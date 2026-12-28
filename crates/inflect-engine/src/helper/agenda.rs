//! What is coming up in the calendar and the reminders, and when to say so. The shell reads both and
//! gives them here with the time. No clock and no calendar of its own: see `helper`.
//!
//! Everything to say follows from the items each time (`nudges`), so an event that was moved or
//! deleted needs no care of its own. Kept is only what was said already.

mod flight;
mod meeting;

use super::{HelperAlert, HelperMark, HelperScreen, HelperStep, tidy};
use inflect_core::tokens::duration_ms;
use inflect_core::{HelperSettings, HelperTold, copy, setting_descriptor};

const MINUTE: u64 = 60 * 1000;
const HOUR: u64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR as i64;

/// Before an event, before one at another place, and before one with a time to travel, on top of it.
const LEAD: u64 = 10 * MINUTE;
const LEAD_PLACE: u64 = 30 * MINUTE;
const LEAD_FLIGHT: u64 = 4 * HOUR;
/// Later brings an event back this long before it starts.
const LAST_CALL: u64 = 2 * MINUTE;
/// How long an event that started, and a reminder that is due, is still news.
const STARTED: u64 = 5 * MINUTE;
const OVERDUE: u64 = 15 * MINUTE;
/// The same for a reminder that came while the user worked and the screen was not free.
const OVERDUE_HELD: u64 = 3 * HOUR;
/// Minutes of the day. The night before an early start ends at `NIGHT_ENDS`, and what starts before
/// `EARLY` is early.
const NIGHT_ENDS: i64 = 3 * 60;
const EARLY: i64 = 10 * 60;
const BEDTIME: (i64, i64) = (21 * 60, 23 * 60);
const SLEEP: i64 = 9 * 60;
const MORNING: (i64, i64) = (5 * 60, 12 * 60);
/// Nobody touched the computer for this long: they may not be there.
const AWAY: u64 = 2 * MINUTE;
/// The most a day beside events and reminders with a time.
const MOST_NUDGES: usize = 5;
/// From this many at the same moment on they are one card.
const JOINED: usize = 3;
const IN_MENU: usize = 3;
const TITLE_CHARS: usize = 80;
const PLACE_CHARS: usize = 120;
const KEPT: u64 = 3 * DAY as u64;

/// One occurrence of an event. Every text in it came from outside.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgendaEvent {
    /// The same for every occurrence of an event that repeats.
    pub id: String,
    pub title: String,
    pub place: String,
    /// Where the link of a call may be: the address of the event, its place and its notes.
    pub texts: Vec<String>,
    pub start: u64,
    pub end: u64,
    pub travel_ms: u64,
    pub all_day: bool,
    /// Declined, cancelled or a birthday.
    pub skipped: bool,
}

/// A reminder that is not done yet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgendaReminder {
    pub id: String,
    pub title: String,
    /// Without a time, any moment of its day.
    pub due: u64,
    pub whole_day: bool,
}

/// The time zone of this computer around now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgendaZone {
    /// Seconds east of Greenwich, and since when. The first counts for everything before too.
    pub offsets: Vec<AgendaOffset>,
    /// 7:10 PM instead of 19:10.
    pub twelve_hours: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgendaOffset {
    pub since: u64,
    pub seconds: i32,
}

impl AgendaZone {
    fn offset(&self, time: i64) -> i64 {
        self.offsets
            .iter()
            .rev()
            .find(|it| it.since as i64 <= time)
            .or(self.offsets.first())
            .map_or(0, |it| i64::from(it.seconds) * 1000)
    }

    /// The day, counted from any one day on, and the minute in it.
    pub(super) fn local(&self, time: u64) -> (i64, i64) {
        let local = time as i64 + self.offset(time as i64);
        (local.div_euclid(DAY), local.rem_euclid(DAY) / MINUTE as i64)
    }

    pub(super) fn day(&self, time: u64) -> i64 {
        self.local(time).0
    }

    /// When the clock shows this. In the hour that a change of the clock leaves out, the same time
    /// after midnight as on any other day.
    pub(super) fn at(&self, day: i64, minute: i64) -> u64 {
        let local = day * DAY + minute * MINUTE as i64;
        let exact = self
            .offsets
            .iter()
            .map(|it| local - i64::from(it.seconds) * 1000)
            .find(|time| time + self.offset(*time) == local);
        exact
            .unwrap_or_else(|| local - self.offset(local - DAY))
            .max(0) as u64
    }

