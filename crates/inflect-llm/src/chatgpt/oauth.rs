//! The requests of a sign-in to OpenAI's authorization server.

use super::failure::Failure;
use super::id_token::KeySet;
use super::record::{Account, Session, Tokens, now};
use crate::http::{
    ERROR_BODY_LIMIT, ValidatedBaseUrl, build_agent, map_transport_error, read_bounded_string,
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use inflect_core::Result;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use std::thread;
use std::time::{Duration, Instant};
use ureq::Agent;
use url::Url;

/// Stands in for a client id until the first sign-in brings one.
pub(super) const NEW_CLIENT: &str = "dynamic_agent_client";
const APP_NAME: &str = "Onset";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
/// What the tokens are for, wherever the requests of a test go.
const RESOURCE: &str = "https://api.openai.com/v1";
const REQUEST_LIMIT: Duration = Duration::from_secs(20);
const REVOKE_LIMIT: Duration = Duration::from_secs(5);
const REVOKE_AGAIN: [Duration; 2] = [Duration::from_millis(300), Duration::from_millis(900)];
const TOKEN_BYTES: usize = 256 * 1024;

pub(super) struct OAuth {
    issuer: String,
    base: ValidatedBaseUrl,
    agent: Agent,
}

/// One trip to the browser. Every value is fresh.
pub(super) struct Attempt {
    pub client_id: String,
    pub redirect_uri: String,
    pub state: String,
    pub nonce: String,
    pub verifier: String,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum TokenError {
    /// The code or the refresh token is of no use any more.
    Unusable,
    /// OpenAI does not know the client id.
    InvalidClient,
    Other(Failure),
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    token_type: String,
    expires_in: Option<u64>,
    scope: Option<String>,
    earliest_refresh_at: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Discovery {
    revocation_endpoint: String,
}

impl OAuth {
    pub fn new(issuer: &str) -> Result<Self> {
        let base = ValidatedBaseUrl::parse(issuer)?;
        Ok(Self {
            issuer: issuer.to_owned(),
            agent: build_agent(base.is_loopback()),
            base,
        })
    }

    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The page to open. `ask_again` has the user asked for the plan once more.
    pub fn authorize_url(
        &self,
        attempt: &Attempt,
        host_id: &str,
        account: Option<&Account>,
        ask_again: bool,
    ) -> Result<String> {
        let mut url = Url::parse(&self.base.endpoint("api/accounts/authorize"))
            .map_err(|_| inflect_core::InflectError::Llm("invalid sign-in address".to_owned()))?;
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("client_id", &attempt.client_id);
            if attempt.client_id == NEW_CLIENT {
                query.append_pair("agent_name_hint", APP_NAME);
            }
            query.append_pair("ext_agent_host_id", host_id);
            if let Some(account) = account {
                match &account.session {
                    Session::Ended { id_token } | Session::Active(Tokens { id_token, .. }) => {
                        query.append_pair("id_token_hint", id_token);
                    }
                    Session::SignedOut => {}
                }
                if let Some(email) = &account.email {
                    query.append_pair("login_hint", email);
                }
            }
            query
                .append_pair("response_type", "code")
                .append_pair("redirect_uri", &attempt.redirect_uri)
                .append_pair("scope", SCOPES)
                .append_pair("resource", RESOURCE)
                .append_pair("state", &attempt.state)
                .append_pair("nonce", &attempt.nonce)
                .append_pair("code_challenge_method", "S256")
                .append_pair("code_challenge", &challenge(&attempt.verifier));
            if ask_again {
                query.append_pair("prompt", "consent");
            }
        }
        Ok(url.into())
    }

    pub fn exchange(
        &self,
        attempt: &Attempt,
        client_id: &str,
        code: &str,
    ) -> std::result::Result<Tokens, TokenError> {
        let answer = self.token(&[
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("code_verifier", &attempt.verifier),
            ("redirect_uri", &attempt.redirect_uri),
            ("resource", RESOURCE),
        ])?;
        let scopes = split_scopes(answer.scope.as_deref().unwrap_or_default());
        let id_token = answer.id_token.clone().ok_or_else(no_sense)?;
        let refresh_token = answer.refresh_token.clone();
        Ok(answer.into_tokens(id_token, refresh_token, scopes))
    }

    /// `before` with everything of it replaced that the answer replaces.
    pub fn refresh(
        &self,
        client_id: &str,
        before: &Tokens,
    ) -> std::result::Result<Tokens, TokenError> {
        let Some(refresh_token) = &before.refresh_token else {
            return Err(TokenError::Unusable);
        };
        let answer = self.token(&[
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", refresh_token),
            ("resource", RESOURCE),
        ])?;
        let scopes = answer
            .scope
            .as_deref()
            .map_or_else(|| before.scopes.clone(), split_scopes);
        let refresh_token = answer
            .refresh_token
            .clone()
            .or_else(|| Some(refresh_token.clone()));
        // This ID token was checked when it came. One in this answer was not.
        Ok(answer.into_tokens(before.id_token.clone(), refresh_token, scopes))
    }

    pub fn keys(&self) -> std::result::Result<KeySet, Failure> {
        self.get(".well-known/jwks.json", Instant::now() + REQUEST_LIMIT)
    }

    /// Whether OpenAI confirmed that the sign-in has ended.
    pub fn revoke(&self, client_id: &str, refresh_token: &str) -> bool {
        let once = || -> std::result::Result<bool, Failure> {
            let deadline = Instant::now() + REVOKE_LIMIT;
            let found: Discovery = self.get(".well-known/openid-configuration", deadline)?;
            let endpoint = ValidatedBaseUrl::parse(&found.revocation_endpoint)?;
            let (status, _) = self.post(
                endpoint.as_str(),
                &[
                    ("token", refresh_token),
                    ("token_type_hint", "refresh_token"),
                    ("client_id", client_id),
                ],
                deadline,
            )?;
            if status >= 500 {
                return Err(Failure::Unreachable(format!("HTTP {status}")));
            }
            Ok(status == 200)
        };
        for wait in REVOKE_AGAIN {
            if let Ok(confirmed) = once() {
                return confirmed;
            }
            thread::sleep(wait);
        }
        once().unwrap_or(false)
    }

    fn token(&self, form: &[(&str, &str)]) -> std::result::Result<TokenAnswer, TokenError> {
        let url = self.base.endpoint("api/accounts/oauth/token");
        let (status, body) = self
            .post(&url, form, Instant::now() + REQUEST_LIMIT)
            .map_err(TokenError::Other)?;
        if status == 200 {
            return serde_json::from_str(&body)
                .ok()
                .filter(|answer: &TokenAnswer| answer.token_type.eq_ignore_ascii_case("bearer"))
                .ok_or_else(no_sense);
        }
        let code = error_code(&body);
        Err(match code.as_deref() {
            Some(
                "invalid_grant"
                | "invalid_refresh_token"
                | "token_expired"
                | "refresh_token_expired"
                | "refresh_token_invalidated"
                | "refresh_token_reused",
            ) => TokenError::Unusable,
            Some("invalid_client") => TokenError::InvalidClient,
            _ => {
                let detail = describe("The sign-in at OpenAI", status, code.as_deref(), None);
                TokenError::Other(if status >= 500 || status == 429 {
                    Failure::Unreachable(detail)
                } else {
                    Failure::Refused(detail)
                })
            }
        })
    }

    fn post(
        &self,
        url: &str,
        form: &[(&str, &str)],
        deadline: Instant,
    ) -> std::result::Result<(u16, String), Failure> {
        let mut answer = self
            .agent
            .post(url)
            .config()
            .timeout_global(Some(deadline.saturating_duration_since(Instant::now())))
            .build()
            .send_form(form.iter().copied())
            .map_err(|error| map_transport_error(error, deadline))?;
        let status = answer.status().as_u16();
        Ok((status, read_bounded_string(answer.body_mut(), TOKEN_BYTES)))
    }

    fn get<T: DeserializeOwned>(
        &self,
        path: &str,
        deadline: Instant,
    ) -> std::result::Result<T, Failure> {
        let mut answer = self
            .agent
            .get(self.base.endpoint(path))
            .config()
            .timeout_global(Some(deadline.saturating_duration_since(Instant::now())))
            .build()
            .call()
            .map_err(|error| map_transport_error(error, deadline))?;
        let status = answer.status().as_u16();
        let body = read_bounded_string(answer.body_mut(), ERROR_BODY_LIMIT);
        if status != 200 {
            return Err(Failure::Unreachable(describe("OpenAI", status, None, None)));
        }
        serde_json::from_str(&body)
            .map_err(|_| Failure::Unreachable("OpenAI sent an unreadable answer".to_owned()))
    }
}

impl TokenAnswer {
    fn into_tokens(
        self,
        id_token: String,
        refresh_token: Option<String>,
        scopes: Vec<String>,
    ) -> Tokens {
        Tokens {
            id_token,
            access_token: self.access_token,
            refresh_token,
            scopes,
            saved_at: now(),
            expires_in: self.expires_in.unwrap_or(3_600),
            earliest_refresh_at: self
                .earliest_refresh_at
                .as_ref()
                .and_then(serde_json::Value::as_u64),
        }
    }
}

fn no_sense() -> TokenError {
    TokenError::Other(Failure::Refused(
        "OpenAI answered the sign-in without the tokens for it".to_owned(),
    ))
}

fn split_scopes(scope: &str) -> Vec<String> {
    scope.split_whitespace().map(ToOwned::to_owned).collect()
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()))
}

