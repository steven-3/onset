use crate::table::Module;
use objc2_core_graphics::CGEventFlags;
use open_platform::hotkey::state::ModifierState;
use open_platform::macos::keycodes::{decode_modifiers, keycode_to_physical, physical_to_keycode};

const STATES: [ModifierState; 9] = [
    ModifierState::LEFT_CONTROL, ModifierState::RIGHT_CONTROL, ModifierState::LEFT_OPTION,
    ModifierState::RIGHT_OPTION, ModifierState::LEFT_SHIFT, ModifierState::RIGHT_SHIFT,
    ModifierState::LEFT_COMMAND, ModifierState::RIGHT_COMMAND, ModifierState::FN,
];
const SIDES: [(u64, u64, u64); 4] = [
    (0x4_0000, 0x1, 0x2000), (0x8_0000, 0x20, 0x40), (0x2_0000, 0x2, 0x4), (0x10_0000, 0x8, 0x10),
];

pub fn cases(module: &mut Module) {
    module.case("code", 0..=u16::MAX, |&code| {
        let key = keycode_to_physical(code);
        format!("{:?} {:?} {}", physical_to_keycode(key), key.binding_key(), key.is_modifier())
    });
    let mut random = module.random();
    // Without a side in the flags, both would ask the keyboard of whoever sits here.
    let flags: Vec<u64> = (0..50_000)
        .map(|_| {
            let mut flags = random.below(1 << 25) as u64;
            for (either, left, right) in SIDES {
                if flags & either != 0 && flags & (left | right) == 0 {
                    flags |= left;
                }
            }
            flags
        })
        .collect();
    module.case("modifiers", flags, |&flags| {
        let state = decode_modifiers(CGEventFlags(flags));
        STATES.iter().enumerate().filter(|(_, one)| state.contains(**one)).map(|(at, _)| 1 << at).sum::<u16>()
    });
}