    pub(super) fn clock(&self, time: u64) -> String {
        copy::clock_time(self.local(time).1 as u32, self.twelve_hours)
    }
}

/// How far ahead a question can look, today not counted: to the end of next week on any day.
const AHEAD: i64 = 14;

/// What to read at this time: from yesterday on, which the rules need, to the last day that can be asked about.
pub fn agenda_span(zone: &AgendaZone, now: u64) -> (u64, u64) {
    let today = zone.day(now);
    (zone.at(today - 1, 0), zone.at(today + AHEAD + 1, 0))
}

/// What the user can turn off. Each is a switch in the settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Event,
    Due,
    Flight,
    Evening,
    Today,
}

impl Kind {
    fn setting(self) -> &'static str {
        match self {
            Self::Event => "helper.events",
            Self::Due => "helper.due",
            Self::Flight => "helper.flights",
            Self::Evening => "helper.evening",
            Self::Today => "helper.today",
        }
    }

    fn wanted(self, choice: &HelperSettings) -> bool {
        match self {
            Self::Event => choice.calendar && choice.events,
            Self::Flight => choice.calendar && choice.flights,
            Self::Evening => choice.calendar && choice.evening,
            Self::Due => choice.reminders && choice.due,
            Self::Today => choice.reminders && choice.today,
        }
    }

    /// The user set it to a time. The others are Onset's own idea: they are few, and wait until
    /// somebody is there.
    fn timed(self) -> bool {
        matches!(self, Self::Event | Self::Due)
    }
}

struct Event {
    /// Of every calendar that has it. The first stands for them.
    ids: Vec<String>,
    title: String,
    place: String,
    link: Option<String>,
    start: u64,
    end: u64,
    travel: u64,
    flight: bool,
}

impl Event {
    /// What this occurrence is called outside.
    fn name(&self) -> String {
        format!("{} {}", self.start, self.ids[0])
    }
}

/// Something to say, whether its time has come or not.
struct Nudge {
    kind: Kind,
    keys: Vec<u64>,
    from: u64,
    until: u64,
    /// Which event, or which reminders.
    about: Vec<usize>,
}

struct Shown {
    /// The kind and the first key of each nudge on the card.
    what: Vec<(Kind, u64)>,
    since: u64,
    until: u64,
    /// Nobody was there to see it, so it stays until somebody is.
    unseen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgendaItem {
    pub id: String,
    pub mark: HelperMark,
    pub title: String,
    /// "10:30", "Tomorrow 10:30" or "Today".
    pub when: String,
    /// A click joins its call, since it starts now.
    pub joins: bool,
}

/// An event or a reminder, for a list.
pub(super) struct Known<'a> {
    pub(super) title: &'a str,
    pub(super) at: u64,
    /// When an event is over. 0 for a reminder.
    pub(super) until: u64,
    pub(super) whole_day: bool,
    pub(super) reminder: bool,
}

/// Where something in the agenda opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgendaLink {
    /// A call of a known service.
    Call { web: String },
    /// In the calendar app.
    Event { id: String, start: u64 },
    /// In the app for reminders.
    Reminder { id: String },
}

#[derive(Default)]
pub(super) struct Agenda {
    /// As of the last look.
    pub(super) choice: HelperSettings,
    zone: AgendaZone,
    /// The day the items were read on. None while there is nothing to read.
    read: Option<i64>,
    /// By start, without those that never interrupt.
    events: Vec<Event>,
    /// Those of whole days. They never interrupt, and are for lists and questions only.
    whole_days: Vec<WholeDay>,
    reminders: Vec<AgendaReminder>,
    told: Vec<HelperTold>,
    /// `told` is not saved yet.
    unsaved: bool,
    /// Came while the user worked, and the screen was not free.
    held: Vec<u64>,
    shown: Option<Shown>,
    /// A kind the user just turned off, and until when the bar says so.
    off: Option<(Kind, u64)>,
}

impl Agenda {
    pub(super) fn new(told: Vec<HelperTold>) -> Self {
        Self {
            told,
            ..Self::default()
        }
    }

