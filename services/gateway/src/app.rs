use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::{any, get};
use axum::{Extension, Router};
use opentelemetry::KeyValue;
use reqwest::Client;
use reqwest::redirect::Policy;

use crate::auth::{TokenVerifier, authenticate};
use crate::errors::GatewayError;
use crate::handlers::{health, proxy};
use crate::limits::concurrency::ConcurrencyLimit;
use crate::limits::rate_limit::limiter::{self, RateLimiter};
use crate::limits::shedding::shed;
use crate::resilience::rotation::RotatingClient;
use crate::settings::{ClientSettings, RetrySettings, Settings};
use crate::telemetry::metrics::metrics;
use crate::telemetry::request::trace_request;
use crate::upstream::{Upstream, UpstreamLimits};
use crate::user_token::{UserTokenSigner, sign_user};

#[derive(Clone)]
pub struct AppState {
    pub client: RotatingClient,
    pub retry: RetrySettings,
}

fn upstream_routes(prefix: &str, upstream: Upstream) -> Router<AppState> {
    Router::new()
        .route(prefix, any(proxy::forward))
        .route(&format!("{prefix}/{{*rest}}"), any(proxy::forward))
        .route_layer(Extension(upstream))
}

/// Routes of an upstream that acts for the user, so it gets the user signed.
fn user_routes(prefix: &str, upstream: Upstream, signer: &UserTokenSigner) -> Router<AppState> {
    upstream_routes(prefix, upstream).route_layer(from_fn_with_state(signer.clone(), sign_user))
}

#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    #[error(transparent)]
    Client(#[from] reqwest::Error),
    #[error(transparent)]
    RateLimit(#[from] redis::RedisError),
    #[error("AUTH__USER_TOKEN_KEY: {0}")]
    UserTokenKey(#[from] jsonwebtoken::errors::Error),
}

/// # Errors
/// An HTTP client that cannot be built, an invalid Valkey URL or an unusable signing key.
pub fn build_app(settings: &Settings) -> Result<Router, BuildError> {
    let state = AppState {
        client: {
            let client = settings.client.clone();
            RotatingClient::new(move || build_client(&client), settings.client.pool_max_age)?
        },
        retry: settings.retry.clone(),
    };
    let verifier = TokenVerifier::new(&settings.auth.jwt_secret);
    let signer = UserTokenSigner::new(&settings.auth.user_token_key)?;

    // A token is the default: a public route is an explicit exception next to /health.
    let upstreams = &settings.upstreams;
    let catalog = Upstream::new(
        "catalog",
        &upstreams.catalog_url,
        &UpstreamLimits {
            timeout: upstreams.catalog_timeout,
            max_concurrent: upstreams.catalog_max_concurrent,
        },
        settings,
    );
    let seat_hold = Upstream::new(
        "seat-hold",
        &upstreams.seat_hold_url,
        &UpstreamLimits {
            timeout: upstreams.seat_hold_timeout,
            max_concurrent: upstreams.seat_hold_max_concurrent,
        },
        settings,
    );
    let booking = Upstream::new(
        "booking",
        &upstreams.booking_url,
        &UpstreamLimits {
            timeout: upstreams.booking_timeout,
            max_concurrent: upstreams.booking_max_concurrent,
        },
        settings,
    );
    let mcp = upstreams.mcp_url.as_ref().map(|url| {
        Upstream::new(
            "mcp",
            url,
            &UpstreamLimits {
                timeout: upstreams.mcp_timeout,
                max_concurrent: upstreams.mcp_max_concurrent,
            },
            settings,
        )
    });
    let bulkheads = [
        Some(&catalog),
        Some(&seat_hold),
        Some(&booking),
        mcp.as_ref(),
    ]
    .into_iter()
    .flatten()
    .map(|upstream| {
        let attributes = vec![KeyValue::new("upstream", upstream.breaker.name())];
        (upstream.bulkhead.clone(), attributes)
    })
    .collect();
    metrics().observe_in_use("gateway.bulkhead.in_use", bulkheads);
    let mut protected = upstream_routes("/api/v1/events", catalog)
        .merge(user_routes("/api/v1/holds", seat_hold, &signer))
        .merge(user_routes("/api/v1/orders", booking, &signer));
    if let Some(mcp) = mcp {
        protected = protected.merge(user_routes("/mcp", mcp, &signer));
    }
    // The last layer added runs first: shedding, then the token, then the rate limit.
    if let Some(limiter) = RateLimiter::new(&settings.rate_limit, &settings.breaker)? {
        protected = protected.route_layer(from_fn_with_state(Arc::new(limiter), limiter::limit));
    }
    let in_flight = ConcurrencyLimit::new(settings.limits.max_in_flight);
    metrics().observe_in_use(
        "gateway.in_flight.in_use",
        vec![(in_flight.clone(), vec![])],
    );
    let protected = protected
        .route_layer(from_fn_with_state(verifier, authenticate))
        .route_layer(from_fn_with_state(in_flight, shed));

    Ok(Router::new()
        .route("/health", get(health::health))
        .route("/ready", get(health::health))
        .merge(protected)
        // After routing, so the route template is known; the fallback gets the same layer.
        .route_layer(from_fn(trace_request))
        .fallback((async || GatewayError::NotFound).layer(from_fn(trace_request)))
        .layer(DefaultBodyLimit::max(settings.limits.max_body_bytes))
        .with_state(state))
}

/// A proxy passes redirects to the client and ignores `HTTP_PROXY` from its environment.
/// The idle timeout stays below uvicorn's keep-alive (5s), so the gateway does not
/// reuse a connection the upstream is about to close.
fn build_client(settings: &ClientSettings) -> Result<Client, reqwest::Error> {
    Client::builder()
        .connect_timeout(settings.connect_timeout)
        .timeout(settings.request_timeout)
        .pool_idle_timeout(settings.pool_idle_timeout)
        .redirect(Policy::none())
        .no_proxy()
        .build()
}
