//! What the window in front shows, for the names a dictation may be about.
//!
//! The walk starts at the focused field and goes outwards: first what stands beside it, then what
//! stands beside its parent, up to the window. So the text nearest to the cursor comes first, and
//! a limit on time or size costs only what is far away. Parts that are not visible are left out
//! with everything in them.
//!
//! Nothing is read while the focused field takes secret text (`secure_input`, the same answer that
//! keeps a dictation from being pasted there, a doubt included), in a password manager or in a
//! private browser window. A browser that does not say which of its windows are private is not
//! read at all. A password field anywhere else in the window is left out.

use crate::macos::{ax, browser_tree, front_app};
use inflect_core::ScreenText;
use objc2_application_services::{
    AXCopyMultipleAttributeOptions, AXError, AXUIElement, AXValue, AXValueType,
};
use objc2_core_foundation::{
    CFArray, CFRange, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize, Type,
};
use std::ptr::{self, NonNull};
use std::time::{Duration, Instant};

/// The most characters taken from the window, and from one piece of it.
const MAX_CHARS: usize = 12_000;
const MAX_PIECE: usize = 2_000;
/// The most elements asked. A page of mail has a few hundred.
const MAX_ELEMENTS: usize = 1_500;
/// So many hidden children in a row after a visible one, and the rest is out of view as well.
const HIDDEN_IN_A_ROW: usize = 6;
const MAX_DEPTH: usize = 60;
/// The most one question may take. An app that is busy gets none after a few of those.
const QUESTION_SECS: f32 = 0.05;
/// How much of the field is taken on each side of the cursor.
const BEFORE_CURSOR: usize = 600;
const AFTER_CURSOR: usize = 200;

/// Apps that show passwords, by the start of their bundle id.
const PASSWORD_MANAGERS: &[&str] = &[
    "com.1password.",
    "com.agilebits.",
    "com.apple.keychainaccess",
    "com.apple.Passwords",
    "com.authy.",
    "com.bitwarden.",
    "com.callpod.keeper",
    "com.dashlane.",
    "com.enpass.",
    "com.hicknhacksoftware.MacPass",
    "com.keepassium.",
    "com.keepersecurity.",
    "com.lastpass.",
    "com.markmcguill.strongbox",
    "com.nordpass.",
    "com.nordvpn.nordpass",
    "com.outercorner.Secrets",
    "com.roboform.",
    "com.sinew.enpass",
    "in.sinew.enpass",
    "me.proton.pass",
    "org.keepassxc.",
];

pub fn read(budget: Duration) -> Option<ScreenText> {
    if !ax::is_accessibility_trusted() {
        return None;
    }
    let info = front_app::frontmost_app_info()?;
    // An app without an id may be anything, a password manager too.
    let bundle = info.bundle_id.as_deref()?;
    if is_password_manager(bundle, &info.app_name) {
        return None;
    }
    let (secret, focused) = front_app::focused_field(&info, false);
    if secret.is_some() {
        return None;
    }
    let deadline = Instant::now() + budget;
    // SAFETY: Valid pid and standard AX constructor.
    let app = unsafe { AXUIElement::new_application(info.pid) };
    ax::set_messaging_timeout(&app, QUESTION_SECS);
    let window = focused
        .as_deref()
        .and_then(|el| ax::copy_element_attribute(el, "AXWindow"))
        .or_else(|| ax::copy_element_attribute(&app, "AXFocusedWindow"))?;
    ax::set_messaging_timeout(&window, QUESTION_SECS);
    let title = ax::copy_string_attribute(&window, "AXTitle").filter(|t| !t.is_empty());
    match browser_tree::Browser::of_app(bundle, info.is_electron) {
        Some(browser) if !browser.is_public(title.as_deref()) => return None,
        Some(browser) => browser.ask_for_tree(&app, info.pid),
        None => {}
    }
    let mut text = read_window(&window, focused.as_deref(), deadline);
    // The user can have gone to a password field or to another app meanwhile.
    if front_app::frontmost_pid() != Some(info.pid)
        || front_app::focused_field(&info, true).0.is_some()
    {
        return None;
    }
    text.app_name = info.app_name;
    text.window_title = title;
    Some(text)
}