    pub(super) fn set(
        &mut self,
        events: Vec<AgendaEvent>,
        reminders: Vec<AgendaReminder>,
        zone: AgendaZone,
        now: u64,
    ) {
        self.read = Some(zone.day(now));
        self.zone = zone;
        self.whole_days = whole_days(&events);
        self.events = once_each(events);
        self.reminders = reminders;
        for reminder in &mut self.reminders {
            reminder.title = titled(&reminder.title, copy::AGENDA_REMINDER);
        }
        self.reminders
            .sort_by(|a, b| (a.due, &a.id).cmp(&(b.due, &b.id)));
    }

    /// Both switches are off, or nothing may be read.
    pub(super) fn clear(&mut self) {
        self.read = None;
        self.events.clear();
        self.whole_days.clear();
        self.reminders.clear();
        self.held.clear();
    }

    /// The day changed since the items were read.
    pub(super) fn is_stale(&self, now: u64) -> bool {
        self.read.is_some_and(|day| day != self.zone.day(now))
    }

    pub(super) fn take_unsaved(&mut self) -> Option<Vec<HelperTold>> {
        std::mem::take(&mut self.unsaved).then(|| self.told.clone())
    }

    // MARK: The rules

    fn nudges(&self, now: u64) -> Vec<Nudge> {
        let mut nudges = Vec::new();
        for (at, event) in self.events.iter().enumerate() {
            let (kind, lead, until) = if event.flight {
                (Kind::Flight, LEAD_FLIGHT + event.travel, event.start)
            } else {
                let lead = match event {
                    _ if event.travel > 0 => LEAD + event.travel,
                    _ if event.link.is_none() && !event.place.is_empty() => LEAD_PLACE,
                    _ => LEAD,
                };
                (
                    Kind::Event,
                    lead,
                    (event.start + STARTED).min(event.end.max(event.start + MINUTE)),
                )
            };
            nudges.push(Nudge {
                kind,
                keys: event
                    .ids
                    .iter()
                    .map(|id| key(kind, id, event.start))
                    .collect(),
                from: event.start.saturating_sub(lead),
                until,
                about: vec![at],
            });
        }
        for (at, reminder) in self.reminders.iter().enumerate() {
            if !reminder.whole_day {
                nudges.push(Nudge {
                    kind: Kind::Due,
                    keys: vec![key(Kind::Due, &reminder.id, reminder.due)],
                    from: reminder.due,
                    until: reminder.due + OVERDUE,
                    about: vec![at],
                });
            }
        }
        let today = self.zone.day(now);
        // Past midnight it is still the night of yesterday.
        nudges.extend(
            [today - 1, today]
                .into_iter()
                .filter_map(|day| self.evening(day)),
        );
        let due: Vec<usize> = (0..self.reminders.len())
            .filter(|at| {
                let reminder = &self.reminders[*at];
                reminder.whole_day && self.zone.day(reminder.due) == today
            })
            .collect();
        if !due.is_empty() {
            nudges.push(Nudge {
                kind: Kind::Today,
                keys: vec![key(Kind::Today, "", today as u64)],
                from: self.zone.at(today, MORNING.0),
                until: self.zone.at(today, MORNING.1),
                about: due,
            });
        }
        nudges.retain(|nudge| nudge.kind.wanted(&self.choice));
        nudges.sort_by_key(|nudge| (nudge.kind as u8, nudge.from));
        nudges
    }

    /// The evening of `day`, when something starts early the next morning or there is a flight.
    fn evening(&self, day: i64) -> Option<Nudge> {
        let next = |event: &&Event| {
            let (on, minute) = self.zone.local(event.start);
            (on == day + 1 && minute >= NIGHT_ENDS).then_some(minute)
        };
        let of_next = |wanted: &dyn Fn(&Event, i64) -> bool| {
            self.events
                .iter()
                .position(|event| next(&event).is_some_and(|minute| wanted(event, minute)))
        };
        let at =
            of_next(&|event, _| event.flight).or_else(|| of_next(&|_, minute| minute < EARLY))?;
        let event = &self.events[at];
        let minute = next(&event)?;
        // Whoever had the same this morning knows.
        let usual = |other: &Event| {
            self.zone.local(other.start) == (day, minute) && same_title(&other.title, &event.title)
        };
        if !event.flight && self.events.iter().any(usual) {
            return None;
        }
        let bedtime = if event.flight {
            BEDTIME.0
        } else {
            (DAY / MINUTE as i64 + minute - SLEEP).clamp(BEDTIME.0, BEDTIME.1)
        };
        Some(Nudge {
            kind: Kind::Evening,
            keys: vec![key(Kind::Evening, "", day as u64)],
            from: self.zone.at(day, bedtime),
            until: self.zone.at(day + 1, NIGHT_ENDS),
            about: vec![at],
        })
    }

