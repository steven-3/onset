//! Checks an ID token against the keys OpenAI publishes.

use super::record::now;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// How far the clock of this computer may be off.
const LEEWAY: u64 = 60;

#[derive(Deserialize)]
pub(super) struct KeySet {
    keys: Vec<Key>,
}

#[derive(Deserialize)]
struct Key {
    kty: String,
    kid: Option<String>,
    alg: Option<String>,
    #[serde(rename = "use")]
    purpose: Option<String>,
    n: Option<String>,
    e: Option<String>,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    aud: Audience,
    azp: Option<String>,
    sub: String,
    exp: u64,
    iat: u64,
    nonce: Option<String>,
    email: Option<String>,
}

pub(super) struct Identity {
    pub issuer: String,
    pub subject: String,
    pub email: Option<String>,
}

/// What the token must say.
pub(super) struct Expected<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub nonce: &'a str,
}

/// `Err` names the first check that failed.
pub(super) fn validate(
    token: &str,
    keys: &KeySet,
    expected: &Expected<'_>,
) -> Result<Identity, &'static str> {
    let mut parts = token.split('.');
    let (Some(header), Some(payload), Some(signature), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err("form");
    };

    let read: Header = decode_json(header).ok_or("header")?;
    if read.alg != "RS256" {
        return Err("algorithm");
    }
    let kid = read.kid.filter(|kid| !kid.is_empty()).ok_or("key")?;
    let mut matching = keys.keys.iter().filter(|key| {
        key.kid.as_ref() == Some(&kid)
            && key.kty == "RSA"
            && key.alg.as_deref().is_none_or(|alg| alg == "RS256")
            && key
                .purpose
                .as_deref()
                .is_none_or(|purpose| purpose == "sig")
    });
    let (Some(key), None) = (matching.next(), matching.next()) else {
        return Err("key");
    };
    let number = |text: &Option<String>| -> Option<Vec<u8>> {
        let bytes = decode(text.as_deref()?)?;
        let start = bytes.iter().position(|byte| *byte != 0)?;
        Some(bytes[start..].to_vec())
    };
    let (Some(n), Some(e)) = (number(&key.n), number(&key.e)) else {
        return Err("key");
    };
    let signed = &token[..header.len() + 1 + payload.len()];
    RsaPublicKeyComponents { n, e }
        .verify(
            &RSA_PKCS1_2048_8192_SHA256,
            signed.as_bytes(),
            &decode(signature).ok_or("signature")?,
        )
        .map_err(|_| "signature")?;

    let claims: Claims = decode_json(payload).ok_or("claims")?;
    if claims.iss != expected.issuer {
        return Err("issuer");
    }
    let for_us = match &claims.aud {
        Audience::One(one) => one == expected.client_id,
        Audience::Many(many) => {
            many.iter().any(|one| one == expected.client_id)
                && (many.len() == 1 || claims.azp.as_deref() == Some(expected.client_id))
        }
    };
    if !for_us {
        return Err("audience");
    }
    let now = now();
    if claims.exp.saturating_add(LEEWAY) <= now || claims.iat > now + LEEWAY {
        return Err("time");
    }
    if claims.nonce.as_deref() != Some(expected.nonce) {
        return Err("nonce");
    }
    if claims.sub.is_empty() {
        return Err("subject");
    }
    Ok(Identity {
        issuer: claims.iss,
        subject: claims.sub,
        email: claims.email,
    })
}

fn decode(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).ok()
}

fn decode_json<T: DeserializeOwned>(text: &str) -> Option<T> {
    serde_json::from_slice(&decode(text)?).ok()
}
