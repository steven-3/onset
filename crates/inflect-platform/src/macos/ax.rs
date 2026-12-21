use objc2_application_services::{AXError, AXIsProcessTrusted, AXUIElement};
use objc2_core_foundation::{CFArray, CFBoolean, CFNumber, CFRetained, CFString, CFType, Type};
use std::ptr::{self, NonNull};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const AX_TIMEOUT_SECS: f32 = 0.12;
const MENU_SEARCH_BUDGET: Duration = Duration::from_millis(180);

static SECURE_INPUT_LOCK: Mutex<()> = Mutex::new(());

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

pub fn is_secure_event_input_enabled() -> bool {
    let _guard = SECURE_INPUT_LOCK
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    // SAFETY: Carbon HIToolbox function with no pointer arguments; serialized by `SECURE_INPUT_LOCK`.
    unsafe { IsSecureEventInputEnabled() != 0 }
}

pub fn is_accessibility_trusted() -> bool {
    // SAFETY: `AXIsProcessTrusted` has no preconditions and never prompts.
    unsafe { AXIsProcessTrusted() }
}

pub fn copy_attribute_value(element: &AXUIElement, attr: &str) -> Option<CFRetained<CFType>> {
    let key = CFString::from_str(attr);
    let mut raw: *const CFType = ptr::null();
    let out = NonNull::from(&mut raw);
    // SAFETY: `out` points to initialized stack storage; on success CoreFoundation transfers a +1 ref.
    let err = unsafe { element.copy_attribute_value(&key, out) };
    if err != AXError::Success {
        return None;
    }
    let non_null = NonNull::new(raw as *mut CFType)?;
    // SAFETY: Copy rule grants ownership of one retain count.
    Some(unsafe { CFRetained::from_raw(non_null) })
}

pub fn copy_string_attribute(element: &AXUIElement, attr: &str) -> Option<String> {
    let value = copy_attribute_value(element, attr)?;
    let cf_str = value.downcast::<CFString>().ok()?;
    Some(cf_str.to_string())
}

pub fn copy_bool_attribute(element: &AXUIElement, attr: &str) -> Option<bool> {
    let value = copy_attribute_value(element, attr)?;
    let cf_bool = value.downcast::<CFBoolean>().ok()?;
    Some(cf_bool.value())
}

pub fn copy_i32_attribute(element: &AXUIElement, attr: &str) -> Option<i32> {
    let value = copy_attribute_value(element, attr)?;
    let cf_num = value.downcast::<CFNumber>().ok()?;
    cf_num.as_i32()
}

pub fn copy_element_attribute(
    element: &AXUIElement,
    attr: &str,
) -> Option<CFRetained<AXUIElement>> {
    let value = copy_attribute_value(element, attr)?;
    value.downcast::<AXUIElement>().ok()
}

pub fn copy_children(element: &AXUIElement) -> Vec<CFRetained<AXUIElement>> {
    let Some(value) = copy_attribute_value(element, "AXChildren") else {
        return Vec::new();
    };
    let Ok(array) = value.downcast::<CFArray>() else {
        return Vec::new();
    };
    let count = array.len();
    let mut out = Vec::with_capacity(count);
    for idx in 0..count {
        // SAFETY: `idx < array.len()` and `CFArray` stores CFType pointers.
        let ptr = unsafe { array.value_at_index(idx as isize) } as *const CFType;
        if ptr.is_null() {
            continue;
        }
        // SAFETY: `ptr` is valid for the lifetime of `array`; retaining creates an owned reference.
        let elem_ref = unsafe { &*ptr };
        if let Some(ax_el) = elem_ref.downcast_ref::<AXUIElement>() {
            out.push(ax_el.retain());
        }
    }
    out
}

pub fn is_attribute_settable(element: &AXUIElement, attr: &str) -> bool {
    let key = CFString::from_str(attr);
    let mut settable: u8 = 0;
    let out = NonNull::from(&mut settable);
    // SAFETY: `out` points to stack storage of `Boolean` (`u8`).
    let err = unsafe { element.is_attribute_settable(&key, out) };
    err == AXError::Success && settable != 0
}

pub fn set_selected_text(element: &AXUIElement, text: &str) -> AXError {
    let key = CFString::from_str("AXSelectedText");
    let value = CFString::from_str(text);
    // SAFETY: Both `key` and `value` are valid `CFString`s.
    unsafe { element.set_attribute_value(&key, value.as_ref()) }
}

pub fn set_messaging_timeout(element: &AXUIElement, timeout_secs: f32) {
    // SAFETY: `element` is a valid `AXUIElement`.
    let _ = unsafe { element.set_messaging_timeout(timeout_secs) };
}

pub fn element_pid(element: &AXUIElement) -> Option<libc::pid_t> {
    let mut pid: libc::pid_t = 0;
    let out = NonNull::from(&mut pid);
    // SAFETY: `out` points to valid `pid_t` storage.
    let err = unsafe { element.pid(out) };
    (err == AXError::Success).then_some(pid)
}

