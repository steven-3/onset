//! A ChatGPT plan from the sign-in to a rewrite, against a made-up OpenAI on this computer.

mod common;
#[path = "common/openai.rs"]
mod openai;

use common::{MemorySecrets, sample_request};
use inflect_core::{LlmCancel, LlmProvider, ProviderId, SecretRef, SecretStore, copy};
use inflect_llm::{
    ChatGptAccount, ChatGptProvider, ChatGptState, ChatGptStatus, ConnectionVerdict,
};
use openai::{ALL_SCOPES, OpenAi, Reply, api_error, browse, completed, deltas, query, stream};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const SECRET: &str = "provider.chatgpt";
const RESPONSES: &str = "/v1/responses";
const TOKENS: &str = "/api/accounts/oauth/token";
const IN_USE: ChatGptState = ChatGptState::Connected { plan_use: true };

struct Setup {
    openai: OpenAi,
    secrets: Arc<MemorySecrets>,
    account: Arc<ChatGptAccount>,
    lock_file: PathBuf,
}

impl Setup {
    fn new() -> Self {
        static NUMBER: AtomicUsize = AtomicUsize::new(0);
        let number = NUMBER.fetch_add(1, Ordering::SeqCst);
        let lock_file = std::env::temp_dir().join(format!(
            "onset-chatgpt-test-{}-{number}.lock",
            std::process::id()
        ));
        let openai = OpenAi::start();
        let secrets = Arc::new(MemorySecrets::default());
        let account = open(&openai, &secrets, &lock_file);
        Self {
            openai,
            secrets,
            account,
            lock_file,
        }
    }

    fn signed_in() -> Self {
        let setup = Self::new();
        setup.sign_in();
        assert!(setup.status().state == IN_USE);
        setup
    }

    /// Goes through the browser, where the user agrees.
    fn sign_in(&self) -> String {
        let page = self.account.start_sign_in(false, || {}).expect("start");
        self.openai.agree(&page)
    }

    fn status(&self) -> ChatGptStatus {
        self.account.status().expect("status")
    }

    /// Another Onset on the same computer.
    fn another(&self) -> Arc<ChatGptAccount> {
        open(&self.openai, &self.secrets, &self.lock_file)
    }

    fn record(&self) -> Value {
        let json = self.secrets.get(&SecretRef::new(SECRET)).expect("secrets");
        serde_json::from_str(&json.expect("a record")).expect("JSON")
    }

    /// Onset starts again with a token that ran out an hour ago.
    fn expire(&mut self) {
        let mut record = self.record();
        record["account"]["session"]["Active"]["saved_at"] = json!(openai::now() - 7200);
        self.secrets
            .set(&SecretRef::new(SECRET), &record.to_string())
            .expect("set");
        self.account = self.another();
    }

    fn provider(&self) -> ChatGptProvider {
        provider(&self.account)
    }

    fn rewrite(&self) -> inflect_core::Result<String> {
        let request = sample_request(Duration::from_secs(5));
        self.provider()
            .complete(&request, &mut |_| {})
            .map(|answer| answer.text)
    }

    fn error(&self) -> String {
        self.rewrite().expect_err("no answer").to_string()
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_file);
    }
}

fn open(
    openai: &OpenAi,
    secrets: &Arc<MemorySecrets>,
    lock_file: &std::path::Path,
) -> Arc<ChatGptAccount> {
    Arc::new(
        ChatGptAccount::new(
            Arc::clone(secrets) as Arc<dyn SecretStore>,
            SecretRef::new(SECRET),
            lock_file.to_owned(),
            &openai.endpoints(),
        )
        .expect("account"),
    )
}

fn provider(account: &Arc<ChatGptAccount>) -> ChatGptProvider {
    ChatGptProvider::new(
        ProviderId::new("chatgpt"),
        "gpt-6-luna",
        Arc::clone(account),
    )
    .expect("provider")
}

