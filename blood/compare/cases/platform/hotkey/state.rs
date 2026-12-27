use crate::table::Module;
use crate::texts::Random;
use inflect_core::{HotkeyBinding, HotkeyEventKind, Modifier};
use open_platform::hotkey::state::{
    CompiledBinding, CompiledShortcuts, HotkeyConfig, HotkeyStateMachine, KeyEventKind, KeyInput,
    ModifierState, PhysicalKey,
};
use open_platform::macos::keycodes::{keycode_to_physical, physical_to_keycode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// One thing that happens to the listener. `kind`: 0 key down, 1 key up, 2 modifier down, 3 modifier up,
/// 4 a look at the keyboard, 5 other shortcuts.
#[derive(Serialize, Deserialize)]
struct Step {
    kind: u8,
    code: u16,
    flags: u16,
    repeat: bool,
    ms: u64,
    /// What is really down, and whether the listener asks for that.
    down: Vec<u16>,
    checked: bool,
}

#[derive(Serialize, Deserialize)]
struct Course {
    hold: HotkeyBinding,
    paste: Option<HotkeyBinding>,
    talk: Option<HotkeyBinding>,
    tap_ms: u64,
    window_ms: u64,
    steps: Vec<Step>,
}

const BITS: [(u16, u16); 9] = [
    (0x3B, 1), (0x3E, 2), (0x3A, 4), (0x3D, 8), (0x38, 16), (0x3C, 32), (0x37, 64), (0x36, 128), (0x3F, 256),
];

fn modifiers(bits: u16) -> ModifierState {
    BITS.iter()
        .filter(|(_, bit)| bits & bit != 0)
        .map(|(code, _)| ModifierState::from_physical_key(keycode_to_physical(*code)))
        .fold(ModifierState::EMPTY, ModifierState::union)
}

fn shortcuts(course: &Course) -> Option<CompiledShortcuts> {
    let paste_last = match &course.paste {
        Some(paste) => Some(CompiledBinding::compile(paste).ok()?),
        None => None,
    };
    let talk = match &course.talk {
        Some(talk) => Some(CompiledBinding::compile(talk).ok()?),
        None => None,
    };
    Some(CompiledShortcuts { hold: CompiledBinding::compile(&course.hold).ok()?, paste_last, talk })
}

/// What the listener says after each step: the event with its time, whether the key is kept, whether a hold is on.
fn run(course: &Course) -> Vec<String> {
    let Some(shortcuts) = shortcuts(course) else {
        return vec!["no shortcut".to_owned()];
    };
    let config = HotkeyConfig { max_tap_duration_ms: course.tap_ms, double_tap_window_ms: course.window_ms };
    let mut machine = HotkeyStateMachine::from_compiled(shortcuts, config);
    let mut said = vec![format!("{} {}", shortcuts.may_swallow(), machine.is_modifier_only())];
    for step in &course.steps {
        let down = |key: PhysicalKey| physical_to_keycode(key).is_some_and(|code| step.down.contains(&code));
        let (event, swallow) = match step.kind {
            4 => (machine.reconcile_keyboard_state(step.ms, down), false),
            5 => {
                machine.apply_compiled(shortcuts);
                (None, false)
            }
            kind => {
                let input = KeyInput {
                    kind: match kind {
                        0 => KeyEventKind::KeyDown,
                        1 => KeyEventKind::KeyUp,
                        _ => KeyEventKind::ModifierChanged { pressed: kind == 2 },
                    },
                    key: keycode_to_physical(step.code),
                    modifiers: modifiers(step.flags),
                    is_repeat: step.repeat,
                    monotonic_ms: step.ms,
                    epoch_ms: step.ms + 1_000_000,
                };
                let decision = if step.checked { machine.handle_checked(input, down) } else { machine.handle(input) };
                (decision.event, decision.swallow)
            }
        };
        let event = event.map_or("-".to_owned(), |event| {
            let kind = match event.kind {
                HotkeyEventKind::Down => "down",
                HotkeyEventKind::Up => "up",
                HotkeyEventKind::DoubleTap => "double",
                HotkeyEventKind::Cancel => "cancel",
                HotkeyEventKind::PasteLast => "paste",
                HotkeyEventKind::TalkDown => "talk",
            };
            format!("{kind} {}", event.at_ms)
        });
        said.push(format!("{event} {swallow} {}", machine.is_active()));
    }
    said
}

const HOLDS: [&str; 22] = [
    "Right Option", "Left Option", "Option", "Fn", "Right Command", "Command", "Control", "Left Shift",
    "Shift", "Option+Space", "Control+Space", "Control+Option+Space", "Right Option+Space", "Fn+F5", "F5",
    "F18", "Control+Option+F1", "Shift+Command+D", "Fn+Control+V", "Command+Left", "Control+Command+V",
    "Control+Option+Shift+Command+Fn+Space",
];
const PASTES: [&str; 6] = ["Control+Command+V", "Option+Command+V", "F5", "Control+Option+V", "Command+Space", "Left Option"];

fn named(name: &str) -> HotkeyBinding {
    HotkeyBinding::parse(name).unwrap()
}

/// The keys of a shortcut, those a person would press for it.
fn keys_of(binding: &HotkeyBinding, random: &mut Random) -> Vec<u16> {
    let mut keys: Vec<u16> = binding
        .modifiers
        .iter()
        .map(|modifier| {
            let (left, right) = match modifier {
                Modifier::Control => (0x3B, 0x3E),
                Modifier::Option => (0x3A, 0x3D),
                Modifier::Shift => (0x38, 0x3C),
                Modifier::Command => (0x37, 0x36),
                Modifier::LeftControl => (0x3B, 0x3B),
                Modifier::RightControl => (0x3E, 0x3E),
                Modifier::LeftOption => (0x3A, 0x3A),
                Modifier::RightOption => (0x3D, 0x3D),
                Modifier::LeftShift => (0x38, 0x38),
                Modifier::RightShift => (0x3C, 0x3C),
                Modifier::LeftCommand => (0x37, 0x37),
                Modifier::RightCommand => (0x36, 0x36),
                Modifier::Fn => (0x3F, 0x3F),
            };
            if random.one_in(2) { left } else { right }
        })
        .collect();
    let key = binding.key.as_deref().and_then(PhysicalKey::from_binding_key);
    keys.extend(key.and_then(physical_to_keycode));
    keys
}

/// Somebody at a keyboard: mostly the keys of the shortcuts, held, tapped, let go in any order, with other
/// keys in between, some events that never arrive, and some that make no sense.
fn course(random: &mut Random) -> Course {
    let hold = named(random.pick(&HOLDS));
    let paste = random.one_in(2).then(|| named(random.pick(&PASTES)));
    let talk = random.one_in(2).then(|| named(random.pick(&HOLDS)));
    let mut keys = keys_of(&hold, random);
    if let Some(talk) = &talk {
        keys.extend(keys_of(talk, random));
    }
    if let Some(paste) = &paste {
        keys.extend(keys_of(paste, random));
    }
    let mut down: BTreeSet<u16> = BTreeSet::new();
    let mut steps = Vec::new();
    let mut ms = 10_000;
    for _ in 0..4 + random.below(24) {
        ms += *random.pick(&[0, 5, 40, 120, 299, 300, 301, 349, 350, 351, 900]);
        let is_down: Vec<u16> = down.iter().copied().collect();
        let what = random.below(100);
        let mut step = Step { kind: 4, code: 0, flags: 0, repeat: false, ms, down: Vec::new(), checked: !random.one_in(5) };
        if what < 4 {
            step.kind = 5;
        } else if what < 12 {
            // The listener looks at the keyboard.
        } else {
            let code = if what < 18 {
                0x35
            } else if what < 28 {
                random.below(0x80) as u16
            } else if what < 60 && !is_down.is_empty() {
                *random.pick(&is_down)
            } else {
                *random.pick(&keys)
            };
            let is_modifier = BITS.iter().any(|(modifier, _)| *modifier == code);
            let goes_down = !down.contains(&code);
            step.code = code;
            step.kind = match (is_modifier, goes_down) {
                (false, true) => 0,
                (false, false) if random.one_in(3) => {
                    step.repeat = true;
                    0
                }
                (false, false) => 1,
                (true, true) => 2,
                (true, false) => 3,
            };
            if !step.repeat {
                if goes_down { down.insert(code) } else { down.remove(&code) };
            }
            if random.one_in(12) {
                // The listener was off.
                continue;
            }
            if random.one_in(40) {
                step.kind = random.below(4) as u8;
            }
        }
        step.flags = BITS.iter().filter(|(code, _)| down.contains(code)).map(|(_, bit)| bit).sum();
        if random.one_in(40) {
            step.flags = random.below(512) as u16;
        }
        step.down = down.iter().copied().collect();
        steps.push(step);
    }
    let usual = !random.one_in(10);
    Course {
        hold,
        paste,
        talk,
        tap_ms: if usual { 300 } else { random.below(600) as u64 },
        window_ms: if usual { 350 } else { random.below(600) as u64 },
        steps,
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let courses: Vec<Course> = (0..300_000).map(|_| course(&mut random)).collect();
    module.case("courses", courses, run);
    let mut names = module.some_texts(3_000);
    names.extend(["f0", "f1", "F20", "f21", "f+5", "f005", "f256", "F", "f+", "f-1", "f٣", " v ", "ß", "é"].map(str::to_owned));
    names.extend((0..=255u8).map(|c| char::from(c).to_string()));
    module.case("key", names, |name| {
        let key = PhysicalKey::from_binding_key(name)?;
        Some(format!("{:?} {:?} {}", physical_to_keycode(key), key.binding_key(), key.is_modifier()))
    });
    let files = [r#"{"modifiers":["Control"],"key":"Space"}"#, r#"{"modifiers":["RightOption"],"key":null}"#, r#"{"modifiers":["Control"],"key":"pgup"}"#, r#"{"modifiers":["Fn","LeftShift"],"key":"f7"}"#];
    module.case("compile", module.values::<HotkeyBinding>(&files, 5_000), |binding| match CompiledBinding::compile(binding) {
        Ok(compiled) => format!("fine {}", compiled.is_modifier_only()),
        Err(why) => why.to_string(),
    });
}
