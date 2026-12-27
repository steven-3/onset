//! A ChatGPT plan that the user signed in to: "Sign in with ChatGPT" for open-source apps,
//! <https://developers.openai.com/siwc/token-sharing-open-source>.
//!
//! `ChatGptAccount` owns the sign-in. Its tokens change while they are used, so there is one for
//! the engine, and everything that reads or replaces them goes through it.

mod callback;
mod failure;
mod id_token;
mod oauth;
mod provider;
mod record;

pub use provider::ChatGptProvider;

use self::callback::{Callback, Waited};
use self::failure::Failure;
use self::id_token::Expected;
use self::oauth::{Attempt, NEW_CLIENT, OAuth, TokenError};
use self::record::{Account, Record, Session, Tokens};
use crate::http::{ValidatedBaseUrl, build_agent_that_stays_connected};
use inflect_core::{InflectError, Result, SecretRef, SecretStore, copy};
use std::collections::HashMap;
use std::fs::File;
use std::net::{Ipv4Addr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use ureq::Agent;

/// How long the browser may take. The user may have to look for a password.
const SIGN_IN_LIMIT: Duration = Duration::from_secs(10 * 60);
/// How long a connection waits for the next dictation. `prepare` replaces it at key down when it
/// has not been used for a while, so this only has to outlast one dictation.
const STAY_CONNECTED: Duration = Duration::from_secs(5 * 60);
/// No request is made for this long after the plan ran into a limit. OpenAI does not say when it
/// ends, and each dictation would wait for the same answer.
const LIMIT_PAUSE: Duration = Duration::from_secs(5 * 60);
const NOT_ELIGIBLE_PAUSE: Duration = Duration::from_secs(60 * 60);

/// Where OpenAI is. Tests give their own server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatGptEndpoints {
    pub issuer: String,
    pub api: String,
}

