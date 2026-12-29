use axum::Router;
use reqwest::Client;
use seat_hold::app::{AppState, build_app, build_internal_app};
use seat_hold::core::db::DbPool;
use seat_hold::core::settings::HoldSettings;
use seat_hold::core::user_token::UserTokenVerifier;
use tokio::net::TcpListener;

use super::telemetry;
use super::user_token::DEV_PUBLIC_KEY;

pub async fn spawn_service<D: DbPool>(db: D) -> String {
    spawn_service_with(db, HoldSettings::default()).await
}

pub async fn spawn_service_with<D: DbPool>(db: D, holds: HoldSettings) -> String {
    serve(build_app(state(db, holds))).await
}

/// The internal port of the service.
pub async fn spawn_internal_service<D: DbPool>(db: D) -> String {
    serve(build_internal_app(state(db, HoldSettings::default()))).await
}

fn state<D: DbPool>(db: D, holds: HoldSettings) -> AppState<D> {
    let user_tokens =
        UserTokenVerifier::new(&[DEV_PUBLIC_KEY.to_owned()]).expect("a valid public key");
    AppState {
        db,
        holds,
        user_tokens,
    }
}

async fn serve(app: Router) -> String {
    telemetry::spans();
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("a free port");
    let addr = listener.local_addr().expect("a bound address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{addr}")
}

pub fn client() -> Client {
    Client::builder()
        .no_proxy()
        .build()
        .expect("a valid test client")
}
