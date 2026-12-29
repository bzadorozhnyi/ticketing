use std::future::{Future, ready};

use axum::extract::{FromRef, FromRequestParts};
use axum::http::request::Parts;

use crate::core::errors::ServiceError;
use crate::core::user_token::UserTokenVerifier;

/// The caller, from the token the gateway signed (ADR 0020).
pub struct UserId(pub String);

/// The user booking's saga acts for, taken at its word: it runs minutes after the request,
/// when a token has expired. Only for `/internal`, which a `NetworkPolicy` keeps to the saga.
pub struct NamedUserId(pub String);

impl<S> FromRequestParts<S> for UserId
where
    S: Send + Sync,
    UserTokenVerifier: FromRef<S>,
{
    type Rejection = ServiceError;

    fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        let user = header(parts, "x-user-token")
            .and_then(|token| {
                UserTokenVerifier::from_ref(state)
                    .verify(token)
                    .inspect_err(|error| tracing::info!(reason = %error, "User token rejected"))
                    .ok()
            })
            .map(Self)
            .ok_or(ServiceError::Unauthorized);
        ready(user)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for NamedUserId {
    type Rejection = ServiceError;

    fn from_request_parts(
        parts: &mut Parts,
        _state: &S,
    ) -> impl Future<Output = Result<Self, Self::Rejection>> + Send {
        let user = header(parts, "x-user-id")
            .map(|value| Self(value.to_owned()))
            .ok_or(ServiceError::Unauthorized);
        ready(user)
    }
}

fn header<'a>(parts: &'a Parts, name: &str) -> Option<&'a str> {
    let value = parts.headers.get(name)?.to_str().ok()?;
    (!value.is_empty()).then_some(value)
}
