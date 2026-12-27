use super::*;
use serde_json::{Value, json};

const MINI: &str = "https://mini.example.ts.net";
const MINUTE: u64 = 60 * 1000;

fn sent(frame: Value) -> Vec<u8> {
    let json = frame.to_string().into_bytes();
    let mut bytes = (json.len() as u32).to_le_bytes().to_vec();
    bytes.extend(json);
    bytes
}

fn said(bytes: &[u8]) -> Vec<Value> {
    let mut rest = bytes;
    let mut frames = Vec::new();
    while let Some((length, after)) = rest.split_first_chunk::<4>() {
        let (frame, after) = after.split_at(u32::from_le_bytes(*length) as usize);
        frames.push(serde_json::from_slice(frame).unwrap());
        rest = after;
    }
    frames
}

fn item(id: &str, state: &str, title: &str, line: &str, time: u64) -> Value {
    json!({ "id": id, "source": "t3_code", "server": MINI, "state": state, "place": "site",
            "title": title, "line": line, "time": time,
            "link": format!("https://app.t3.codes/threads/env/{id}") })
}

fn news(state: &str, id: &str, title: &str, time: u64) -> Vec<u8> {
    sent(json!({ "event": state, "item": item(id, state, title, "Keep it?", time) }))
}

const FREE: HelperScreen = HelperScreen {
    bar_free: true,
    free: true,
    away: false,
    menu_open: false,
    idle_ms: 0,
};

fn opening(id: &str) -> HelperStep {
    HelperStep::Open { id: id.to_owned() }
}

/// A desk with one connected machine, all switches on and a free screen.
struct Bench {
    desk: HelperDesk,
    choice: HelperSettings,
    free: bool,
    menu_open: bool,
    now: u64,
}

impl Bench {
    fn new() -> Self {
        let known = HelperServer {
            server: MINI.to_owned(),
            name: "Mini".to_owned(),
        };
        Self {
            desk: HelperDesk::new(vec![known], Vec::new()),
            choice: HelperSettings::default(),
            free: true,
            menu_open: false,
            now: 1_000_000,
        }
    }

    fn hears(&mut self, bytes: Vec<u8>) -> HelperOrders {
        self.desk.receive(&bytes, self.now)
    }

    fn view(&mut self) -> HelperView {
        let screen = HelperScreen {
            free: self.free,
            menu_open: self.menu_open,
            ..HelperScreen::default()
        };
        self.desk.view(&self.choice, &screen, self.now)
    }

    fn after(&mut self, ms: u64) -> HelperView {
        self.now += ms;
        self.view()
    }

    fn alert(&mut self) -> Option<String> {
        self.view()
            .alert
            .map(|it| format!("{} {}", it.title, it.what).trim().to_owned())
    }

    fn menu(&mut self) -> Vec<String> {
        self.view().waiting.into_iter().map(|it| it.title).collect()
    }
}

#[test]
fn a_question_is_shown_then_stays_in_the_menu_until_it_is_answered() {
    let mut bench = Bench::new();
    bench.hears(news("waiting", "a", "Website redesign", 5));
    let view = bench.view();
    let alert = view.alert.unwrap();
    assert_eq!(
        (alert.title.as_str(), alert.what.as_str()),
        ("Website redesign", "waits for you")
    );
    assert_eq!(alert.line, "Keep it?");
    assert!(alert.can_wait && alert.step == opening("a"));
    assert_eq!(view.wake_at, Some(bench.now + 12_000));

    assert!(bench.after(11_999).alert.is_some());
    let view = bench.after(1);
    assert_eq!(view.alert, None);
    assert_eq!((view.waiting.len(), view.wake_at), (1, None));
    // Opening it is no answer either.
    bench.desk.opened();
    assert_eq!(bench.menu(), ["Website redesign"]);

    bench.hears(sent(json!({ "event": "no_longer_waiting", "ids": ["a"] })));
    assert!(bench.menu().is_empty());
}

