//! The helper's rules on random sequences of frames, items of the agenda, clicks and times. After every
//! step both sides say everything the shell would get to see.

use crate::table::Module;
use crate::texts::{Random, changed_json};
use inflect_core::{HelperServer, HelperSettings, HelperTold};
use open_engine::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt::Debug;

const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

/// Of two for a whole day the second one goes, whichever day it is.
fn is_new(known: &mut Vec<(String, Option<u64>)>, title: &str, whole_day: bool, at: u64) -> bool {
    let letters = title.chars().filter(|c| !c.is_whitespace() && !c.is_control() && !"\u{200b}\u{200d}\u{feff}'’‘ʼ`´".contains(*c)).flat_map(char::to_lowercase).collect();
    let one = (letters, (!whole_day).then_some(at));
    let is_new = !known.contains(&one);
    known.push(one);
    is_new
}

#[derive(Serialize, Deserialize, Clone)]
struct Event {
    id: String,
    title: String,
    place: String,
    texts: Vec<String>,
    start: u64,
    end: u64,
    travel_ms: u64,
    all_day: bool,
    skipped: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct Reminder {
    id: String,
    title: String,
    due: u64,
    whole_day: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct Offset {
    since: u64,
    seconds: i32,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct Zone {
    offsets: Vec<Offset>,
    twelve_hours: bool,
}

impl Zone {
    fn real(&self) -> AgendaZone {
        AgendaZone { offsets: self.offsets.iter().map(|it| AgendaOffset { since: it.since, seconds: it.seconds }).collect(), twelve_hours: self.twelve_hours }
    }
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct Screen {
    free: bool,
    bar_free: bool,
    away: bool,
    menu_open: bool,
    idle_ms: u64,
}

/// How an order went, as Blood writes it.
#[derive(Serialize, Deserialize, Clone)]
enum Done {
    Reminded { id: String },
    RemindersRefused,
    ReminderFailed,
    Unmade { removed: bool },
    ShotSaved { path: String },
    ShotCopied,
    ShotCancelled,
    ShotRefused,
    ShotFailed,
    Answered { id: u64, answer: String },
    NotAnswered { id: u64, why: String },
}

impl Done {
    fn real(&self) -> TalkDone {
        match self.clone() {
            Self::Reminded { id } => TalkDone::Reminded { id },
            Self::RemindersRefused => TalkDone::RemindersRefused,
            Self::ReminderFailed => TalkDone::ReminderFailed,
            Self::Unmade { removed } => TalkDone::Unmade { removed },
            Self::ShotSaved { path } => TalkDone::ShotSaved { path },
            Self::ShotCopied => TalkDone::ShotCopied,
            Self::ShotCancelled => TalkDone::ShotCancelled,
            Self::ShotRefused => TalkDone::ShotRefused,
            Self::ShotFailed => TalkDone::ShotFailed,
            Self::Answered { id, answer } => TalkDone::Answered { id, answer },
            Self::NotAnswered { id, why } => {
                let all = [NoAnswer::Off, NoAnswer::TooSlow, NoAnswer::Offline, NoAnswer::Failed];
                TalkDone::NotAnswered { id, why: all.into_iter().find(|it| word(it) == why).unwrap() }
            }
        }
    }
}

/// See `after_the_instructions` in helper.blood.
pub fn after_the_instructions(system: &str) -> &str { system.find("\n\nIt is ").map_or(system, |at| &system[at..]) }

fn order(it: TalkOrder) -> Value {
    match it {
        TalkOrder::Nothing => json!("Nothing"),
        TalkOrder::Shot { of, copies } => json!({"Shot": {"of": word(of), "copies": copies}}),
        TalkOrder::Remind { title, due, whole_day } => json!({"Remind": {"title": title, "due": due, "whole_day": whole_day}}),
        TalkOrder::Unmake { id } => json!({"Unmake": {"id": id}}),
        TalkOrder::AddEvent { title, start, end, whole_day } => json!({"AddEvent": {"title": title, "start": start, "end": end, "whole_day": whole_day}}),
        TalkOrder::RemoveEvent { id } => json!({"RemoveEvent": {"id": id}}),
        TalkOrder::FindApp => json!("FindApp"),
        TalkOrder::OpenApp { path } => json!({"OpenApp": {"path": path}}),
        TalkOrder::OpenPage { address } => json!({"OpenPage": {"address": address}}),
        TalkOrder::Open { id } => json!({"Open": {"id": id}}),
        TalkOrder::Ask { id, system, user } => json!({"Ask": {"id": id, "system": after_the_instructions(&system), "user": user, "search": null, "window": false}}),
    }
}

/// One thing that happens, `after` some time, or at the moment the last view asked to be woken at.
#[derive(Serialize, Deserialize, Clone, Default)]
struct Step {
    what: String,
    after: u64,
    wakes: bool,
    text: String,
    on: bool,
    bytes: Vec<u8>,
    screen: Screen,
    choice: HelperSettings,
    events: Vec<Event>,
    reminders: Vec<Reminder>,
    zone: Zone,
    service: Option<String>,
    done: Option<Done>,
    /// The question of a part of an answer.
    id: u64,
}

#[derive(Serialize, Deserialize, Clone)]
struct Run {
    servers: Vec<HelperServer>,
    told: Vec<HelperTold>,
    start: u64,
    steps: Vec<Step>,
}

fn word(it: impl Debug) -> String {
    format!("{it:?}")
}

fn snake(it: impl Debug) -> String {
    let mut out = String::new();
    for c in word(it).chars() {
        if c.is_uppercase() && !out.is_empty() { out.push('_') }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// `full` says who may write to a thread. The Rust desk writes to none and does not know it, and no frame here has it.
fn item(it: &HelperItem) -> Value {
    json!({"id": it.id, "server": it.server, "state": snake(it.state), "place": it.place, "title": it.title, "line": it.line, "time": it.time, "link": it.link, "full": false})
}

fn alert(it: &HelperAlert) -> Value {
    let step = match &it.step {
        HelperStep::Open { id } => json!({"Open": {"id": id}}),
        HelperStep::Show => json!("Show"),
        HelperStep::Join { id } => json!({"Join": {"id": id}}),
        HelperStep::Event { id } => json!({"Event": {"id": id}}),
        HelperStep::Done { id } => json!({"Done": {"id": id}}),
        HelperStep::Undo => json!("Undo"),
        HelperStep::Unmake { id } => json!({"Unmake": {"id": id}}),
        HelperStep::UnmakeEvent { id } => json!({"UnmakeEvent": {"id": id}}),
        HelperStep::StopTimer { id } => json!({"StopTimer": {"id": id}}),
        HelperStep::Copy { text } => json!({"Copy": {"text": text}}),
        HelperStep::Reveal { path } => json!({"Reveal": {"path": path}}),
        step @ (HelperStep::Settings | HelperStep::AllowReminders | HelperStep::AllowScreen | HelperStep::Nothing) => json!(word(step)),
    };
    json!({"mark": word(it.mark), "title": it.title, "what": it.what, "line": it.line, "rows": it.rows.iter().map(|row| json!({"when": row.when, "title": row.title})).collect::<Vec<_>>(), "button": it.button, "step": step, "can_wait": it.can_wait, "can_stop": it.can_stop})
}

fn view(it: &HelperView) -> Value {
    let attempt = it.attempt.as_ref().map(|attempt| match attempt {
        HelperAttempt::Asking => json!("Asking"),
        HelperAttempt::InBrowser => json!("InBrowser"),
        HelperAttempt::Refused(why) => json!({"Refused": snake(why)}),
        HelperAttempt::Done { name } => json!({"Done": {"name": name}}),
    });
    json!({
        "servers": it.servers.iter().map(|one| json!({"server": one.server, "name": one.name, "standing": snake(one.standing)})).collect::<Vec<_>>(),
        "attempt": attempt,
        "not_revoked": it.not_revoked,
        "waiting": it.waiting.iter().map(item).collect::<Vec<_>>(),
        "coming": it.coming.iter().map(|one| json!({"id": one.id, "mark": word(one.mark), "title": one.title, "when": one.when, "joins": one.joins})).collect::<Vec<_>>(),
        "alert": it.alert.as_ref().map(alert),
        "held_back": it.held_back,
        "wake_at": it.wake_at,
        "wants_somebody": it.wants_somebody,
        "read_again": it.read_again,
        "told": it.told,
    })
}

#[derive(Serialize)]
struct Said {
    text: String,
    order: Option<Value>,
    view: Value,
    is_needed: bool,
    link: Option<Value>,
    agenda_link: Option<Value>,
}

fn run(all: &Run) -> Vec<Said> {
    let mut desk = HelperDesk::new(all.servers.clone(), all.told.clone());
    let mut now = all.start;
    let mut wake_at = None;
    all.steps
        .iter()
        .map(|step| {
            now = if step.wakes { wake_at.unwrap_or(now) } else { now + step.after };
            let bytes = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
            let mut ordered = None;
            let text = match step.what.as_str() {
                "started" => bytes(desk.started()),
                "ended" => { desk.ended(); String::new() }
                "connect" => bytes(desk.connect(&step.text)),
                "stop_connecting" => bytes(desk.stop_connecting()),
                "disconnect" => bytes(desk.disconnect(&step.text)),
                "retry" => bytes(desk.retry()),
                "receive" => {
                    let orders = desk.receive(&step.bytes, now);
                    format!("{} {} {}", orders.open.unwrap_or_default(), orders.restart, serde_json::to_string(&orders.save).unwrap())
                }
                "pointed" => { desk.pointed(step.on, now); String::new() }
                "later" => { desk.later(now); String::new() }
                "opened" => { desk.opened(); String::new() }
                "set_agenda" => {
                    let events = step.events.iter().map(|it| AgendaEvent { id: it.id.clone(), title: it.title.clone(), place: it.place.clone(), texts: it.texts.clone(), start: it.start, end: it.end, travel_ms: it.travel_ms, all_day: it.all_day, skipped: it.skipped });
                    let reminders = step.reminders.iter().map(|it| AgendaReminder { id: it.id.clone(), title: it.title.clone(), due: it.due, whole_day: it.whole_day });
                    desk.set_agenda(events.collect(), reminders.collect(), step.zone.real(), now);
                    let (from, to) = agenda_span(&step.zone.real(), now);
                    format!("{from} {to}")
                }
                "clear_agenda" => { desk.clear_agenda(); String::new() }
                "stop_kind" => desk.stop_kind(now).unwrap_or_default().to_owned(),
                "undo_stop" => desk.undo_stop().unwrap_or_default().to_owned(),
                "talked" => {
                    ordered = Some(order(desk.talked(&step.text, &step.choice, step.service.as_deref(), &step.zone.real(), now)));
                    String::new()
                }
                "talk_done" => { desk.talk_done(step.done.as_ref().unwrap().real(), now); String::new() }
                "talk_part" => desk.talk_part(step.id, &step.text).to_string(),
                "escape" => desk.escape().to_string(),
                "reminder_done" => { desk.reminder_done(&step.text); String::new() }
                _ => String::new(),
            };
            let screen = HelperScreen { free: step.screen.free, bar_free: step.screen.bar_free, away: step.screen.away, menu_open: step.screen.menu_open, idle_ms: step.screen.idle_ms };
            let seen = desk.view(&step.choice, &screen, now);
            wake_at = seen.wake_at;
            let first = seen.coming.first().map(|it| desk.agenda_link(&it.id, step.on));
            Said {
                text,
                order: ordered,
                is_needed: desk.is_needed(),
                link: desk.link(seen.waiting.first().map_or(&step.text, |it| &it.id)).map(|it| json!({"app": it.app, "web": it.web})),
                agenda_link: first.flatten().map(|link| match link {
                    AgendaLink::Call { web } => json!({"Call": {"web": web}}),
                    AgendaLink::Event { id, start } => json!({"Event": {"id": id, "start": start}}),
                    AgendaLink::Reminder { id } => json!({"Reminder": {"id": id}}),
                }),
                view: view(&seen),
            }
        })
        .collect()
}

const SERVERS: &[&str] = &["https://mini.example.ts.net", "https://studio.example.ts.net", "http://localhost:3773", "plain"];
const TITLES: &[&str] = &[
    "Flight to Lisbon", "flight to Porto (TP 1234)", "Flight TP1234", "✈️ LIS → JFK", "TP1234 LIS-JFK", "BA 117 LHR to JFK", "Flight simulator", "Flight to be booked", "✈️ Pack the bags",
    "Standup", "standup", "Exam", "Design review", "", "\u{200b}\n", "Lunch with Kim", "ΟΔΟΣ", "οδος", "Call the bank", "Pay rent", "A very long title that goes on and on until no card has the room for all of it any more, and then some",
];
const PLACES: &[&str] = &["", "", "", "Main Street 5", "Microsoft Teams Meeting", "https://zoom.us/j/1", "Harbour", " \t", "Zoomstraat 3", "Room 4 (online)", "Terminal 1"];
const NOTES: &[&str] = &[
    "Join: https://meet.google.com/abc-defg-hij.", "<a href=\"https://us02web.zoom.us/j/12?pwd=a&amp;b=2\">x</a>", "https://zoom.us@example.com/j/1", "https://evilzoom.us/j/1 https://zoom.us/j/5", "no link", "https://example.com/?u=https://zoom.us/j/9",
    "https://ZOOM.us/j/3,", "https://zoom.us:8443/j/1", "https://teams.live.com/meet/9é", "https://meet.google.com/",
];

// "Remind me every day to walk" is not here: only the Blood engine sets up reminders that repeat.
const SAID: &[&str] = &[
    "what's next", "what's on today", "what do I have tomorrow", "what's still open", "did I forget something", "open the thread that waits", "undo that", "never mind", "Screenshot this window", "remind me at 5 to call the bank", "remind me in 20 minutes", "remind me to buy milk", "remind me",
    "How far is the moon?", "How far is the moon?", "Am I free at 3?", "What meetings do we have this evening, and who is there?", "",
];

fn frame(text: &str) -> Vec<u8> {
    let mut bytes = u32::try_from(text.len()).unwrap().to_le_bytes().to_vec();
    bytes.extend(text.as_bytes());
    bytes
}

struct Making {
    /// Changed frames, most of which nobody can read.
    odd: Vec<String>,
    day: u64,
    zone: Zone,
}

impl Making {
    fn frame(&self, random: &mut Random) -> String {
        if random.one_in(5) { return random.pick(&self.odd).clone() }
        let server = *random.pick(SERVERS);
        let id = format!("t{}", random.below(5));
        let thread = |random: &mut Random, state: &str| {
            let id = format!("t{}", random.below(5));
            let link = match random.below(6) {
                0 => Value::Null,
                1 => json!(format!("{server}/threads/env/{id}")),
                2 => json!("https://app.t3.codes/threads/env/../x"),
                3 => json!("https://app.t3.codes/settings/env/7b"),
                _ => json!(format!("https://app.t3.codes/threads/env/mcp%3A{id}")),
            };
            json!({"id": id, "source": "t3_code", "server": server, "state": state, "place": "site", "title": random.pick(TITLES), "line": random.pick(&["Keep it?", "", "  two\n lines "]), "time": random.below(6), "link": link})
        };
        let states = ["connecting", "signing_in", "connected", "sign_in_needed", "unreachable", "too_old", "connected"];
        let value = match random.below(16) {
            0 => json!({"event": "state", "servers": (0..random.below(4)).map(|_| json!({"server": random.pick(SERVERS), "name": random.pick(&["Mini", "", "A name that is too long to stand in a row of the menu"]), "state": random.pick(&states)})).collect::<Vec<_>>(), "waiting": []}),
            1 => json!({"event": "sign_in", "server": server, "url": random.pick(&["https://mini.example.ts.net/authorize", "http://127.0.0.1:3773/a", "http://localhost.example.com/a", "file:///etc/hosts", "https:///a", "https://a.b/a b", "https://:80/a", "http://localhost?x"])}),
            2 | 3 => json!({"event": "connected", "server": server, "name": random.pick(&["Mini", "", "Studio"])}),
            4 => json!({"event": random.pick(&["sign_in_needed", "unreachable", "too_old"]), "server": server}),
            5 => json!({"event": "refused", "server": random.pick(&[server, ""]), "why": random.pick(&["bad_address", "not_found", "denied", "timed_out", "no_token", "too_many_servers", "keychain", "keychain", "bad_command", "later"])}),
            6 => json!({"event": "disconnected", "server": server, "revoked": random.one_in(2)}),
            7 => json!({"event": "summary", "items": (0..random.below(4)).map(|_| { let state = *random.pick(&["finished", "failed", "waiting"]); thread(random, state) }).collect::<Vec<_>>(), "more": *random.pick(&[0, 1, 2, 3, u64::MAX])}),
            8 | 9 => json!({"event": "no_longer_waiting", "ids": [id]}),
            10 | 11 => { let state = *random.pick(&["finished", "failed"]); json!({"event": state, "item": thread(random, state)}) }
            _ => json!({"event": "waiting", "item": thread(random, "waiting")}),
        };
        value.to_string()
    }

    /// A time around the start day, mostly at a round quarter.
    fn time(&self, random: &mut Random) -> u64 {
        let minute = if random.one_in(5) { random.below(1_440) } else { random.below(96) * 15 };
        self.day + random.below(3) as u64 * DAY + minute as u64 * MINUTE - DAY
    }

    fn agenda(&self, now: u64, random: &mut Random) -> (Vec<Event>, Vec<Reminder>) {
        let near = |random: &mut Random| if random.one_in(2) { self.time(random) } else { now + random.below(40) as u64 * MINUTE - 5 * MINUTE };
        let mut events: Vec<Event> = (0..random.below(7))
            .map(|_| {
                let start = near(random);
                Event {
                    id: format!("e{}", random.below(6)),
                    title: (*random.pick(TITLES)).to_owned(),
                    place: (*random.pick(PLACES)).to_owned(),
                    texts: (0..random.below(3)).map(|_| (*random.pick(NOTES)).to_owned()).collect(),
                    start,
                    end: start + *random.pick(&[0, 1, 2, 60]) * MINUTE,
                    travel_ms: *random.pick(&[0, 0, 0, 15, 45]) * MINUTE,
                    all_day: random.one_in(9),
                    skipped: random.one_in(9),
                }
            })
            .collect();
        let at_once = near(random);
        let mut reminders: Vec<Reminder> = (0..random.below(6))
            .map(|n| Reminder { id: format!("r{n}"), title: (*random.pick(TITLES)).to_owned(), due: if random.one_in(3) { at_once } else { near(random) }, whole_day: random.one_in(3) })
            .collect();
        // Blood shows the same thing at the same time once, and Rust, which has no Buddy any more, twice.
        let mut known = Vec::new();
        events.retain(|it| is_new(&mut known, &it.title, it.all_day, it.start));
        known.clear();
        reminders.retain(|it| is_new(&mut known, &it.title, it.whole_day, it.due));
        (events, reminders)
    }

    fn step(&self, now: u64, random: &mut Random) -> Step {
        let what = *random.pick(&["receive", "receive", "receive", "receive", "set_agenda", "set_agenda", "nothing", "nothing", "nothing", "later", "opened", "pointed", "pointed", "stop_kind", "undo_stop", "reminder_done", "started", "ended", "connect", "stop_connecting", "disconnect", "clear_agenda", "retry", "talked", "talked", "talked", "talked", "talk_part", "talk_part", "talk_part", "talk_part", "talk_done", "talk_done", "talk_done", "escape"]);
        let mut step = Step { what: what.to_owned(), wakes: random.one_in(3), on: random.one_in(2), ..Step::default() };
        step.after = match random.below(8) {
            0 | 1 => 0,
            2 => random.below(20_000) as u64,
            3 => MINUTE,
            4 => random.below(90) as u64 * MINUTE,
            5 => *random.pick(&[4_000, 5_000, 12_000, 15 * MINUTE, 3 * HOUR]),
            6 => random.below(12) as u64 * HOUR,
            _ => 1_000,
        };
        step.text = match what {
            "reminder_done" => format!("r{}", random.below(4)),
            "connect" => (*random.pick(&[" https://mini.example.ts.net/mcp ", "https://mini.example.ts.net", "nonsense"])).to_owned(),
            "talked" => (*random.pick(SAID)).to_owned(),
            // An empty one says in Blood that the service searches the web, which nothing here can.
            "talk_part" => (*random.pick(&[" **", "**Ab", "**About*", "**About** 384,000 km.\n\n- ", "# Far\n- **away", "\u{200b}", "The moon is about 384,000 kilometres away. It is"])).to_owned(),
            _ => (*random.pick(SERVERS)).to_owned(),
        };
        if what == "talked" {
            step.zone = self.zone.clone();
            step.service = (!random.one_in(4)).then(|| "Made-up".to_owned());
        }
        // The one that is asked is among the first of a run.
        if what == "talk_part" { step.id = 1 + random.below(3) as u64 }
        if what == "talk_done" {
            // The one that is asked is among the first of a run.
            let id = 1 + random.below(3) as u64;
            step.done = Some(match random.below(14) {
                0..=2 => Done::Reminded { id: "made".to_owned() },
                3 => Done::RemindersRefused,
                4 => Done::ReminderFailed,
                5 => Done::Unmade { removed: random.one_in(2) },
                6 => Done::ShotSaved { path: "/tmp/a b.png".to_owned() },
                7 => Done::ShotCopied,
                8 => random.pick(&[Done::ShotCancelled, Done::ShotRefused, Done::ShotFailed]).clone(),
                9 | 10 => Done::NotAnswered { id, why: (*random.pick(&["Off", "TooSlow", "Offline", "Failed"])).to_owned() },
                _ => Done::Answered { id, answer: (*random.pick(&["Far.", "# Far\n- **away**", "\u{200b}", "The moon is about 384,000 kilometres away. It is far, and nobody walks there."])).to_owned() },
            });
        }
        if what == "receive" {
            for _ in 0..=random.below(3) { step.bytes.extend(frame(&self.frame(random))) }
            match random.below(12) {
                // The rest comes with the next one, or never.
                0 => { let end = random.below(step.bytes.len()); step.bytes.truncate(end) }
                1 => step.bytes.extend([255; 5]),
                _ => {}
            }
        }
        if what == "set_agenda" {
            (step.events, step.reminders) = self.agenda(now, random);
            step.zone = self.zone.clone();
        }
        let switch = |random: &mut Random| !random.one_in(8);
        step.choice = HelperSettings {
            waiting: switch(random), finished: switch(random), failed: switch(random), servers: Vec::new(), calendar: switch(random), events: switch(random), flights: switch(random),
            evening: switch(random), reminders: switch(random), due: switch(random), today: switch(random), ..HelperSettings::default()
        };
        if !random.one_in(4) { step.choice = HelperSettings { calendar: true, reminders: true, ..HelperSettings::default() } }
        step.screen = Screen { free: !random.one_in(4), bar_free: !random.one_in(5), away: random.one_in(9), menu_open: random.one_in(9), idle_ms: *random.pick(&[0, 0, 0, 119_999, 120_000, 9_000_000]) };
        step
    }
}

fn zone(day: u64, random: &mut Random) -> Zone {
    let first = *random.pick(&[0, 3600, 7200, -18_000, 19_800, 45_900, -39_600]);
    let mut offsets = vec![Offset { since: 0, seconds: first }];
    // The clock changes on this very day, or the days beside it.
    if random.one_in(2) { offsets.push(Offset { since: day + random.below(72) as u64 * HOUR - DAY, seconds: first + *random.pick(&[3600, -3600, 1800]) }) }
    if random.one_in(12) { offsets.clear() }
    Zone { offsets, twelve_hours: random.one_in(2) }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let frames = [
        json!({"event": "state", "servers": [{"server": SERVERS[0], "name": "Mini", "state": "connected"}], "waiting": []}),
        json!({"event": "sign_in", "server": SERVERS[0], "url": "https://a.b/c"}),
        json!({"event": "connected", "server": SERVERS[0], "name": "Mini"}),
        json!({"event": "refused", "server": SERVERS[0], "why": "denied"}),
        json!({"event": "disconnected", "server": SERVERS[0], "revoked": false}),
        json!({"event": "waiting", "item": {"id": "t1", "server": SERVERS[0], "state": "waiting", "place": "p", "title": "T", "line": "l", "time": 4, "link": null}}),
        json!({"event": "summary", "items": [{"id": "t2", "server": SERVERS[0], "state": "failed", "place": "p", "title": "T", "line": "l", "time": 4}], "more": 2}),
        json!({"event": "no_longer_waiting", "ids": ["t1", "t2"]}),
    ];
    let words: Vec<String> = ["locked", "connected", "connecting", "waiting", "finished", "too_old", "event", "id", "state", "Mini", "t1", "t2"].iter().map(ToString::to_string).collect();
    let odd = changed_json(&frames.map(|frame| frame.to_string()), &words, 3_000, &mut random);

    let runs: Vec<Run> = (0..12_000)
        .map(|n| {
            // Some at the very start of time, where a computer without a battery thinks it is.
            let day = if n % 50 == 0 { DAY } else { (20_000 + random.below(1_000) as u64) * DAY };
            let making = Making { odd: odd.clone(), day, zone: zone(day, &mut random) };
            let start = day + random.below(1_440) as u64 * MINUTE;
            let mut now = start;
            let steps = (0..=random.below(14))
                .map(|_| {
                    let step = making.step(now, &mut random);
                    now += step.after;
                    step
                })
                .collect();
            let servers = SERVERS[..random.below(3)].iter().map(|server| HelperServer { server: (*server).to_owned(), name: "Mini\n".to_owned() }).collect();
            let told = (0..random.below(6)).map(|n| HelperTold { key: n as u64, at: start - random.below(80) as u64 * HOUR.min(start / 80), again: random.one_in(3).then_some(start), own: random.one_in(2) }).collect();
            Run { servers, told, start, steps }
        })
        .collect();
    module.case("run", runs, run);
    // Whole days as the shell lives them: from one wake to the next, with somebody there.
    let days: Vec<Run> = (0..3_000)
        .map(|_| {
            let day = (20_000 + random.below(1_000) as u64) * DAY;
            let making = Making { odd: Vec::new(), day, zone: zone(day, &mut random) };
            let mut events = Vec::new();
            let mut add = |id: String, title: &str, start: u64| events.push(Event { id, title: title.to_owned(), place: String::new(), texts: Vec::new(), start, end: start + HOUR, travel_ms: 0, all_day: false, skipped: false });
            for n in 0..random.below(9) {
                let start = day + random.below(30) as u64 * HOUR;
                let title = format!("Flight TP{n}");
                // In two calendars, which tells it under two keys.
                for copy in 0..=random.below(2) { add(format!("f{n}-{copy}"), &title, start) }
            }
            for n in 0..random.below(4) {
                let start = day + random.below(24) as u64 * 30 * MINUTE;
                for on in 0..=random.below(2) { add(format!("m{n}"), random.pick(&["Standup", "standup", "Exam"]), start + on as u64 * DAY) }
            }
            let reminders = (0..random.below(3)).map(|n| Reminder { id: format!("r{n}"), title: "Pay rent".to_owned(), due: day + 6 * HOUR, whole_day: true }).collect();
            let first = Step { what: "set_agenda".to_owned(), events, reminders, zone: making.zone.clone(), ..Step::default() };
            let mut steps = vec![first];
            steps.extend((0..40).map(|_| Step { what: (*random.pick(&["nothing", "nothing", "nothing", "opened", "later"])).to_owned(), wakes: true, ..Step::default() }));
            for step in &mut steps {
                step.choice = HelperSettings { calendar: true, reminders: true, ..HelperSettings::default() };
                (step.screen.free, step.screen.bar_free) = (true, true);
            }
            Run { servers: Vec::new(), told: Vec::new(), start: day + random.below(20) as u64 * HOUR, steps }
        })
        .collect();
    module.case("day", days, run);
    module.case("frame", odd.into_iter().take(3_000), |text| {
        let mut desk = HelperDesk::new(vec![HelperServer { server: SERVERS[0].to_owned(), name: "Mini".to_owned() }], Vec::new());
        desk.connect(SERVERS[0]);
        desk.receive(&frame(text), 5);
        view(&desk.view(&HelperSettings::default(), &HelperScreen { free: true, ..HelperScreen::default() }, 5))
    });

    let titles: Vec<String> = module.literals().iter().chain(TITLES.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>().iter()).cloned().chain(crate::texts::with_changed_copies(TITLES.iter().map(|it| (*it).to_owned()).collect(), 30_000, &mut module.random())).collect();
    module.case("flight", titles, |title| open_engine::helper::agenda::flight::is_flight(title));
    let notes = crate::texts::with_changed_copies(NOTES.iter().map(|it| (*it).to_owned()).collect(), 30_000, &mut module.random());
    module.case("meeting", notes, |text| open_engine::helper::agenda::meeting::meeting_link([text.as_str()].into_iter()));
    let standings = [HelperStanding::Connecting, HelperStanding::SigningIn, HelperStanding::Connected, HelperStanding::SignInNeeded, HelperStanding::Unreachable, HelperStanding::TooOld, HelperStanding::Locked];
    module.case("standing_line", standings.map(snake), |name| helper_standing_line(standings.into_iter().find(|it| snake(it) == *name).unwrap(), SERVERS[0]));
    let refusals = [HelperRefusal::BadAddress, HelperRefusal::NotFound, HelperRefusal::Denied, HelperRefusal::TimedOut, HelperRefusal::NoToken, HelperRefusal::TooManyServers, HelperRefusal::Keychain, HelperRefusal::BadCommand];
    module.case("refusal_line", refusals.map(snake), |name| helper_refusal_line(refusals.into_iter().find(|it| snake(it) == *name).unwrap()));
    module.case("restart_pause", 0..50_u32, |ends| helper_restart_pause_ms(*ends));
}
