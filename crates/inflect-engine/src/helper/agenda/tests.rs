use super::super::{HelperDesk, HelperView, READ_MS};
use super::flight::is_flight;
use super::meeting::meeting_link;
use super::*;

/// A Tuesday.
const TODAY: i64 = 20_445;
const CALL: &str = "https://meet.google.com/abc-defg-hij";

/// A desk with both switches on and somebody at a free screen.
struct Bench {
    desk: HelperDesk,
    choice: HelperSettings,
    screen: HelperScreen,
    zone: AgendaZone,
    events: Vec<AgendaEvent>,
    reminders: Vec<AgendaReminder>,
    now: u64,
}

impl Bench {
    fn at(clock: &str) -> Self {
        let zone = AgendaZone {
            offsets: vec![AgendaOffset {
                since: 0,
                seconds: 3600,
            }],
            twelve_hours: false,
        };
        Self {
            desk: HelperDesk::new(Vec::new(), Vec::new()),
            choice: HelperSettings {
                calendar: true,
                reminders: true,
                ..HelperSettings::default()
            },
            screen: HelperScreen {
                free: true,
                ..HelperScreen::default()
            },
            now: time(&zone, TODAY, clock),
            zone,
            events: Vec::new(),
            reminders: Vec::new(),
        }
    }

    fn event(&mut self, day: i64, clock: &str, title: &str) -> &mut AgendaEvent {
        let start = time(&self.zone, TODAY + day, clock);
        self.events.push(AgendaEvent {
            id: format!("e{}", self.events.len()),
            title: title.to_owned(),
            start,
            end: start + HOUR,
            ..AgendaEvent::default()
        });
        self.events.last_mut().unwrap()
    }

    /// Without a time when `clock` is empty.
    fn reminder(&mut self, day: i64, clock: &str, title: &str) {
        let whole_day = clock.is_empty();
        let clock = if whole_day { "0:00" } else { clock };
        self.reminders.push(AgendaReminder {
            id: format!("r{}", self.reminders.len()),
            title: title.to_owned(),
            due: time(&self.zone, TODAY + day, clock),
            whole_day,
        });
    }

    fn read(&mut self) -> &mut Self {
        let (events, reminders) = (self.events.clone(), self.reminders.clone());
        self.desk
            .set_agenda(events, reminders, self.zone.clone(), self.now);
        self
    }

    fn view(&mut self) -> HelperView {
        self.desk.view(&self.choice, &self.screen, self.now)
    }

    fn alert(&mut self) -> Option<HelperAlert> {
        self.view().alert
    }

    /// The first line of the card, as it is read.
    fn says(&mut self) -> Option<String> {
        self.alert()
            .map(|it| format!("{} {}", it.title, it.what).trim().to_owned())
    }

    fn later(&mut self, day: i64, clock: &str) -> &mut Self {
        self.now = time(&self.zone, TODAY + day, clock);
        self
    }

    fn after(&mut self, ms: u64) -> &mut Self {
        self.now += ms;
        self
    }

    /// Runs as the shell does, from one `wake_at` to the next, and writes down every new card.
    fn runs_until(&mut self, day: i64, clock: &str) -> Vec<String> {
        let end = time(&self.zone, TODAY + day, clock);
        let mut said: Vec<String> = Vec::new();
        for _ in 0..10_000 {
            let view = self.view();
            if view.read_again {
                self.read();
            }
            if let Some(alert) = view.alert {
                let (_, minute) = self.zone.local(self.now);
                let clock = copy::clock_time(minute as u32, false);
                let line = format!("{clock} {} {}", alert.title, alert.what);
                if !said.contains(&line) {
                    said.push(line.trim().to_owned());
                }
            }
            match view.wake_at {
                Some(next) if next <= end => {
                    assert!(next > self.now, "it would ask again at once");
                    self.now = next;
                }
                _ => break,
            }
        }
        self.now = end;
        said
    }
}

fn time(zone: &AgendaZone, day: i64, clock: &str) -> u64 {
    let (hour, minute) = clock.split_once(':').unwrap();
    zone.at(
        day,
        hour.parse::<i64>().unwrap() * 60 + minute.parse::<i64>().unwrap(),
    )
}