impl Default for ChatGptEndpoints {
    fn default() -> Self {
        Self {
            issuer: "https://auth.openai.com".to_owned(),
            api: "https://api.openai.com/v1".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatGptState {
    SignedOut,
    WaitingForBrowser,
    /// Without `plan_use` the user is signed in and did not let Onset use the plan.
    Connected {
        plan_use: bool,
    },
    SignInAgain,
}

/// Has no `Debug`: the address belongs in no log.
#[derive(Clone, PartialEq, Eq)]
pub struct ChatGptStatus {
    pub state: ChatGptState,
    /// Of the account in use, or of the one that the next sign-in goes to.
    pub email: Option<String>,
    /// An account was signed in to before. Another one takes a new registration.
    pub knows_account: bool,
    pub limit_reached: bool,
    /// Why the last sign-in did not work, for the user.
    pub problem: Option<String>,
}

pub struct ChatGptAccount {
    secrets: Arc<dyn SecretStore>,
    key: SecretRef,
    /// Held while the tokens are replaced. The app and the command line can run side by side, and
    /// a refresh token works once.
    lock_file: PathBuf,
    oauth: OAuth,
    api_base: ValidatedBaseUrl,
    api: Agent,
    inner: Mutex<Inner>,
    changed: Condvar,
}

#[derive(Default)]
struct Inner {
    /// `record` is what the store holds, or `None` with nothing there.
    read: bool,
    record: Option<Record>,
    /// The store did not take the record. The one here is newer.
    unsaved: bool,
    /// Somebody replaces the record. See `Turn`.
    busy: bool,
    renewing: bool,
    /// How the last renewal ended.
    renewal: Option<Failure>,
    disconnecting: bool,
    sign_ins: u64,
    sign_in: Option<SignIn>,
    problem: Option<String>,
    pause: Option<(Instant, Failure)>,
    last_used: Option<Instant>,
    efforts: HashMap<String, provider::Effort>,
}

struct SignIn {
    number: u64,
    cancelled: Arc<AtomicBool>,
}

impl ChatGptAccount {
    pub fn new(
        secrets: Arc<dyn SecretStore>,
        key: SecretRef,
        lock_file: PathBuf,
        endpoints: &ChatGptEndpoints,
    ) -> Result<Self> {
        let api_base = ValidatedBaseUrl::parse(&endpoints.api)?;
        Ok(Self {
            secrets,
            key,
            lock_file,
            oauth: OAuth::new(&endpoints.issuer)?,
            api: build_agent_that_stays_connected(api_base.is_loopback(), STAY_CONNECTED),
            api_base,
            inner: Mutex::default(),
            changed: Condvar::new(),
        })
    }

    /// The first call reads the store, which can take a moment.
    pub fn status(&self) -> Result<ChatGptStatus> {
        let mut inner = self.lock();
        self.read_once(&mut inner)?;
        let account = inner.record.as_ref().and_then(|it| it.account.as_ref());
        let state = match account.map(|account| &account.session) {
            _ if inner.sign_in.is_some() => ChatGptState::WaitingForBrowser,
            _ if inner.disconnecting => ChatGptState::SignedOut,
            None | Some(Session::SignedOut) => ChatGptState::SignedOut,
            Some(Session::Ended { .. }) => ChatGptState::SignInAgain,
            Some(Session::Active(tokens)) => ChatGptState::Connected {
                plan_use: tokens.plan_use(),
            },
        };
        Ok(ChatGptStatus {
            state,
            email: account.and_then(|account| account.email.clone()),
            knows_account: account.is_some(),
            limit_reached: inner.paused() == Some(Failure::LimitReached),
            problem: inner.problem.clone(),
        })
    }

    /// Returns the page to open in the browser, and waits for it to come back on a thread of its
    /// own. `on_plan` runs there once Onset may use the plan, before `status` says so.
    pub fn start_sign_in(
        self: &Arc<Self>,
        another_account: bool,
        on_plan: impl FnOnce() + Send + 'static,
    ) -> Result<String> {
        self.cancel_sign_in();
        let record = self
            .change(|record| Ok::<_, InflectError>(record.clone()))?
            .map_err(|_| InflectError::Io(copy::CHATGPT_NOT_KEPT.to_owned()))?;
        let known = record.account.clone().filter(|_| !another_account);
        let unfinished = record.unfinished_client.clone();
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
            .map_err(|err| InflectError::Io(format!("wait for the browser: {err}")))?;
        let port = listener
            .local_addr()
            .map_err(|err| InflectError::Io(format!("wait for the browser: {err}")))?
            .port();
        let attempt = Attempt {
            client_id: known
                .as_ref()
                .map(|account| account.client_id.clone())
                .or_else(|| unfinished.filter(|_| !another_account))
                .unwrap_or_else(|| NEW_CLIENT.to_owned()),
            redirect_uri: format!("http://127.0.0.1:{port}{}", callback::PATH),
            state: oauth::random_text()?,
            nonce: oauth::random_text()?,
            verifier: oauth::random_text()?,
        };
        let plan_is_off = record.tokens().is_some_and(|tokens| !tokens.plan_use());
        let page =
            self.oauth
                .authorize_url(&attempt, &record.host_id, known.as_ref(), plan_is_off)?;

        let cancelled = Arc::new(AtomicBool::new(false));
        let number = {
            let mut inner = self.lock();
            inner.sign_ins += 1;
            inner.problem = None;
            inner.sign_in = Some(SignIn {
                number: inner.sign_ins,
                cancelled: Arc::clone(&cancelled),
            });
            inner.sign_ins
        };
        let account = Arc::clone(self);
        let spawned = thread::Builder::new()
            .name("inflect-chatgpt-sign-in".to_owned())
            .spawn(move || {
                let waited = callback::wait(&listener, &attempt.state, &cancelled, SIGN_IN_LIMIT);
                drop(listener);
                let browser = match waited {
                    Waited::Cancelled => return,
                    Waited::TimedOut => {
                        account.end_sign_in(number, Some(copy::CHATGPT_TIMED_OUT.to_owned()));
                        return;
                    }
                    Waited::Came(browser) => browser,
                };
                let result = account.finish_sign_in(number, &attempt, known.as_ref(), &browser);
                if account.lock().active().is_ok() {
                    on_plan();
                }
                account.end_sign_in(number, result.as_ref().err().cloned());
                browser.finish(result.is_ok());
            });
        if let Err(err) = spawned {
            self.end_sign_in(number, None);
            return Err(InflectError::Io(format!("wait for the browser: {err}")));
        }
        Ok(page)
    }

    pub fn cancel_sign_in(&self) {
        if let Some(sign_in) = self.lock().sign_in.take() {
            sign_in.cancelled.store(true, Ordering::SeqCst);
        }
    }

    /// Ends the sign-in at OpenAI and forgets the tokens. The account is remembered, for the next
    /// sign-in. `false` when OpenAI did not confirm it.
    pub fn disconnect(&self) -> Result<bool> {
        self.cancel_sign_in();
        self.lock().disconnecting = true;
        let ended = self.change(|record| {
            let Some(account) = &mut record.account else {
                return Ok::<_, InflectError>(true);
            };
            let refresh_token = match &account.session {
                Session::Active(tokens) => tokens.refresh_token.clone(),
                _ => None,
            };
            let confirmed =
                refresh_token.is_none_or(|token| self.oauth.revoke(&account.client_id, &token));
            account.session = Session::SignedOut;
            Ok(confirmed)
        });
        let mut inner = self.lock();
        inner.disconnecting = false;
        inner.problem = None;
        inner.pause = None;
        ended?
    }

    /// Gets ready for a request that is about to come: a token that works, and an open connection.
    /// Sends nothing the user said.
    pub fn prepare(self: &Arc<Self>, deadline: Instant) -> Result<()> {
        if self.lock().paused().is_some() {
            return Ok(());
        }
        provider::connect(self, deadline).map_err(Into::into)
    }

    fn end_sign_in(&self, number: u64, problem: Option<String>) {
        let mut inner = self.lock();
        if inner.is_current(number) {
            inner.sign_in = None;
            inner.problem = problem;
        }
    }

    /// An `Err` is what the user reads about it.
    fn finish_sign_in(
        &self,
        number: u64,
        attempt: &Attempt,
        known: Option<&Account>,
        browser: &Callback,
    ) -> std::result::Result<(), String> {
        let failed = |why: &str| format!("{} ({why})", copy::CHATGPT_SIGN_IN_FAILED);
        if let Some(error) = browser.param("error") {
            return Err(match error {
                "access_denied" => copy::CHATGPT_DECLINED.to_owned(),
                other => failed(&oauth::as_code(other)),
            });
        }
        let is_new = attempt.client_id == NEW_CLIENT;
        let client_id = match browser.param("client_id") {
            Some(given) if is_new && given != NEW_CLIENT => given,
            Some(given) if !is_new && given == attempt.client_id => given,
            None if !is_new => &attempt.client_id,
            _ => return Err(failed("client id")),
        };
        let code = browser.param("code").ok_or_else(|| failed("no code"))?;
        if is_new {
            // The registration is there now. When the rest fails, the next try goes on with it.
            self.keep_unfinished(Some(client_id));
        }

        let tokens =
            self.oauth
                .exchange(attempt, client_id, code)
                .map_err(|error| match error {
                    TokenError::Unusable => failed("invalid_grant"),
                    TokenError::InvalidClient => {
                        self.keep_unfinished(None);
                        failed("invalid_client")
                    }
                    TokenError::Other(Failure::Refused(why)) => failed(&why),
                    TokenError::Other(_) => copy::CHATGPT_SIGN_IN_OFFLINE.to_owned(),
                })?;
        let keys = self
            .oauth
            .keys()
            .map_err(|_| copy::CHATGPT_SIGN_IN_OFFLINE.to_owned())?;
        let expected = Expected {
            issuer: self.oauth.issuer(),
            client_id,
            nonce: &attempt.nonce,
        };
        let identity = id_token::validate(&tokens.id_token, &keys, &expected)
            .map_err(|check| failed(&format!("ID token, {check}")))?;
        if known.is_some_and(|known| {
            known.subject != identity.subject || known.issuer != identity.issuer
        }) {
            return Err(copy::CHATGPT_WRONG_ACCOUNT.to_owned());
        }

        self.change(|record| {
            if !self.lock().is_current(number) {
                return Err(String::new());
            }
            record.unfinished_client = None;
            record.account = Some(Account {
                client_id: client_id.to_owned(),
                issuer: identity.issuer,
                subject: identity.subject,
                email: identity.email,
                session: Session::Active(tokens),
            });
            Ok(())
        })
        .map_err(|_| copy::CHATGPT_NOT_KEPT.to_owned())??;
        self.lock().pause = None;
        Ok(())
    }

    fn keep_unfinished(&self, client_id: Option<&str>) {
        let _ = self.change(|record| {
            if record.account.is_none() {
                record.unfinished_client = client_id.map(ToOwned::to_owned);
            }
            Ok::<_, InflectError>(())
        });
    }

    /// A token to send now. `rejected` is one that OpenAI did not take. Waits for a renewal until
    /// `deadline`. The renewal itself goes on after that: stopped half way, it would lose the only
    /// refresh token that still works.
    fn access_token(
        self: &Arc<Self>,
        deadline: Instant,
        rejected: Option<&str>,
    ) -> std::result::Result<String, Failure> {
        let mut inner = self.lock();
        self.read_once(&mut inner).map_err(Failure::from)?;
        let tokens = inner.active()?;
        if tokens.is_usable() && rejected != Some(tokens.access_token.as_str()) {
            let token = tokens.access_token.clone();
            if tokens.is_due() {
                self.renew(&mut inner, None);
            }
            return Ok(token);
        }
        self.renew(&mut inner, rejected);
        while inner.renewing {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Failure::Deadline);
            }
            inner = self
                .changed
                .wait_timeout(inner, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        if let Some(failure) = &inner.renewal {
            return Err(failure.clone());
        }
        Ok(inner.active()?.access_token.clone())
    }

    /// Starts a renewal, unless one runs.
    fn renew(self: &Arc<Self>, inner: &mut Inner, rejected: Option<&str>) {
        if inner.renewing {
            return;
        }
        inner.renewing = true;
        let account = Arc::clone(self);
        let rejected = rejected.map(ToOwned::to_owned);
        let spawned = thread::Builder::new()
            .name("inflect-chatgpt-renew".to_owned())
            .spawn(move || {
                let mut renewal = Renewal {
                    account: &account,
                    failure: Some(Failure::Unreachable("the renewal stopped".to_owned())),
                };
                renewal.failure = account.renew_now(rejected.as_deref()).err();
            });
        if spawned.is_err() {
            inner.renewing = false;
            inner.renewal = Some(Failure::Unreachable("no thread to renew on".to_owned()));
        }
    }

    fn renew_now(&self, rejected: Option<&str>) -> std::result::Result<(), Failure> {
        // `change` reads the store again: another Onset may have renewed the tokens meanwhile.
        let renewed = self.change(|record| {
            let Some(account) = &mut record.account else {
                return Err(Failure::SignedOut);
            };
            let tokens = match &account.session {
                Session::Active(tokens) => tokens,
                Session::Ended { .. } => return Err(Failure::SignInAgain),
                Session::SignedOut => return Err(Failure::SignedOut),
            };
            if tokens.is_usable()
                && !tokens.is_due()
                && rejected != Some(tokens.access_token.as_str())
            {
                return Ok(None);
            }
            match self.oauth.refresh(&account.client_id, tokens) {
                Ok(tokens) => {
                    account.session = Session::Active(tokens);
                    Ok(None)
                }
                Err(TokenError::Unusable | TokenError::InvalidClient) => {
                    account.session = Session::Ended {
                        id_token: tokens.id_token.clone(),
                    };
                    Ok(Some(Failure::SignInAgain))
                }
                Err(TokenError::Other(failure)) => Err(failure),
            }
        });
        match renewed {
            Ok(Ok(None)) => Ok(()),
            Ok(Ok(Some(failure)) | Err(failure)) => Err(failure),
            // The tokens are here and work. The store is asked again at the next change.
            Err(_) if self.lock().active().is_ok_and(Tokens::is_usable) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    /// Runs `edit` on the newest record, alone, and keeps what it made of it. An `Err` of `edit`
    /// keeps nothing. The outer `Err` is the store's, and then the change counts until Onset quits.
    fn change<T, E>(
        &self,
        edit: impl FnOnce(&mut Record) -> std::result::Result<T, E>,
    ) -> Result<std::result::Result<T, E>> {
        let _turn = Turn::take(self);
        let stored = if self.lock().unsaved {
            self.lock().record.clone()
        } else {
            self.load()?
        };
        let is_new = stored.is_none();
        let before = match stored {
            Some(record) => record,
            None => Record {
                host_id: oauth::new_host_id()?,
                unfinished_client: None,
                account: None,
            },
        };
        let mut record = before.clone();
        let made = edit(&mut record);
        if made.is_err() {
            record = before.clone();
        }
        let must_save = is_new || record != before || self.lock().unsaved;
        {
            let mut inner = self.lock();
            inner.read = true;
            inner.unsaved = must_save;
            inner.record = Some(record.clone());
        }
        if must_save {
            let json = serde_json::to_string(&record)
                .map_err(|_| InflectError::Io(copy::CHATGPT_NOT_KEPT.to_owned()))?;
            self.secrets.set(&self.key, &json)?;
            self.lock().unsaved = false;
        }
        Ok(made)
    }

    fn read_once(&self, inner: &mut Inner) -> Result<()> {
        if !inner.read {
            inner.record = self.load()?;
            inner.read = true;
        }
        Ok(())
    }

    /// One that cannot be read counts as none: there is nothing to do but to sign in again.
    fn load(&self) -> Result<Option<Record>> {
        let stored = self.secrets.get(&self.key)?;
        Ok(stored.and_then(|json| serde_json::from_str(&json).ok()))
    }

    fn pause(&self, failure: &Failure) {
        let time = match failure {
            Failure::LimitReached => LIMIT_PAUSE,
            Failure::NotEligible => NOT_ELIGIBLE_PAUSE,
            _ => return,
        };
        self.lock().pause = Some((Instant::now() + time, failure.clone()));
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Inner {
    fn is_current(&self, number: u64) -> bool {
        self.sign_in
            .as_ref()
            .is_some_and(|sign_in| sign_in.number == number)
    }

    fn active(&self) -> std::result::Result<&Tokens, Failure> {
        if self.disconnecting {
            return Err(Failure::SignedOut);
        }
        match self.record.as_ref().map(Record::session) {
            None | Some(Session::SignedOut) => Err(Failure::SignedOut),
            Some(Session::Ended { .. }) => Err(Failure::SignInAgain),
            Some(Session::Active(tokens)) if !tokens.plan_use() => Err(Failure::PlanOff),
            Some(Session::Active(tokens)) => Ok(tokens),
        }
    }

    fn paused(&self) -> Option<Failure> {
        self.pause
            .as_ref()
            .filter(|(until, _)| Instant::now() < *until)
            .map(|(_, failure)| failure.clone())
    }
}

/// The right to replace the record, in this process and among all that share the lock file.
struct Turn<'a> {
    account: &'a ChatGptAccount,
    _file: Option<File>,
}

impl<'a> Turn<'a> {
    fn take(account: &'a ChatGptAccount) -> Self {
        let mut inner = account.lock();
        while inner.busy {
            inner = account
                .changed
                .wait(inner)
                .unwrap_or_else(PoisonError::into_inner);
        }
        inner.busy = true;
        drop(inner);
        // Without the file there is still one turn at a time here.
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&account.lock_file)
            .ok()
            .filter(|file| file.lock().is_ok());
        Self {
            account,
            _file: file,
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.account.lock().busy = false;
        self.account.changed.notify_all();
    }
}

/// Tells everybody who waits how the renewal ended, also when its thread panics.
struct Renewal<'a> {
    account: &'a ChatGptAccount,
    failure: Option<Failure>,
}

impl Drop for Renewal<'_> {
    fn drop(&mut self) {
        let mut inner = self.account.lock();
        inner.renewing = false;
        inner.renewal = self.failure.take();
        drop(inner);
        self.account.changed.notify_all();
    }
}