/// By its id, and any app that says so in its id or its name.
fn is_password_manager(bundle: &str, name: &str) -> bool {
    let (bundle, name) = (bundle.to_ascii_lowercase(), name.to_ascii_lowercase());
    PASSWORD_MANAGERS
        .iter()
        .any(|start| bundle.starts_with(&start.to_ascii_lowercase()))
        || ["password", "passwort", "keepass", "keychain", "vaultwarden"]
            .iter()
            .any(|word| bundle.contains(word) || name.contains(word))
}

/// Reads `window` outwards from `focused`, or from its first child when nothing has the focus.
/// `read` decides whether the window may be read. This does not.
pub fn read_window(
    window: &AXUIElement,
    focused: Option<&AXUIElement>,
    deadline: Instant,
) -> ScreenText {
    let mut text = ScreenText::default();
    if let Some(field) = focused {
        (text.before_cursor, text.after_cursor) = around_cursor(field);
    }
    let mut walk = Walk::new(deadline);
    let clip = frame_of(window);
    let Some(focused) = focused else {
        walk.visit(window, clip, Order::Down, 0);
        text.pieces = walk.pieces;
        return text;
    };
    walk.visit(focused, clip, Order::Down, 0);
    let mut inner = focused.retain();
    for _ in 0..MAX_DEPTH {
        if walk.is_over() || *inner == *window {
            break;
        }
        let Some(outer) = ax::copy_element_attribute(&inner, "AXParent") else {
            break;
        };
        ax::set_messaging_timeout(&outer, QUESTION_SECS);
        let role = ax::copy_string_attribute(&outer, "AXRole").unwrap_or_default();
        if role == "AXApplication" {
            break;
        }
        let children = visible_children(&outer, &role);
        let from = children.iter().position(|c| **c == *inner);
        for (child, order) in nearest_first(&children, from) {
            walk.visit(child, clip, order, 0);
        }
        inner = outer;
    }
    text.pieces = walk.pieces;
    text
}

/// Which end of an element is nearest to the cursor.
#[derive(Clone, Copy)]
enum Order {
    Down,
    /// It stands before the field, so its last child is the nearest: the newest message of a chat.
    Up,
}

/// The children without the one at `from`, by how near they are to it: the one before it, the one
/// after it, and so on outwards.
fn nearest_first(
    children: &[CFRetained<AXUIElement>],
    from: Option<usize>,
) -> impl Iterator<Item = (&CFRetained<AXUIElement>, Order)> {
    let middle = from.unwrap_or(0);
    let mut order: Vec<usize> = (0..children.len()).filter(|&i| Some(i) != from).collect();
    order.sort_by_key(|&i| (i.abs_diff(middle), i > middle));
    order.into_iter().map(move |i| {
        let order = if i < middle { Order::Up } else { Order::Down };
        (&children[i], order)
    })
}

struct Walk {
    deadline: Instant,
    asked: usize,
    chars: usize,
    pieces: Vec<String>,
}

impl Walk {
    fn new(deadline: Instant) -> Self {
        Self {
            deadline,
            asked: 0,
            chars: 0,
            pieces: Vec::new(),
        }
    }

    fn is_over(&self) -> bool {
        self.asked >= MAX_ELEMENTS || self.chars >= MAX_CHARS || Instant::now() >= self.deadline
    }

