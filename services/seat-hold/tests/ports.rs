mod common;

use axum::http::StatusCode;
use common::db::TestPool;
use common::factories::hold_factory;
use common::service::{client, spawn_internal_service, spawn_service};
use reqwest::Method;
use uuid::Uuid;

const USER: &str = "user-1";

async fn status(service: &str, method: Method, path: &str) -> StatusCode {
    client()
        .request(method, format!("{service}{path}"))
        .header("x-user-id", USER)
        .send()
        .await
        .expect("a service response")
        .status()
}

#[tokio::test]
async fn the_internal_port_serves_nothing_public() {
    let service = spawn_internal_service(TestPool::new().await).await;
    let hold = format!("/api/v1/holds/{}", Uuid::now_v7());

    assert_eq!(
        status(&service, Method::POST, "/api/v1/holds").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status(&service, Method::DELETE, &hold).await,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn the_public_port_does_not_serve_a_hold_on_internal_routes() {
    let pool = TestPool::new().await;
    let public = spawn_service(pool.clone()).await;
    let internal = spawn_internal_service(pool.clone()).await;
    let row = hold_factory()
        .pool(&pool)
        .owner_id(USER.to_owned())
        .call()
        .await;
    let hold = format!("/internal/v1/holds/{}", row.hold_id);

    for (method, path) in [
        (Method::GET, hold.clone()),
        (Method::POST, format!("{hold}/extend")),
        (Method::POST, format!("{hold}/confirm")),
    ] {
        assert_eq!(
            status(&public, method.clone(), &path).await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(status(&internal, method, &path).await, StatusCode::OK);
    }
}
