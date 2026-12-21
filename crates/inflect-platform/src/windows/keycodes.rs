use crate::hotkey::state::{CompiledBinding, PhysicalKey};
use inflect_core::{HotkeyBinding, InflectError, Modifier, Result};

pub const VK_BACK: u32 = 0x08;
pub const VK_TAB: u32 = 0x09;
pub const VK_RETURN: u32 = 0x0D;
pub const VK_SHIFT: u32 = 0x10;
pub const VK_CONTROL: u32 = 0x11;
pub const VK_MENU: u32 = 0x12;
pub const VK_ESCAPE: u32 = 0x1B;
pub const VK_SPACE: u32 = 0x20;
pub const VK_PRIOR: u32 = 0x21;
pub const VK_NEXT: u32 = 0x22;
pub const VK_END: u32 = 0x23;
pub const VK_HOME: u32 = 0x24;
pub const VK_LEFT: u32 = 0x25;
pub const VK_UP: u32 = 0x26;
pub const VK_RIGHT: u32 = 0x27;
pub const VK_DOWN: u32 = 0x28;
pub const VK_DELETE: u32 = 0x2E;
pub const VK_LWIN: u32 = 0x5B;
pub const VK_RWIN: u32 = 0x5C;
pub const VK_F1: u32 = 0x70;
pub const VK_F20: u32 = 0x83;
pub const VK_LSHIFT: u32 = 0xA0;
pub const VK_RSHIFT: u32 = 0xA1;
pub const VK_LCONTROL: u32 = 0xA2;
pub const VK_RCONTROL: u32 = 0xA3;
pub const VK_LMENU: u32 = 0xA4;
pub const VK_RMENU: u32 = 0xA5;
pub const VK_OEM_1: u32 = 0xBA;
pub const VK_OEM_PLUS: u32 = 0xBB;
pub const VK_OEM_COMMA: u32 = 0xBC;
pub const VK_OEM_MINUS: u32 = 0xBD;
pub const VK_OEM_PERIOD: u32 = 0xBE;
pub const VK_OEM_2: u32 = 0xBF;
pub const VK_OEM_3: u32 = 0xC0;
pub const VK_OEM_4: u32 = 0xDB;
pub const VK_OEM_5: u32 = 0xDC;
pub const VK_OEM_6: u32 = 0xDD;
pub const VK_OEM_7: u32 = 0xDE;

pub const SCAN_LSHIFT: u32 = 0x2A;
pub const SCAN_RSHIFT: u32 = 0x36;
pub const SCAN_LCTRL: u32 = 0x1D;
/// Scan code Windows attaches to the synthetic Left Control event generated before Right Alt on
/// AltGr layouts (`0x0200 | 0x1D`).
pub const SCAN_ALTGR_LCTRL: u32 = 0x021D;

pub const LLKHF_EXTENDED: u32 = 0x01;
pub const LLKHF_LOWER_IL_INJECTED: u32 = 0x02;
pub const LLKHF_INJECTED: u32 = 0x10;
pub const LLKHF_ALTDOWN: u32 = 0x20;
pub const LLKHF_UP: u32 = 0x80;

pub const RI_KEY_BREAK: u16 = 0x0001;
pub const RI_KEY_E0: u16 = 0x0002;
pub const RI_KEY_E1: u16 = 0x0004;
pub const KEYBOARD_OVERRUN_MAKE_CODE: u16 = 0x00FF;
pub const VK_MENU_MASK: u16 = 0x00E8;

/// Returns whether `vkey` is a valid hardware keyboard virtual-key code, rejecting
/// mouse buttons, sentinels (`0x00`, `0xFF`), `VK_PACKET` (`0xE7`), `VK_MENU_MASK` (`0xE8`),
/// and documented unassigned or reserved Win32 ranges.
pub fn is_mapped_keyboard_vk(vkey: u16) -> bool {
    matches!(
        vkey,
        0x03
            | 0x08..=0x09
            | 0x0C..=0x0D
            | 0x10..=0x39
            | 0x41..=0x5D
            | 0x5F..=0x87
            | 0x90..=0x96
            | 0xA0..=0xB7
            | 0xBA..=0xC0
            | 0xDB..=0xDF
            | 0xE1..=0xE6
            | 0xE9..=0xFE
    )
}