#[test]
fn a_first_sign_in_leads_to_a_rewrite() {
    let setup = Setup::new();
    assert!(setup.status().state == ChatGptState::SignedOut);

    let told = Arc::new(AtomicUsize::new(0));
    let tell = Arc::clone(&told);
    let page = setup
        .account
        .start_sign_in(false, move || {
            tell.fetch_add(1, Ordering::SeqCst);
        })
        .expect("start");
    assert!(setup.status().state == ChatGptState::WaitingForBrowser);
    assert!(page.starts_with(&format!("{}/api/accounts/authorize?", setup.openai.base)));
    let asked = query(&page);
    assert_eq!(asked["client_id"], "dynamic_agent_client");
    assert_eq!(asked["agent_name_hint"], "Onset");
    assert!(asked["ext_agent_host_id"].starts_with("urn:uuid:"));
    assert_eq!(asked["response_type"], "code");
    assert_eq!(asked["scope"], ALL_SCOPES);
    assert_eq!(asked["resource"], "https://api.openai.com/v1");
    assert_eq!(asked["code_challenge_method"], "S256");
    assert!(asked["redirect_uri"].starts_with("http://127.0.0.1:"));
    assert!(asked["redirect_uri"].ends_with("/auth/callback"));
    for absent in ["id_token_hint", "login_hint", "prompt"] {
        assert!(!asked.contains_key(absent), "{absent}");
    }

    let shown = setup.openai.agree(&page);
    assert!(shown.contains(copy::CHATGPT_PAGE_DONE), "{shown}");
    let status = setup.status();
    assert!(status.state == IN_USE);
    assert_eq!(status.email.as_deref(), Some("person@example.com"));
    assert_eq!(status.problem, None);
    assert_eq!(told.load(Ordering::SeqCst), 1);

    let exchange = setup.openai.requests(TOKENS)[0].form();
    assert_eq!(exchange["grant_type"], "authorization_code");
    assert_eq!(exchange["client_id"], "oaiapp_issued");
    assert_eq!(exchange["code"], "the-code");
    assert_eq!(exchange["redirect_uri"], asked["redirect_uri"]);
    assert_eq!(exchange["resource"], "https://api.openai.com/v1");
    assert_ne!(exchange["code_verifier"], asked["code_challenge"]);

    let mut heard = Vec::new();
    let answer = setup
        .provider()
        .complete(&sample_request(Duration::from_secs(5)), &mut |piece| {
            heard.push(piece.to_owned());
        })
        .expect("rewrite");
    assert_eq!(answer.text, "Ship it.");
    assert_eq!(heard, ["Ship ", "it."]);
    assert_eq!(answer.prompt_tokens, Some(21));
    assert_eq!(answer.completion_tokens, Some(6));
    let sent = &setup.openai.requests(RESPONSES)[0];
    assert_eq!(sent.method, "POST");
    assert_eq!(sent.bearer(), "access-secret-1");
    assert_eq!(
        sent.json(),
        json!({
            "model": "gpt-6-luna",
            "instructions": "Clean up spoken filler words.",
            "input": [{"role": "user", "content": "um so like I think we should ship it"}],
            "reasoning": {"effort": "none"},
            "store": false,
            "stream": true,
        })
    );

    // Onset starts again, and is still signed in.
    let later = setup.another();
    assert!(later.status().expect("status").state == IN_USE);
}

#[test]
fn a_browser_with_another_state_is_turned_away_and_the_right_one_still_counts() {
    let setup = Setup::new();
    let page = setup.account.start_sign_in(false, || {}).expect("start");
    let back = &query(&page)["redirect_uri"];
    for address in [
        format!("{back}?code=stolen&state=wrong&client_id=oaiapp_other"),
        format!("{back}?code=stolen&client_id=oaiapp_other"),
        format!("{back}?error=access_denied&state=wrong"),
    ] {
        assert!(browse(&address).contains(copy::CHATGPT_PAGE_OLD));
    }
    assert!(browse(&back.replace("/auth/callback", "/other")).starts_with("HTTP/1.1 404"));
    assert!(setup.openai.requests(TOKENS).is_empty());
    assert!(setup.status().state == ChatGptState::WaitingForBrowser);

    setup.openai.agree(&page);
    assert!(setup.status().state == IN_USE);
}

