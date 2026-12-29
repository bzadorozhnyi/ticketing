use std::time::Duration;

use jsonwebtoken::{Algorithm, EncodingKey, Header, encode, get_current_timestamp};
use serde::Serialize;

/// The development key of docker-compose.yml and its public half.
pub const DEV_KEY: &str = "MC4CAQAwBQYDK2VwBCIEIPX8wwReo1vKsgSCCqhptx/YJUbjF/kPyjQEh0ZeHvSe";
pub const DEV_PUBLIC_KEY: &str = "JnylMXfD2egY4SddfJVwwkkRdrf1s6rPU_UeBUbtEzc";

#[derive(Serialize)]
pub struct Claims<'a> {
    pub sub: &'a str,
    pub aud: &'a str,
    pub exp: u64,
}

pub fn claims(user: &str) -> Claims<'_> {
    Claims {
        sub: user,
        aud: "ticketing-services",
        exp: get_current_timestamp() + Duration::from_mins(1).as_secs(),
    }
}

pub fn signed(key: &str, claims: &impl Serialize) -> String {
    let der = EncodingKey::from_base64_secret(key).expect("a key in base64");
    let key = EncodingKey::from_ed_der(der.as_bytes());
    encode(&Header::new(Algorithm::EdDSA), claims, &key).expect("a signed token")
}

/// What the gateway sends for this user.
pub fn user_token(user: &str) -> String {
    signed(DEV_KEY, &claims(user))
}
