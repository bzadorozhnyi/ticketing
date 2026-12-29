from enum import StrEnum
from typing import Literal

from pydantic import BaseModel
from pydantic_settings import BaseSettings, SettingsConfigDict


class DBSettings(BaseModel):
    NAME: str
    USER: str
    PASS: str
    HOST: str
    PORT: int = 5432
    CONNECT_TIMEOUT_SECONDS: float = 5
    POOL_PRE_PING: bool = True
    # The wait for a connection of the pool, then Postgres's own limits on each
    # statement; 0 turns either of the last two off.
    POOL_TIMEOUT_SECONDS: float = 5
    LOCK_TIMEOUT_SECONDS: float = 1
    STATEMENT_TIMEOUT_SECONDS: float = 5

    @property
    def url(self) -> str:
        return f"postgresql+asyncpg://{self.USER}:{self.PASS}@{self.HOST}:{self.PORT}/{self.NAME}"


class LogFormat(StrEnum):
    JSON = "JSON"
    PRETTY = "PRETTY"


class MigrationSettings(BaseModel):
    LOCK_TIMEOUT_SECONDS: float = 2
    ATTEMPTS: int = 10
    RETRY_BASE_DELAY_SECONDS: float = 1
    MAX_RETRY_DELAY_SECONDS: float = 15


class LoggingSettings(BaseModel):
    FORMAT: LogFormat = LogFormat.JSON
    LEVEL: str = "INFO"


class RabbitMQSettings(BaseModel):
    HOST: str = "localhost"
    PORT: int = 5672
    USER: str = "ticketing"
    PASS: str = "password"
    PREFETCH_COUNT: int = 10

    @property
    def url(self) -> str:
        return f"amqp://{self.USER}:{self.PASS}@{self.HOST}:{self.PORT}/"


class OutboxSettings(BaseModel):
    POLL_INTERVAL_SECONDS: float = 0.5
    BATCH_SIZE: int = 100
    PUBLISH_TIMEOUT_SECONDS: float = 5


class UpstreamSettings(BaseModel):
    SEAT_HOLD_URL: str = "http://seat-hold:8001"  # its internal port
    CATALOG_URL: str = "http://catalog:8000"
    CONNECT_TIMEOUT_SECONDS: float = 1
    TIMEOUT_SECONDS: float = 3


class AuthSettings(BaseModel):
    # Public halves of the key the gateway signs the user with, as the `x` of a JWK.
    # Only the API needs them, and it does not start without one (core/user.py).
    USER_TOKEN_PUBLIC_KEYS: list[str] = []


class SagaSettings(BaseModel):
    # Which saga runs a new order; an order keeps its engine (ADR 0018).
    ENGINE: Literal["builtin", "temporal"] = "builtin"
    POLL_INTERVAL_SECONDS: float = 0.5
    RETRY_BASE_DELAY_SECONDS: float = 1
    MAX_RETRY_DELAY_SECONDS: float = 30
    PAYMENT_COMMANDS_QUEUE: str = "payment.commands"
    PAYMENT_REPLIES_QUEUE: str = "payment.replies"
    REPLY_TIMEOUT_SECONDS: float = 30
    REPLY_WAIT_SECONDS: float = 30
    MAX_REPLY_WAIT_SECONDS: float = 120
    GIVE_UP_AFTER_SECONDS: float = 600


class TemporalSettings(BaseModel):
    """The second saga engine, an experiment (ADR 0018)."""

    ADDRESS: str = "temporal:7233"
    NAMESPACE: str = "default"
    TASK_QUEUE: str = "orders"


class BreakerSettings(BaseModel):
    WINDOW: int = 10
    MIN_CALLS: int = 5
    FAILURE_PERCENT: int = 50
    OPEN_SECONDS: float = 10


class ReplicationSettings(BaseModel):
    PROBE_INTERVAL_SECONDS: float = 5


class VacuumSettings(BaseModel):
    PROBE_INTERVAL_SECONDS: float = 15


class FaultSettings(BaseModel):
    CRASH_RATE: float = 0


class Settings(BaseSettings):
    SERVICE_NAME: str = "booking"
    DB: DBSettings
    MIGRATIONS: MigrationSettings = MigrationSettings()
    # A streaming replica for reads that may lag behind (GET /orders/{id}); without it
    # they go to DB.
    DB_REPLICA: DBSettings | None = None
    REPLICATION: ReplicationSettings = ReplicationSettings()
    VACUUM: VacuumSettings = VacuumSettings()
    LOGGING: LoggingSettings = LoggingSettings()
    AUTH: AuthSettings = AuthSettings()
    RABBITMQ: RabbitMQSettings = RabbitMQSettings()
    OUTBOX: OutboxSettings = OutboxSettings()
    UPSTREAMS: UpstreamSettings = UpstreamSettings()
    SAGA: SagaSettings = SagaSettings()
    TEMPORAL: TemporalSettings = TemporalSettings()
    BREAKER: BreakerSettings = BreakerSettings()
    FAULTS: FaultSettings = FaultSettings()

    # No env_file: this reads only os.environ. Docker compose sets the values
    # directly; tests/conftest.py loads .env.test before anything is imported.
    model_config = SettingsConfigDict(env_nested_delimiter="__")


settings = Settings()