#[test]
fn an_id_token_that_does_not_check_out_signs_nobody_in() {
    for (claims, check) in [
        (json!({"nonce": "old"}), "nonce"),
        (json!({"aud": "oaiapp_other"}), "audience"),
        (json!({"iss": "https://example.com"}), "issuer"),
        (json!({"exp": openai::now() - 600}), "time"),
        (json!({"signature": "wrong"}), "signature"),
    ] {
        let setup = Setup::new();
        setup.openai.change_claims(claims);
        let shown = setup.sign_in();
        assert!(shown.contains(copy::CHATGPT_PAGE_FAILED), "{check}");
        let status = setup.status();
        assert!(status.state == ChatGptState::SignedOut, "{check}");
        let problem = status.problem.expect("a reason");
        assert!(problem.contains(check), "{check}: {problem}");
        assert!(!setup.record().to_string().contains("secret-"), "{check}");
    }
}

#[test]
fn a_sign_in_declined_in_the_browser_ends_there() {
    let setup = Setup::new();
    let page = setup.account.start_sign_in(false, || {}).expect("start");
    let asked = query(&page);
    browse(&format!(
        "{}?error=access_denied&state={}",
        asked["redirect_uri"], asked["state"]
    ));
    let status = setup.status();
    assert!(status.state == ChatGptState::SignedOut);
    assert_eq!(status.problem.as_deref(), Some(copy::CHATGPT_DECLINED));
    assert!(setup.openai.requests(TOKENS).is_empty());
}

#[test]
fn without_the_plan_permission_nothing_is_sent_until_it_is_given() {
    let setup = Setup::new();
    setup.openai.grant("openid profile email offline_access");
    let page = setup
        .account
        .start_sign_in(false, || panic!("the plan may not be used"))
        .expect("start");
    setup.openai.agree(&page);
    assert!(setup.status().state == ChatGptState::Connected { plan_use: false });
    assert!(setup.error().contains(copy::CHATGPT_PLAN_OFF_ABOUT));
    assert!(setup.openai.requests(RESPONSES).is_empty());

    // The user changes their mind: the same registration, asked for everything once more.
    setup.openai.grant(ALL_SCOPES);
    let page = setup.account.start_sign_in(false, || {}).expect("start");
    let asked = query(&page);
    assert_eq!(asked["client_id"], "oaiapp_issued");
    assert_eq!(asked["prompt"], "consent");
    assert_eq!(asked["scope"], ALL_SCOPES);
    assert_eq!(asked["login_hint"], "person@example.com");
    assert!(asked.contains_key("id_token_hint"));
    assert!(!asked.contains_key("agent_name_hint"));
    setup.openai.agree(&page);
    assert_eq!(setup.rewrite().expect("rewrite"), "Ship it.");
}

#[test]
fn another_account_does_not_take_the_place_of_the_known_one_by_mistake() {
    let setup = Setup::signed_in();
    setup.openai.change_claims(json!({"sub": "user-2"}));
    setup.sign_in();
    let status = setup.status();
    assert!(status.state == IN_USE);
    assert_eq!(status.problem.as_deref(), Some(copy::CHATGPT_WRONG_ACCOUNT));
    setup.rewrite().expect("the first account goes on");
    assert_eq!(
        setup.openai.requests(RESPONSES)[0].bearer(),
        "access-secret-1"
    );

    let page = setup.account.start_sign_in(true, || {}).expect("start");
    let asked = query(&page);
    assert_eq!(asked["client_id"], "dynamic_agent_client");
    assert!(!asked.contains_key("id_token_hint"));
    setup.openai.agree(&page);
    assert_eq!(setup.record()["account"]["subject"], "user-2");
}

#[test]
fn an_unfinished_first_sign_in_goes_on_with_its_registration() {
    let setup = Setup::new();
    setup.openai.answer(
        TOKENS,
        [Reply::Json(400, json!({"error": "invalid_grant"}))],
    );
    setup.sign_in();
    assert!(setup.status().state == ChatGptState::SignedOut);

    let page = setup.account.start_sign_in(false, || {}).expect("start");
    assert_eq!(query(&page)["client_id"], "oaiapp_issued");
    setup.openai.agree(&page);
    assert!(setup.status().state == IN_USE);
}