    fn told(&self, nudge: &Nudge) -> Option<&HelperTold> {
        self.told.iter().find(|told| nudge.keys.contains(&told.key))
    }

    /// When to say it, for the first time or again. None once it was said, and when it is too late.
    fn moment(&self, nudge: &Nudge, now: u64) -> Option<u64> {
        let told = self.told(nudge);
        let from = match told {
            Some(told) => told.again?,
            None => nudge.from,
        };
        let mut until = nudge.until;
        if nudge.kind == Kind::Due {
            until = until.max(from + OVERDUE);
            if self.held.contains(&nudge.keys[0]) {
                until = until.max(from + OVERDUE_HELD);
            }
        }
        if !nudge.kind.timed() && told.is_none() {
            let today = self.zone.day(now);
            let own = |told: &&HelperTold| told.own && self.zone.day(told.at) == today;
            if self.told.iter().filter(own).count() >= MOST_NUDGES {
                return None;
            }
        }
        (now < until && from < until).then_some(from)
    }

    /// When Later brings it back. None when it would be too late.
    fn later_at(&self, nudge: &Nudge, now: u64) -> Option<u64> {
        let soon = |time: u64| Some(time).filter(|time| *time < nudge.until);
        match nudge.kind {
            Kind::Event => {
                let start = self.events[nudge.about[0]].start;
                [LEAD, LAST_CALL]
                    .into_iter()
                    .map(|lead| start.saturating_sub(lead))
                    .find(|time| *time > now + MINUTE)
            }
            Kind::Due => Some(now + super::LATER_MS),
            Kind::Flight => soon(now + HOUR).filter(|time| time + HOUR <= nudge.until),
            Kind::Evening => soon(now + 30 * MINUTE),
            Kind::Today => soon(now + HOUR),
        }
    }

    // MARK: The card

    pub(super) fn is_shown(&self) -> bool {
        self.shown.is_some() || self.off.is_some()
    }

    /// Takes the card away when it was there long enough, or when what it says is no longer so.
    pub(super) fn end_shown(&mut self, screen: &HelperScreen, pointed_at: bool, now: u64) {
        if self
            .off
            .is_some_and(|(_, until)| !screen.shows() || !pointed_at && now >= until)
        {
            self.off = None;
        }
        let there = screen.idle_ms < AWAY;
        let nudges = self.nudges(now);
        if !screen.free && !screen.away {
            for nudge in &nudges {
                let due = self.moment(nudge, now).is_some_and(|time| time <= now);
                if due && !self.held.contains(&nudge.keys[0]) {
                    self.held.push(nudge.keys[0]);
                }
            }
        }
        let Some(shown) = &mut self.shown else { return };
        if there && shown.unseen {
            shown.until = shown.until.max(now + duration_ms::HELPER_WAITING);
        }
        shown.unseen = !there;
        shown.what.retain(|what| {
            nudges.iter().any(|nudge| {
                (nudge.kind, nudge.keys[0]) == *what
                    && (there || now < nudge.until.max(shown.since + OVERDUE))
            })
        });
        if shown.what.is_empty() {
            self.shown = None;
        } else if !screen.shows() {
            let read = screen.menu_open || there && now >= shown.since + super::READ_MS;
            let what = std::mem::take(&mut shown.what);
            self.shown = None;
            if !read {
                self.say_again(&what, now);
            }
        } else if there && !pointed_at && now >= shown.until {
            self.shown = None;
        }
    }

    fn say_again(&mut self, what: &[(Kind, u64)], time: u64) {
        for told in &mut self.told {
            if what.iter().any(|(_, key)| *key == told.key) {
                told.again = Some(time);
                self.unsaved = true;
            }
        }
    }