#[test]
fn an_event_is_told_ten_minutes_before_and_offers_its_call() {
    let mut bench = Bench::at("9:00");
    bench.event(0, "10:00", "Design review").texts = vec![format!("Join: {CALL}")];
    bench.event(0, "11:00", "Lunch with Kim");
    let view = bench.read().view();
    assert_eq!((view.alert, view.held_back), (None, false));
    assert_eq!(view.wake_at, Some(time(&bench.zone, TODAY, "9:50")));

    let alert = bench.later(0, "9:50").alert().unwrap();
    assert_eq!(
        (&*alert.title, &*alert.what, &*alert.line, &*alert.button),
        ("Design review", "in 10 minutes", "", "Join")
    );
    assert!(alert.can_wait && alert.can_stop);
    let HelperStep::Join { id } = alert.step else {
        panic!("{:?}", alert.step);
    };
    let call = AgendaLink::Call { web: CALL.into() };
    assert_eq!(bench.desk.agenda_link(&id, true), Some(call));

    assert!(bench.after(duration_ms::HELPER_WAITING).alert().is_none());
    let alert = bench.later(0, "10:50").alert().unwrap();
    assert_eq!(alert.button, "Open");
    assert!(matches!(alert.step, HelperStep::Event { .. }));
    bench.desk.opened();
    assert_eq!(bench.says(), None);
}

#[test]
fn a_place_and_the_way_there_need_more_time() {
    let mut bench = Bench::at("8:00");
    bench.event(0, "10:00", "Dentist").place = "Main Street 5".into();
    let event = bench.event(0, "12:00", "Lunch");
    (event.place, event.travel_ms) = ("Harbour".into(), 45 * MINUTE);
    let event = bench.event(0, "14:00", "Sync");
    (event.place, event.texts) = ("Room 4".into(), vec![CALL.into()]);
    bench.event(0, "15:00", "Call").place = "Microsoft Teams Meeting".into();
    assert_eq!(
        bench.read().runs_until(0, "16:00"),
        [
            "9:30 Dentist in 30 minutes",
            "11:05 Lunch in 55 minutes",
            "13:50 Sync in 10 minutes",
            "14:50 Call in 10 minutes",
        ]
    );
}

#[test]
fn later_brings_an_event_back_before_it_starts() {
    let mut bench = Bench::at("9:30");
    bench.event(0, "10:00", "Dentist").place = "Main Street 5".into();
    assert_eq!(bench.read().says().unwrap(), "Dentist in 30 minutes");
    bench.desk.later(bench.now);
    assert_eq!(bench.says(), None);
    assert_eq!(
        bench.later(0, "9:50").says().unwrap(),
        "Dentist in 10 minutes"
    );
    bench.desk.later(bench.now);
    let alert = bench.later(0, "9:58").alert().unwrap();
    assert_eq!((&*alert.what, alert.can_wait), ("in 2 minutes", false));
    // Without Later it does not come back.
    bench.desk.opened();
    assert_eq!(bench.runs_until(0, "12:00"), [""; 0]);
}

#[test]
fn some_events_never_interrupt() {
    let mut bench = Bench::at("8:00");
    bench.event(0, "9:00", "Declined").skipped = true;
    bench.event(0, "0:00", "A holiday").all_day = true;
    // Declined where it came from, and copied into another calendar.
    bench.event(0, "10:00", "Planning");
    bench.event(0, "10:00", "planning").skipped = true;
    assert_eq!(bench.read().runs_until(0, "18:00"), [""; 0]);
    assert!(bench.later(0, "8:00").view().coming.is_empty());
}

#[test]
fn the_same_event_in_two_calendars_counts_once() {
    let mut bench = Bench::at("9:50");
    bench.event(0, "10:00", "Planning");
    bench.event(0, "10:00", " Planning ").texts = vec![CALL.into()];
    let view = bench.read().view();
    assert_eq!(view.coming.len(), 1);
    let alert = view.alert.unwrap();
    assert_eq!((&*alert.title, &*alert.button), ("Planning", "Join"));
    bench.desk.opened();
    assert_eq!(bench.says(), None);
    // One of the two calendars is gone.
    bench.events.remove(0);
    assert_eq!(bench.read().says(), None);
}

