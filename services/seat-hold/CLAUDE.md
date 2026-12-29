# seat-hold

Authoritative seat holds with a TTL: no seat is held by two people. Project-wide rules: see the root CLAUDE.md.

## Run

All commands from `services/seat-hold/`:

```
docker compose up -d --wait seat-hold-db         # from the repo root; Postgres on localhost:5436
cargo test                                       # creates testing_seat_hold_db, see tests/common/db.rs
cargo fmt && cargo clippy --all-targets -- -D warnings
```

After changing a query or a migration, update the offline cache (needs `sqlx-cli` 0.9.0):

```
export DATABASE_URL=postgres://postgres:password@localhost:5436/seat_hold_db
sqlx migrate run
SQLX_OFFLINE=false cargo sqlx prepare
```

The pre-commit hook `seat-hold-contract` regenerates `contracts/seat-hold.openapi.json`.

## Run in Docker

From the repo root. The port is not published: clients go through the gateway.

```
docker compose up -d --wait --build              # db -> seat-hold-migrate -> seat-hold
```

## Settings

| Variable | Default | Meaning |
|---|---|---|
| `DB__HOST`, `DB__NAME`, `DB__USER`, `DB__PASS` | required | Postgres connection |
| `DB__PORT` | 5432 | Postgres port |
| `AUTH__USER_TOKEN_PUBLIC_KEYS` | none | JSON list of the gateway's public keys, each the `x` of a JWK (32 bytes in base64url); the service does not start without one, `migrate` needs none |
| `POOL__MAX_CONNECTIONS` | 10 | connection pool size |
| `POOL__ACQUIRE_TIMEOUT_SECONDS` | 5 | wait for a connection; `/ready` fails after this time |
| `POOL__LOCK_TIMEOUT_SECONDS` | 1 | Postgres `lock_timeout` of every service session: a statement waiting longer for a lock fails with 503; 0 turns it off |
| `POOL__STATEMENT_TIMEOUT_SECONDS` | 5 | Postgres `statement_timeout`: below the gateway's timeout, so seat-hold answers first; 0 turns it off |
| `MIGRATIONS__LOCK_TIMEOUT_SECONDS` | 2 | the `migrate` binary's session gives up a lock after this, so it never queues queries behind it |
| `MIGRATIONS__ATTEMPTS` | 10 | runs of the migrations when a lock was not available; then `migrate` fails and the service is not started |
| `MIGRATIONS__RETRY_BASE_DELAY_SECONDS`, `MIGRATIONS__MAX_RETRY_DELAY_SECONDS` | 1, 15 | the pause before the next run doubles up to the maximum |
| `HOLDS__TTL_SECONDS` | 300 | how long a hold lasts |
| `HOLDS__PAYMENT_TTL_SECONDS` | 900 | how long a hold lasts once extended for a payment |
| `HOLDS__MAX_SEATS` | 10 | seats in one request |
| `HOLDS__MAX_SEATS_PER_USER` | 10 | seats one user may hold at once for one event; sold seats do not count |
| `HOLDS__CLEANUP_INTERVAL_SECONDS` | 60 | how often expired rows are removed |
| `HOLDS__CLEANUP_BATCH_SIZE` | 1000 | rows removed in one statement |
| `HOLDS__IDEMPOTENCY_RETENTION_SECONDS` | 86400 | how long a used `Idempotency-Key` is remembered |
| `OTEL_EXPORTER_OTLP_ENDPOINT` | none | OTLP/HTTP collector; without it nothing is exported |
| `OTEL_SERVICE_NAME` | `unknown_service` | `seat-hold` in compose |
| `PORT` | 8000 | listening port: `/api`, `/health` and `/ready` |
| `INTERNAL_PORT` | 8001 | `/internal` only, for booking's saga |
| `LOGGING__FORMAT` | `JSON` | `JSON` or `PRETTY` |
| `LOGGING__LEVEL` | `INFO` | `ERROR`, `WARN`, `INFO`, `DEBUG`, `TRACE` |

## Notes

- Migrations are SQL files in `migrations/`, embedded into the `migrate` binary. It connects without a statement
  timeout (`build_migration_pool`), since an index or a backfill may take minutes, but with a short lock timeout and
  retries (`core/migrations.rs`, `tests/migration_locks.rs`). An index built `CONCURRENTLY` that fails, for example on
  the lock timeout while a long transaction runs, stays behind invalid; each attempt first drops invalid indexes, under
  the migrator's advisory lock, so it never drops one another `migrate` is building.
- A lock held by someone else costs a request, not the pool: the service's sessions start with `lock_timeout` and
  `statement_timeout`, and Postgres cancels the waiting statement (55P03, 57014), which answers 503 and gives the
  connection back. A deadlock or serialization victim, a database that is shutting down, starting or out of
  connections, and a lost connection answer 503 too (`core/errors.rs`, `tests/database_errors.rs`). It does not remove
  the lock: while a migration locks `holds`, every write to it fails, but reads and `/ready` go on.
  `tests/session_limits.rs`; the concurrency tests run with the same limits, except the per-user limit test: its twenty
  requests queue on one lock, and on a slow CI runner the last waited past `lock_timeout` and answered 503.
