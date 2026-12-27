//! What is kept of a sign-in, as one secret. Nothing here has `Debug`, so that no token can reach
//! a log by way of `{:?}`.

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
/// A token with less time than this left is not sent any more.
const LAST_SECONDS: u64 = 30;
/// A token with less time than this left is renewed while it is still used.
const RENEW_AHEAD: u64 = 10 * 60;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Record {
    /// Names this installation to OpenAI. Random, and the same for every sign-in.
    pub host_id: String,
    /// Given out in a first sign-in that did not get to its end. The next one goes on with it.
    #[serde(default)]
    pub unfinished_client: Option<String>,
    #[serde(default)]
    pub account: Option<Account>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Account {
    pub client_id: String,
    pub issuer: String,
    pub subject: String,
    pub email: Option<String>,
    pub session: Session,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) enum Session {
    /// The user disconnected. The account is remembered, and nothing of the sign-in.
    SignedOut,
    /// OpenAI ended it. The ID token names the account in the next sign-in.
    Ended {
        id_token: String,
    },
    Active(Tokens),
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Tokens {
    pub id_token: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub scopes: Vec<String>,
    pub saved_at: u64,
    pub expires_in: u64,
    #[serde(default)]
    pub earliest_refresh_at: Option<u64>,
}

impl Record {
    pub fn session(&self) -> &Session {
        self.account
            .as_ref()
            .map_or(&Session::SignedOut, |account| &account.session)
    }

    pub fn tokens(&self) -> Option<&Tokens> {
        match self.session() {
            Session::Active(tokens) => Some(tokens),
            _ => None,
        }
    }
}

impl Tokens {
    pub fn plan_use(&self) -> bool {
        self.scopes.iter().any(|scope| scope == PLAN_SCOPE)
    }

    pub fn is_usable(&self) -> bool {
        self.left() > LAST_SECONDS
    }

    pub fn is_due(&self) -> bool {
        self.left() < RENEW_AHEAD
            && self.refresh_token.is_some()
            && self.earliest_refresh_at.is_none_or(|at| at <= now())
    }

    /// Seconds. None when the clock was set back to before the token came.
    fn left(&self) -> u64 {
        let now = now();
        if now < self.saved_at {
            return 0;
        }
        self.saved_at
            .saturating_add(self.expires_in)
            .saturating_sub(now)
    }
}

pub(super) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The time comes from the server, and a sum that starts at 0 again would renew the token at
    /// every request.
    #[test]
    fn a_token_that_lasts_for_ever_is_usable() {
        let tokens = Tokens {
            id_token: String::new(),
            access_token: String::new(),
            refresh_token: Some(String::new()),
            scopes: Vec::new(),
            saved_at: now(),
            expires_in: u64::MAX,
            earliest_refresh_at: None,
        };
        assert!(tokens.is_usable() && !tokens.is_due());
    }
}