    fn take(&mut self, text: &str) {
        let text = text.trim();
        // One letter or an icon says nothing.
        if text.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
            return;
        }
        // Links and buttons repeat the text inside them.
        if self.pieces.last().is_some_and(|last| last == text) {
            return;
        }
        let room = MAX_PIECE.min(MAX_CHARS - self.chars.min(MAX_CHARS));
        let text: String = text.chars().take(room).collect();
        self.chars += text.chars().count();
        self.pieces.push(text);
    }

    /// Reads `element` and what is in it. `false` when it is out of view.
    fn visit(
        &mut self,
        element: &AXUIElement,
        clip: Option<CGRect>,
        order: Order,
        depth: usize,
    ) -> bool {
        if depth > MAX_DEPTH || self.is_over() {
            return true;
        }
        self.asked += 1;
        ax::set_messaging_timeout(element, QUESTION_SECS);
        let Some(about) = About::of(element) else {
            return true;
        };
        if about.is_secret() || is_never_text(&about.role) {
            return true;
        }
        let mut clip = clip;
        if let (Some(frame), Some(shown)) = (about.frame, clip) {
            let (width, height) = (frame.size.width, frame.size.height);
            // Containers without a size of their own still have visible children. Chromium leaves
            // what is scrolled out of view one point high, at the edge of what is visible.
            if width > 1.0 || height > 1.0 {
                let both = overlap(frame, shown).filter(|_| width > 1.0 && height > 1.0);
                let Some(both) = both else {
                    return false;
                };
                if matches!(about.role.as_str(), "AXScrollArea" | "AXWebArea") {
                    clip = Some(both);
                }
            }
        }
        match about.role.as_str() {
            "AXTextArea" | "AXTextField" | "AXComboBox" => {
                if let Some(text) = visible_text(element) {
                    self.take(&text);
                }
                return true;
            }
            "AXStaticText" => {
                let value = ax::copy_string_attribute(element, "AXValue");
                if let Some(text) = value.or(about.title) {
                    self.take(&text);
                }
                return true;
            }
            _ => {}
        }
        let before = self.pieces.len();
        let mut children = visible_children(element, &about.role);
        if matches!(order, Order::Up) {
            children.reverse();
        }
        let (mut seen, mut hidden) = (false, 0);
        for child in &children {
            if self.visit(child, clip, order, depth + 1) {
                (seen, hidden) = (true, 0);
            } else {
                hidden += 1;
            }
            if self.is_over() || (seen && hidden >= HIDDEN_IN_A_ROW) {
                break;
            }
        }
        // Buttons and tabs without text in them have it as their name.
        if self.pieces.len() == before
            && let Some(title) = about.title.filter(|t| t.chars().count() < 200)
        {
            self.take(&title);
        }
        true
    }
}

fn is_never_text(role: &str) -> bool {
    matches!(
        role,
        "AXMenuBar" | "AXMenu" | "AXScrollBar" | "AXSplitter" | "AXValueIndicator" | "AXGrowArea"
    )
}

/// What one question tells about an element.
struct About {
    role: String,
    subrole: Option<String>,
    title: Option<String>,
    frame: Option<CGRect>,
}

impl About {
    fn of(element: &AXUIElement) -> Option<Self> {
        let names = [
            "AXRole",
            "AXSubrole",
            "AXTitle",
            "AXDescription",
            "AXPosition",
            "AXSize",
        ]
        .map(CFString::from_static_str);
        let names = CFArray::from_retained_objects(&names);
        let mut raw: *const CFArray = ptr::null();
        // SAFETY: `names` holds strings, and `raw` is initialized storage for one pointer.
        let err = unsafe {
            element.copy_multiple_attribute_values(
                names.as_opaque(),
                AXCopyMultipleAttributeOptions(0),
                NonNull::from(&mut raw),
            )
        };
        if err != AXError::Success {
            return None;
        }
        // SAFETY: Copy rule grants ownership of one retain count.
        let values = unsafe { CFRetained::from_raw(NonNull::new(raw.cast_mut())?) };
        let value = |at: usize| -> Option<CFRetained<CFType>> {
            if at >= values.len() {
                return None;
            }
            // SAFETY: `at` is inside the array, which holds CFType pointers. What an element does
            // not have comes back as an error value, which no cast below accepts.
            let value = unsafe { values.value_at_index(at as isize) }.cast::<CFType>();
            (!value.is_null()).then(|| unsafe { &*value }.retain())
        };
        let string = |at: usize| -> Option<String> {
            let text = value(at)?.downcast::<CFString>().ok()?.to_string();
            (!text.trim().is_empty()).then_some(text)
        };
        let mut origin = CGPoint::default();
        let mut size = CGSize::default();
        let placed = [
            (4, AXValueType::CGPoint, NonNull::from(&mut origin).cast()),
            (5, AXValueType::CGSize, NonNull::from(&mut size).cast()),
        ]
        .into_iter()
        .all(|(at, kind, out)| {
            value(at)
                .and_then(|v| v.downcast::<AXValue>().ok())
                // SAFETY: `out` points to a value of the type `kind` names.
                .is_some_and(|v| unsafe { v.value(kind, out) })
        });
        Some(Self {
            role: string(0)?,
            subrole: string(1),
            title: string(2).or_else(|| string(3)),
            frame: placed.then_some(CGRect { origin, size }),
        })
    }

    fn is_secret(&self) -> bool {
        self.role == "AXSecureTextField" || self.subrole.as_deref() == Some("AXSecureTextField")
    }
}

fn frame_of(element: &AXUIElement) -> Option<CGRect> {
    About::of(element)?.frame
}