pub const ALL_WINDOWS_MODIFIER_KEYS: [PhysicalKey; 8] = [
    PhysicalKey::LeftControl,
    PhysicalKey::RightControl,
    PhysicalKey::LeftOption,
    PhysicalKey::RightOption,
    PhysicalKey::LeftShift,
    PhysicalKey::RightShift,
    PhysicalKey::LeftCommand,
    PhysicalKey::RightCommand,
];

/// Common characters produced via AltGr across European, Latin American, and US-International
/// layouts, probed first so AltGr detection returns on the first few lookups.
const PRIORITY_ALTGR_CHARS: &[u16] = &[
    '@' as u16,
    0x20AC, // €
    '[' as u16,
    ']' as u16,
    '{' as u16,
    '}' as u16,
    '\\' as u16,
    '|' as u16,
    '~' as u16,
    '#' as u16,
    'µ' as u16,
    'á' as u16,
    'é' as u16,
    'ó' as u16,
    '£' as u16,
    '§' as u16,
    '°' as u16,
    '¡' as u16,
    '²' as u16,
    'ą' as u16,
    'ł' as u16,
    'ß' as u16,
    0x20B4, // ₴
    0x20B9, // ₹
    0x20BA, // ₺
];

pub fn vk_to_physical(vk_code: u32, scan_code: u32, extended: bool) -> PhysicalKey {
    match vk_code {
        VK_LCONTROL => PhysicalKey::LeftControl,
        VK_RCONTROL => PhysicalKey::RightControl,
        VK_CONTROL => {
            if extended {
                PhysicalKey::RightControl
            } else {
                PhysicalKey::LeftControl
            }
        }
        VK_LMENU => PhysicalKey::LeftOption,
        VK_RMENU => PhysicalKey::RightOption,
        VK_MENU => {
            if extended {
                PhysicalKey::RightOption
            } else {
                PhysicalKey::LeftOption
            }
        }
        VK_LSHIFT => PhysicalKey::LeftShift,
        VK_RSHIFT => PhysicalKey::RightShift,
        VK_SHIFT => {
            if scan_code == SCAN_RSHIFT {
                PhysicalKey::RightShift
            } else {
                PhysicalKey::LeftShift
            }
        }
        VK_LWIN => PhysicalKey::LeftCommand,
        VK_RWIN => PhysicalKey::RightCommand,
        VK_ESCAPE => PhysicalKey::Escape,
        VK_SPACE => PhysicalKey::Space,
        VK_RETURN => PhysicalKey::Return,
        VK_TAB => PhysicalKey::Tab,
        VK_BACK => PhysicalKey::Delete,
        VK_DELETE => PhysicalKey::ForwardDelete,
        0x41..=0x5A => PhysicalKey::Letter(vk_code as u8 as char),
        0x30..=0x39 => PhysicalKey::Digit(vk_code as u8 as char),
        VK_F1..=VK_F20 => PhysicalKey::Function((vk_code - VK_F1 + 1) as u8),
        VK_LEFT => PhysicalKey::ArrowLeft,
        VK_RIGHT => PhysicalKey::ArrowRight,
        VK_UP => PhysicalKey::ArrowUp,
        VK_DOWN => PhysicalKey::ArrowDown,
        VK_HOME => PhysicalKey::Home,
        VK_END => PhysicalKey::End,
        VK_PRIOR => PhysicalKey::PageUp,
        VK_NEXT => PhysicalKey::PageDown,
        VK_OEM_MINUS => PhysicalKey::Minus,
        VK_OEM_PLUS => PhysicalKey::Equal,
        VK_OEM_4 => PhysicalKey::LeftBracket,
        VK_OEM_6 => PhysicalKey::RightBracket,
        VK_OEM_5 => PhysicalKey::Backslash,
        VK_OEM_1 => PhysicalKey::Semicolon,
        VK_OEM_7 => PhysicalKey::Quote,
        VK_OEM_COMMA => PhysicalKey::Comma,
        VK_OEM_PERIOD => PhysicalKey::Period,
        VK_OEM_2 => PhysicalKey::Slash,
        VK_OEM_3 => PhysicalKey::Grave,
        other => PhysicalKey::Other(u16::try_from(other).unwrap_or(u16::MAX)),
    }
}