#[test]
fn what_is_past_after_sleep_is_not_told() {
    let mut bench = Bench::at("8:00");
    bench.event(0, "9:00", "Standup");
    bench.event(0, "13:00", "Review");
    bench.reminder(0, "9:30", "Call the bank");
    bench.read().view();
    bench.screen.free = false;
    bench.screen.away = true;
    assert_eq!(bench.runs_until(0, "12:57"), [""; 0]);
    (bench.screen.free, bench.screen.away) = (true, false);
    assert_eq!(bench.says().unwrap(), "Review in 3 minutes");
    // The menu still has the reminder, because it is not done.
    let titles: Vec<_> = bench.view().coming.into_iter().map(|it| it.title).collect();
    assert_eq!(titles, ["Call the bank", "Review"]);
}

#[test]
fn an_event_that_just_started_is_still_told() {
    let mut bench = Bench::at("10:03");
    bench.event(0, "10:00", "Standup");
    assert_eq!(
        bench.read().says().unwrap(),
        "Standup started 3 minutes ago"
    );
    let mut bench = Bench::at("10:05");
    bench.event(0, "10:00", "Standup");
    assert_eq!(bench.read().says(), None);
}

#[test]
fn a_moved_event_is_told_again_and_a_deleted_one_leaves() {
    let mut bench = Bench::at("9:50");
    bench.event(0, "10:00", "Review");
    assert!(bench.read().says().is_some());
    // Another name is no news.
    bench.events[0].title = "Design review".into();
    bench.desk.opened();
    assert_eq!(bench.read().says(), None);
    bench.events[0].start += HOUR;
    bench.events[0].end += HOUR;
    bench.read();
    assert_eq!(
        bench.later(0, "10:50").says().unwrap(),
        "Design review in 10 minutes"
    );
    bench.events.clear();
    assert_eq!(bench.read().says(), None);
}

#[test]
fn every_occurrence_of_an_event_is_told() {
    let mut bench = Bench::at("8:00");
    bench.event(0, "14:00", "Standup").id = "daily".into();
    bench.event(1, "14:00", "Standup").id = "daily".into();
    let told = ["13:50 Standup in 10 minutes"];
    assert_eq!(bench.read().runs_until(1, "0:00"), told);
    assert_eq!(bench.read().runs_until(1, "16:00"), told);
    // Each row of the menu opens its own day.
    let view = bench.later(0, "9:00").read().view();
    let starts = view.coming.iter().map(|item| {
        let Some(AgendaLink::Event { id, start }) = bench.desk.agenda_link(&item.id, false) else {
            panic!("{item:?}");
        };
        (id, start)
    });
    let of = |day| ("daily".to_owned(), time(&bench.zone, TODAY + day, "14:00"));
    assert_eq!(Vec::from_iter(starts), [of(0), of(1)]);
}

#[test]
fn a_reminder_comes_at_its_time_with_done_and_later() {
    let mut bench = Bench::at("13:00");
    bench.reminder(0, "14:00", "Call the bank");
    assert_eq!(bench.read().says(), None);
    let alert = bench.later(0, "14:00").alert().unwrap();
    assert_eq!(
        (&*alert.title, &*alert.what, &*alert.button),
        ("Call the bank", "at 14:00", "Done")
    );
    assert!(alert.can_wait);
    bench.desk.later(bench.now);
    assert_eq!(bench.after(14 * MINUTE).says(), None);
    assert!(bench.after(MINUTE).says().is_some());
    bench.desk.reminder_done("r0");
    let view = bench.view();
    assert!(view.alert.is_none() && view.coming.is_empty());
}

#[test]
fn a_reminder_that_a_call_held_back_is_told_after_it() {
    let mut bench = Bench::at("14:00");
    bench.reminder(0, "14:00", "Call the bank");
    bench.screen.free = false;
    let view = bench.read().view();
    assert!(view.alert.is_none() && view.held_back);
    bench.screen.free = true;
    assert_eq!(
        bench.later(0, "15:30").says().unwrap(),
        "Call the bank at 14:00"
    );
}

