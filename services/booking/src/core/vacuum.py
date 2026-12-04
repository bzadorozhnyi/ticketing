"""What keeps VACUUM from removing deleted rows, and how many it has not removed yet,
read by a background job of the API process every few seconds and exported as gauges
(core/telemetry.py). Runs with or without a replica.
"""

import asyncio
from contextlib import suppress

from loguru import logger
from pydantic import BaseModel
from sqlalchemy import text

from core.db import engine

# The open transaction of a client that started longest ago, while it holds back the
# cleanup horizon: it has a transaction id or a snapshot in use. Until it ends, VACUUM
# removes no row deleted after it began, in any database of the server, and the saga's
# and the relay's polls read more of the dead rows each time. An idle one is ended after
# a minute (idle_in_transaction_session_timeout, TIK-129); a running one is not. Other
# users' sessions are visible with pg_monitor, as for core/replication.py.
OLDEST_TRANSACTION = text(
    "SELECT coalesce(extract(epoch FROM max(now() - xact_start)), 0) "
    "FROM pg_stat_activity "
    "WHERE backend_type = 'client backend' AND pid <> pg_backend_pid() "
    "AND (backend_xid IS NOT NULL OR backend_xmin IS NOT NULL)"
)
# Rows deleted or replaced and not yet removed, in the two tables the workers poll.
DEAD_ROWS = text(
    "SELECT relname, n_dead_tup FROM pg_stat_user_tables "
    "WHERE schemaname = 'public' AND relname IN ('orders', 'outbox')"
)
# Transactions since the oldest row not yet frozen in this database. Autovacuum forces a
# vacuum of every table at autovacuum_freeze_max_age (200 million); near 2 billion the
# server stops assigning transaction ids, that is, it refuses every write.
XID_AGE = text(
    "SELECT age(datfrozenxid) FROM pg_database WHERE datname = current_database()"
)


class VacuumState(BaseModel):
    oldest_transaction_seconds: float
    dead_rows: dict[str, int]
    xid_age: int


# The latest measurement; None until the first probe or after a failed one.
latest: VacuumState | None = None


async def probe() -> None:
    global latest
    async with engine.connect() as connection:
        oldest = (await connection.execute(OLDEST_TRANSACTION)).scalar_one()
        dead = (await connection.execute(DEAD_ROWS)).all()
        xid_age = (await connection.execute(XID_AGE)).scalar_one()
    latest = VacuumState(
        oldest_transaction_seconds=float(oldest),
        dead_rows={row.relname: row.n_dead_tup for row in dead},
        xid_age=xid_age,
    )


async def run(*, interval: float, stop: asyncio.Event) -> None:
    global latest
    while not stop.is_set():
        try:
            await probe()
        except Exception as exc:
            latest = None
            logger.bind(error=repr(exc)).warning("VACUUM probe failed")
        with suppress(TimeoutError):
            async with asyncio.timeout(interval):
                await stop.wait()
