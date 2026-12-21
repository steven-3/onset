use crate::hotkey::state::{ModifierState, PhysicalKey};
use objc2_core_graphics::{CGEventFlags, CGEventSource, CGEventSourceStateID, CGKeyCode};

const NX_DEVICE_LCTL: u64 = 0x0000_0001;
const NX_DEVICE_LSHIFT: u64 = 0x0000_0002;
const NX_DEVICE_RSHIFT: u64 = 0x0000_0004;
const NX_DEVICE_LCMD: u64 = 0x0000_0008;
const NX_DEVICE_RCMD: u64 = 0x0000_0010;
const NX_DEVICE_LALT: u64 = 0x0000_0020;
const NX_DEVICE_RALT: u64 = 0x0000_0040;
const NX_DEVICE_RCTL: u64 = 0x0000_2000;

pub(crate) fn is_physical_key_down(key: PhysicalKey) -> bool {
    physical_to_keycode(key)
        .is_some_and(|vk| CGEventSource::key_state(CGEventSourceStateID::CombinedSessionState, vk))
}

pub(crate) fn decode_modifiers(flags: CGEventFlags) -> ModifierState {
    let raw = flags.0;
    let mut state = ModifierState::EMPTY;

    let pairs = [
        (
            CGEventFlags::MaskControl.0,
            NX_DEVICE_LCTL,
            NX_DEVICE_RCTL,
            ModifierState::LEFT_CONTROL,
            ModifierState::RIGHT_CONTROL,
            0x3B_u16,
            0x3E_u16,
        ),
        (
            CGEventFlags::MaskAlternate.0,
            NX_DEVICE_LALT,
            NX_DEVICE_RALT,
            ModifierState::LEFT_OPTION,
            ModifierState::RIGHT_OPTION,
            0x3A_u16,
            0x3D_u16,
        ),
        (
            CGEventFlags::MaskShift.0,
            NX_DEVICE_LSHIFT,
            NX_DEVICE_RSHIFT,
            ModifierState::LEFT_SHIFT,
            ModifierState::RIGHT_SHIFT,
            0x38_u16,
            0x3C_u16,
        ),
        (
            CGEventFlags::MaskCommand.0,
            NX_DEVICE_LCMD,
            NX_DEVICE_RCMD,
            ModifierState::LEFT_COMMAND,
            ModifierState::RIGHT_COMMAND,
            0x37_u16,
            0x36_u16,
        ),
    ];

    for (generic, left_dev, right_dev, left_bit, right_bit, left_vk, right_vk) in pairs {
        if (raw & generic) == 0 {
            continue;
        }
        let has_left_dev = (raw & left_dev) != 0;
        let has_right_dev = (raw & right_dev) != 0;
        if has_left_dev || has_right_dev {
            if has_left_dev {
                state = state.union(left_bit);
            }
            if has_right_dev {
                state = state.union(right_bit);
            }
        } else {
            let left_down = CGEventSource::key_state(
                CGEventSourceStateID::CombinedSessionState,
                left_vk as CGKeyCode,
            );
            let right_down = CGEventSource::key_state(
                CGEventSourceStateID::CombinedSessionState,
                right_vk as CGKeyCode,
            );
            if left_down {
                state = state.union(left_bit);
            }
            if right_down {
                state = state.union(right_bit);
            }
            if !left_down && !right_down {
                state = state.union(left_bit);
            }
        }
    }

    if (raw & CGEventFlags::MaskSecondaryFn.0) != 0 {
        state = state.union(ModifierState::FN);
    }

    state
}