    /// Shows what is due, if anything is. `timed`: only what stands at a time.
    pub(super) fn show_next(&mut self, screen: &HelperScreen, timed: bool, now: u64) {
        let nudges = self.nudges(now);
        let mut due: Vec<&Nudge> = nudges
            .iter()
            .filter(|nudge| self.moment(nudge, now).is_some_and(|time| time <= now))
            .filter(|nudge| nudge.kind.timed() || !timed && screen.idle_ms < AWAY)
            .collect();
        let together = due.iter().filter(|nudge| nudge.kind.timed()).count();
        due.truncate(if together >= JOINED { together } else { 1 });
        if due.is_empty() {
            return;
        }
        let keys: Vec<_> = due.iter().map(|it| (it.kind, it.keys.clone())).collect();
        self.told.retain(|told| now < told.at + KEPT);
        for (kind, keys) in &keys {
            self.told.retain(|told| !keys.contains(&told.key));
            self.held.retain(|key| !keys.contains(key));
            // Its first key stands for all of them, and any of them may be the first tomorrow.
            self.told
                .extend(keys.iter().enumerate().map(|(at, key)| HelperTold {
                    key: *key,
                    at: now,
                    again: None,
                    own: at == 0 && !kind.timed(),
                }));
        }
        self.unsaved = true;
        self.shown = Some(Shown {
            what: keys
                .into_iter()
                .map(|(kind, keys)| (kind, keys[0]))
                .collect(),
            since: now,
            until: now + duration_ms::HELPER_WAITING,
            unseen: false,
        });
    }

    /// The card stays a little after the pointer left it.
    pub(super) fn stay(&mut self, now: u64) {
        let until = now + super::READ_MS;
        if let Some(shown) = &mut self.shown {
            shown.until = shown.until.max(until);
        }
        if let Some(off) = &mut self.off {
            off.1 = off.1.max(until);
        }
    }

    fn on_card(&self, now: u64) -> Vec<Nudge> {
        let Some(shown) = &self.shown else {
            return Vec::new();
        };
        let mut nudges = self.nudges(now);
        nudges.retain(|nudge| shown.what.contains(&(nudge.kind, nudge.keys[0])));
        nudges
    }

    pub(super) fn later(&mut self, now: u64) {
        for nudge in self.on_card(now) {
            if let Some(time) = self.later_at(&nudge, now) {
                self.say_again(&[(nudge.kind, nudge.keys[0])], time);
            }
        }
        self.close();
    }

    pub(super) fn close(&mut self) {
        self.shown = None;
        self.off = None;
    }