#[test]
fn three_at_once_are_one_card_and_two_come_after_each_other() {
    let mut bench = Bench::at("9:00");
    bench.reminder(0, "9:00", "One");
    bench.reminder(0, "9:00", "Two");
    assert_eq!(
        bench.read().runs_until(0, "9:05"),
        ["9:00 One at 9:00", "9:00 Two at 9:00"]
    );
    let mut bench = Bench::at("9:00");
    for title in ["One", "Two", "Three"] {
        bench.reminder(0, "9:00", title);
    }
    let alert = bench.read().alert().unwrap();
    assert_eq!(
        (&*alert.title, &*alert.line, alert.step),
        ("3 reminders for now", "One, Two, Three", HelperStep::Show)
    );
    bench.desk.later(bench.now);
    assert!(bench.says().is_none() && bench.after(15 * MINUTE).says().is_some());
}

#[test]
fn what_is_due_today_comes_once_in_the_morning_when_somebody_is_there() {
    let mut bench = Bench::at("4:00");
    bench.reminder(0, "", "Pay rent");
    bench.reminder(0, "", "Water the plants");
    bench.reminder(-1, "", "Yesterday");
    bench.screen.idle_ms = AWAY;
    bench.read();
    let view = bench.later(0, "7:00").view();
    assert!(view.alert.is_none() && view.wants_somebody && !view.held_back);
    bench.screen.idle_ms = 0;
    let alert = bench.later(0, "8:12").alert().unwrap();
    assert_eq!(
        (&*alert.title, &*alert.line, alert.step),
        (
            "2 reminders for today",
            "Pay rent, Water the plants",
            HelperStep::Show
        )
    );
    assert_eq!(bench.after(MINUTE).runs_until(0, "23:00"), [""; 0]);

    let mut bench = Bench::at("8:00");
    bench.reminder(0, "", "Pay rent");
    let alert = bench.read().alert().unwrap();
    assert_eq!(format!("{} {}", alert.title, alert.what), "Pay rent today");
    assert_eq!(alert.step, HelperStep::Done { id: "r0".into() });
    // In the afternoon it is no longer the morning.
    let mut bench = Bench::at("13:00");
    bench.reminder(0, "", "Pay rent");
    assert_eq!(bench.read().says(), None);
}

#[test]
fn an_early_start_is_told_the_evening_before() {
    for (tomorrow, title, told) in [
        ("7:10", "Exam", Some("22:10 Exam at 7:10 tomorrow")),
        ("5:00", "Exam", Some("21:00 Exam at 5:00 tomorrow")),
        ("9:50", "Exam", Some("23:00 Exam at 9:50 tomorrow")),
        ("10:00", "Exam", None),
        ("2:30", "Exam", None),
        (
            "7:10",
            "Flight to Lisbon",
            Some("21:00 Flight to Lisbon at 7:10 tomorrow"),
        ),
        (
            "14:10",
            "Flight to Lisbon",
            Some("21:00 Flight to Lisbon at 14:10 tomorrow"),
        ),
    ] {
        let mut bench = Bench::at("18:00");
        bench.event(1, tomorrow, title);
        assert_eq!(
            bench.read().runs_until(1, "0:00"),
            Vec::from_iter(told),
            "{title} {tomorrow}"
        );
    }
    let mut bench = Bench::at("22:30");
    bench.event(1, "7:10", "Flight to Lisbon");
    let alert = bench.read().alert().unwrap();
    assert_eq!(alert.line, "Maybe head to bed.");
    bench.desk.later(bench.now);
    // After midnight it is the same night, and tomorrow has become today.
    let alert = bench.later(1, "0:30").read().alert().unwrap();
    assert_eq!(alert.what, "at 7:10");
}

#[test]
fn the_evening_waits_for_somebody_and_ends_with_the_night() {
    let mut bench = Bench::at("21:30");
    bench.event(1, "6:00", "Exam");
    bench.screen.idle_ms = AWAY;
    let view = bench.read().view();
    assert!(view.alert.is_none() && view.wants_somebody);
    bench.screen.idle_ms = 0;
    assert_eq!(bench.later(1, "3:00").read().says(), None);
}

#[test]
fn a_usual_morning_is_no_early_start() {
    let mut bench = Bench::at("20:00");
    bench.event(0, "9:00", "Standup");
    bench.event(1, "9:00", "Standup");
    assert_eq!(bench.read().runs_until(1, "0:00"), [""; 0]);
}