fn overlap(a: CGRect, b: CGRect) -> Option<CGRect> {
    let left = a.origin.x.max(b.origin.x);
    let top = a.origin.y.max(b.origin.y);
    let right = (a.origin.x + a.size.width).min(b.origin.x + b.size.width);
    let bottom = (a.origin.y + a.size.height).min(b.origin.y + b.size.height);
    (right > left && bottom > top).then_some(CGRect {
        origin: CGPoint { x: left, y: top },
        size: CGSize {
            width: right - left,
            height: bottom - top,
        },
    })
}

/// Lists and tables tell which of their rows are visible. The others can be thousands.
fn visible_children(element: &AXUIElement, role: &str) -> Vec<CFRetained<AXUIElement>> {
    let attribute = match role {
        "AXTable" | "AXOutline" => "AXVisibleRows",
        "AXList" => "AXVisibleChildren",
        _ => return ax::copy_children(element),
    };
    let visible = ax::copy_elements(element, attribute);
    if visible.is_empty() {
        ax::copy_children(element)
    } else {
        visible
    }
}

/// The part of a text field that is on the screen. The whole text of an editor or a terminal can
/// be megabytes, so it is never asked for.
fn visible_text(field: &AXUIElement) -> Option<String> {
    if let Some(range) = ax::copy_range_attribute(field, "AXVisibleCharacterRange")
        && range.length > 0
    {
        let length = range.length.min(MAX_CHARS as isize);
        return string_for(field, range.location, length);
    }
    // A field that does not say. A short text is all visible, of a long one what is around the
    // cursor surely is.
    let length = ax::copy_i32_attribute(field, "AXNumberOfCharacters")? as isize;
    if length <= MAX_PIECE as isize {
        return ax::copy_string_attribute(field, "AXValue");
    }
    let cursor = ax::copy_range_attribute(field, "AXSelectedTextRange")?.location;
    let start = (cursor - MAX_PIECE as isize / 2).clamp(0, length);
    string_for(field, start, (length - start).min(MAX_PIECE as isize))
}

fn string_for(field: &AXUIElement, location: isize, length: isize) -> Option<String> {
    let mut range = CFRange { location, length };
    // SAFETY: `range` is a `CFRange`, the type named.
    let range = unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&mut range).cast()) }?;
    ax::copy_parameterized_string(field, "AXStringForRange", &range)
}

fn around_cursor(field: &AXUIElement) -> (String, String) {
    let Some(selected) = ax::copy_range_attribute(field, "AXSelectedTextRange") else {
        return (String::new(), String::new());
    };
    let start = selected.location.max(0);
    let end = start + selected.length.max(0);
    let before = start.min(BEFORE_CURSOR as isize);
    let text = |at, length| {
        (length > 0)
            .then(|| string_for(field, at, length))
            .flatten()
            .unwrap_or_default()
    };
    let total = ax::copy_i32_attribute(field, "AXNumberOfCharacters").unwrap_or(0) as isize;
    let after = (total - end).clamp(0, AFTER_CURSOR as isize);
    (text(start - before, before), text(end, after))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_managers_are_known_in_any_case() {
        for bundle in [
            "com.1password.1password",
            "com.apple.Passwords",
            "com.apple.keychainaccess",
            "org.keepassxc.KeePassXC",
            "com.hicknhacksoftware.MacPass",
            "org.example.keepass-reader",
        ] {
            assert!(is_password_manager(bundle, "App"), "{bundle}");
        }
        assert!(is_password_manager("org.example.safe", "Password Safe"));
        for bundle in ["com.apple.mail", "com.apple.TextEdit", ""] {
            assert!(!is_password_manager(bundle, "Compass"), "{bundle}");
        }
    }

    #[test]
    fn what_does_not_overlap_is_not_visible() {
        let rect = |x, y, width, height| CGRect {
            origin: CGPoint { x, y },
            size: CGSize { width, height },
        };
        let window = rect(100.0, 100.0, 400.0, 300.0);
        assert!(overlap(rect(0.0, 0.0, 100.0, 100.0), window).is_none());
        assert!(overlap(rect(100.0, 400.0, 400.0, 20.0), window).is_none());
        assert_eq!(
            overlap(rect(50.0, 50.0, 100.0, 100.0), window),
            Some(rect(100.0, 100.0, 50.0, 50.0))
        );
    }
}