    /// The user wants no more of the kind on the card. Answers with its setting.
    pub(super) fn stop(&mut self, now: u64) -> Option<&'static str> {
        let kind = self.kind_on_card()?;
        self.shown = None;
        self.off = Some((kind, now + duration_ms::HELPER_NEWS));
        Some(kind.setting())
    }

    /// The kind on the card, when it is one.
    fn kind_on_card(&self) -> Option<Kind> {
        let what = &self.shown.as_ref()?.what;
        let kind = what.first()?.0;
        what.iter().all(|(other, _)| *other == kind).then_some(kind)
    }

    /// Takes back `stop`.
    pub(super) fn undo(&mut self) -> Option<&'static str> {
        self.off.take().map(|(kind, _)| kind.setting())
    }

    /// The user did it, so it leaves at once.
    pub(super) fn done(&mut self, id: &str) {
        self.reminders.retain(|reminder| reminder.id != id);
        self.shown = None;
    }

    pub(super) fn alert(&self, now: u64) -> Option<HelperAlert> {
        if let Some((kind, _)) = self.off {
            let label = setting_descriptor(kind.setting()).map_or("", |setting| setting.label);
            return Some(HelperAlert {
                mark: HelperMark::Off,
                title: copy::AGENDA_OFF.to_owned(),
                what: String::new(),
                line: copy::agenda_off_about(label),
                rows: Vec::new(),
                button: copy::UNDO.to_owned(),
                step: HelperStep::Undo,
                can_wait: false,
                can_stop: false,
            });
        }
        let nudges = self.on_card(now);
        let [nudge] = &nudges[..] else {
            return (!nudges.is_empty()).then(|| self.joined(&nudges));
        };
        let mut alert = match nudge.kind {
            Kind::Due | Kind::Today => self.reminder_alert(nudge),
            _ => self.event_alert(nudge, now),
        };
        alert.can_wait = self.later_at(nudge, now).is_some();
        Some(alert)
    }

    fn event_alert(&self, nudge: &Nudge, now: u64) -> HelperAlert {
        let event = &self.events[nudge.about[0]];
        // A card that comes a moment early still says 10 minutes.
        let left = event.start.saturating_sub(now).div_ceil(MINUTE);
        let clock = self.zone.clock(event.start);
        let (what, line) = match nudge.kind {
            Kind::Evening => {
                let (day, minute) = self.zone.local(event.start);
                let bed = if minute < EARLY { copy::AGENDA_BED } else { "" };
                let tomorrow = day != self.zone.day(now);
                (copy::agenda_at(&clock, tomorrow), bed)
            }
            Kind::Flight => {
                let rest = if left * MINUTE > 2 * HOUR + event.travel {
                    copy::AGENDA_BREAK
                } else {
                    &event.place
                };
                (copy::agenda_flight(&clock, left), rest)
            }
            _ if now > event.start => (
                copy::agenda_started((now - event.start) / MINUTE),
                event.place.as_str(),
            ),
            _ => (copy::agenda_in(left), event.place.as_str()),
        };
        let id = event.name();
        let joins = nudge.kind == Kind::Event && event.link.is_some();
        HelperAlert {
            mark: match nudge.kind {
                Kind::Evening => HelperMark::Evening,
                Kind::Flight => HelperMark::Flight,
                _ => HelperMark::Event,
            },
            title: event.title.clone(),
            what,
            line: line.to_owned(),
            rows: Vec::new(),
            button: if joins {
                copy::AGENDA_JOIN
            } else {
                copy::HELPER_OPEN
            }
            .to_owned(),
            step: if joins {
                HelperStep::Join { id }
            } else {
                HelperStep::Event { id }
            },
            can_wait: false,
            can_stop: true,
        }
    }

    fn reminder_alert(&self, nudge: &Nudge) -> HelperAlert {
        let reminder = &self.reminders[nudge.about[0]];
        let mut alert = HelperAlert {
            mark: HelperMark::Reminder,
            title: reminder.title.clone(),
            what: copy::AGENDA_TODAY.to_owned(),
            line: String::new(),
            rows: Vec::new(),
            button: copy::AGENDA_DONE.to_owned(),
            step: HelperStep::Done {
                id: reminder.id.clone(),
            },
            can_wait: false,
            can_stop: true,
        };
        if nudge.kind == Kind::Due {
            alert.what = copy::agenda_at(&self.zone.clock(reminder.due), false);
        } else if nudge.about.len() > 1 {
            alert.title = copy::agenda_due_today(nudge.about.len() as u64);
            alert.what = String::new();
            alert.line = names(nudge.about.iter().map(|at| &self.reminders[*at].title));
            (alert.button, alert.step) = (copy::HELPER_SHOW.to_owned(), HelperStep::Show);
        }
        alert
    }

    fn joined(&self, nudges: &[Nudge]) -> HelperAlert {
        let events = nudges.iter().filter(|it| it.kind == Kind::Event).count();
        HelperAlert {
            mark: if events > 0 {
                HelperMark::Event
            } else {
                HelperMark::Reminder
            },
            title: copy::agenda_several(events as u64, (nudges.len() - events) as u64),
            what: String::new(),
            line: names(nudges.iter().map(|nudge| self.title(nudge))),
            rows: Vec::new(),
            button: copy::HELPER_SHOW.to_owned(),
            step: HelperStep::Show,
            can_wait: true,
            can_stop: self.kind_on_card().is_some(),
        }
    }

    fn title(&self, nudge: &Nudge) -> &String {
        match nudge.kind {
            Kind::Due | Kind::Today => &self.reminders[nudge.about[0]].title,
            _ => &self.events[nudge.about[0]].title,
        }
    }

    // MARK: The menu

    /// The next things today and tomorrow. A reminder that is overdue today stays until it is done.
    pub(super) fn coming(&self, now: u64) -> Vec<AgendaItem> {
        let today = self.zone.day(now);
        let mut items: Vec<(u64, AgendaItem)> = Vec::new();
        let when = |time: u64| match self.zone.day(time) - today {
            1 => format!("{} {}", copy::AGENDA_TOMORROW, self.zone.clock(time)),
            _ => self.zone.clock(time),
        };
        let soon = |time: u64| (today..=today + 1).contains(&self.zone.day(time));
        for event in &self.events {
            if self.choice.calendar && now < event.start + STARTED && soon(event.start) {
                items.push((
                    event.start,
                    AgendaItem {
                        id: event.name(),
                        mark: if event.flight {
                            HelperMark::Flight
                        } else {
                            HelperMark::Event
                        },
                        title: event.title.clone(),
                        when: when(event.start),
                        joins: event.link.is_some() && now + LEAD >= event.start,
                    },
                ));
            }
        }
        for reminder in &self.reminders {
            if self.choice.reminders && soon(reminder.due) {
                let day = self.zone.day(reminder.due);
                let (order, when) = match (reminder.whole_day, day == today) {
                    (false, _) => (reminder.due, when(reminder.due)),
                    (true, true) => (self.zone.at(day + 1, 0) - 1, copy::AGENDA_DAY.to_owned()),
                    (true, false) => (
                        self.zone.at(day + 1, 0) - 1,
                        copy::AGENDA_TOMORROW.to_owned(),
                    ),
                };
                let item = AgendaItem {
                    id: reminder.id.clone(),
                    mark: HelperMark::Reminder,
                    title: reminder.title.clone(),
                    when,
                    joins: false,
                };
                items.push((order, item));
            }
        }
        items.sort_by_key(|(order, _)| *order);
        items.truncate(IN_MENU);
        items.into_iter().map(|(_, item)| item).collect()
    }

    pub(super) fn link(&self, id: &str, joins: bool) -> Option<AgendaLink> {
        if let Some(event) = self.events.iter().find(|event| event.name() == id) {
            return Some(match &event.link {
                Some(web) if joins => AgendaLink::Call { web: web.clone() },
                _ => AgendaLink::Event {
                    id: event.ids[0].clone(),
                    start: event.start,
                },
            });
        }
        let reminder = self.reminders.iter().find(|it| it.id == id)?;
        Some(AgendaLink::Reminder {
            id: reminder.id.clone(),
        })
    }

    // MARK: For a question

    /// Whether there is anything to look at.
    pub(super) fn is_read(&self) -> bool {
        self.read.is_some()
    }

    /// Everything that was read and is not over, by time. An event is over when it has begun. A question
    /// also gets those that still go on.
    pub(super) fn known(&self, now: u64, running: bool) -> Vec<Known<'_>> {
        let events = self
            .events
            .iter()
            .filter(|event| {
                self.choice.calendar && (now < event.start + STARTED || running && now < event.end)
            })
            .map(|event| Known {
                title: &event.title,
                at: event.start,
                until: event.end,
                whole_day: false,
                reminder: false,
            });
        let reminders = self
            .reminders
            .iter()
            .filter(|_| self.choice.reminders)
            .map(|reminder| Known {
                title: &reminder.title,
                at: reminder.due,
                until: 0,
                whole_day: reminder.whole_day,
                reminder: true,
            });
        // Once for each of its days, so that a trip stands on the Friday that is asked about.
        let today = self.zone.day(now);
        let days = self
            .whole_days
            .iter()
            .filter(|_| self.choice.calendar)
            .flat_map(|it| {
                let first = self.zone.day(it.start).max(today);
                let last = self
                    .zone
                    .day(it.end.max(it.start + 1) - 1)
                    .min(today + AHEAD);
                (first..=last).map(|day| Known {
                    title: &it.title,
                    at: self.zone.at(day, 0),
                    until: 0,
                    whole_day: true,
                    reminder: false,
                })
            });
        let mut known: Vec<_> = events.chain(days).chain(reminders).collect();
        // Without a time it comes after what has one that day.
        known.sort_by_key(|it| (self.zone.day(it.at), it.whole_day, it.at));
        known
    }

    // MARK: When to ask again

    /// The next moment something changes by itself.
    pub(super) fn wake_at(&self, screen: &HelperScreen, pointed_at: bool, now: u64) -> Option<u64> {
        let day = self.read?;
        let mut times = vec![self.zone.at(day + 1, 0)];
        let nudges = self.nudges(now);
        times.extend(nudges.iter().filter_map(|it| self.moment(it, now)));
        if screen.menu_open {
            times.extend(
                self.events
                    .iter()
                    .flat_map(|it| [it.start.saturating_sub(LEAD), it.start + STARTED]),
            );
        }
        if let Some(shown) = &self.shown {
            if !pointed_at && screen.idle_ms < AWAY {
                times.push(shown.until);
            }
            // The card counts the minutes.
            let counted = nudges
                .iter()
                .filter(|it| shown.what.contains(&(it.kind, it.keys[0])));
            for nudge in counted.filter(|it| matches!(it.kind, Kind::Event | Kind::Flight)) {
                let start = self.events[nudge.about[0]].start;
                times.push(now + 1 + (start + MINUTE * 60 * 24 - now - 1) % MINUTE);
            }
            times.extend(nudges.iter().map(|it| it.until));
            times.push(shown.since + OVERDUE);
        }
        times.extend(self.off.filter(|_| !pointed_at).map(|(_, until)| until));
        times.into_iter().filter(|time| *time > now).min()
    }

    /// Something is due and waits for the screen, and whether it waits for somebody to be there.
    pub(super) fn waits(&self, screen: &HelperScreen, now: u64) -> (bool, bool) {
        let away = screen.idle_ms >= AWAY;
        if self.shown.is_some() {
            return (false, away);
        }
        let nudges = self.nudges(now);
        let due = nudges
            .iter()
            .filter(|nudge| self.moment(nudge, now).is_some_and(|time| time <= now));
        let (timed, own): (Vec<_>, Vec<_>) = due.partition(|nudge| nudge.kind.timed());
        (
            !timed.is_empty() || !own.is_empty() && !away,
            !own.is_empty() && away && !screen.away,
        )
    }
}

