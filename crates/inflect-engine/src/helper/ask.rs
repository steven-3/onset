//! What the user says to Onset with the talk shortcut, and the card that answers it.
//!
//! `wish` finds out what is wanted, by rules and without a language model. Lists and hints are done
//! here at once. For a screenshot, a reminder, a thread or a question the shell gets an order
//! (`TalkOrder`), and says how it went (`TalkDone`). Nothing here deletes, sends or buys anything,
//! and nothing said is kept: the words are gone with the card.

mod question;
mod when;
mod wish;
mod words;

pub use wish::ShotOf;

use std::collections::VecDeque;

use super::agenda::{Agenda, AgendaZone, Known};
use super::{HelperAlert, HelperDesk, HelperItem, HelperMark, HelperRow, HelperStep, tidy};
use crate::runtime::NoAnswer;
use inflect_core::tokens::duration_ms;
use inflect_core::{HelperSettings, copy};
use question::{Item, Today, full_day};
use wish::{List, Wish, understand};

const TITLE_CHARS: usize = 200;
/// More than this many are told by their number.
const ROWS: usize = 5;
/// This close, an event is something not to forget.
const SOON: u64 = 60 * 60 * 1000;

/// What the shell has to do. It tells how it went with `HelperDesk::talk_done`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TalkOrder {
    Nothing,
    /// With the system's own screenshots. `copies`: to the clipboard, and into no file.
    Shot {
        of: ShotOf,
        copies: bool,
    },
    Remind {
        title: String,
        due: u64,
        whole_day: bool,
    },
    /// Takes out this reminder, which Onset added.
    Unmake {
        id: String,
    },
    /// For the calendar. Only the desk in Blood gives this one and the next.
    AddEvent {
        title: String,
        start: u64,
        end: u64,
        whole_day: bool,
    },
    RemoveEvent {
        id: String,
    },
    /// Lists the installed apps for `pick_app`. Only the desk in Blood opens any, or a page.
    FindApp,
    OpenApp {
        path: String,
    },
    OpenPage {
        address: String,
    },
    Open {
        id: String,
    },
    /// With `Engine::answer`. `id` comes back with the answer and with every part of it.
    Ask {
        id: u64,
        system: String,
        user: String,
    },
}

/// How an order went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TalkDone {
    Reminded {
        id: String,
    },
    RemindersRefused,
    ReminderFailed,
    Unmade {
        removed: bool,
    },
    /// Of an event. The desk here never asks for one.
    EventAdded {
        id: String,
    },
    EventRefused,
    EventFailed,
    EventRemoved {
        removed: bool,
    },
    AppFailed,
    ShotSaved {
        path: String,
    },
    ShotCopied,
    /// The user pressed Escape instead of picking a part.
    ShotCancelled,
    ShotRefused,
    ShotFailed,
    Answered {
        id: u64,
        answer: String,
    },
    NotAnswered {
        id: u64,
        why: NoAnswer,
    },
}

struct Card {
    alert: HelperAlert,
    /// None while a service is asked, and while its answer comes.
    until: Option<u64>,
    /// It was on the screen.
    seen: bool,
}

#[derive(Default)]
pub(super) struct Ask {
    card: Option<Card>,
    /// The question a service is asked now, and its name.
    asking: Option<(u64, String, String)>,
    asked: u64,
    /// The reminders being added, in the order in which they were said: the title and what stands behind it.
    adding: VecDeque<(String, String, bool)>,
    /// The id and title of the last reminder that was added, for "undo that".
    made: Option<(String, String)>,
    /// The title of the one that "undo that" is taking out.
    undoing: Option<String>,
}

fn card(mark: HelperMark, title: impl Into<String>) -> HelperAlert {
    HelperAlert {
        mark,
        title: title.into(),
        what: String::new(),
        line: String::new(),
        rows: Vec::new(),
        button: String::new(),
        step: HelperStep::Nothing,
        can_wait: false,
        can_stop: false,
    }
}

