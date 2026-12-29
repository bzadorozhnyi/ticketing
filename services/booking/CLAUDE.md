# booking

Orders, idempotency keys, saga orchestrator with persisted state. Project-wide rules: see the root CLAUDE.md.

## Run

All commands from `services/booking/`:

```
docker compose up -d --wait booking-db          # from the repo root; Postgres on localhost:5434
cp .env.example .env && cp .env.test.example .env.test
cd src && set -a && . ../.env && set +a && uv run uvicorn main:app --reload
uv run pytest                                    # creates and drops testing_booking_db
uv run alembic -c src/alembic.ini upgrade head   # needs DB__* in the environment
```

The pre-commit hook `contract` regenerates `contracts/booking.openapi.json`.
If the API changed, the commit stops: review the diff, `git add` the file, and commit again.

## Run in Docker

From the repo root. The port is not published: clients go through the gateway.
For a direct call, `docker compose run --rm -p 8002:8000 booking` starts a second container on `localhost:8002`.

```
docker compose up -d --wait --build                     # db -> booking-migrate -> booking
```

## The caller

The API takes the user from `X-User-Token`, which the gateway signs (ADR 0020, `core/user.py`), and does not start without
`AUTH__USER_TOKEN_PUBLIC_KEYS`, a JSON list of public keys. The saga and the relay need none: they name the user to
seat-hold's `/internal` with `X-User-Id`, minutes after the request, when a token has expired. Tests sign with the
development key (`tests/helpers/user_token.py`).

## Telemetry

See ADR 0006; `core/telemetry.py` follows catalog's. One trace per order, from the gateway to `confirmed`:
- `orders.traceparent` and `outbox.traceparent` are filled by a column default, `current_traceparent()`, in the same
  INSERT as the row, so no use case or repository handles them.
- `continue_trace()` gives the later work a span in that trace: a saga step (`saga {step}`, in `SagaRunner`), a publish
  (`publish {queue}`, a producer span in the relay, whose `traceparent` the message carries) and a reply (a consumer span).
- `HttpClient` makes a client span per call to seat-hold or catalog and sends its `traceparent`; it uses aiohttp,
  which has no instrumentation here.
- A trace starts only at the gateway: the polls of the saga and the relay and the health checks are not recorded.
- A failure caught to retry (a saga step, a reply) calls `mark_span_failed()`, so its span ends in error: the collector keeps
  traces by that (ADR 0010). A breaker that postpones a step is not a failure of the step.
- Metrics: `http.server.request.duration` (FastAPI), `http.client.request.duration` (upstream, status),
  `booking.saga.steps` (step, outcome `ran`/`postponed`/`failed`), `booking.outbox.publish.delay` (how long a command
  waited for the relay, from the INSERT: `outbox.created_at` is `clock_timestamp()`, since `now()` is the start of a
  saga step's transaction, before its calls to other services), `booking.order.duration` (creation to `confirmed` or
  `failed`, outcome, `failure_reason` of a failed one; the purchase SLO),
  `db.client.connection.count`. Each process has its own `OTEL_SERVICE_NAME`:
  `booking`, `booking-saga`, `booking-relay`.
- A use case that ends an order returns `FinishedOrder`, and one that changed nothing returns None, so a repeated
  reply is not counted twice; `SagaRunner` and `PaymentReplyConsumer` record the duration after the commit.
- A process killed with buffered spans loses up to about 5 s of them. Not measured yet: a relay crash after a publish
  should show as two publish and two consumer spans, the duplicate that at-least-once delivery allows.

## Payment tokens

A token lives in `order_payment_tokens`, apart from the order: the saga needs it only until the charge, and every move
to `confirmed` or `failed` deletes it in the same transaction. `POST /orders` writes the order and its token in one
statement, the token only for an order it created. A repeat of `POST /orders` is compared with `request_fingerprint`,
a sha256 of the hold and the token. An order in flight without a token row is a bug: its step fails and is retried.
The move out of `orders.payment_token` took five releases (TIK-64, 66, 67, 68, 69; ADR 0008).