pub(crate) fn keycode_to_physical(keycode: u16) -> PhysicalKey {
    match keycode {
        0x00 => PhysicalKey::Letter('A'),
        0x01 => PhysicalKey::Letter('S'),
        0x02 => PhysicalKey::Letter('D'),
        0x03 => PhysicalKey::Letter('F'),
        0x04 => PhysicalKey::Letter('H'),
        0x05 => PhysicalKey::Letter('G'),
        0x06 => PhysicalKey::Letter('Z'),
        0x07 => PhysicalKey::Letter('X'),
        0x08 => PhysicalKey::Letter('C'),
        0x09 => PhysicalKey::Letter('V'),
        0x0B => PhysicalKey::Letter('B'),
        0x0C => PhysicalKey::Letter('Q'),
        0x0D => PhysicalKey::Letter('W'),
        0x0E => PhysicalKey::Letter('E'),
        0x0F => PhysicalKey::Letter('R'),
        0x10 => PhysicalKey::Letter('Y'),
        0x11 => PhysicalKey::Letter('T'),
        0x12 => PhysicalKey::Digit('1'),
        0x13 => PhysicalKey::Digit('2'),
        0x14 => PhysicalKey::Digit('3'),
        0x15 => PhysicalKey::Digit('4'),
        0x16 => PhysicalKey::Digit('6'),
        0x17 => PhysicalKey::Digit('5'),
        0x18 => PhysicalKey::Equal,
        0x19 => PhysicalKey::Digit('9'),
        0x1A => PhysicalKey::Digit('7'),
        0x1B => PhysicalKey::Minus,
        0x1C => PhysicalKey::Digit('8'),
        0x1D => PhysicalKey::Digit('0'),
        0x1E => PhysicalKey::RightBracket,
        0x1F => PhysicalKey::Letter('O'),
        0x20 => PhysicalKey::Letter('U'),
        0x21 => PhysicalKey::LeftBracket,
        0x22 => PhysicalKey::Letter('I'),
        0x23 => PhysicalKey::Letter('P'),
        0x24 => PhysicalKey::Return,
        0x25 => PhysicalKey::Letter('L'),
        0x26 => PhysicalKey::Letter('J'),
        0x27 => PhysicalKey::Quote,
        0x28 => PhysicalKey::Letter('K'),
        0x29 => PhysicalKey::Semicolon,
        0x2A => PhysicalKey::Backslash,
        0x2B => PhysicalKey::Comma,
        0x2C => PhysicalKey::Slash,
        0x2D => PhysicalKey::Letter('N'),
        0x2E => PhysicalKey::Letter('M'),
        0x2F => PhysicalKey::Period,
        0x30 => PhysicalKey::Tab,
        0x31 => PhysicalKey::Space,
        0x32 => PhysicalKey::Grave,
        0x33 => PhysicalKey::Delete,
        0x35 => PhysicalKey::Escape,
        0x36 => PhysicalKey::RightCommand,
        0x37 => PhysicalKey::LeftCommand,
        0x38 => PhysicalKey::LeftShift,
        0x3A => PhysicalKey::LeftOption,
        0x3B => PhysicalKey::LeftControl,
        0x3C => PhysicalKey::RightShift,
        0x3D => PhysicalKey::RightOption,
        0x3E => PhysicalKey::RightControl,
        0x3F => PhysicalKey::Fn,
        0x40 => PhysicalKey::Function(17),
        0x4F => PhysicalKey::Function(18),
        0x50 => PhysicalKey::Function(19),
        0x5A => PhysicalKey::Function(20),
        0x60 => PhysicalKey::Function(5),
        0x61 => PhysicalKey::Function(6),
        0x62 => PhysicalKey::Function(7),
        0x63 => PhysicalKey::Function(3),
        0x64 => PhysicalKey::Function(8),
        0x65 => PhysicalKey::Function(9),
        0x67 => PhysicalKey::Function(11),
        0x69 => PhysicalKey::Function(13),
        0x6A => PhysicalKey::Function(16),
        0x6B => PhysicalKey::Function(14),
        0x6D => PhysicalKey::Function(10),
        0x6F => PhysicalKey::Function(12),
        0x71 => PhysicalKey::Function(15),
        0x73 => PhysicalKey::Home,
        0x74 => PhysicalKey::PageUp,
        0x75 => PhysicalKey::ForwardDelete,
        0x76 => PhysicalKey::Function(4),
        0x77 => PhysicalKey::End,
        0x78 => PhysicalKey::Function(2),
        0x79 => PhysicalKey::PageDown,
        0x7A => PhysicalKey::Function(1),
        0x7B => PhysicalKey::ArrowLeft,
        0x7C => PhysicalKey::ArrowRight,
        0x7D => PhysicalKey::ArrowDown,
        0x7E => PhysicalKey::ArrowUp,
        other => PhysicalKey::Other(other),
    }
}