/// An event without a time, such as a trip.
struct WholeDay {
    title: String,
    start: u64,
    end: u64,
}

fn whole_days(all: &[AgendaEvent]) -> Vec<WholeDay> {
    let mut days: Vec<WholeDay> = Vec::new();
    for event in all.iter().filter(|event| event.all_day && !event.skipped) {
        let title = titled(&event.title, copy::AGENDA_EVENT);
        if !days
            .iter()
            .any(|it| it.start == event.start && same_title(&it.title, &title))
        {
            days.push(WholeDay {
                title,
                start: event.start,
                end: event.end,
            });
        }
    }
    days
}

/// The events that may interrupt, by start. One that is in several calendars counts once, and not at
/// all when it was declined in one of them.
fn once_each(mut given: Vec<AgendaEvent>) -> Vec<Event> {
    given.retain(|event| !event.all_day);
    given.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
    let mut events: Vec<(Event, bool)> = Vec::new();
    for event in given {
        let title = titled(&event.title, copy::AGENDA_EVENT);
        let link = meeting::meeting_link(event.texts.iter().map(String::as_str));
        let place = if is_somewhere(&event.place) {
            tidy(&event.place, PLACE_CHARS)
        } else {
            String::new()
        };
        let same = events.iter_mut().rev().find(|(there, _)| {
            there.start == event.start
                && (there.ids.contains(&event.id) || same_title(&there.title, &title))
        });
        if let Some((there, skipped)) = same {
            if !there.ids.contains(&event.id) {
                there.ids.push(event.id);
            }
            there.link = there.link.take().or(link);
            there.travel = there.travel.max(event.travel_ms);
            if there.place.is_empty() {
                there.place = place;
            }
            *skipped |= event.skipped;
            continue;
        }
        events.push((
            Event {
                flight: flight::is_flight(&title),
                ids: vec![event.id],
                title,
                place,
                link,
                start: event.start,
                end: event.end,
                travel: event.travel_ms,
            },
            event.skipped,
        ));
    }
    events
        .into_iter()
        .filter(|(_, skipped)| !skipped)
        .map(|(event, _)| event)
        .collect()
}

/// A place to go to, and not a link or the name of a service.
fn is_somewhere(place: &str) -> bool {
    const NOWHERE: &[&str] = &[
        "zoom", "meet", "teams", "webex", "facetime", "online", "virtual", "remote", "phone", "tbd",
    ];
    let place = place.to_lowercase();
    let mut words = place.split(|c: char| !c.is_alphanumeric());
    !place.trim().is_empty() && !place.contains("://") && !words.any(|it| NOWHERE.contains(&it))
}

fn titled(title: &str, without: &str) -> String {
    match tidy(title, TITLE_CHARS) {
        title if title.is_empty() => without.to_owned(),
        title => title,
    }
}

fn same_title(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn names<'a>(titles: impl Iterator<Item = &'a String>) -> String {
    titles.map(String::as_str).collect::<Vec<_>>().join(", ")
}

/// What was said is remembered by this number (FNV-1a), so that no title and no id is written down.
/// It keeps to 53 bits, which every reader of JSON takes.
fn key(kind: Kind, id: &str, number: u64) -> u64 {
    let start = [kind as u8].into_iter();
    let bytes = start.chain(id.bytes()).chain(number.to_le_bytes());
    let hash = bytes.fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    hash >> 11
}

#[cfg(test)]
mod tests;
