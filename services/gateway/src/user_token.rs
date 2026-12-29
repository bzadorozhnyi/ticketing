use std::time::Duration;

use axum::extract::{Request, State};
use axum::http::header::HeaderValue;
use axum::middleware::Next;
use axum::response::Response;
use jsonwebtoken::errors::Error as TokenError;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode, get_current_timestamp};
use serde::Serialize;

use crate::auth::AuthenticatedUser;
use crate::errors::GatewayError;

const ALGORITHM: Algorithm = Algorithm::EdDSA;
const AUDIENCE: &str = "ticketing-services";

/// Longer than any request with its retries; whoever steals a token may use it this long.
const LIFETIME: Duration = Duration::from_mins(1);

#[derive(Serialize)]
struct Claims<'a> {
    sub: &'a str,
    aud: &'a str,
    exp: u64,
}

/// Signs who the caller is for the services behind the gateway. They hold only the public
/// key, so none of them can name a user the gateway did not authenticate (ADR 0020).
#[derive(Clone)]
pub struct UserTokenSigner {
    key: EncodingKey,
}

impl UserTokenSigner {
    /// # Errors
    /// Not an Ed25519 private key, PKCS#8 DER in base64. The library reads the key itself only when it
    /// signs, so it signs once here: a wrong key stops the start and not every request.
    pub fn new(key: &str) -> Result<Self, TokenError> {
        let der = EncodingKey::from_base64_secret(key)?;
        let signer = Self {
            key: EncodingKey::from_ed_der(der.as_bytes()),
        };
        signer.sign("")?;
        Ok(signer)
    }

    fn sign(&self, user_id: &str) -> Result<String, TokenError> {
        let claims = Claims {
            sub: user_id,
            aud: AUDIENCE,
            exp: get_current_timestamp() + LIFETIME.as_secs(),
        };
        encode(&Header::new(ALGORITHM), &claims, &self.key)
    }

    fn header(&self, user_id: &HeaderValue) -> Option<HeaderValue> {
        let user_id = std::str::from_utf8(user_id.as_bytes()).ok()?;
        let mut token = HeaderValue::try_from(self.sign(user_id).ok()?).ok()?;
        token.set_sensitive(true);
        Some(token)
    }
}

/// Runs after `authenticate`, only on the routes of an upstream that acts for the user:
/// a service that does not need the token never holds one.
pub async fn sign_user(
    State(signer): State<UserTokenSigner>,
    mut request: Request,
    next: Next,
) -> Result<Response, GatewayError> {
    let user = request
        .extensions_mut()
        .get_mut::<AuthenticatedUser>()
        .ok_or(GatewayError::Unauthorized)?;
    let token = signer.header(&user.id).ok_or(GatewayError::UserNotSigned)?;
    user.token = Some(token);
    Ok(next.run(request).await)
}
