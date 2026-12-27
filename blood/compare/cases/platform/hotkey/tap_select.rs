use crate::table::Module;
use inflect_core::{HotkeyTapKind, HotkeyTimestampUnit};
use open_platform::hotkey::tap_select::{TapSignals, select_tap};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Asked {
    wants_swallow: bool,
    trusted: bool,
    may_listen: bool,
    active_works: bool,
    listening_works: bool,
}

pub fn cases(module: &mut Module) {
    let all = (0..32).map(|n| Asked {
        wants_swallow: n & 1 != 0,
        trusted: n & 2 != 0,
        may_listen: n & 4 != 0,
        active_works: n & 8 != 0,
        listening_works: n & 16 != 0,
    });
    module.case("select", all, |asked| {
        let mut tried = Vec::new();
        let selected = select_tap(asked.wants_swallow, asked.trusted, asked.may_listen, |kind| {
            tried.push(kind.as_str().to_owned());
            let works = if kind == HotkeyTapKind::Active { asked.active_works } else { asked.listening_works };
            works.then_some(kind.as_str())
        });
        tried.push(selected.map_or("none".to_owned(), |s| format!("{} {} {}", s.tap, s.kind.as_str(), s.swallow_enabled)));
        tried
    });
    let mut random = module.random();
    let courses: Vec<Vec<u8>> = (0..20_000).map(|_| (0..random.below(30)).map(|_| random.below(12) as u8).collect()).collect();
    module.case("signals", courses, |steps| {
        let signals = TapSignals::new();
        let said: Vec<String> = steps
            .iter()
            .map(|step| match step {
                0 => signals.record_event(HotkeyTimestampUnit::Nanoseconds).to_string(),
                1 => signals.record_event(HotkeyTimestampUnit::MachTicks).to_string(),
                2 => signals.record_event(HotkeyTimestampUnit::CallbackTime).to_string(),
                3 => signals.take_pending_first_event().map_or("-".to_owned(), |unit| unit.as_str().to_owned()),
                4 | 5 => signals.record_reenable().to_string(),
                6 => signals.take_pending_reenable().map_or("-".to_owned(), |count| count.to_string()),
                7 => {
                    signals.request_reconcile();
                    String::new()
                }
                8 => signals.take_pending_reconcile().to_string(),
                9 | 10 => {
                    signals.set_shortcut_active(*step == 9);
                    String::new()
                }
                _ => format!("{} {} {}", signals.is_shortcut_active(), signals.received_event(), signals.reenable_count()),
            })
            .collect();
        said
    });
}