pub fn physical_to_vk(key: PhysicalKey) -> Option<i32> {
    let vk: u32 = match key {
        PhysicalKey::LeftControl => VK_LCONTROL,
        PhysicalKey::RightControl => VK_RCONTROL,
        PhysicalKey::LeftOption => VK_LMENU,
        PhysicalKey::RightOption => VK_RMENU,
        PhysicalKey::LeftShift => VK_LSHIFT,
        PhysicalKey::RightShift => VK_RSHIFT,
        PhysicalKey::LeftCommand => VK_LWIN,
        PhysicalKey::RightCommand => VK_RWIN,
        PhysicalKey::Fn => return None,
        PhysicalKey::Escape => VK_ESCAPE,
        PhysicalKey::Space => VK_SPACE,
        PhysicalKey::Return => VK_RETURN,
        PhysicalKey::Tab => VK_TAB,
        PhysicalKey::Delete => VK_BACK,
        PhysicalKey::ForwardDelete => VK_DELETE,
        PhysicalKey::Letter(ch) if ch.is_ascii_uppercase() => u32::from(ch as u8),
        PhysicalKey::Digit(ch) if ch.is_ascii_digit() => u32::from(ch as u8),
        PhysicalKey::Function(n) if (1..=20).contains(&n) => VK_F1 + u32::from(n - 1),
        PhysicalKey::ArrowLeft => VK_LEFT,
        PhysicalKey::ArrowRight => VK_RIGHT,
        PhysicalKey::ArrowUp => VK_UP,
        PhysicalKey::ArrowDown => VK_DOWN,
        PhysicalKey::Home => VK_HOME,
        PhysicalKey::End => VK_END,
        PhysicalKey::PageUp => VK_PRIOR,
        PhysicalKey::PageDown => VK_NEXT,
        PhysicalKey::Minus => VK_OEM_MINUS,
        PhysicalKey::Equal => VK_OEM_PLUS,
        PhysicalKey::LeftBracket => VK_OEM_4,
        PhysicalKey::RightBracket => VK_OEM_6,
        PhysicalKey::Backslash => VK_OEM_5,
        PhysicalKey::Semicolon => VK_OEM_1,
        PhysicalKey::Quote => VK_OEM_7,
        PhysicalKey::Comma => VK_OEM_COMMA,
        PhysicalKey::Period => VK_OEM_PERIOD,
        PhysicalKey::Slash => VK_OEM_2,
        PhysicalKey::Grave => VK_OEM_3,
        PhysicalKey::Other(code) if code <= 0xFF => u32::from(code),
        _ => return None,
    };
    Some(vk as i32)
}

pub fn is_altgr_synthetic_lctrl_scan(vk_code: u32, scan_code: u32, extended: bool) -> bool {
    scan_code == SCAN_ALTGR_LCTRL
        && (vk_code == VK_LCONTROL || (vk_code == VK_CONTROL && !extended))
}

pub fn validate_windows_binding(binding: &HotkeyBinding) -> Result<CompiledBinding> {
    let compiled = CompiledBinding::compile(binding)
        .map_err(|err| InflectError::Deliver(format!("invalid hotkey binding: {err}")))?;
    if binding.modifiers.contains(&Modifier::Fn) {
        return Err(InflectError::Deliver(
            "Fn key bindings are not supported on Windows because Windows does not deliver Fn key events"
                .to_owned(),
        ));
    }
    Ok(compiled)
}

/// Decodes a `VkKeyScanExW` return value and reports whether the character requires Ctrl+Alt
/// (AltGr) on that layout. Rejects `-1` (`0xFFFF`, unmapped character), whose high byte `0xFF`
/// would otherwise match the `0x06` shift mask.
pub fn vk_key_scan_indicates_altgr(raw: i16) -> bool {
    if raw == -1 {
        return false;
    }
    let bits = raw as u16;
    let vk = (bits & 0x00FF) as u8;
    let shift = ((bits >> 8) & 0x00FF) as u8;
    vk != 0xFF && shift != 0xFF && (shift & 0x06) == 0x06
}

pub fn layout_has_altgr_with(mut lookup: impl FnMut(u16) -> i16) -> bool {
    for &ch in PRIORITY_ALTGR_CHARS {
        if vk_key_scan_indicates_altgr(lookup(ch)) {
            return true;
        }
    }
    for ch in 0x0021_u16..=0x00FF {
        if vk_key_scan_indicates_altgr(lookup(ch)) {
            return true;
        }
    }
    for ch in 0x0100_u16..=0x017F {
        if vk_key_scan_indicates_altgr(lookup(ch)) {
            return true;
        }
    }
    false
}

/// Checks bit 15 (`0x8000`) of a `GetAsyncKeyState` result, ignoring bit 0 (`0x0001`).
pub fn async_key_state_is_down(state: i16) -> bool {
    ((state as u16) & 0x8000) != 0
}