#[test]
fn an_answer_elsewhere_takes_the_alert_away() {
    let mut bench = Bench::new();
    bench.hears(news("waiting", "a", "One", 5));
    assert!(bench.alert().is_some());
    bench.hears(sent(json!({ "event": "no_longer_waiting", "ids": ["a"] })));
    assert_eq!(bench.alert(), None);
}

#[test]
fn it_stays_while_the_pointer_is_on_it() {
    let mut bench = Bench::new();
    bench.hears(news("waiting", "a", "One", 5));
    bench.view();
    bench.desk.pointed(true, bench.now);
    let view = bench.after(MINUTE);
    assert!(view.alert.is_some() && view.wake_at.is_none());
    bench.desk.pointed(false, bench.now);
    assert!(bench.after(READ_MS - 1).alert.is_some());
    assert!(bench.after(1).alert.is_none());
}

#[test]
fn later_brings_back_only_what_still_waits() {
    let mut bench = Bench::new();
    bench.hears(news("waiting", "a", "One", 5));
    bench.hears(news("waiting", "b", "Two", 6));
    assert_eq!(bench.alert().unwrap(), "2 threads wait for you");
    bench.desk.later(bench.now);
    let view = bench.view();
    assert_eq!(
        (view.alert, view.wake_at),
        (None, Some(bench.now + LATER_MS))
    );
    // A look into the menu meanwhile does not take the promise back.
    bench.menu_open = true;
    bench.after(MINUTE);
    bench.menu_open = false;
    bench.hears(sent(json!({ "event": "no_longer_waiting", "ids": ["b"] })));
    assert!(bench.after(LATER_MS - MINUTE - 1).alert.is_none());
    bench.after(1);
    assert_eq!(bench.alert().unwrap(), "One waits for you");
}

#[test]
fn a_dictation_comes_first_and_what_it_covered_comes_back() {
    let mut bench = Bench::new();
    bench.free = false;
    bench.hears(news("waiting", "a", "One", 5));
    let view = bench.view();
    assert!(view.alert.is_none() && view.held_back);
    bench.free = true;
    assert!(bench.alert().is_some());

    // Two seconds are too short to read it.
    bench.free = false;
    assert!(bench.after(2_000).alert.is_none());
    bench.free = true;
    assert!(bench.after(30_000).alert.is_some());

    // Five are not.
    bench.free = false;
    assert!(bench.after(5_000).alert.is_none());
    bench.free = true;
    let view = bench.after(30_000);
    assert!(view.alert.is_none() && !view.held_back);
    assert_eq!(view.waiting.len(), 1);
}

#[test]
fn what_gathers_is_one_alert() {
    let mut bench = Bench::new();
    bench.free = false;
    bench.hears(news("finished", "a", "Export", 5));
    bench.hears(news("failed", "b", "Tests", 6));
    bench.hears(news("waiting", "c", "Website", 7));
    bench.free = true;
    let alert = bench.view().alert.unwrap();
    assert_eq!(
        alert.title,
        "1 thread waits for you, 1 has failed, 1 has finished"
    );
    assert_eq!(alert.line, "Website, Tests, Export");
    // The menu lists what waits.
    assert!(alert.step == HelperStep::Show && alert.can_wait);

    let mut bench = Bench::new();
    let items = [
        item("a", "finished", "New", "", 9),
        item("b", "finished", "Old", "", 5),
    ];
    bench.hears(sent(
        json!({ "event": "summary", "items": items, "more": 3 }),
    ));
    let alert = bench.view().alert.unwrap();
    assert_eq!(alert.title, "2 threads have finished, 3 more");
    assert!(alert.step == opening("a") && !alert.can_wait);
    assert!(bench.after(5_000).alert.is_none());
}

