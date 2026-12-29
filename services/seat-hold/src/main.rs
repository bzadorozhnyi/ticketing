use std::error::Error;

use seat_hold::app::{AppState, build_app, build_internal_app};
use seat_hold::core::db::build_pool;
use seat_hold::core::logging;
use seat_hold::core::settings::Settings;
use seat_hold::core::shutdown::shutdown_signal;
use seat_hold::core::telemetry::init as telemetry;
use seat_hold::core::telemetry::metrics::metrics;
use seat_hold::core::user_token::UserTokenVerifier;
use seat_hold::holds::cleanup_job;
use seat_hold::holds::use_cases::cleanup_expired_holds::CleanupExpiredHoldsUseCase;
use tokio::net::TcpListener;
use tokio::signal::unix::{SignalKind, signal};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let telemetry = telemetry::init()?;
    let settings = Settings::from_env()?;
    logging::init(&settings.logging)?;
    let user_tokens = UserTokenVerifier::new(&settings.auth.user_token_public_keys)?;

    let db = build_pool(&settings);
    metrics().observe_pool(db.clone());
    let cleanup = CleanupExpiredHoldsUseCase::new(
        db.clone(),
        settings.holds.cleanup_batch_size,
        settings.holds.idempotency_retention,
    );
    let cleanup_job = tokio::spawn(cleanup_job::run(cleanup, settings.holds.cleanup_interval));

    let state = AppState {
        db,
        holds: settings.holds,
        user_tokens,
    };
    let public_listener = TcpListener::bind(("0.0.0.0", settings.port)).await?;
    let internal_listener = TcpListener::bind(("0.0.0.0", settings.internal_port)).await?;
    let public = axum::serve(public_listener, build_app(state.clone()))
        .with_graceful_shutdown(shutdown_signal(signal(SignalKind::terminate())?));
    let internal = axum::serve(internal_listener, build_internal_app(state))
        .with_graceful_shutdown(shutdown_signal(signal(SignalKind::terminate())?));

    tracing::info!(
        port = settings.port,
        internal_port = settings.internal_port,
        "Seat-hold started"
    );
    tokio::try_join!(public, internal)?;
    cleanup_job.abort();
    telemetry.shutdown();
    tracing::info!("Seat-hold stopped");
    Ok(())
}
