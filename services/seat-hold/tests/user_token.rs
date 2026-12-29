mod common;

use axum::http::StatusCode;
use common::db::TestPool;
use common::service::{client, spawn_service};
use common::user_token::{Claims, DEV_KEY, DEV_PUBLIC_KEY, claims, signed, user_token};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode, get_current_timestamp};
use seat_hold::core::user_token::{PublicKeyError, UserTokenVerifier};
use uuid::Uuid;

const OTHER_KEY: &str = "MC4CAQAwBQYDK2VwBCIEIIuIHoJHBuvntG8Y1sEONtCZDmXzBHw2erC2yfhplIu1";
const OTHER_PUBLIC_KEY: &str = "maPSEQDCGiFzvCOBjJlAF0PDTz15AFJWZOwqAFMQ4TQ";

fn verifier(keys: &[&str]) -> UserTokenVerifier {
    let keys: Vec<_> = keys.iter().map(|key| (*key).to_owned()).collect();
    UserTokenVerifier::new(&keys).expect("valid public keys")
}

async fn release(service: &str, header: &str, value: &str) -> StatusCode {
    client()
        .delete(format!("{service}/api/v1/holds/{}", Uuid::now_v7()))
        .header(header, value)
        .send()
        .await
        .expect("a service response")
        .status()
}

#[tokio::test]
async fn the_public_port_believes_the_gateway_s_signature_and_not_a_name() {
    let service = spawn_service(TestPool::new().await).await;

    let signed_user = release(&service, "x-user-token", &user_token("user-1")).await;
    let named = release(&service, "x-user-id", "user-1").await;
    let forged = signed(OTHER_KEY, &claims("user-1"));
    let forged = release(&service, "x-user-token", &forged).await;

    assert_eq!(signed_user, StatusCode::NO_CONTENT);
    assert_eq!(named, StatusCode::UNAUTHORIZED);
    assert_eq!(forged, StatusCode::UNAUTHORIZED);
}

#[test]
fn a_token_that_is_late_or_not_for_the_services_is_refused() {
    let verifier = verifier(&[DEV_PUBLIC_KEY]);
    let expired = Claims {
        exp: get_current_timestamp() - 10,
        ..claims("user-1")
    };
    let elsewhere = Claims {
        aud: "another-system",
        ..claims("user-1")
    };

    assert_eq!(verifier.verify(&user_token("user-1")).unwrap(), "user-1");
    for refused in [expired, elsewhere, claims("")] {
        assert!(verifier.verify(&signed(DEV_KEY, &refused)).is_err());
    }
}

/// The classic attack on a public key: use it, as it is known, as an HS256 secret.
#[test]
fn a_token_signed_with_the_public_key_is_refused() {
    let key = EncodingKey::from_urlsafe_base64_secret(&format!("{DEV_PUBLIC_KEY}=")).unwrap();
    let token = encode(&Header::new(Algorithm::HS256), &claims("user-1"), &key).unwrap();

    assert!(verifier(&[DEV_PUBLIC_KEY]).verify(&token).is_err());
}

#[test]
fn two_keys_are_accepted_while_the_gateway_s_key_is_replaced() {
    let old = user_token("user-1");
    let new = signed(OTHER_KEY, &claims("user-1"));

    let both = verifier(&[DEV_PUBLIC_KEY, OTHER_PUBLIC_KEY]);
    assert!(both.verify(&old).is_ok());
    assert!(both.verify(&new).is_ok());

    let after = verifier(&[OTHER_PUBLIC_KEY]);
    assert!(after.verify(&old).is_err());
    assert!(after.verify(&new).is_ok());
}

#[test]
fn the_service_does_not_start_without_a_usable_key() {
    assert!(matches!(
        UserTokenVerifier::new(&[]),
        Err(PublicKeyError::Missing)
    ));
    for key in ["", "not a key", "c2hvcnQ"] {
        assert!(matches!(
            UserTokenVerifier::new(&[key.to_owned()]),
            Err(PublicKeyError::Invalid)
        ));
    }
}
