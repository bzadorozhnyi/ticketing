"""A lock held by someone else costs a request, not the pool: real commits and several
connections.
"""

import asyncio
import time
import uuid
from collections import Counter
from collections.abc import AsyncIterator, Callable

import pytest
from fastapi import status
from sqlalchemy import delete, text
from sqlalchemy.ext.asyncio import AsyncEngine, async_sessionmaker

from core.db import build_engine
from core.settings import settings
from orders.models.order import Order
from tests.helpers.user_token import user_token

pytestmark = pytest.mark.anyio

# SQLAlchemy's defaults: 5 connections and 10 of overflow.
POOL_SIZE = 15
REQUESTS = 40


@pytest.fixture
async def limited(
    async_engine, monkeypatch
) -> AsyncIterator[Callable[..., AsyncEngine]]:
    """Gives the app's sessions an engine with other limits."""
    engines: list[AsyncEngine] = []

    def use(**limits: float) -> AsyncEngine:
        engine = build_engine(settings.DB.model_copy(update=limits))
        engines.append(engine)
        monkeypatch.setattr("core.db.async_session", async_sessionmaker(engine))
        return engine

    yield use
    for engine in engines:
        await engine.dispose()
    async with async_engine.begin() as conn:
        await conn.execute(delete(Order))


@pytest.fixture
async def locked_orders(async_engine):
    """What a migration or a forgotten psql session does: reads go on, writes wait."""
    async with async_engine.connect() as conn:
        await conn.execute(text("LOCK TABLE orders IN EXCLUSIVE MODE"))
        yield conn


async def create_order(client) -> int:
    response = await client.post(
        "/api/v1/orders",
        json={"hold_id": str(uuid.uuid4()), "payment_token": "tok_ok"},
        headers={
            "X-User-Token": user_token("user-1"),
            "Idempotency-Key": str(uuid.uuid4()),
        },
    )
    return response.status_code


async def create_orders_at_once(client) -> Counter[int]:
    """Without the limits these wait as long as the lock is held, here for ever."""
    async with asyncio.timeout(20):
        return Counter(
            await asyncio.gather(*(create_order(client) for _ in range(REQUESTS)))
        )


async def test_a_locked_table_fails_writes_fast_and_gives_the_pool_back(
    real_session_client, limited, locked_orders
):
    engine = limited(LOCK_TIMEOUT_SECONDS=0.2)

    started = time.monotonic()
    answers = await create_orders_at_once(real_session_client)
    elapsed = time.monotonic() - started
    ready = await real_session_client.get("/ready")

    assert answers == {status.HTTP_503_SERVICE_UNAVAILABLE: REQUESTS}
    # 40 requests over 15 connections, 200 ms each: 3 rounds.
    assert elapsed < 3
    assert ready.status_code == status.HTTP_200_OK
    assert engine.sync_engine.pool.checkedout() == 0

    await locked_orders.rollback()
    assert await create_order(real_session_client) == status.HTTP_202_ACCEPTED


async def test_without_a_lock_timeout_the_statement_timeout_still_ends_the_wait(
    real_session_client, limited, locked_orders
):
    limited(LOCK_TIMEOUT_SECONDS=0, STATEMENT_TIMEOUT_SECONDS=0.2)

    answers = await create_orders_at_once(real_session_client)

    assert answers == {status.HTTP_503_SERVICE_UNAVAILABLE: REQUESTS}


async def test_a_pool_with_no_free_connection_answers_503(
    real_session_client, probe_routes, limited
):
    engine = limited(POOL_TIMEOUT_SECONDS=0.2)
    taken = [await engine.connect() for _ in range(POOL_SIZE)]

    started = time.monotonic()
    response = await real_session_client.get("/_probe/db")
    elapsed = time.monotonic() - started
    for connection in taken:
        await connection.close()

    assert response.status_code == status.HTTP_503_SERVICE_UNAVAILABLE
    assert response.json()["code"] == "service_unavailable"
    assert elapsed < 2


async def test_each_session_starts_with_both_timeouts(limited):
    engine = limited(LOCK_TIMEOUT_SECONDS=1.5, STATEMENT_TIMEOUT_SECONDS=5)

    async with engine.connect() as conn:
        limits = (
            await conn.execute(
                text(
                    "SELECT current_setting('lock_timeout'),"
                    " current_setting('statement_timeout')"
                )
            )
        ).one()

    assert tuple(limits) == ("1500ms", "5s")