#[test]
fn a_count_from_outside_that_is_too_large_does_no_harm() {
    let mut bench = Bench::new();
    bench.free = false;
    for _ in 0..2 {
        let items = [item("a", "finished", "New", "", 9)];
        bench.hears(sent(
            json!({ "event": "summary", "items": items, "more": u64::MAX }),
        ));
    }
    bench.free = true;
    let told = format!("2 threads have finished, {} more", u64::MAX);
    assert_eq!(bench.alert(), Some(told));
}

#[test]
fn the_switches_decide_what_is_shown_and_the_menu_keeps_what_waits() {
    let mut bench = Bench::new();
    bench.choice.waiting = false;
    bench.choice.finished = false;
    bench.hears(news("waiting", "a", "One", 5));
    bench.hears(news("finished", "b", "Two", 6));
    assert_eq!(bench.alert(), None);
    assert_eq!(bench.menu(), ["One"]);
    bench.hears(news("failed", "c", "Three", 7));
    assert_eq!(bench.alert().unwrap(), "Three has failed");
    // What was not told then is old news once a switch is on again.
    bench.now += MINUTE;
    bench.choice = HelperSettings::default();
    assert_eq!(bench.alert(), None);
}

#[test]
fn an_open_menu_shows_it_already() {
    let mut bench = Bench::new();
    bench.menu_open = true;
    bench.hears(news("waiting", "a", "One", 5));
    assert!(bench.view().alert.is_none());
    bench.menu_open = false;
    let view = bench.view();
    assert!(view.alert.is_none() && !view.held_back);
}

#[test]
fn news_that_never_found_a_moment_is_dropped() {
    let mut bench = Bench::new();
    bench.free = false;
    bench.hears(news("finished", "a", "One", 5));
    bench.hears(news("waiting", "b", "Two", 5));
    bench.after(STALE_MS);
    bench.free = true;
    assert_eq!(bench.alert().unwrap(), "Two waits for you");
}

#[test]
fn a_new_question_is_told_and_the_same_one_is_not() {
    let mut bench = Bench::new();
    bench.hears(news("waiting", "a", "One", 5));
    assert!(bench.alert().is_some());
    bench.after(12_000);
    bench.hears(news("waiting", "a", "One", 5));
    assert_eq!(bench.alert(), None);
    bench.hears(news("waiting", "a", "One", 6));
    assert!(bench.alert().is_some());
    assert_eq!(bench.menu().len(), 1);
}

#[test]
fn after_a_restart_the_helper_has_to_name_what_still_waits() {
    let mut bench = Bench::new();
    bench.hears(news("waiting", "a", "One", 5));
    bench.hears(news("waiting", "b", "Two", 6));
    bench.view();
    bench.after(12_000);
    bench.desk.ended();
    // While nobody can say otherwise, both still wait.
    assert_eq!(bench.after(10 * MINUTE).waiting.len(), 2);
    assert_eq!(said(&bench.desk.started()), [json!({ "do": "state" })]);
    bench.hears(sent(
        json!({ "event": "connected", "server": MINI, "name": "Mini" }),
    ));
    bench.hears(news("waiting", "a", "One", 5));
    assert!(bench.view().alert.is_none());
    bench.after(CONFIRM_MS);
    assert_eq!(bench.menu(), ["One"]);
}

#[test]
fn frames_may_come_in_pieces_and_nonsense_does_no_harm() {
    let mut bench = Bench::new();
    let mut bytes = sent(json!({ "event": "from the future", "x": 1 }));
    bytes.extend(sent(json!({ "event": "waiting", "item": 3 })));
    bytes.extend(news("waiting", "a", "One", 5));
    for byte in bytes {
        assert_eq!(bench.hears(vec![byte]), HelperOrders::default());
    }
    assert_eq!(bench.menu(), ["One"]);
    assert!(bench.hears(vec![255; 8]).restart);
}