pub fn focused_element_for_app(
    pid: libc::pid_t,
    is_electron: bool,
) -> Option<CFRetained<AXUIElement>> {
    if !is_accessibility_trusted() {
        return None;
    }

    // SAFETY: Valid pid and standard AX constructor.
    let app = unsafe { AXUIElement::new_application(pid) };
    set_messaging_timeout(&app, AX_TIMEOUT_SECS);

    let mut focused = query_focused(&app, pid);
    let needs_electron_opt_in = is_electron
        && focused.as_ref().is_none_or(|el| {
            !is_element_secure(el) && !is_attribute_settable(el, "AXSelectedText")
        });

    if needs_electron_opt_in {
        let key = CFString::from_str("AXManualAccessibility");
        let enabled = CFBoolean::new(true);
        // SAFETY: Electron apps honor `AXManualAccessibility = true` to expose DOM focus.
        let err = unsafe { app.set_attribute_value(&key, enabled.as_ref()) };
        if err == AXError::Success {
            focused = query_focused(&app, pid);
        }
    }

    focused
}

fn query_focused(app: &AXUIElement, pid: libc::pid_t) -> Option<CFRetained<AXUIElement>> {
    // SAFETY: Standard AX system-wide handle.
    let system = unsafe { AXUIElement::new_system_wide() };
    set_messaging_timeout(&system, AX_TIMEOUT_SECS);

    for root in [&*system, app] {
        let Some(candidate) = copy_element_attribute(root, "AXFocusedUIElement") else {
            continue;
        };
        if element_pid(&candidate) == Some(pid) {
            set_messaging_timeout(&candidate, AX_TIMEOUT_SECS);
            return Some(candidate);
        }
    }
    None
}

pub fn is_element_secure(element: &AXUIElement) -> bool {
    let subrole = copy_string_attribute(element, "AXSubrole");
    if subrole.as_deref() == Some("AXSecureTextField") {
        return true;
    }
    let role = copy_string_attribute(element, "AXRole");
    role.as_deref() == Some("AXSecureTextField")
}

pub fn focused_window_title(pid: libc::pid_t, focused: Option<&AXUIElement>) -> Option<String> {
    if !is_accessibility_trusted() {
        return None;
    }
    if let Some(el) = focused
        && let Some(window) = copy_element_attribute(el, "AXWindow")
        && let Some(title) = copy_string_attribute(&window, "AXTitle")
        && !title.is_empty()
    {
        return Some(title);
    }
    // SAFETY: Valid pid.
    let app = unsafe { AXUIElement::new_application(pid) };
    set_messaging_timeout(&app, AX_TIMEOUT_SECS);
    let window = copy_element_attribute(&app, "AXFocusedWindow")?;
    let title = copy_string_attribute(&window, "AXTitle")?;
    (!title.is_empty()).then_some(title)
}

pub fn find_paste_menu_item(pid: libc::pid_t) -> Option<CFRetained<AXUIElement>> {
    if !is_accessibility_trusted() {
        return None;
    }
    // SAFETY: Valid pid.
    let app = unsafe { AXUIElement::new_application(pid) };
    set_messaging_timeout(&app, 0.15);
    let menu_bar = copy_element_attribute(&app, "AXMenuBar")?;
    let deadline = Instant::now() + MENU_SEARCH_BUDGET;
    let top_items = copy_children(&menu_bar);

    // Standard macOS menu bar order puts Edit at index 3 (Apple, App, File, Edit).
    let mut indices: Vec<usize> = (0..top_items.len()).collect();
    indices.sort_by_key(|&idx| idx.abs_diff(3));

    for idx in indices {
        if Instant::now() >= deadline {
            break;
        }
        let Some(submenu) = copy_children(&top_items[idx]).into_iter().next() else {
            continue;
        };
        for item in copy_children(&submenu) {
            if Instant::now() >= deadline {
                return None;
            }
            let cmd_char =
                copy_string_attribute(&item, "AXMenuItemCmdChar").map(|s| s.to_ascii_lowercase());
            let matches_key = cmd_char.as_deref() == Some("v")
                || (cmd_char.as_deref().is_none_or(str::is_empty)
                    && copy_string_attribute(&item, "AXTitle").as_deref() == Some("Paste"));
            if !matches_key {
                continue;
            }
            let modifiers = copy_i32_attribute(&item, "AXMenuItemCmdModifiers").unwrap_or(0);
            let enabled = copy_bool_attribute(&item, "AXEnabled").unwrap_or(true);
            if modifiers == 0 && enabled {
                return Some(item);
            }
        }
    }
    None
}

pub fn press_element(element: &AXUIElement) -> AXError {
    set_messaging_timeout(element, 0.6);
    let action = CFString::from_str("AXPress");
    // SAFETY: `element` and `action` are valid CF objects.
    unsafe { element.perform_action(&action) }
}