impl HelperAlert {
    fn line(mut self, line: impl Into<String>) -> Self {
        self.line = line.into();
        self
    }

    fn button(mut self, button: &str, step: HelperStep) -> Self {
        (self.button, self.step) = (button.to_owned(), step);
        self
    }
}

/// Long enough to read it twice without hurry.
fn reading_ms(alert: &HelperAlert) -> u64 {
    let words = |text: &str| text.split_whitespace().count() as u64;
    let rows: u64 = alert.rows.iter().map(|row| 1 + words(&row.title)).sum();
    let all = words(&alert.title) + words(&alert.what) + words(&alert.line) + rows;
    duration_ms::HELPER_ANSWER + all * duration_ms::HELPER_ANSWER_WORD
}

impl Ask {
    fn show(&mut self, alert: HelperAlert, now: u64) {
        let until = Some(now + reading_ms(&alert));
        self.card = Some(Card {
            alert,
            until,
            seen: false,
        });
    }

    pub(super) fn is_shown(&self) -> bool {
        self.card.is_some()
    }

    pub(super) fn alert(&self) -> Option<HelperAlert> {
        self.card
            .as_ref()
            .filter(|card| card.seen)
            .map(|card| card.alert.clone())
    }

    /// It waits for the end of a dictation to be shown, and is gone when one took its place.
    pub(super) fn end_shown(&mut self, bar_free: bool, pointed_at: bool, now: u64) {
        let Some(card) = &mut self.card else { return };
        if !bar_free {
            if card.seen && card.until.is_some() {
                self.card = None;
            } else {
                card.seen = false;
            }
            return;
        }
        if !card.seen {
            card.seen = true;
            card.until = card.until.map(|_| now + reading_ms(&card.alert));
        } else if !pointed_at && card.until.is_some_and(|until| now >= until) {
            self.card = None;
        }
    }

    pub(super) fn wake_at(&self, pointed_at: bool) -> Option<u64> {
        self.card
            .as_ref()
            .filter(|card| card.seen && !pointed_at)
            .and_then(|card| card.until)
    }

    pub(super) fn stay(&mut self, now: u64) {
        if let Some(card) = &mut self.card {
            card.until = card.until.map(|until| until.max(now + super::READ_MS));
        }
    }

    /// Also ends the wait for an answer.
    pub(super) fn close(&mut self) {
        self.card = None;
        self.asking = None;
    }
}