- The trace comes from the gateway: a valid `traceparent` is continued, an invalid one starts a new trace that is not
  recorded (ADR 0006: a trace starts only at the gateway). `core/telemetry/` mirrors the gateway's: a server span per
  request named by route template, `http.server.request.duration` with `error.type` = the error code, and
  `db.client.connection.count` for the pool. sqlx makes no spans, so each repository function opens one with
  `let _span = db_span("INSERT", "holds");`; the context is attached to the task, so it needs no extra argument.
  The per-user lock shows as `SELECT pg_advisory_xact_lock`. Histograms are exponential. The resource has
  `service.instance.id`, set at start as in the gateway, so the collector exposes a `target_info` for seat-hold.
- `POST /api/v1/holds` takes all seats or none, see ADR 0003. The owner is the user of `X-User-Token`, which the
  gateway signs (ADR 0020, `core/user_token.rs`, `tests/user_token.rs`); a plain `X-User-Id` on the public port gets 401.
- Before its transaction, `POST /api/v1/holds` reads who holds the seats and answers 409 at once when another user does:
  the insert's `ON CONFLICT` locks the row even to refuse, so refusals for a hot seat would queue on one lock and hold
  pooled connections. The read only refuses; the insert decides. A seat held by the same user goes the full way, so a repeat
  with an `Idempotency-Key` still replays.
- A user holds at most `HOLDS__MAX_SEATS_PER_USER` seats of one event; more get 409 `hold_limit_reached`. The requests of one user
  for one event take turns on an advisory lock inside the transaction, so two of them cannot count the same free places;
  other users never wait for it.
- `POST /api/v1/holds` takes an optional `Idempotency-Key`, per user. A repeat of a success returns the first response
  from `hold_requests`, even after the hold ended and another user took the seats: the key is looked up before the
  seats. The key is written first in the same transaction: a concurrent repeat waits on it, and a refused request
  rolls it back, so it can be tried again. The same key with another request gets 422.
- `GET /internal/v1/holds/{hold_id}`, `POST .../extend` and `.../confirm` are for booking. The gateway does not route `/internal`:
  a client must not confirm a hold without paying. Both are safe to repeat, and both answer 409 when the hold is gone.
  They take the user from `X-User-Id` (`NamedUserId`): the saga calls minutes after the request, when a token has expired.
  They have a port of their own, 8001, which in the cluster only booking-saga may reach (ADR 0019): a `NetworkPolicy`
  matches a port, not a path. booking reads any 404 as "no such hold" and fails the order, so a route the saga calls
  moves in two releases: serve it in both places, then remove the old one (TIK-134).
- Only the first `extend` adds time (`extended_at`); later ones return the time left. A declined card keeps the hold, but new
  orders cannot keep a seat for ever: a hold lasts at most `TTL_SECONDS` plus `PAYMENT_TTL_SECONDS`. Taking over an expired
  seat clears the mark.
- A confirmed seat is sold: it never expires, cannot be released, and the cleanup leaves it alone.
- A client that goes away (the gateway's timeout does) makes hyper drop the handler's future at its current `.await`
  (`tests/cancellation.rs`). Before `COMMIT` nothing is left: sqlx queues a `ROLLBACK` for the dropped transaction and
  runs it when the connection goes back to the pool. But the query already sent keeps waiting in Postgres: dropping
  the future does not cancel it, so a pooled connection stays busy until the lock it waits for frees or
  `lock_timeout` ends. During `COMMIT` the hold is made and the client never hears of it: a repeat with the same
  `Idempotency-Key` gets it back, and one without a key gets 409 `already_held_by_you`.
- A repeat by the holder of the seats (every seat refused is the requester's own unexpired hold) answers 409
  `already_held_by_you` with the ids of those holds in `details`, so a lost answer does not lock the seats away
  from their owner (`tests/already_held.rs`). Without a key it is checked before the per-user limit, so a user at
  the limit gets it too; with a key the request goes the full way, so a concurrent repeat still replays. A sold
  seat, or one held by someone else, stays `conflict`.
- `DELETE /api/v1/holds/{hold_id}` always answers 204, so a retry is safe. Another user's hold stays untouched.
- Background job: `holds/cleanup_job.rs` removes expired rows. Correctness does not depend on it, and replicas need no coordination.
- `/ready` checks the database; the pool connects lazily, so the service starts during an outage.
- The database loads `pg_stat_statements` (time per statement; compose `command`, the StatefulSet's `args`). The view
  appears after `CREATE EXTENSION IF NOT EXISTS pg_stat_statements` as `postgres` in `seat_hold_db`, run by hand once per
  data volume: it is a diagnostic, not something the service needs. Sample `pg_stat_activity` with short queries
  (`\watch`), never from one long transaction: that holds back the cleanup of deleted holds and slowed holds 3 times (TIK-112).
- A long transaction anywhere on the server keeps every hold deleted meanwhile, and a query that walks many holds reads
  them all. The per-user limit counts through `ix_holds_held_by_owner`, which holds only this user's rows; expiry is a
  `FILTER`, because as a `WHERE` condition the planner picked `ix_holds_expires_at` (it does not see deleted rows) and
  read the holds of every event. The database ends a transaction left idle for 60 s (`idle_in_transaction_session_timeout`),
  a forgotten `BEGIN` in psql included; a running one is not limited (TIK-113).
- `core/time.rs` is the only module that names the date-time library (`time`): code uses `Timestamp`, `now()` and
  `parse()` from it. A field in a response or an event adds `#[serde(with = "rfc3339")]` (RFC 3339 text) and, in the API,
  `#[schema(value_type = String, format = DateTime)]`, since utoipa does not know the alias.