#[test]
fn a_flight_is_told_hours_before() {
    let mut bench = Bench::at("8:00");
    bench.event(0, "14:10", "Flight to Lisbon").place = "Terminal 1".into();
    bench.read().view();
    let alert = bench.later(0, "10:10").alert().unwrap();
    assert_eq!(
        (&*alert.title, &*alert.what, &*alert.line),
        (
            "Flight to Lisbon",
            "at 14:10, in 4 hours",
            "Maybe take a break before you go."
        )
    );
    bench.desk.opened();
    assert_eq!(bench.runs_until(0, "18:00"), [""; 0]);

    // With little time left there is nothing to rest for, and Later would be too late.
    let mut bench = Bench::at("12:40");
    bench.event(0, "14:10", "Flight to Lisbon").place = "Terminal 1".into();
    let alert = bench.read().alert().unwrap();
    assert_eq!((&*alert.line, alert.can_wait), ("Terminal 1", false));
}

#[test]
fn there_are_five_nudges_a_day_at_most() {
    let mut bench = Bench::at("6:00");
    for hour in 10..20 {
        bench.event(0, &format!("{hour}:00"), &format!("Flight to Paris {hour}"));
    }
    bench.reminder(0, "20:00", "Call home");
    let said = bench.read().runs_until(0, "21:00");
    assert_eq!(said.iter().filter(|it| it.contains("Flight")).count(), 5);
    assert_eq!(said.last().unwrap(), "20:00 Call home at 20:00");
}

#[test]
fn a_kind_can_be_turned_off_on_its_card_and_on_again() {
    let mut bench = Bench::at("9:50");
    bench.event(0, "10:00", "Review");
    bench.read().view();
    assert_eq!(bench.desk.stop_kind(bench.now), Some("helper.events"));
    bench.choice.events = false;
    let alert = bench.alert().unwrap();
    assert_eq!(
        (alert.mark, alert.step),
        (HelperMark::Off, HelperStep::Undo)
    );
    assert!(alert.line.contains("Before an event starts"));
    assert_eq!(bench.desk.undo_stop(), Some("helper.events"));
    assert_eq!(bench.says(), None);

    // Every kind has a switch of its own.
    for kind in [
        Kind::Event,
        Kind::Due,
        Kind::Flight,
        Kind::Evening,
        Kind::Today,
    ] {
        assert!(setting_descriptor(kind.setting()).is_some());
        assert!(kind.wanted(&bench.choice) || kind == Kind::Event);
    }
}

#[test]
fn the_cards_of_threads_and_of_the_agenda_take_turns() {
    let mut bench = Bench::at("9:49");
    bench.event(0, "10:00", "Review");
    bench.read().view();
    let item = serde_json::json!({ "id": "a", "server": "https://mini.example.ts.net", "state": "waiting",
        "place": "", "title": "Website", "line": "Keep it?", "time": 5, "link": null });
    let json = serde_json::json!({ "event": "waiting", "item": item }).to_string();
    let mut bytes = (json.len() as u32).to_le_bytes().to_vec();
    bytes.extend(json.into_bytes());
    bench.desk.receive(&bytes, bench.now);
    assert_eq!(bench.says().unwrap(), "Website waits for you");
    // Under the pointer the thread stays, and the event waits for its turn.
    bench.desk.pointed(true, bench.now);
    assert_eq!(
        bench.later(0, "9:50").says().unwrap(),
        "Website waits for you"
    );
    bench.desk.pointed(false, bench.now);
    assert_eq!(bench.after(READ_MS).says().unwrap(), "Review in 10 minutes");
    // Later is for the card on the screen, and not for the thread.
    bench.desk.later(bench.now);
    assert_eq!(bench.says(), None);
    assert_eq!(bench.view().waiting.len(), 1);
}

#[test]
fn a_dictation_puts_an_unread_card_off() {
    let mut bench = Bench::at("9:50");
    bench.event(0, "10:00", "Review");
    assert!(bench.read().says().is_some());
    bench.screen.free = false;
    assert_eq!(bench.after(1000).says(), None);
    bench.screen.free = true;
    assert_eq!(bench.after(30_000).says().unwrap(), "Review in 10 minutes");
    // It was read by now.
    bench.screen.free = false;
    bench.after(READ_MS).view();
    bench.screen.free = true;
    assert_eq!(bench.says(), None);
}