## Read replica

See ADR 0007 and `infra/replication/README.md`. `GET /orders/{id}` reads from `booking-db-replica` (`DB_REPLICA__HOST`,
`__NAME`, `__USER`, `__PASS`); everything else uses `DB`. Without `DB_REPLICA` those reads go to the primary.
In the cluster CloudNativePG runs the primary (`booking-db-rw`) and two replicas (`booking-db-ro`), see ADR 0012.
- Read-your-writes (`core/consistency.py`): `POST /orders` returns `X-Consistency-Token`; a `GET` that sends it reads
  from the replica if it has that write, else from the primary; it does not wait (TIK-65). Without a token, an order the replica does not have yet is read from the primary. A replica that cannot be
  reached sends reads to the primary, and so does a read the replica cancels for a conflict with its WAL replay
  (40001, reason `conflict`). `db.replica.reads` (source, reason) counts it.
- `pg_lsn` parameters go to asyncpg as text and are cast in SQL: asyncpg would encode a `pg_lsn` as an integer.
- Background job of the API process, only with a replica: `core/replication.py` reads every replica's lag
  (`pg_stat_replication.replay_lag`) and the WAL its slot keeps from the primary every `REPLICATION__PROBE_INTERVAL_SECONDS`
  (5), exported per physical slot (`db.replication.slot`) as `db.replica.lag` and `db.replication_slot.retained`.
  The role needs `pg_monitor`, or Postgres hides the replicas' state; the superuser of compose has it.
- Tests: `get_replica_session` is overridden like `get_session`; the `lagging_replica` fixture gives it another
  connection, which does not see the test's uncommitted order, as a lagging replica does not.

## Database limits

A lock held by someone else costs a request, not the pool. Every session starts with `lock_timeout`
(`DB__LOCK_TIMEOUT_SECONDS`, 1) and `statement_timeout` (`DB__STATEMENT_TIMEOUT_SECONDS`, 5), and a request waits
`DB__POOL_TIMEOUT_SECONDS` (5) for a connection. Each ends in a 503 (`is_timeout` in `core/db.py`); a repeat of
`POST /orders` is safe by its key. The gateway waits 10 s, so booking answers first.
- The saga, the relay and the Temporal worker set both timeouts to 0 (compose, `infra/k8s/apps/booking.yaml`): nobody
  queues behind them, and a payment reply is meant to wait for the worker on its order. Migrations have their own engine.
- A timed out read of the replica answers 503 and does not go to the primary, which would then carry the replica's load.

## Temporal (experiment)

See ADR 0018. A second engine for the purchase saga, beside `SagaRunner`, which stays the default and is not removed.
- `SAGA__ENGINE` (`builtin` or `temporal`) is the engine of new orders; `orders.saga_engine` keeps it, so an order in
  flight is finished by the engine that started it. `lock_next_due` takes only `builtin` orders.
- `orders/workflows/order_workflow.py` is the saga as one function, with the rules of `SagaRunner`: before the charge
  it gives up after `GIVE_UP_AFTER_SECONDS`; confirm and refund never give up. `activities.py` holds its side effects,
  each safe to repeat. The workflow imports only through `workflow.unsafe.imports_passed_through()` and calls no clock
  or I/O of its own: a replay must take the same path.
- Background job: `python -m scripts.temporal_worker` (`booking-temporal-worker`, compose profile `temporal`) runs the
  workflow and `WorkflowStarter`, which starts the workflow of each new Temporal order every `POLL_INTERVAL_SECONDS`:
  the order is committed by the API and the workflow lives in Temporal, so the two cannot be written together.
  A start uses `REJECT_DUPLICATE`: Temporal's default would run a finished order's saga again.
- The payment token never enters the workflow: `send_charge` reads it from the database. Temporal keeps a workflow's
  input and results in its history.
- Commands go to RabbitMQ from the activities, not through the outbox: Temporal runs the next step after a crash.
  Replies of a Temporal order become signals in `PaymentReplyConsumer` (`booking-saga`); a reply for a finished
  workflow is acknowledged and dropped.