impl HelperDesk {
    /// The user said `words` to Onset. `service` is the name of the one that may answer questions.
    pub fn talked(
        &mut self,
        words: &str,
        choice: &HelperSettings,
        service: Option<&str>,
        zone: &AgendaZone,
        now: u64,
    ) -> TalkOrder {
        self.pointed_at = false;
        self.ask.close();
        if self.agenda.choice != *choice {
            self.agenda.choice = choice.clone();
        }
        let hint = |title: &str, line: &str| card(HelperMark::Hint, title).line(line);
        let alert = match understand(words) {
            Wish::Nothing | Wish::NeverMind => return TalkOrder::Nothing,
            Wish::Undo => match self.ask.made.take() {
                Some((id, title)) => {
                    self.ask.undoing = Some(title);
                    return TalkOrder::Unmake { id };
                }
                None => card(HelperMark::Hint, copy::ASK_NOTHING_TO_UNDO),
            },
            Wish::Shot { of, copies } => return TalkOrder::Shot { of, copies },
            Wish::RemindOfNothing => hint(copy::ASK_REMINDER_EMPTY, copy::ASK_REMINDER_EMPTY_ABOUT),
            Wish::RemindAgainAndAgain => {
                hint(copy::ASK_REMINDER_REPEATS, copy::ASK_REMINDER_REPEATS_ABOUT)
            }
            Wish::Remind { title, when } => {
                let title = match tidy(&title, TITLE_CHARS) {
                    title if title.is_empty() => copy::ASK_REMINDER_UNTITLED.to_owned(),
                    title => title,
                };
                let due = when.due(zone, now);
                let day = question::day_name(zone.day(due.at), zone.day(now));
                let clock = (!due.whole_day).then(|| zone.clock(due.at));
                let what = copy::ask_reminder_when(&day, clock.as_deref());
                let clear = when.is_clear();
                self.ask.adding.push_back((title.clone(), what, clear));
                return TalkOrder::Remind {
                    title,
                    due: due.at,
                    whole_day: due.whole_day,
                };
            }
            Wish::OpenThread => match self.waiting_items().first() {
                Some(item) => {
                    return TalkOrder::Open {
                        id: item.id.clone(),
                    };
                }
                None => card(HelperMark::List, copy::ASK_NOTHING_WAITS),
            },
            Wish::List(list) => {
                if self.agenda.is_read() || !self.servers.is_empty() {
                    listed(list, &self.agenda, &self.waiting_items(), zone, now)
                } else {
                    hint(copy::ASK_NO_SOURCES, copy::ASK_NO_SOURCES_ABOUT)
                        .button(copy::ASK_SETTINGS, HelperStep::Settings)
                }
            }
            Wish::Question => {
                let Some(service) = service else {
                    let alert = hint(copy::ASK_NO_SERVICE, copy::ASK_NO_SERVICE_ABOUT)
                        .button(copy::ASK_SETTINGS, HelperStep::Settings);
                    self.ask.show(alert, now);
                    return TalkOrder::Nothing;
                };
                let today = question::is_about_the_day(words)
                    .then(|| today(&self.agenda, &self.waiting_items(), zone, now));
                let (system, user) = question::ask(words, today, zone, now);
                self.ask.asked += 1;
                let id = self.ask.asked;
                self.ask.asking = Some((id, tidy(words, TITLE_CHARS), service.to_owned()));
                self.ask.card = Some(Card {
                    alert: card(HelperMark::Asking, copy::ask_service(service)),
                    until: None,
                    seen: false,
                });
                return TalkOrder::Ask { id, system, user };
            }
        };
        self.ask.show(alert, now);
        TalkOrder::Nothing
    }

    /// The answer to question `id` as far as it has come. `true` when the card changed.
    pub fn talk_part(&mut self, id: u64, text: &str) -> bool {
        let question = match &self.ask.asking {
            Some((asked, question, _)) if *asked == id => question.clone(),
            _ => return false,
        };
        let line = question::so_far(text);
        if line.is_empty() {
            return false;
        }
        let alert = card(HelperMark::Answer, question).line(line);
        let old = self.ask.card.as_ref();
        if old.is_some_and(|card| card.alert == alert) {
            return false;
        }
        let seen = old.is_some_and(|card| card.seen);
        self.ask.card = Some(Card {
            alert,
            until: None,
            seen,
        });
        true
    }

