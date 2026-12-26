//! What the keys type on the keyboard layout in use. An app looks at the letter of a shortcut and
//! not at the place of its key, so on Dvorak the key that is V elsewhere is Command-K. Onset's own
//! shortcut is the place of a key, by its name on a US keyboard.

use crate::hotkey::state::PhysicalKey;
use crate::macos::keycodes::{keycode_to_physical, physical_to_keycode};
use objc2_core_foundation::{CFData, CFString};
use objc2_core_graphics::CGKeyCode;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

/// The key of a US keyboard, for a layout that types no v at all.
const US_V: CGKeyCode = 0x09;
/// Long enough for an app that is drawing. A program without a main loop never answers.
const ANSWER_WITHIN: Duration = Duration::from_millis(100);
const LETTER_KEYS: std::ops::Range<CGKeyCode> = 0..0x33;

const KEY_DOWN: u16 = 0;
/// `cmdKey >> 8`, the way `UCKeyTranslate` wants modifiers.
const COMMAND: u32 = 1;
const NO_DEAD_KEYS: u32 = 1;

#[repr(C)]
struct InputSource(c_void);
#[repr(C)]
struct Queue(c_void);

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: &'static CFString;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *mut InputSource;
    fn TISGetInputSourceProperty(source: *mut InputSource, key: &CFString) -> *const CFData;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const u8,
        key: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        capacity: usize,
        length: *mut usize,
        text: *mut u16,
    ) -> i32;
    fn CFRelease(object: *const c_void);
    static _dispatch_main_q: Queue;
    fn dispatch_async_f(queue: &Queue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

/// The key that is Command-V now. Asked on the main thread, the only one macOS answers on.
pub fn paste_key() -> CGKeyCode {
    // SAFETY: takes nothing and only reads which thread this is.
    if unsafe { libc::pthread_main_np() } == 1 {
        return current_paste_key();
    }
    let (send, answer) = mpsc::sync_channel::<CGKeyCode>(1);
    let context = Box::into_raw(Box::new(send)).cast();
    // SAFETY: `answer_on_main` takes back the box, once.
    unsafe { dispatch_async_f(&_dispatch_main_q, context, answer_on_main) };
    answer.recv_timeout(ANSWER_WITHIN).unwrap_or(US_V)
}

extern "C" fn answer_on_main(context: *mut c_void) {
    // SAFETY: the box `paste_key` made for this one call.
    let send = unsafe { Box::from_raw(context.cast::<mpsc::SyncSender<CGKeyCode>>()) };
    let _ = send.send(current_paste_key());
}

fn current_paste_key() -> CGKeyCode {
    with_layout(|layout| key_for(layout, 'v')).unwrap_or(US_V)
}

/// The name a shortcut has for the key macOS numbers so.
pub fn key_name(code: CGKeyCode) -> Option<String> {
    keycode_to_physical(code).binding_key()
}

/// What stands on the key a shortcut calls `name`, on the main thread. Nothing for a key that types
/// no character, such as an arrow.
pub fn label(name: &str) -> Option<String> {
    let key = PhysicalKey::from_binding_key(name)?;
    // SAFETY: takes nothing and only reads which thread this is.
    if key == PhysicalKey::Space || unsafe { libc::pthread_main_np() } != 1 {
        return None;
    }
    let code = physical_to_keycode(key).filter(|code| LETTER_KEYS.contains(code))?;
    let typed = with_layout(|layout| typed(layout, code, 0))?;
    (!typed.is_control() && !typed.is_whitespace()).then(|| typed.to_uppercase().collect())
}

fn with_layout<T>(read: impl FnOnce(&CFData) -> Option<T>) -> Option<T> {
    // SAFETY: on the main thread. The source is released after the last use of its layout, which it
    // owns.
    unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return None;
        }
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let found = NonNull::new(data.cast_mut()).and_then(|data| read(data.as_ref()));
        CFRelease(source.cast());
        found
    }
}

/// The key that types `letter` while Command is down. Some layouts change with Command, such as
/// "Dvorak - QWERTY ⌘", and those for other alphabets have Latin letters there.
fn key_for(layout: &CFData, letter: char) -> Option<CGKeyCode> {
    LETTER_KEYS
        .into_iter()
        .find(|&key| typed(layout, key, COMMAND) == Some(letter))
}

fn typed(layout: &CFData, key: CGKeyCode, modifiers: u32) -> Option<char> {
    let (mut dead_keys, mut length, mut text) = (0, 0, [0_u16; 4]);
    // SAFETY: `layout` is a whole 'uchr' resource, and the lengths are those of `text`.
    let status = unsafe {
        UCKeyTranslate(
            layout.byte_ptr(),
            key,
            KEY_DOWN,
            modifiers,
            u32::from(LMGetKbdType()),
            NO_DEAD_KEYS,
            &mut dead_keys,
            text.len(),
            &mut length,
            text.as_mut_ptr(),
        )
    };
    (status == 0 && length == 1)
        .then(|| char::from_u32(u32::from(text[0])))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_foundation::{CFArray, CFDictionary, CFRetained};

    unsafe extern "C" {
        static kTISPropertyInputSourceID: &'static CFString;
        fn TISCreateInputSourceList(
            filter: *const CFDictionary,
            all: bool,
        ) -> Option<NonNull<CFArray>>;
    }

    #[test]
    fn a_recorded_key_has_the_name_the_listener_knows_it_by() {
        for (code, name) in [
            (0x09, "V"),
            (0x12, "1"),
            (0x31, "Space"),
            (0x60, "F5"),
            (0x7B, "Left"),
            (0x2F, "Period"),
        ] {
            assert_eq!(key_name(code).as_deref(), Some(name));
        }
        for code in 0..0x80 {
            if let Some(name) = key_name(code) {
                let key = keycode_to_physical(code);
                assert_eq!(PhysicalKey::from_binding_key(&name), Some(key), "{name}");
            }
        }
    }

    /// Finds V on layouts that come with macOS, without choosing any of them.
    #[test]
    fn command_v_is_the_key_that_types_v() {
        // SAFETY: the list holds input sources, and each layout is used while the list is alive.
        unsafe {
            let id = |source| {
                TISGetInputSourceProperty(source, kTISPropertyInputSourceID)
                    .cast::<CFString>()
                    .as_ref()
                    .map(ToString::to_string)
            };
            let all =
                CFRetained::from_raw(TISCreateInputSourceList(std::ptr::null(), true).unwrap());
            for (name, key) in [
                ("US", 0x09),
                ("Dvorak", 0x2F),
                ("DVORAK-QWERTYCMD", 0x09),
                ("French", 0x09),
                ("Russian", 0x09),
            ] {
                let wanted = format!("com.apple.keylayout.{name}");
                let source = (0..all.count())
                    .map(|at| all.value_at_index(at).cast_mut().cast::<InputSource>())
                    .find(|&source| id(source).as_deref() == Some(&wanted))
                    .unwrap_or_else(|| panic!("no layout {name}"));
                let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
                assert_eq!(key_for(&*data, 'v'), Some(key), "{name}");
                if name == "Dvorak" {
                    assert_eq!(typed(&*data, 0x09, 0), Some('k'), "what stands on the key");
                }
            }
        }
    }
}