pub(crate) fn physical_to_keycode(key: PhysicalKey) -> Option<CGKeyCode> {
    match key {
        PhysicalKey::Letter('A') => Some(0x00),
        PhysicalKey::Letter('S') => Some(0x01),
        PhysicalKey::Letter('D') => Some(0x02),
        PhysicalKey::Letter('F') => Some(0x03),
        PhysicalKey::Letter('H') => Some(0x04),
        PhysicalKey::Letter('G') => Some(0x05),
        PhysicalKey::Letter('Z') => Some(0x06),
        PhysicalKey::Letter('X') => Some(0x07),
        PhysicalKey::Letter('C') => Some(0x08),
        PhysicalKey::Letter('V') => Some(0x09),
        PhysicalKey::Letter('B') => Some(0x0B),
        PhysicalKey::Letter('Q') => Some(0x0C),
        PhysicalKey::Letter('W') => Some(0x0D),
        PhysicalKey::Letter('E') => Some(0x0E),
        PhysicalKey::Letter('R') => Some(0x0F),
        PhysicalKey::Letter('Y') => Some(0x10),
        PhysicalKey::Letter('T') => Some(0x11),
        PhysicalKey::Digit('1') => Some(0x12),
        PhysicalKey::Digit('2') => Some(0x13),
        PhysicalKey::Digit('3') => Some(0x14),
        PhysicalKey::Digit('4') => Some(0x15),
        PhysicalKey::Digit('6') => Some(0x16),
        PhysicalKey::Digit('5') => Some(0x17),
        PhysicalKey::Equal => Some(0x18),
        PhysicalKey::Digit('9') => Some(0x19),
        PhysicalKey::Digit('7') => Some(0x1A),
        PhysicalKey::Minus => Some(0x1B),
        PhysicalKey::Digit('8') => Some(0x1C),
        PhysicalKey::Digit('0') => Some(0x1D),
        PhysicalKey::RightBracket => Some(0x1E),
        PhysicalKey::Letter('O') => Some(0x1F),
        PhysicalKey::Letter('U') => Some(0x20),
        PhysicalKey::LeftBracket => Some(0x21),
        PhysicalKey::Letter('I') => Some(0x22),
        PhysicalKey::Letter('P') => Some(0x23),
        PhysicalKey::Return => Some(0x24),
        PhysicalKey::Letter('L') => Some(0x25),
        PhysicalKey::Letter('J') => Some(0x26),
        PhysicalKey::Quote => Some(0x27),
        PhysicalKey::Letter('K') => Some(0x28),
        PhysicalKey::Semicolon => Some(0x29),
        PhysicalKey::Backslash => Some(0x2A),
        PhysicalKey::Comma => Some(0x2B),
        PhysicalKey::Slash => Some(0x2C),
        PhysicalKey::Letter('N') => Some(0x2D),
        PhysicalKey::Letter('M') => Some(0x2E),
        PhysicalKey::Period => Some(0x2F),
        PhysicalKey::Tab => Some(0x30),
        PhysicalKey::Space => Some(0x31),
        PhysicalKey::Grave => Some(0x32),
        PhysicalKey::Delete => Some(0x33),
        PhysicalKey::Escape => Some(0x35),
        PhysicalKey::RightCommand => Some(0x36),
        PhysicalKey::LeftCommand => Some(0x37),
        PhysicalKey::LeftShift => Some(0x38),
        PhysicalKey::LeftOption => Some(0x3A),
        PhysicalKey::LeftControl => Some(0x3B),
        PhysicalKey::RightShift => Some(0x3C),
        PhysicalKey::RightOption => Some(0x3D),
        PhysicalKey::RightControl => Some(0x3E),
        PhysicalKey::Fn => Some(0x3F),
        PhysicalKey::Function(17) => Some(0x40),
        PhysicalKey::Function(18) => Some(0x4F),
        PhysicalKey::Function(19) => Some(0x50),
        PhysicalKey::Function(20) => Some(0x5A),
        PhysicalKey::Function(5) => Some(0x60),
        PhysicalKey::Function(6) => Some(0x61),
        PhysicalKey::Function(7) => Some(0x62),
        PhysicalKey::Function(3) => Some(0x63),
        PhysicalKey::Function(8) => Some(0x64),
        PhysicalKey::Function(9) => Some(0x65),
        PhysicalKey::Function(11) => Some(0x67),
        PhysicalKey::Function(13) => Some(0x69),
        PhysicalKey::Function(16) => Some(0x6A),
        PhysicalKey::Function(14) => Some(0x6B),
        PhysicalKey::Function(10) => Some(0x6D),
        PhysicalKey::Function(12) => Some(0x6F),
        PhysicalKey::Function(15) => Some(0x71),
        PhysicalKey::Home => Some(0x73),
        PhysicalKey::PageUp => Some(0x74),
        PhysicalKey::ForwardDelete => Some(0x75),
        PhysicalKey::Function(4) => Some(0x76),
        PhysicalKey::End => Some(0x77),
        PhysicalKey::Function(2) => Some(0x78),
        PhysicalKey::PageDown => Some(0x79),
        PhysicalKey::Function(1) => Some(0x7A),
        PhysicalKey::ArrowLeft => Some(0x7B),
        PhysicalKey::ArrowRight => Some(0x7C),
        PhysicalKey::ArrowDown => Some(0x7D),
        PhysicalKey::ArrowUp => Some(0x7E),
        PhysicalKey::Other(code) => Some(code),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. `physical_to_keycode` disagrees with `keycode_to_physical`, breaking physical key state reconciliation.

    #[test]
    fn keycode_mapping_round_trips_for_all_mapped_keys() {
        for code in 0x00_u16..=0x7F {
            let physical = keycode_to_physical(code);
            assert_eq!(
                physical_to_keycode(physical),
                Some(code),
                "round-trip failed for keycode 0x{code:02X} ({physical:?})"
            );
        }
    }
}
