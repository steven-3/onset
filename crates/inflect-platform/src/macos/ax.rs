use objc2_application_services::{
    AXError, AXIsProcessTrusted, AXTextMarkerRange, AXUIElement, AXValue, AXValueType,
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFNumber, CFRange, CFRetained, CFString, CFType, Type,
};
use std::ptr::{self, NonNull};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const AX_TIMEOUT_SECS: f32 = 0.12;
const MIN_FOCUS_TIMEOUT_SECS: f32 = 0.02;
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

pub fn copy_range_attribute(element: &AXUIElement, attr: &str) -> Option<CFRange> {
    let value = copy_attribute_value(element, attr)?
        .downcast::<AXValue>()
        .ok()?;
    let mut range = CFRange {
        location: 0,
        length: 0,
    };
    // SAFETY: `range` is a `CFRange`, the type asked for.
    let is_range = unsafe { value.value(AXValueType::CFRange, NonNull::from(&mut range).cast()) };
    is_range.then_some(range)
}

pub fn copy_children(element: &AXUIElement) -> Vec<CFRetained<AXUIElement>> {
    copy_elements(element, "AXChildren")
}

/// The elements that `attr` lists, or none.
pub fn copy_elements(element: &AXUIElement, attr: &str) -> Vec<CFRetained<AXUIElement>> {
    let Some(value) = copy_attribute_value(element, attr) else {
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

/// The process that has the keyboard, and its focused element when it tells: asked of the system,
/// because a floating panel can have the keyboard without its app being the one in front.
pub fn keyboard_focus(at_most: Duration) -> (Option<libc::pid_t>, Option<CFRetained<AXUIElement>>) {
    if !is_accessibility_trusted() {
        return (None, None);
    }
    // Zero would mean the system's own wait, which is seconds.
    let wait = at_most
        .as_secs_f32()
        .clamp(MIN_FOCUS_TIMEOUT_SECS, AX_TIMEOUT_SECS);
    // SAFETY: Standard AX system-wide handle.
    let system = unsafe { AXUIElement::new_system_wide() };
    set_messaging_timeout(&system, wait);
    if let Some(element) = copy_element_attribute(&system, "AXFocusedUIElement") {
        set_messaging_timeout(&element, wait);
        return (element_pid(&element), Some(element));
    }
    let app = copy_element_attribute(&system, "AXFocusedApplication");
    (app.and_then(|app| element_pid(&app)), None)
}

pub fn is_element_secure(element: &AXUIElement) -> bool {
    let subrole = copy_string_attribute(element, "AXSubrole");
    if subrole.as_deref() == Some("AXSecureTextField") {
        return true;
    }
    let role = copy_string_attribute(element, "AXRole");
    role.as_deref() == Some("AXSecureTextField")
}

/// The character right before the cursor in `element`. `None` when nothing is there on that line,
/// when text is selected, or when the app has not told within `budget`. Reads at most two UTF-16
/// units of the user's text, the most one character takes. The caller has made sure that the field
/// takes no secret text.
pub fn char_before_cursor(element: &AXUIElement, budget: Duration) -> Option<char> {
    let deadline = Instant::now() + budget;
    // Zero would mean the system's own wait, which is seconds.
    let may_wait = || {
        let left = deadline.saturating_duration_since(Instant::now());
        (!left.is_zero()).then(|| set_messaging_timeout(element, left.as_secs_f32()))
    };

    may_wait()?;
    let selected = copy_attribute_value(element, "AXSelectedTextRange")?
        .downcast::<AXValue>()
        .ok()?;
    let mut cursor = CFRange {
        location: 0,
        length: 0,
    };
    // SAFETY: `cursor` is a `CFRange`, the type asked for.
    let is_range =
        unsafe { selected.value(AXValueType::CFRange, NonNull::from(&mut cursor).cast()) };
    if !is_range || cursor.length != 0 || cursor.location <= 0 {
        return None;
    }

    may_wait()?;
    let length = cursor.location.min(2);
    let mut before = CFRange {
        location: cursor.location - length,
        length,
    };
    // SAFETY: `before` is a `CFRange`, the type named.
    let before = unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&mut before).cast()) }?;
    let last = copy_parameterized_string(element, "AXStringForRange", &before)?
        .chars()
        .last()?;

    // At the start of a paragraph Chromium's range can point at the end of an earlier one. Its text
    // markers tell the start of the line. Fields that have none count their characters right.
    may_wait()?;
    let selected = copy_attribute_value(element, "AXSelectedTextMarkerRange")
        .and_then(|value| value.downcast::<AXTextMarkerRange>().ok());
    // Out of time is not the same as having none.
    may_wait()?;
    let Some(selected) = selected else {
        return Some(last);
    };
    // SAFETY: `selected` is a valid marker range.
    let cursor = unsafe { selected.start_marker() };
    let line = copy_parameterized_value(element, "AXLineTextMarkerRangeForTextMarker", &cursor)?
        .downcast::<AXTextMarkerRange>()
        .ok()?;
    // SAFETY: Both markers come from the same element.
    let on_line = unsafe { AXTextMarkerRange::new(None, &line.start_marker(), &cursor) };
    may_wait()?;
    let length = copy_parameterized_value(element, "AXLengthForTextMarkerRange", &on_line)?
        .downcast::<CFNumber>()
        .ok()?
        .as_i32()?;
    (length > 0).then_some(last)
}

pub(super) fn copy_parameterized_value(
    element: &AXUIElement,
    attr: &str,
    parameter: &CFType,
) -> Option<CFRetained<CFType>> {
    let key = CFString::from_str(attr);
    let mut raw: *const CFType = ptr::null();
    let out = NonNull::from(&mut raw);
    // SAFETY: `out` points to initialized stack storage; on success CoreFoundation transfers a +1 ref.
    let err = unsafe { element.copy_parameterized_attribute_value(&key, parameter, out) };
    if err != AXError::Success {
        return None;
    }
    let non_null = NonNull::new(raw.cast_mut())?;
    // SAFETY: Copy rule grants ownership of one retain count.
    Some(unsafe { CFRetained::from_raw(non_null) })
}

pub(super) fn copy_parameterized_string(
    element: &AXUIElement,
    attr: &str,
    parameter: &CFType,
) -> Option<String> {
    let value = copy_parameterized_value(element, attr, parameter)?;
    Some(value.downcast::<CFString>().ok()?.to_string())
}

/// The window around `focused`, or else the app's focused window, with its title. An app that takes
/// longer than a moment for a question has none.
pub fn focused_window(
    pid: libc::pid_t,
    focused: Option<&AXUIElement>,
) -> Option<(CFRetained<AXUIElement>, Option<String>)> {
    if !is_accessibility_trusted() {
        return None;
    }
    let titled = |window: CFRetained<AXUIElement>| {
        set_messaging_timeout(&window, AX_TIMEOUT_SECS);
        let title = copy_string_attribute(&window, "AXTitle").filter(|title| !title.is_empty());
        (window, title)
    };
    let around = focused
        .and_then(|element| copy_element_attribute(element, "AXWindow"))
        .map(titled);
    if let Some((_, Some(_))) = around {
        return around;
    }
    // SAFETY: Valid pid.
    let app = unsafe { AXUIElement::new_application(pid) };
    set_messaging_timeout(&app, AX_TIMEOUT_SECS);
    copy_element_attribute(&app, "AXFocusedWindow")
        .map(titled)
        .or(around)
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