#[test]
fn signing_in_opens_the_page_and_keeps_the_machine() {
    let mut desk = HelperDesk::new(Vec::new(), Vec::new());
    assert!(!desk.is_needed());
    let choice = HelperSettings::default();
    let asked = desk.connect(" https://mini.example.ts.net/mcp ");
    assert_eq!(
        said(&asked),
        [json!({ "do": "connect", "server": "https://mini.example.ts.net/mcp" })]
    );
    assert!(desk.is_needed());
    let page = "https://mini.example.ts.net/oauth/mcp/authorize?x=1";
    let orders = desk.receive(
        &sent(json!({ "event": "sign_in", "server": MINI, "url": page })),
        1,
    );
    assert_eq!(orders.open.as_deref(), Some(page));
    let orders = desk.receive(
        &sent(json!({ "event": "connected", "server": MINI, "name": "Mini" })),
        2,
    );
    let known = [HelperServer {
        server: MINI.to_owned(),
        name: "Mini".to_owned(),
    }];
    assert_eq!(orders.save.as_deref(), Some(&known[..]));
    let view = desk.view(&choice, &FREE, 3);
    assert_eq!(
        view.attempt,
        Some(HelperAttempt::Done {
            name: "Mini".to_owned()
        })
    );
    assert_eq!(view.servers[0].standing, HelperStanding::Connected);
    // Every start says so again. The settings have it already.
    let again = desk.receive(
        &sent(json!({ "event": "connected", "server": MINI, "name": "Mini" })),
        4,
    );
    assert_eq!(again, HelperOrders::default());
}

#[test]
fn only_a_web_page_is_opened_for_a_sign_in() {
    for (url, opens) in [
        ("https://mini.example.ts.net/authorize", true),
        ("http://127.0.0.1:3773/authorize", true),
        ("http://localhost/authorize", true),
        ("http://localhost.example.com/authorize", false),
        ("http://mini.example.ts.net/authorize", false),
        ("file:///etc/hosts", false),
        ("https:///authorize", false),
        ("https://mini.example.ts.net/a b", false),
    ] {
        assert_eq!(is_web_page(url), opens, "{url}");
    }
}

#[test]
fn a_refused_or_stopped_sign_in_leaves_nothing() {
    let mut desk = HelperDesk::new(Vec::new(), Vec::new());
    desk.connect("nonsense");
    desk.receive(
        &sent(json!({ "event": "refused", "server": "nonsense", "why": "bad_address" })),
        1,
    );
    let view = desk.view(&HelperSettings::default(), &FREE, 1);
    assert_eq!(
        view.attempt,
        Some(HelperAttempt::Refused(HelperRefusal::BadAddress))
    );
    assert!(!desk.is_needed() && desk.stop_connecting().is_empty());

    desk.connect(MINI);
    assert_eq!(
        said(&desk.stop_connecting()),
        [json!({ "do": "disconnect", "server": MINI })]
    );
    // It runs until it has done that.
    assert!(desk.is_needed());
    desk.receive(
        &sent(json!({ "event": "disconnected", "server": MINI, "revoked": false })),
        2,
    );
    assert!(!desk.is_needed());
    assert!(!desk.view(&HelperSettings::default(), &FREE, 3).not_revoked);
}

#[test]
fn stopping_a_new_sign_in_keeps_a_machine_that_was_connected() {
    let mut bench = Bench::new();
    bench.desk.connect(MINI);
    assert!(bench.desk.stop_connecting().is_empty());
    assert_eq!(bench.view().servers.len(), 1);
}

