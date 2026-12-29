use jsonwebtoken::errors::{Error as TokenError, ErrorKind};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::Deserialize;
use thiserror::Error;

const ALGORITHM: Algorithm = Algorithm::EdDSA;
const AUDIENCE: &str = "ticketing-services";
const PUBLIC_KEY_BYTES: usize = 32;

/// How far this service's clock may be from the gateway's.
const LEEWAY_SECONDS: u64 = 5;

#[derive(Debug, Error)]
pub enum PublicKeyError {
    #[error("AUTH__USER_TOKEN_PUBLIC_KEYS has no key: every request would be refused")]
    Missing,
    #[error("AUTH__USER_TOKEN_PUBLIC_KEYS has a value that is not an Ed25519 public key")]
    Invalid,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
}

/// Checks the token in which the gateway names the caller (ADR 0020). Several keys are
/// accepted, so the gateway's key can be replaced while requests keep coming.
#[derive(Clone)]
pub struct UserTokenVerifier {
    keys: Vec<DecodingKey>,
    validation: Validation,
}

impl UserTokenVerifier {
    /// # Errors
    /// No key, or one that is not 32 bytes in base64url (the `x` of a JWK).
    pub fn new(public_keys: &[String]) -> Result<Self, PublicKeyError> {
        if public_keys.is_empty() {
            return Err(PublicKeyError::Missing);
        }
        let keys = public_keys
            .iter()
            .map(|key| public_key(key).ok_or(PublicKeyError::Invalid))
            .collect::<Result<_, _>>()?;
        let mut validation = Validation::new(ALGORITHM);
        validation.set_audience(&[AUDIENCE]);
        validation.set_required_spec_claims(&["aud", "exp", "sub"]);
        validation.leeway = LEEWAY_SECONDS;
        Ok(Self { keys, validation })
    }

    /// The user the token names.
    ///
    /// # Errors
    /// No key made the signature, or the token is expired, malformed or not for the services.
    pub fn verify(&self, token: &str) -> Result<String, TokenError> {
        let mut error = TokenError::from(ErrorKind::InvalidSignature);
        for key in &self.keys {
            match decode::<Claims>(token, key, &self.validation) {
                Ok(token) if token.claims.sub.is_empty() => {
                    return Err(ErrorKind::InvalidSubject.into());
                }
                Ok(token) => return Ok(token.claims.sub),
                Err(failed) => error = failed,
            }
            if !matches!(error.kind(), ErrorKind::InvalidSignature) {
                break;
            }
        }
        Err(error)
    }
}

fn public_key(value: &str) -> Option<DecodingKey> {
    let key = DecodingKey::from_ed_components(value).ok()?;
    let length = key.try_get_as_bytes().ok()?.len();
    (length == PUBLIC_KEY_BYTES).then_some(key)
}