#[test]
fn a_card_stays_until_somebody_is_there() {
    let mut bench = Bench::at("9:50");
    bench.event(0, "10:00", "Review");
    bench.screen.idle_ms = AWAY;
    assert!(bench.read().says().is_some());
    let view = bench.later(0, "9:55").view();
    assert_eq!(view.alert.unwrap().what, "in 5 minutes");
    assert!(view.wants_somebody);
    bench.screen.idle_ms = 0;
    assert!(bench.says().is_some());
    assert!(
        bench
            .after(duration_ms::HELPER_WAITING - 1)
            .says()
            .is_some()
    );
    assert_eq!(bench.after(1).says(), None);
}

#[test]
fn a_new_start_does_not_tell_it_again() {
    let mut bench = Bench::at("8:00");
    bench.reminder(0, "", "Pay rent");
    bench.reminder(0, "8:01", "Call the bank");
    let told = bench.read().view().told.unwrap();
    assert_eq!(bench.view().told, None);
    assert_eq!(told.len(), 1);
    bench.desk = HelperDesk::new(Vec::new(), told);
    assert_eq!(bench.read().says(), None);
    assert!(bench.later(0, "8:01").says().is_some());
    bench.desk.later(bench.now);
    let told = bench.view().told.unwrap();
    bench.desk = HelperDesk::new(Vec::new(), told);
    assert_eq!(bench.read().says(), None);
    assert!(bench.after(15 * MINUTE).says().is_some());
}

#[test]
fn the_menu_lists_three_things_of_today_and_tomorrow() {
    let mut bench = Bench::at("9:52");
    bench.event(-1, "10:00", "Over");
    bench.event(0, "10:00", "Review").texts = vec![CALL.into()];
    bench.reminder(0, "", "Pay rent");
    bench.event(1, "7:10", "Flight to Lisbon");
    let rows = |bench: &mut Bench| -> Vec<_> {
        let coming = bench.view().coming.into_iter();
        coming
            .map(|it| (it.title, it.when, it.mark, it.joins))
            .collect()
    };
    let row =
        |title: &str, when: &str, mark, joins| (title.to_owned(), when.to_owned(), mark, joins);
    let all = [
        row("Review", "10:00", HelperMark::Event, true),
        row("Pay rent", "Today", HelperMark::Reminder, false),
        row(
            "Flight to Lisbon",
            "Tomorrow 7:10",
            HelperMark::Flight,
            false,
        ),
    ];
    assert_eq!(rows(bench.read()), all);
    bench.event(1, "15:00", "Fourth");
    assert_eq!(rows(bench.read()), all);
    bench.choice.calendar = false;
    assert_eq!(rows(&mut bench), all[1..2]);
    // A click on the row of a call that is near joins it, and else opens the event.
    bench.choice.calendar = true;
    let id = bench.view().coming[0].id.clone();
    let link = |joins| bench.desk.agenda_link(&id, joins);
    assert!(matches!(link(true), Some(AgendaLink::Call { .. })));
    assert!(matches!(link(false), Some(AgendaLink::Event { .. })));
    bench.desk.clear_agenda();
    assert!(bench.view().coming.is_empty() && bench.view().wake_at.is_none());
}

#[test]
fn an_open_menu_follows_what_starts() {
    let mut bench = Bench::at("9:00");
    bench.event(0, "10:00", "Review");
    bench.screen.menu_open = true;
    bench.read().view();
    bench.runs_until(0, "10:05");
    assert!(bench.view().coming.is_empty());
}

#[test]
fn a_change_of_the_clock_moves_nothing() {
    // Berlin in 2026: summer time began on March 29 at 1:00 UTC and ended on October 25 at 1:00 UTC.
    for (day, change, before, after) in [
        (20_541, 1_774_746_000_000, 3600, 7200),
        (20_751, 1_792_890_000_000, 7200, 3600),
    ] {
        let zone = AgendaZone {
            offsets: vec![
                AgendaOffset {
                    since: 0,
                    seconds: before,
                },
                AgendaOffset {
                    since: change,
                    seconds: after,
                },
            ],
            twelve_hours: true,
        };
        assert_eq!(zone.day(change), day);
        for minute in [0, 60, 180, 430, 1439] {
            for on in [day - 1, day, day + 1] {
                assert_eq!(zone.local(zone.at(on, minute)), (on, minute));
            }
        }
        // The hour that is left out ends up beside it.
        let (on, minute) = zone.local(zone.at(day, 150));
        assert!(on == day && (90..=210).contains(&minute));

        let mut bench = Bench::at("0:00");
        bench.now = zone.at(day - 1, 20 * 60);
        bench.zone = zone;
        bench.event(day - TODAY, "8:00", "Exam");
        assert_eq!(
            bench.read().runs_until(day - TODAY, "9:00"),
            ["23:00 Exam at 8:00 AM tomorrow", "7:50 Exam in 10 minutes"]
        );
    }
}