#[test]
fn disconnecting_forgets_at_once_and_outlives_a_crash() {
    let mut bench = Bench::new();
    bench.hears(news("waiting", "a", "One", 5));
    bench.view();
    let left = json!({ "do": "disconnect", "server": MINI });
    assert_eq!(
        said(&bench.desk.disconnect(MINI)),
        std::slice::from_ref(&left)
    );
    let view = bench.view();
    assert!(view.servers.is_empty() && view.waiting.is_empty() && view.alert.is_none());
    bench.desk.ended();
    assert!(bench.desk.is_needed());
    assert_eq!(
        said(&bench.desk.started()),
        [json!({ "do": "state" }), left]
    );
    let there = json!({ "server": MINI, "name": "Mini", "state": "connecting" });
    let state = json!({ "event": "state", "servers": [there], "waiting": [] });
    assert_eq!(bench.hears(sent(state)).save, None);
    bench.hears(sent(
        json!({ "event": "disconnected", "server": MINI, "revoked": false }),
    ));
    assert!(bench.view().not_revoked && !bench.desk.is_needed());
}

#[test]
fn a_machine_says_how_it_stands() {
    let mut bench = Bench::new();
    let standing = |bench: &mut Bench| bench.view().servers[0].standing;
    for (event, expected) in [
        ("unreachable", HelperStanding::Unreachable),
        ("too_old", HelperStanding::TooOld),
        ("sign_in_needed", HelperStanding::SignInNeeded),
    ] {
        bench.hears(sent(json!({ "event": event, "server": MINI })));
        assert_eq!(standing(&mut bench), expected);
    }
    let locked = json!({ "event": "refused", "server": "", "why": "keychain" });
    assert!(bench.hears(sent(locked)).restart);
    assert_eq!(standing(&mut bench), HelperStanding::Locked);
    let empty = json!({ "event": "state", "servers": [], "waiting": [] });
    bench.hears(sent(empty.clone()));
    assert_eq!(standing(&mut bench), HelperStanding::Locked);
    // Without a sign-in in the Keychain, a machine from the settings needs a new one.
    let mut bench = Bench::new();
    bench.hears(sent(empty));
    assert_eq!(standing(&mut bench), HelperStanding::SignInNeeded);
}

#[test]
fn only_the_two_kinds_of_links_open() {
    let given: HelperItem = serde_json::from_value(item("a", "waiting", "One", "", 5)).unwrap();
    let opens = |link: &str| {
        let link = Some(link.to_owned());
        thread_link(&HelperItem {
            link,
            ..given.clone()
        })
    };
    let app = |link: &str| opens(link).unwrap().app;
    assert_eq!(
        app("https://app.t3.codes/threads/env/mcp%3A7b"),
        "t3code://threads/env/mcp%3A7b"
    );
    assert_eq!(
        app(&format!("{MINI}/threads/env/7b")),
        "t3code://threads/env/7b"
    );
    for bad in [
        "https://app.t3.codes.example.com/threads/env/7b",
        "https://app.t3.codes/threads/env/7b?x=1",
        "https://app.t3.codes/threads/env/../x",
        "https://app.t3.codes/threads/env",
        "https://app.t3.codes/settings/env/7b",
        "file:///etc/hosts",
        "",
    ] {
        assert_eq!(opens(bad), None, "{bad}");
    }
}

#[test]
fn text_from_outside_is_one_short_line() {
    assert_eq!(tidy("  Mend\n\tthe   fence\r\n", 80), "Mend the fence");
    assert_eq!(tidy("ab\u{202e}cd\u{200b}e\u{7}f", 80), "abcde f");
    assert_eq!(tidy("one two three", 8), "one two…");
    assert_eq!(tidy("👩🏽‍💻 日本", 80), "👩🏽‍💻 日本");
    let mut bench = Bench::new();
    bench.hears(news("waiting", "a", "\u{200b}\n", 5));
    assert_eq!(bench.alert().unwrap(), "A thread waits for you");
}

#[test]
fn a_helper_that_keeps_ending_is_started_more_and_more_seldom() {
    let pauses: Vec<_> = [0, 1, 2, 8, 9, 40].map(helper_restart_pause_ms).into();
    assert_eq!(pauses, [1_000, 2_000, 4_000, 256_000, 300_000, 300_000]);
}
