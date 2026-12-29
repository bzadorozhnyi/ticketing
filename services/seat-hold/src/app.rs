use axum::Router;
use axum::extract::{DefaultBodyLimit, FromRef};
use axum::handler::Handler;
use axum::middleware::from_fn;
use axum::routing::get;

use crate::core::db::DbPool;
use crate::core::errors::ServiceError;
use crate::core::health;
use crate::core::settings::HoldSettings;
use crate::core::telemetry::request::trace_request;
use crate::core::user_token::UserTokenVerifier;
use crate::routes;

const MAX_BODY_BYTES: usize = 64 * 1024;

#[derive(Clone)]
pub struct AppState<D: DbPool> {
    pub db: D,
    pub holds: HoldSettings,
    pub user_tokens: UserTokenVerifier,
}

impl<D: DbPool> FromRef<AppState<D>> for UserTokenVerifier {
    fn from_ref(state: &AppState<D>) -> Self {
        state.user_tokens.clone()
    }
}

pub fn build_app<D: DbPool>(state: AppState<D>) -> Router {
    let routes = Router::new()
        .merge(routes::public_router::<D>())
        .route("/health", get(health::health))
        .route("/ready", get(health::ready::<D>));
    with_layers(routes, state)
}

/// `/internal` on a port of its own: a `NetworkPolicy` tells callers apart by port, not by path (ADR 0019).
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
