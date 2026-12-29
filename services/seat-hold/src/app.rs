use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::handler::Handler;
use axum::middleware::from_fn;
use axum::routing::get;

use crate::core::db::DbPool;
use crate::core::errors::ServiceError;
use crate::core::health;
use crate::core::settings::HoldSettings;
use crate::core::telemetry::request::trace_request;
use crate::routes;

const MAX_BODY_BYTES: usize = 64 * 1024;

#[derive(Clone)]
pub struct AppState<D: DbPool> {
    pub db: D,
    pub holds: HoldSettings,
}

/// The public port. It still serves `/internal`: a booking of the previous release calls it here
/// and would read a 404 as "no such hold" and fail the order.
pub fn build_app<D: DbPool>(state: AppState<D>) -> Router {
    let routes = Router::new()
        .merge(routes::public_router::<D>())
        .merge(routes::internal_router::<D>())
        .route("/health", get(health::health))
        .route("/ready", get(health::ready::<D>));
    with_layers(routes, state)
}

/// A port of its own, because a `NetworkPolicy` tells callers apart by port, not by path (ADR 0019).
pub fn build_internal_app<D: DbPool>(state: AppState<D>) -> Router {
    with_layers(routes::internal_router::<D>(), state)
}

fn with_layers<D: DbPool>(routes: Router<AppState<D>>, state: AppState<D>) -> Router {
    routes
        // After routing, so the route template is known; the fallback gets the same layer.
        .route_layer(from_fn(trace_request))
        .fallback((async || ServiceError::NotFound).layer(from_fn(trace_request)))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(state)
}