#[test]
fn a_cancelled_sign_in_waits_for_no_browser() {
    let setup = Setup::new();
    let page = setup.account.start_sign_in(false, || {}).expect("start");
    setup.account.cancel_sign_in();
    assert!(setup.status().state == ChatGptState::SignedOut);
    let address = query(&page)["redirect_uri"].clone();
    let host = address
        .trim_start_matches("http://")
        .trim_end_matches("/auth/callback")
        .to_owned();
    let deadline = Instant::now() + Duration::from_secs(5);
    while std::net::TcpStream::connect(&host).is_ok() {
        assert!(Instant::now() < deadline, "still listening");
        thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn two_requests_renew_an_expired_token_once() {
    let mut setup = Setup::signed_in();
    setup.expire();
    setup.openai.slow_tokens(Duration::from_millis(200));
    thread::scope(|scope| {
        let both: Vec<_> = (0..2).map(|_| scope.spawn(|| setup.rewrite())).collect();
        for one in both {
            assert_eq!(one.join().expect("thread").expect("rewrite"), "Ship it.");
        }
    });
    let asked = setup.openai.requests(TOKENS);
    assert_eq!(asked.len(), 2, "the sign-in and one renewal");
    let renewal = asked[1].form();
    assert_eq!(renewal["grant_type"], "refresh_token");
    assert_eq!(renewal["client_id"], "oaiapp_issued");
    assert_eq!(renewal["refresh_token"], "refresh-secret-1");
    assert_eq!(renewal["resource"], "https://api.openai.com/v1");
    assert!(!renewal.contains_key("scope"));
    for request in setup.openai.requests(RESPONSES) {
        assert_eq!(request.bearer(), "access-secret-2");
    }
    let session = &setup.record()["account"]["session"]["Active"];
    assert_eq!(session["access_token"], "access-secret-2");
    assert_eq!(session["refresh_token"], "refresh-secret-2");
}

#[test]
fn two_onsets_on_one_computer_renew_once_between_them() {
    let mut setup = Setup::signed_in();
    setup.expire();
    let other = setup.another();
    setup.openai.slow_tokens(Duration::from_millis(200));
    thread::scope(|scope| {
        let first = scope.spawn(|| setup.rewrite());
        let request = sample_request(Duration::from_secs(5));
        provider(&other)
            .complete(&request, &mut |_| {})
            .expect("the other one");
        first.join().expect("thread").expect("the first one");
    });
    assert_eq!(setup.openai.requests(TOKENS).len(), 2);
}

/// Given up half way, the renewal would lose the only refresh token that still works.
#[test]
fn a_renewal_outlives_the_dictation_that_asked_for_it() {
    let mut setup = Setup::signed_in();
    setup.expire();
    setup.openai.slow_tokens(Duration::from_millis(400));
    let started = Instant::now();
    let error = setup
        .provider()
        .complete(&sample_request(Duration::from_millis(100)), &mut |_| {})
        .expect_err("too late")
        .to_string();
    assert!(error.contains("deadline expired"), "{error}");
    assert!(started.elapsed() < Duration::from_millis(350));
    setup.rewrite().expect("the next dictation");
    assert_eq!(setup.openai.requests(TOKENS).len(), 2);
    assert_eq!(
        setup.openai.requests(RESPONSES)[0].bearer(),
        "access-secret-2"
    );
}

#[test]
fn a_token_that_openai_does_not_take_is_renewed_once() {
    let setup = Setup::signed_in();
    let refused = || Reply::Json(401, json!({"detail": "Unauthorized"}));
    setup.openai.answer(RESPONSES, [refused()]);
    assert_eq!(setup.rewrite().expect("second try"), "Ship it.");
    assert_eq!(setup.openai.requests(TOKENS).len(), 2);

    setup.openai.answer(RESPONSES, [refused(), refused()]);
    let error = setup.error();
    assert!(error.contains("HTTP 401"), "{error}");
    assert!(error.contains("req_123"), "{error}");
    assert_eq!(setup.openai.requests(TOKENS).len(), 3);
    assert!(
        setup.status().state == IN_USE,
        "nothing says it was revoked"
    );
}

#[test]
fn a_revoked_sign_in_asks_for_another_one() {
    let mut setup = Setup::signed_in();
    setup.expire();
    setup.openai.answer(
        TOKENS,
        [Reply::Json(
            400,
            json!({"error": "refresh_token_invalidated"}),
        )],
    );
    assert!(setup.error().contains(copy::CHATGPT_SIGN_IN_AGAIN_ABOUT));
    assert!(setup.status().state == ChatGptState::SignInAgain);
    assert!(!setup.record().to_string().contains("secret-"));
    setup.error();
    assert_eq!(
        setup.openai.requests(TOKENS).len(),
        2,
        "it is not tried again"
    );
    assert!(setup.openai.requests(RESPONSES).is_empty());

    let page = setup.account.start_sign_in(false, || {}).expect("start");
    assert_eq!(query(&page)["client_id"], "oaiapp_issued");
    setup.openai.agree(&page);
    setup.rewrite().expect("signed in again");
}

#[test]
fn a_renewal_that_openai_could_not_answer_keeps_the_sign_in() {
    let mut setup = Setup::signed_in();
    setup.expire();
    setup
        .openai
        .answer(TOKENS, [Reply::Json(503, json!({"detail": "later"}))]);
    assert!(setup.error().contains("HTTP 503"));
    assert!(setup.status().state == IN_USE);
    setup.rewrite().expect("the next dictation");
}

/// Reads as `MemorySecrets` does, and stops writing when told to, as a locked Keychain does.
struct Locked {
    secrets: Arc<MemorySecrets>,
    locked: AtomicBool,
}

impl SecretStore for Locked {
    fn get(&self, key: &SecretRef) -> inflect_core::Result<Option<String>> {
        self.secrets.get(key)
    }
    fn set(&self, key: &SecretRef, secret: &str) -> inflect_core::Result<()> {
        if self.locked.load(Ordering::SeqCst) {
            return Err(inflect_core::InflectError::Io("locked".to_owned()));
        }
        self.secrets.set(key, secret)
    }
    fn delete(&self, key: &SecretRef) -> inflect_core::Result<()> {
        self.secrets.delete(key)
    }
}

/// The old refresh token works no more, so the new one may not get lost.
#[test]
fn tokens_the_store_did_not_take_are_used_and_saved_later() {
    let mut setup = Setup::signed_in();
    setup.expire();
    let store = Arc::new(Locked {
        secrets: Arc::clone(&setup.secrets),
        locked: AtomicBool::new(true),
    });
    let key = SecretRef::new(SECRET);
    let file = setup.lock_file.clone();
    let endpoints = setup.openai.endpoints();
    let secrets = Arc::clone(&store) as Arc<dyn SecretStore>;
    let account = ChatGptAccount::new(secrets, key, file, &endpoints).expect("account");
    setup.account = Arc::new(account);
    setup.rewrite().expect("with the new token");
    assert!(setup.record().to_string().contains("refresh-secret-1"));

    store.locked.store(false, Ordering::SeqCst);
    let refused = Reply::Json(401, json!({"detail": "No"}));
    setup.openai.answer(RESPONSES, [refused]);
    setup.rewrite().expect("renewed again");
    let last = &setup.openai.requests(TOKENS)[2].form();
    assert_eq!(last["refresh_token"], "refresh-secret-2");
    assert!(setup.record().to_string().contains("refresh-secret-3"));
}

#[test]
fn a_usage_limit_pauses_requests_until_a_test_passes() {
    let failed = json!({"type": "response.failed", "response": {
        "error": {"code": "subscription_sharing_usage_limit_exceeded", "message": "Limit"}}});
    for limit in [
        api_error(
            429,
            "subscription_sharing_usage_limit_exceeded",
            None,
            "Limit",
        ),
        stream(format!("{}data: {failed}\n\n", deltas(&["Ship "]))),
    ] {
        let setup = Setup::signed_in();
        setup.openai.answer(RESPONSES, [limit]);
        assert!(setup.error().contains(copy::CHATGPT_LIMIT));
        assert!(setup.status().limit_reached);
        assert!(setup.status().state == IN_USE);
        assert!(setup.error().contains(copy::CHATGPT_LIMIT));
        assert_eq!(setup.openai.requests(RESPONSES).len(), 1, "paused");

        let verdict = setup.provider().test_connection(Duration::from_secs(5));
        assert_eq!(verdict, ConnectionVerdict::Works);
        assert!(!setup.status().limit_reached);
        setup.rewrite().expect("there is room again");
    }
}

#[test]
fn half_an_answer_is_no_answer() {
    let setup = Setup::signed_in();
    let cut = |whole| Reply::Stream {
        pieces: vec![(Duration::ZERO, deltas(&["Ship "]))],
        whole,
    };
    let incomplete = json!({"type": "response.incomplete", "response": {
        "incomplete_details": {"reason": "max_output_tokens"}}});
    setup.openai.answer(
        RESPONSES,
        [
            cut(true),
            cut(false),
            stream(format!("{}data: {incomplete}\n\n", deltas(&["Ship "]))),
            stream("data: {\"type\":\"error\",\"code\":\"server_error\"}\n\n".to_owned()),
        ],
    );
    assert!(setup.error().contains("before it was complete"));
    setup.error();
    assert!(setup.error().contains("cut off"));
    assert!(setup.error().contains("server_error"));
    setup.rewrite().expect("the next dictation");
}

#[test]
fn a_slow_answer_is_given_up_at_the_deadline() {
    let setup = Setup::signed_in();
    setup.openai.answer(
        RESPONSES,
        [Reply::Stream {
            pieces: vec![
                (Duration::ZERO, deltas(&["Ship "])),
                (Duration::from_secs(3), deltas(&["it."])),
            ],
            whole: true,
        }],
    );
    let started = Instant::now();
    let error = setup
        .provider()
        .complete(&sample_request(Duration::from_millis(300)), &mut |_| {})
        .expect_err("too late")
        .to_string();
    assert!(error.contains("deadline expired"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_cancelled_rewrite_stops_at_its_next_piece() {
    let setup = Setup::signed_in();
    let cancel = LlmCancel::new();
    let stop = cancel.clone();
    let mut pieces = 0;
    let error = setup
        .provider()
        .complete_cancellable(
            &sample_request(Duration::from_secs(5)),
            &cancel,
            &mut |_| {
                pieces += 1;
                stop.cancel();
            },
        )
        .expect_err("cancelled")
        .to_string();
    assert!(error.contains("cancelled"), "{error}");
    assert_eq!(pieces, 1);
}

#[test]
fn a_model_that_must_think_is_asked_to_think_little_and_only_told_once() {
    let setup = Setup::signed_in();
    setup.openai.answer(
        RESPONSES,
        [api_error(
            400,
            "unsupported_value",
            Some("reasoning.effort"),
            "No",
        )],
    );
    setup.rewrite().expect("with little thinking");
    setup.rewrite().expect("the next dictation");
    let efforts: Vec<_> = setup
        .openai
        .requests(RESPONSES)
        .iter()
        .map(|request| request.json()["reasoning"]["effort"].clone())
        .collect();
    assert_eq!(efforts, ["none", "low", "low"]);
}

#[test]
fn a_test_says_what_is_wrong() {
    let setup = Setup::signed_in();
    setup.openai.answer(
        RESPONSES,
        [
            api_error(
                400,
                "subscription_sharing_unsupported_capability",
                Some("model"),
                "No",
            ),
            api_error(403, "subscription_sharing_user_not_eligible", None, "No"),
            api_error(503, "subscription_sharing_usage_unavailable", None, "Later"),
        ],
    );
    let test = || setup.provider().test_connection(Duration::from_secs(5));
    assert!(matches!(test(), ConnectionVerdict::WrongModel { detail } if detail.contains("luna")));
    assert!(matches!(test(), ConnectionVerdict::NotAvailable { .. }));
    assert!(matches!(test(), ConnectionVerdict::Unreachable { detail } if detail.contains("503")));
    setup.account.disconnect().expect("disconnect");
    assert!(matches!(test(), ConnectionVerdict::NotAvailable { .. }));
}

#[test]
fn a_dictation_finds_the_connection_open() {
    let setup = Setup::signed_in();
    let soon = || Instant::now() + Duration::from_secs(5);
    setup.account.prepare(soon()).expect("key down");
    setup.rewrite().expect("first");
    // The rest of the first answer is read behind it.
    thread::sleep(Duration::from_millis(200));
    setup.account.prepare(soon()).expect("key down again");
    setup.rewrite().expect("second");
    let opened = setup.openai.requests("/v1/models");
    assert_eq!(opened.len(), 1, "the second key down found it open");
    for request in setup.openai.requests(RESPONSES) {
        assert_eq!(request.connection, opened[0].connection);
    }
}

#[test]
fn key_down_renews_a_token_that_openai_does_not_take() {
    let setup = Setup::signed_in();
    setup
        .openai
        .answer("/v1/models", [Reply::Json(401, json!({"detail": "No"}))]);
    setup
        .account
        .prepare(Instant::now() + Duration::from_secs(5))
        .expect("key down");
    setup.rewrite().expect("rewrite");
    let sent = setup.openai.requests(RESPONSES);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].bearer(), "access-secret-2");
}

#[test]
fn disconnecting_revokes_the_sign_in_and_keeps_only_who_it_was() {
    let setup = Setup::signed_in();
    let host = setup.record()["host_id"].clone();
    assert!(setup.account.disconnect().expect("disconnect"));
    let revoked = setup.openai.requests("/revoke")[0].form();
    assert_eq!(revoked["token"], "refresh-secret-1");
    assert_eq!(revoked["token_type_hint"], "refresh_token");
    assert_eq!(revoked["client_id"], "oaiapp_issued");
    let status = setup.status();
    assert!(status.state == ChatGptState::SignedOut);
    assert!(status.knows_account);
    assert!(!setup.record().to_string().contains("secret-"));
    assert!(setup.error().contains(copy::CHATGPT_SIGNED_OUT));

    let page = setup.account.start_sign_in(false, || {}).expect("start");
    let asked = query(&page);
    assert_eq!(asked["client_id"], "oaiapp_issued");
    assert_eq!(host, asked["ext_agent_host_id"]);
    assert!(!asked.contains_key("id_token_hint"));
}

#[test]
fn disconnecting_says_when_openai_did_not_hear_of_it() {
    let setup = Setup::signed_in();
    let down = || Reply::Json(503, json!({}));
    setup.openai.answer("/revoke", [down(), down(), down()]);
    assert!(!setup.account.disconnect().expect("disconnect"));
    assert_eq!(setup.openai.requests("/revoke").len(), 3);
    assert!(setup.status().state == ChatGptState::SignedOut);
    assert!(!setup.record().to_string().contains("secret-"));
}

/// The server repeats what it was sent. None of it may come back in an error or in `{:?}`.
#[test]
fn no_error_and_no_debug_output_holds_a_token_or_the_dictation() {
    let mut setup = Setup::signed_in();
    let echo = "access-secret-1 refresh-secret-1 I think we should ship it";
    setup.openai.answer(
        RESPONSES,
        [
            api_error(400, echo, Some(echo), echo),
            Reply::Json(403, json!({"detail": echo})),
            stream(format!("data: {echo}\n\n")),
        ],
    );
    let mut said = vec![format!("{:?}", setup.provider())];
    said.extend((0..3).map(|_| setup.error()));
    setup.expire();
    setup.openai.answer(
        TOKENS,
        [Reply::Json(
            400,
            json!({"error": echo, "error_description": echo}),
        )],
    );
    said.push(setup.error());
    for text in said {
        assert!(!text.contains("secret"), "{text}");
        assert!(!text.contains("ship it"), "{text}");
    }
}

#[test]
fn an_answer_without_text_is_no_rewrite() {
    let setup = Setup::signed_in();
    setup.openai.answer(RESPONSES, [completed(&[])]);
    assert!(setup.error().contains("no text"));
}