#[test]
fn another_time_zone_moves_what_is_told() {
    let mut bench = Bench::at("18:00");
    bench.event(1, "7:10", "Exam");
    bench.read().view();
    // Six hours to the west it is the middle of the night, but not a start in the morning.
    bench.zone.offsets[0].seconds -= 6 * 3600;
    let view = bench.read().view();
    assert_eq!(view.coming[0].when, "Tomorrow 1:10");
    assert_eq!(bench.runs_until(1, "0:30"), [""; 0]);
}

#[test]
fn the_items_are_read_again_every_day() {
    let mut bench = Bench::at("23:00");
    let view = bench.read().view();
    let midnight = time(&bench.zone, TODAY + 1, "0:00");
    assert_eq!((view.read_again, view.wake_at), (false, Some(midnight)));
    bench.now = midnight;
    assert!(bench.view().read_again);
    assert!(!bench.read().view().read_again);
    let (from, to) = agenda_span(&bench.zone, bench.now);
    assert_eq!(from, midnight - 24 * HOUR);
    assert_eq!(to, midnight + 15 * 24 * HOUR);
}

#[test]
fn only_a_title_written_like_a_flight_is_one() {
    for title in [
        "Flight to Lisbon",
        "flight to Porto (TP 1234)",
        "Flight from Lisbon to Porto",
        "Flight TP1234",
        "Flight: LH 400",
        "✈️ LIS → JFK",
        "TP1234 LIS-JFK",
        "BA 117 LHR to JFK",
    ] {
        assert!(is_flight(title), "{title}");
    }
    for title in [
        "",
        "Flight",
        "Flight club",
        "Flight simulator",
        "Flight to-do list",
        "Flight to be booked",
        "Book the flight to Lisbon",
        "Mom’s flight to Boston",
        "✈️ Pack the bags",
        "Room B2 12",
        "Review of PR 1234",
        "CEO to CFO handover",
    ] {
        assert!(!is_flight(title), "{title}");
    }
}

#[test]
fn only_links_of_known_services_are_joined() {
    let found = |text: &str| meeting_link([text].into_iter());
    for link in [
        CALL,
        "https://us02web.zoom.us/j/123456789?pwd=abc",
        "https://zoom.us/my/kim",
        "https://teams.microsoft.com/l/meetup-join/19%3ameeting_x%40thread.v2/0?context=%7b%7d",
        "https://teams.live.com/meet/9312345",
        "https://acme.webex.com/meet/kim",
        "https://facetime.apple.com/join#v=1&p=abc",
        "https://whereby.com/kim",
        "https://meet.jit.si/Room",
    ] {
        assert_eq!(found(&format!("Notes.\nJoin here: {link}.")).unwrap(), link);
        assert_eq!(
            found(&format!("<a href=\"{link}\">Join</a>")).unwrap(),
            link
        );
    }
    assert_eq!(
        found("https://zoom.us/j/1?a=1&amp;b=2").unwrap(),
        "https://zoom.us/j/1?a=1&b=2"
    );
    for bad in [
        "",
        "http://zoom.us/j/123",
        "https://zoom.us/",
        "https://support.zoom.us/hc/en-us",
        "https://us02web.zoom.us/u/kdial",
        "https://zoom.us.example.com/j/123",
        "https://evilzoom.us/j/123",
        "https://zoom.us@example.com/j/123",
        "https://zoom.us:8443/j/123",
        "https://example.com/?next=https://example.org/j/1",
        "https://teams.microsoft.com/meetingOptions/?x=1",
        "https://meet.google.com/",
    ] {
        assert_eq!(found(bad), None, "{bad}");
    }
    let texts = ["https://example.com/agenda", "see https://zoom.us/j/5"];
    assert_eq!(
        meeting_link(texts.into_iter()).unwrap(),
        "https://zoom.us/j/5"
    );
}