/// 256 random bits, as text for an address.
pub(super) fn random_text() -> Result<String> {
    Ok(URL_SAFE_NO_PAD.encode(random::<32>()?))
}

/// A random UUID (version 4) in the form OpenAI asks for.
pub(super) fn new_host_id() -> Result<String> {
    let mut bytes = random::<16>()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| inflect_core::InflectError::Io("no random numbers".to_owned()))?;
    Ok(bytes)
}

/// The code of an error, in the form of OAuth or in that of the API.
pub(super) fn error_code(body: &str) -> Option<String> {
    let body: serde_json::Value = serde_json::from_str(body).ok()?;
    let error = body.get("error")?;
    let code = error
        .as_str()
        .or_else(|| error.get("code").and_then(serde_json::Value::as_str))?;
    Some(as_code(code)).filter(|code| !code.is_empty())
}

/// Codes are safe to show. Anything longer or with other signs is no code.
pub(super) fn as_code(text: &str) -> String {
    let fits = text.len() <= 80
        && text
            .chars()
            .all(|sign| sign.is_ascii_alphanumeric() || "_-.[]".contains(sign));
    if fits { text.to_owned() } else { String::new() }
}

pub(super) fn describe(
    who: &str,
    status: u16,
    code: Option<&str>,
    request: Option<&str>,
) -> String {
    let code = code.unwrap_or("no code");
    let request = request
        .map(as_code)
        .filter(|id| !id.is_empty())
        .map(|id| format!(", request {id}"))
        .unwrap_or_default();
    format!("{who} answered with an error (HTTP {status}, {code}{request})")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example of RFC 7636, appendix B.
    #[test]
    fn the_challenge_is_the_one_of_the_standard() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn a_host_id_is_a_random_uuid_of_version_4() {
        let id = new_host_id().expect("id");
        let uuid = id.strip_prefix("urn:uuid:").expect("prefix");
        assert_eq!(uuid.len(), 36);
        assert_eq!(uuid.as_bytes()[14], b'4');
        assert!(b"89ab".contains(&uuid.as_bytes()[19]));
        assert_ne!(id, new_host_id().expect("another"));
    }

    #[test]
    fn only_a_code_of_an_error_is_shown() {
        assert_eq!(
            error_code(r#"{"error":"invalid_grant"}"#).as_deref(),
            Some("invalid_grant")
        );
        assert_eq!(
            error_code(r#"{"error":{"code":"model_not_found","message":"x"}}"#).as_deref(),
            Some("model_not_found")
        );
        assert_eq!(error_code(r#"{"error":"the token abc is wrong"}"#), None);
        assert_eq!(error_code(r#"{"detail":"no"}"#), None);
    }
}