- The server sees a dead worker only by timeouts, so they set the recovery (TIK-118): each activity's
  `start_to_close_timeout` sits a little above its longest legitimate run (`ACTIVITY_TIMEOUTS`; lower would repeat
  slow calls still alive); every activity heartbeats every 0.5 s (`Heartbeats` interceptor in `core/temporal.py`)
  against a 2 s `heartbeat_timeout`; a workflow task times out after 2 s and a dead worker's sticky queue after 3 s.
- `core/temporal.py` is the only module that builds Temporal's client and worker (`TEMPORAL__ADDRESS`, `__NAMESPACE`,
  `__TASK_QUEUE`); it connects on first use.
- `tests/test_order_workflow.py` runs every branch against Temporal's test server with time skipped. The SDK downloads
  the server (about 66 MB) into the temp directory on the first run.
- Try it: `SAGA_ENGINE=temporal docker compose --profile temporal up -d --wait --build`; the UI is on `localhost:8233`.

## Internal API

`POST /internal/v1/orders/existing` (`orders/endpoints/internal/`): which of the given orders exist, up to 1,000 a
request, read from the primary. payment checks its charges against it (ADR 0013). The gateway does not route `/internal`.

## Layout notes

- Code lives in `src/` and is imported without a package prefix (`from core.db import ...`);
  pytest and ty use `src` as the import root.
- `core/` is copied from catalog, not shared: services stay independent. A fix there may need repeating in each service.
- Property tests with Hypothesis: `tests/test_breaker_model.py` runs the circuit breaker against a model of its rules
  on generated calls, results, cancellations and time. `event()` in the model shows in
  `pytest --hypothesis-show-statistics` how often each transition was reached; check it after changing the rules, or a
  passing test may never have tried them. Found examples are kept in `.hypothesis/` (not committed) and replayed first.
- `tests_e2e/test_saga_differential.py` runs one generated scenario of seat-hold, catalog and payment through both
  engines, the saga through real commits and `PaymentReplyConsumer`, the workflow on Temporal's test server, and
  compares both with a model of the rules (`expected()`). Final results are compared, not counts of repeated commands.
  The driver counts outbox commands by type: rows come back in no particular order after deletes.
- Cancellation (`tests_e2e/test_cancellation.py`): Starlette does not cancel an endpoint whose client went away, so
  `POST /orders` runs on and makes the order; the required `Idempotency-Key` finds it again. An `asyncio.timeout` that
  cancels a coroutine in the middle of a query also cancels the query in Postgres (asyncpg sends a cancel request),
  so a reply cut off by `REPLY_TIMEOUT_SECONDS` leaves no query waiting and no transaction open.
- The `probe_routes` fixture (`tests/helpers/probe_routes.py`) gives tests failures a real route cannot produce on demand.
- `src/tests_e2e/` has real commits and several connections: run it with `uv run pytest src/tests_e2e`. It needs RabbitMQ.
- The outbox relay is a background job: `python -m scripts.relay`, the `booking-relay` service in compose.
  Payment declares its queues, so booking only publishes: a message for a queue that does not exist stays in the outbox.
- The saga worker is a background job too: `python -m scripts.saga`, the `booking-saga` service in compose.
  Recovery lives there as well: a step that waits for payment has a timer in `next_attempt_at`.
- Calls to seat-hold and catalog go through a circuit breaker per upstream (`core/breaker.py`, `BREAKER__*`).
  While it is open, `HttpClient` raises `CircuitOpenError` without a call, and the saga postpones the order until
  the breaker may probe. It mirrors the gateway's breaker; a shared library or a service mesh comes if services multiply.
- `crash_point(name)` (`core/faults.py`) kills the process with the probability in `FAULTS__CRASH_RATE`, 0 by default.
  It is for crash experiments only; the points are `after_extend`, `after_publish`, `after_reply_commit`, `after_confirm`,
  the same names in the saga and in the Temporal activities.
  Alembic autogenerate does not see a `CHECK` on an existing table: add it to the migration by hand.
