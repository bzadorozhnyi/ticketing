mod common;

use axum::Router;
use axum::http::StatusCode;
use axum::http::header::HeaderMap;
use axum::routing::any;
use common::app::{gateway_for, spawn_gateway, test_settings};
use common::client::client;
use common::upstream::{Upstream, spawn_upstream};
use gateway::app::{BuildError, build_app};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, get_current_timestamp};
use serde::Deserialize;

/// The public half of `DEV_USER_TOKEN_KEY`, as the services get it.
const PUBLIC_KEY: &str = "JnylMXfD2egY4SddfJVwwkkRdrf1s6rPU_UeBUbtEzc";

#[derive(Deserialize)]
struct Claims {
    sub: String,
    exp: u64,
}

fn verified(headers: &HeaderMap) -> Claims {
    let mut validation = Validation::new(Algorithm::EdDSA);
    validation.set_audience(&["ticketing-services"]);
    let key = DecodingKey::from_ed_components(PUBLIC_KEY).expect("a public key");
    assert_eq!(headers.get_all("x-user-token").iter().count(), 1);
    decode::<Claims>(&headers["x-user-token"], &key, &validation)
        .expect("a token signed by the gateway")
        .claims
}

fn routes() -> Router {
    Router::new().fallback(any(async || "ok"))
}

async fn gateway_with_mcp() -> (String, Upstream) {
    let upstream = spawn_upstream(routes()).await;
    let mut settings = test_settings(&upstream.url);
    settings.upstreams.mcp_url = Some(upstream.url.parse().expect("a valid url"));
    (spawn_gateway(&settings).await, upstream)
}

#[tokio::test]
async fn an_upstream_that_acts_for_the_user_gets_the_user_signed() {
    let (gateway, upstream) = gateway_with_mcp().await;

    for path in ["/api/v1/holds", "/api/v1/orders/7", "/mcp"] {
        let response = client()
            .post(format!("{gateway}{path}"))
            .header("x-user-token", "forged")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    let received = upstream.received();
    assert_eq!(received.len(), 3);
    for request in received {
        let claims = verified(&request.headers);
        assert_eq!(claims.sub, "user-1");
        assert!(claims.exp <= get_current_timestamp() + 60);
    }
}

#[tokio::test]
async fn catalog_never_holds_a_token_of_the_user() {
    let (gateway, upstream) = gateway_for(routes(), |_| ()).await;

    let response = client()
        .get(format!("{gateway}/api/v1/events"))
        .header("x-user-token", "forged")
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let received = upstream.received();
    assert_eq!(received.len(), 1);
    assert!(!received[0].headers.contains_key("x-user-token"));
}

#[test]
fn an_unusable_key_stops_the_start() {
    for key in ["", "not a key", "MC4CAQAwBQYDK2VwBCIEIPX8"] {
        let mut settings = test_settings("http://127.0.0.1:1");
        key.clone_into(&mut settings.auth.user_token_key);

        assert!(matches!(
            build_app(&settings),
            Err(BuildError::UserTokenKey(_))
        ));
    }
}
