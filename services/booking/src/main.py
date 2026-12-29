import asyncio
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager

from fastapi import FastAPI
from fastapi.exceptions import RequestValidationError
from starlette.exceptions import HTTPException

from core import replication, vacuum
from core.exceptions import AppException
from core.health import router as health_router
from core.logging import configure_logging
from core.middlewares.exception_handler import (
    app_exception_handler,
    http_exception_handler,
    unhandled_exception_handler,
    validation_exception_handler,
)
from core.middlewares.trace_context import TraceContextMiddleware
from core.settings import settings
from core.telemetry import setup as setup_telemetry
from core.user import get_user_token_verifier
from routes import internal_router, router

configure_logging()


@asynccontextmanager
async def lifespan(_: FastAPI) -> AsyncGenerator[None]:
    """Background jobs: the probe in core/vacuum.py, and with a replica the one in
    core/replication.py."""
    get_user_token_verifier()
    stop = asyncio.Event()
    probes = [
        asyncio.create_task(
            vacuum.run(interval=settings.VACUUM.PROBE_INTERVAL_SECONDS, stop=stop)
        )
    ]
    if settings.DB_REPLICA is not None:
        probes.append(
            asyncio.create_task(
                replication.run(
                    interval=settings.REPLICATION.PROBE_INTERVAL_SECONDS,
                    stop=stop,
                )
            )
        )
    yield
    stop.set()
    await asyncio.gather(*probes)


# No spans per dependency or serialization: instrumentation lives at the edges.
app = FastAPI(title="booking", telemetry={"operation_spans": False}, lifespan=lifespan)

app.add_middleware(TraceContextMiddleware)
app.include_router(router)
app.include_router(internal_router)
app.include_router(health_router)
app.add_exception_handler(AppException, app_exception_handler)
app.add_exception_handler(RequestValidationError, validation_exception_handler)
app.add_exception_handler(HTTPException, http_exception_handler)
app.add_exception_handler(Exception, unhandled_exception_handler)
setup_telemetry()