    pub fn talk_done(&mut self, done: TalkDone, now: u64) {
        // The card of an answer that came in parts stays, and the pointer may be on it.
        let grew = self.ask.card.as_ref().is_some_and(|card| {
            card.seen && card.until.is_none() && card.alert.mark == HelperMark::Answer
        });
        let failed = |title: &str| card(HelperMark::Failed, title);
        let made = self.ask.made.as_ref().map(|(_, title)| title.clone());
        let undone = self.ask.undoing.take().or(made).unwrap_or_default();
        // "Undo that" is about the last thing that was done, also when it cannot be undone or did not work.
        if !matches!(
            done,
            TalkDone::Answered { .. } | TalkDone::NotAnswered { .. } | TalkDone::ShotCancelled
        ) {
            self.ask.made = None;
        }
        if matches!(done, TalkDone::RemindersRefused | TalkDone::ReminderFailed) {
            self.ask.adding.pop_front();
        }
        let alert = match done {
            TalkDone::Reminded { id } => {
                let Some((title, what, clear)) = self.ask.adding.pop_front() else {
                    return;
                };
                self.ask.made = Some((id.clone(), title.clone()));
                let mut alert = card(HelperMark::Reminder, title)
                    .line(if clear {
                        copy::ASK_REMINDER_ADDED
                    } else {
                        copy::ASK_REMINDER_NO_TIME
                    })
                    .button(copy::UNDO, HelperStep::Unmake { id });
                alert.what = what;
                alert
            }
            TalkDone::RemindersRefused => failed(copy::ASK_REMINDER_REFUSED)
                .line(copy::ASK_REMINDER_REFUSED_ABOUT)
                .button(copy::AGENDA_SYSTEM_SETTINGS, HelperStep::AllowReminders),
            TalkDone::ReminderFailed => failed(copy::ASK_REMINDER_FAILED),
            TalkDone::Unmade { removed: true } => {
                card(HelperMark::Finished, copy::ASK_REMINDER_REMOVED).line(undone)
            }
            TalkDone::Unmade { removed: false } => failed(copy::ASK_REMINDER_NOT_REMOVED),
            TalkDone::ShotSaved { path } => card(HelperMark::Shot, copy::ASK_SHOT_SAVED)
                .button(copy::HELPER_SHOW, HelperStep::Reveal { path }),
            TalkDone::ShotCopied => card(HelperMark::Finished, copy::ASK_SHOT_COPIED),
            TalkDone::ShotCancelled
            | TalkDone::EventAdded { .. }
            | TalkDone::EventRefused
            | TalkDone::EventFailed
            | TalkDone::EventRemoved { .. }
            | TalkDone::AppFailed => return,
            TalkDone::ShotRefused => failed(copy::ASK_SHOT_REFUSED)
                .line(copy::ASK_SHOT_REFUSED_ABOUT)
                .button(copy::AGENDA_SYSTEM_SETTINGS, HelperStep::AllowScreen),
            TalkDone::ShotFailed => failed(copy::ASK_SHOT_FAILED).line(copy::ASK_TRY_AGAIN),
            TalkDone::Answered { id, answer } => {
                let Some((question, service)) = self.ask.answered(id) else {
                    return;
                };
                let answer = question::shown(&answer);
                if answer.is_empty() {
                    failed(&copy::ask_failed(&service)).line(copy::ASK_TRY_AGAIN)
                } else {
                    let copied = HelperStep::Copy {
                        text: answer.clone(),
                    };
                    card(HelperMark::Answer, question)
                        .line(answer)
                        .button(copy::COPY, copied)
                }
            }
            TalkDone::NotAnswered { id, why } => {
                let Some((_, service)) = self.ask.answered(id) else {
                    return;
                };
                match why {
                    NoAnswer::Off => card(HelperMark::Hint, copy::ASK_NO_SERVICE)
                        .line(copy::ASK_NO_SERVICE_ABOUT)
                        .button(copy::ASK_SETTINGS, HelperStep::Settings),
                    NoAnswer::TooSlow => {
                        failed(&copy::ask_too_slow(&service)).line(copy::ASK_TRY_AGAIN)
                    }
                    NoAnswer::Offline => {
                        failed(copy::ASK_OFFLINE).line(copy::ask_offline_about(&service))
                    }
                    NoAnswer::Failed => {
                        failed(&copy::ask_failed(&service)).line(copy::ASK_TRY_AGAIN)
                    }
                }
            }
        };
        self.pointed_at &= grew;
        self.ask.show(alert, now);
    }

    /// Escape takes away what Onset said, and gives up a question. Alerts that came by themselves stay:
    /// the key was for the app in front. `true` when something changed.
    pub fn escape(&mut self) -> bool {
        let was = self.ask.is_shown();
        self.ask.close();
        was
    }
}

impl Ask {
    /// The question and the service, if it is still waited for.
    fn answered(&mut self, id: u64) -> Option<(String, String)> {
        self.asking
            .take_if(|(asked, ..)| *asked == id)
            .map(|(_, question, service)| (question, service))
    }
}

