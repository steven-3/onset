//! Keys as the system hands them to the callback of the tap, made here and sent nowhere.

use crate::table::Module;
use inflect_core::HotkeyBinding;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGEvent, CGEventField, CGEventFlags, CGEventType};
use open_platform::macos::hotkey::{INFLECT_EVENT_MARKER, inside::pretend};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Instant;

#[derive(Serialize, Deserialize)]
struct Key {
    kind: u32,
    code: u16,
    flags: u64,
    is_repeat: bool,
    is_ours: bool,
    at_ms: u64,
}

#[derive(Serialize, Deserialize)]
struct Course {
    hold: String,
    paste: Option<String>,
    talk: Option<String>,
    keys: Vec<Key>,
}

const DOWN: u32 = 10;
const UP: u32 = 11;
const CHANGED: u32 = 12;
/// The key of each modifier, its bit for either side, and the one for its own.
const MODIFIERS: [(u16, u64, u64); 9] = [
    (0x3b, 0x4_0000, 0x1), (0x3e, 0x4_0000, 0x2000), (0x3a, 0x8_0000, 0x20), (0x3d, 0x8_0000, 0x40), (0x38, 0x2_0000, 0x2),
    (0x3c, 0x2_0000, 0x4), (0x37, 0x10_0000, 0x8), (0x36, 0x10_0000, 0x10), (0x3f, 0x80_0000, 0),
];

/// A time of the last seconds in nanoseconds since the Mac started, on a whole millisecond.
fn base_ns() -> u64 {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: only reads a clock into `now`.
    unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &mut now) };
    (now.tv_sec as u64 * 1_000 + now.tv_nsec as u64 / 1_000_000 - 4_500) * 1_000_000
}

fn event(key: &Key, base: u64) -> CFRetained<CGEvent> {
    let event = CGEvent::new_keyboard_event(None, key.code, key.kind == DOWN).unwrap();
    let on = Some(&*event);
    CGEvent::set_type(on, CGEventType(key.kind));
    CGEvent::set_flags(on, CGEventFlags(key.flags));
    CGEvent::set_integer_value_field(on, CGEventField::KeyboardEventAutorepeat, i64::from(key.is_repeat));
    CGEvent::set_integer_value_field(on, CGEventField::EventSourceUserData, if key.is_ours { INFLECT_EVENT_MARKER } else { 0 });
    CGEvent::set_timestamp(on, base + key.at_ms * 1_000_000);
    event
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let holds = ["Right Option", "Option", "Fn", "Left Control", "Option+Space", "Control+Option+F1", "Right Command+D", "F18", "Shift+Command+Left", "Fn+Tab"];
    let pastes = ["Control+Command+V", "Option+Command+V", "F19", "Fn+Space"];
    let talks = ["Right Command", "Right Control", "Control+Space", "F18"];
    let codes = [0x31_u16, 0x7a, 0x02, 0x4f, 0x7b, 0x30, 0x09, 0x50, 0x35, 0x00, 0x24];
    let courses: Vec<Course> = (0..12_000)
        .map(|_| {
            let (mut held, mut at_ms, mut down) = (0_usize, 0, Vec::new());
            let keys = (0..=random.below(40))
                .map(|_| {
                    at_ms += [5, 60, 250, 300, 350, 351][random.below(6)].min(110);
                    let mut key = Key { kind: CHANGED, code: 0, flags: 0, is_repeat: false, is_ours: random.one_in(30), at_ms };
                    if random.one_in(2) {
                        let which = random.below(MODIFIERS.len());
                        held ^= 1 << which;
                        key.code = MODIFIERS[which].0;
                    } else {
                        key.kind = if random.one_in(2) { DOWN } else { UP };
                        key.code = if key.kind == UP && !down.is_empty() { down.remove(0) } else { *random.pick(&codes) };
                        if key.kind == DOWN {
                            down.push(key.code);
                        }
                        key.is_repeat = key.kind == DOWN && random.one_in(4);
                    }
                    for (which, (_, either, own)) in MODIFIERS.iter().enumerate() {
                        if held & (1 << which) != 0 {
                            key.flags |= either | own;
                        }
                    }
                    key.flags |= 0x100;
                    key
                })
                .collect();
            Course { hold: (*random.pick(&holds)).to_owned(), paste: random.one_in(2).then(|| (*random.pick(&pastes)).to_owned()), talk: random.one_in(2).then(|| (*random.pick(&talks)).to_owned()), keys }
        })
        .collect();
    module.case("course", courses, |course| {
        let parse = |keys: &Option<String>| keys.as_ref().map(|keys| HotkeyBinding::parse(keys).unwrap());
        let (paste, talk) = (parse(&course.paste), parse(&course.talk));
        let mut tap = pretend(&HotkeyBinding::parse(&course.hold).unwrap(), paste.as_ref(), talk.as_ref());
        let base = base_ns();
        let passed: Vec<bool> = course.keys.iter().map(|key| tap.passes(&event(key, base), key.kind)).collect();
        json!({"passed": passed, "told": tap.told()})
    });
    let mut tap = pretend(&HotkeyBinding::parse("Right Option").unwrap(), Some(&HotkeyBinding::parse("Control+Command+V").unwrap()), Some(&HotkeyBinding::parse("Right Command").unwrap()));
    let letter = |kind| event(&Key { kind, code: 0, flags: 0x100, is_repeat: false, is_ours: false, at_ms: 4_400 }, base_ns());
    let events = [(letter(DOWN), DOWN), (letter(UP), UP)];
    let mut took: Vec<u64> = (0..200_000)
        .map(|n| {
            let (event, kind) = &events[n % 2];
            let started = Instant::now();
            assert!(tap.passes(event, *kind));
            started.elapsed().as_nanos() as u64
        })
        .collect();
    took.sort_unstable();
    let at = |part: usize| took[took.len() * part / 1_000];
    println!("platform.macos.hotkey: a letter, Rust: middle {} ns, 99.9 % {} ns. Blood: {}", at(500), at(999), module.answer("letter", "200000"));
}
