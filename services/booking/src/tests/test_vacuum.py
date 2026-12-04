import asyncio

import pytest
from sqlalchemy import text

from core import vacuum

pytestmark = pytest.mark.anyio


async def test_an_open_transaction_with_an_id_is_reported_until_it_ends(async_engine):
    async with async_engine.connect() as conn:
        await conn.execute(text("SELECT pg_current_xact_id()"))
        await asyncio.sleep(1.1)
        await vacuum.probe()
        assert vacuum.latest is not None
        assert vacuum.latest.oldest_transaction_seconds >= 1.0
        await conn.rollback()

    await vacuum.probe()

    assert vacuum.latest.oldest_transaction_seconds < 1.0


async def test_dead_rows_of_the_polled_tables_and_the_xid_age_are_reported():
    await vacuum.probe()

    assert vacuum.latest is not None
    assert set(vacuum.latest.dead_rows) == {"orders", "outbox"}
    assert vacuum.latest.xid_age > 0