/// A short list from the calendar, the reminders and the waiting threads.
fn listed(
    list: List,
    agenda: &Agenda,
    waiting: &[HelperItem],
    zone: &AgendaZone,
    now: u64,
) -> HelperAlert {
    let today = zone.day(now);
    let on = |known: &Known| zone.day(known.at) - today;
    let late = |known: &Known| known.reminder && !known.whole_day && known.at <= now;
    let wanted = |known: &Known| match list {
        List::Next => (0..=1).contains(&on(known)) && !late(known),
        List::Today => on(known) == 0 || known.reminder && on(known) < 0,
        List::Tomorrow => on(known) == 1,
        List::Open => on(known) == 0 || known.reminder && on(known) < 0,
        List::Forgotten => {
            known.reminder && (late(known) || known.whole_day && on(known) <= 0)
                || known.at > now && known.at <= now + SOON && !known.whole_day
        }
    };
    let when = |known: &Known| {
        let clock = || zone.clock(known.at);
        match (on(known), known.whole_day) {
            (..=-1, _) => copy::ASK_YESTERDAY.to_owned(),
            (1, false) if list != List::Tomorrow => format!("{} {}", copy::ASK_TOMORROW, clock()),
            (1, true) => copy::ASK_TOMORROW.to_owned(),
            (_, true) => copy::ASK_TODAY.to_owned(),
            _ => clock(),
        }
    };
    let known = agenda.known(now, false);
    let dated = known
        .iter()
        .filter(|known| wanted(known))
        .map(|known| HelperRow {
            when: when(known),
            title: known.title.to_owned(),
        });
    let threads = waiting.iter().map(|item| HelperRow {
        when: copy::ASK_WAITS.to_owned(),
        title: item.title.clone(),
    });
    let mut rows: Vec<HelperRow> = match list {
        List::Open | List::Forgotten => threads.chain(dated).collect(),
        List::Next | List::Today => dated.chain(threads).collect(),
        List::Tomorrow => dated.collect(),
    };
    if rows.len() > ROWS {
        let more = (rows.len() - ROWS + 1) as u64;
        rows.truncate(ROWS - 1);
        rows.push(HelperRow {
            when: String::new(),
            title: copy::helper_more(more),
        });
    }
    let (title, nothing) = match list {
        List::Next => (copy::ASK_NEXT, copy::ASK_NOTHING_NEXT),
        List::Today => (copy::ASK_TODAY, copy::ASK_NOTHING_TODAY),
        List::Tomorrow => (copy::ASK_TOMORROW, copy::ASK_NOTHING_TOMORROW),
        List::Open => (copy::ASK_OPEN, copy::ASK_NOTHING_OPEN),
        List::Forgotten => (copy::ASK_FORGOTTEN, copy::ASK_NOTHING_FORGOTTEN),
    };
    let mut alert = card(
        HelperMark::List,
        if rows.is_empty() { nothing } else { title },
    );
    alert.rows = rows;
    alert
}

/// What a question about the day may send, of the next two weeks: titles and times, no places, notes or addresses.
fn today(agenda: &Agenda, waiting: &[HelperItem], zone: &AgendaZone, now: u64) -> Today {
    let threads = waiting.iter().map(|item| Item {
        title: item.title.clone(),
        at: String::new(),
        until: String::new(),
    });
    let mut today = Today {
        waiting_threads: threads.collect(),
        ..Today::default()
    };
    if !agenda.choice.calendar || !agenda.is_read() {
        today.not_connected.push("calendar");
    }
    if !agenda.choice.reminders || !agenda.is_read() {
        today.not_connected.push("reminders");
    }
    for known in agenda.known(now, true) {
        let day = full_day(zone.day(known.at), zone.day(now));
        let item = Item {
            title: known.title.to_owned(),
            at: if known.whole_day {
                day
            } else {
                format!("{day}, {}", zone.clock(known.at))
            },
            until: if known.until > known.at {
                zone.clock(known.until)
            } else {
                String::new()
            },
        };
        if known.reminder {
            today.reminders.push(item);
        } else {
            today.events.push(item);
        }
    }
    today
}

#[cfg(test)]
mod tests;
