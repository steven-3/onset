//! Whether the focused field takes secret text.
//!
//! macOS tells apps that typing is private with one switch, secure input. It counts for the whole
//! session: a password manager, a terminal or a browser window in the background turns it on for
//! every app, and one that forgets to turn it off leaves it on. So it only starts the questions:
//! which app has the keyboard, and what the focused element says it is.
//!
//! Who turned the switch on is not one of them, because macOS does not tell. Its session has
//! `kCGSSessionSecureInputPID`, but the window server writes the app in front there, whoever
//! turned the switch on (read in SkyLight of macOS 27.2: `foregroundSwitchNotifyProc` is the only
//! place that sets it, and `CGXSetSecureEventInput` does not look at its caller).
//!
//! What Chromium does is from its source (`render_widget_host_view_mac.mm`,
//! `browser_accessibility_cocoa.mm`, `input_method_controller.cc`):
//! - It turns secure input on for a password field, and also for a one-line field that was one
//!   before ("show password") or that a page only draws as one. Accessibility marks the first and
//!   not the others. A text of several lines is never one of them, short of a page that hides a
//!   text area with a style of its own.
//! - It can leave secure input on when the focus goes from a password field in one of its pages
//!   to a text in another.
//! - An app that has not built its accessibility tree yet answers with the page's scroll area or
//!   with nothing, and never with a text area.

use crate::macos::ax;
use crate::macos::front_app::{FrontAppInfo, frontmost_pid};
use inflect_core::copy::{BLOCKED_BY_SYSTEM, BLOCKED_BY_UNKNOWN};
use inflect_core::style::is_terminal;
use inflect_core::{InputHolder, SecretField, SecretWhy};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSRunningApplication;
use objc2_application_services::AXUIElement;
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType,
};
use std::ptr::NonNull;
use std::time::{Duration, Instant};

/// The most the questions about secure input and the later tries take together. A paste waits for
/// them, and only while secure input is on.
const BUDGET: Duration = Duration::from_millis(200);
/// The wait before an app that did not say what its focused element is gets asked again, and
/// before a keyboard that is not in the app in front is believed: while the user changes apps the
/// two disagree for a moment.
const ASK_AGAIN: Duration = Duration::from_millis(40);
const ASK_AGAIN_TIMES: u8 = 3;
/// How long a web page has to tell that the focus went to a password field. Its browser turns
/// secure input on at once and changes the accessibility tree a moment later.
const SETTLE: Duration = Duration::from_millis(60);

/// Apps that ask for a password on behalf of macOS.
const SYSTEM_DIALOGS: [&str; 3] = [
    "com.apple.SecurityAgent",
    "com.apple.LocalAuthentication.UIAgent",
    "com.apple.loginwindow",
];

/// What the focused element says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Element {
    pub role: Option<String>,
    pub takes_passwords: bool,
    /// Text can be put into it, whatever its role is.
    pub is_editable: bool,
    /// It is in a page Chromium shows.
    pub in_chromium: bool,
    /// It is in a web page, whatever shows it.
    pub in_web_page: bool,
}

impl Element {
    fn has_text_role(&self) -> bool {
        matches!(
            self.role.as_deref(),
            Some("AXTextField" | "AXTextArea" | "AXComboBox")
        )
    }
}

/// The element with the keyboard, asked of the system and not of the app in front: a password
/// manager's panel can have the keyboard without its app coming to the front.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Focus {
    pub pid: Option<libc::pid_t>,
    pub element: Option<Element>,
}

/// An app that has the keyboard without being the one a look began with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct OtherApp {
    pub bundle_id: Option<String>,
    pub name: Option<String>,
    /// It has come to the front since: the user changed apps, and it is no panel.
    pub is_in_front: bool,
}

/// The Mac as a look sees it. Tests have their own. All but `is_secure_input_on` and the
/// questions about the app in front are asked only while secure input is on.
pub(super) trait Screen {
    type Handle;
    fn is_secure_input_on(&self) -> bool;
    fn is_locked(&self) -> bool;
    fn focus(&self, at_most: Duration) -> Focus;
    /// Asked only when the keyboard is not in the app in front.
    fn other_app(&self, pid: libc::pid_t) -> OtherApp;
    /// Whether macOS shows a window that asks for a password. Asked only when nobody says where
    /// the keyboard is: such a window can stay open for hours while the user types elsewhere.
    fn is_password_window_open(&self) -> bool;
    /// The focused element of the app in front, wherever the keyboard is.
    fn focused_in_front(&self) -> Option<Self::Handle>;
    fn takes_passwords(&self, element: &Self::Handle) -> bool;
    fn describe(&self, element: &Self::Handle) -> Element;
    fn wait(&self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// The answer when macOS names no app in front: a doubt while secure input is on.
pub(super) fn without_an_app_in_front() -> Option<SecretField> {
    ax::is_secure_event_input_enabled().then(|| SecretField {
        certain: false,
        why: SecretWhy::FocusUnknown,
        holder: InputHolder::Unknown,
        role: None,
        blocked_by: Some(BLOCKED_BY_UNKNOWN.to_owned()),
    })
}

enum Verdict {
    Ordinary,
    /// The page may be about to say more.
    OrdinaryIfItStays,
    Secret(SecretField),
}

/// The focused element of the app in front, and why the words may not go there, if they may not.
/// `settled` when another look has just ended: a web page is not given time again.
pub(super) fn look<S: Screen>(
    screen: &S,
    front: &FrontAppInfo,
    settled: bool,
) -> (Option<SecretField>, Option<S::Handle>) {
    let deadline = Instant::now() + BUDGET;
    let left = || deadline.saturating_duration_since(Instant::now());
    let mut stayed = settled;
    let mut asked_again = 0;
    loop {
        let focused = screen.focused_in_front();
        match verdict(screen, front, focused.as_ref(), left()) {
            Verdict::Ordinary => return (None, focused),
            Verdict::OrdinaryIfItStays if stayed => return (None, focused),
            Verdict::OrdinaryIfItStays => {
                stayed = true;
                screen.wait(SETTLE);
            }
            Verdict::Secret(field) => {
                let may_change_soon = matches!(
                    field.why,
                    SecretWhy::ElementUnknown | SecretWhy::FocusUnknown | SecretWhy::OtherWindow
                );
                if !may_change_soon || asked_again == ASK_AGAIN_TIMES || left() < ASK_AGAIN {
                    return (Some(field), focused);
                }
                asked_again += 1;
                screen.wait(ASK_AGAIN);
            }
        }
    }
}

/// The rules. In doubt a field counts as a password field.
fn verdict<S: Screen>(
    screen: &S,
    front: &FrontAppInfo,
    focused: Option<&S::Handle>,
    left: Duration,
) -> Verdict {
    if let Some(element) = focused.filter(|element| screen.takes_passwords(element)) {
        let role = screen.describe(element).role;
        return Verdict::Secret(SecretField {
            role,
            ..SecretField::password()
        });
    }
    if !screen.is_secure_input_on() {
        return Verdict::Ordinary;
    }
    let system_window = |role| {
        Verdict::Secret(SecretField {
            certain: true,
            why: SecretWhy::SystemDialog,
            holder: InputHolder::System,
            role,
            blocked_by: Some(BLOCKED_BY_SYSTEM.to_owned()),
        })
    };
    if screen.is_locked() {
        return system_window(None);
    }
    let focus = screen.focus(left);
    match focus.pid {
        Some(pid) if pid == front.pid => {
            in_front(front, focused.map(|element| screen.describe(element)))
        }
        Some(pid) => {
            let app = screen.other_app(pid);
            let element = focus.element.unwrap_or_default();
            if app
                .bundle_id
                .as_deref()
                .is_some_and(|id| SYSTEM_DIALOGS.contains(&id))
            {
                return system_window(element.role);
            }
            if element.takes_passwords {
                return Verdict::Secret(SecretField {
                    role: element.role,
                    ..SecretField::password()
                });
            }
            if app.is_in_front {
                return doubt(SecretWhy::FocusUnknown, element.role);
            }
            Verdict::Secret(SecretField {
                certain: true,
                why: SecretWhy::OtherWindow,
                holder: InputHolder::OtherApp,
                role: element.role,
                blocked_by: Some(app.name.unwrap_or_else(|| BLOCKED_BY_UNKNOWN.to_owned())),
            })
        }
        None if screen.is_password_window_open() => system_window(None),
        None => doubt(SecretWhy::FocusUnknown, None),
    }
}

fn doubt(why: SecretWhy, role: Option<String>) -> Verdict {
    Verdict::Secret(SecretField {
        certain: false,
        why,
        holder: InputHolder::Unknown,
        role,
        blocked_by: Some(BLOCKED_BY_UNKNOWN.to_owned()),
    })
}

/// The rules for a field of the app in front that has the keyboard and is not marked, while that
/// app or any other keeps typing private.
fn in_front(front: &FrontAppInfo, element: Option<Element>) -> Verdict {
    let element = element.unwrap_or_default();
    let role = element.role.clone();
    if !element.is_editable && !element.has_text_role() {
        return doubt(SecretWhy::ElementUnknown, role);
    }
    if front.bundle_id.as_deref().is_some_and(is_terminal) {
        // Its question for a password looks like any other line.
        return doubt(SecretWhy::Terminal, role);
    }
    if element.in_chromium || front.is_electron {
        return if role.as_deref() == Some("AXTextArea") {
            Verdict::OrdinaryIfItStays
        } else {
            doubt(SecretWhy::NotMarked, role)
        };
    }
    if !element.has_text_role() {
        // The app draws its fields itself, and may not mark one for passwords.
        return doubt(SecretWhy::NotMarked, role);
    }
    // AppKit, WebKit and Gecko mark their password fields.
    if element.in_web_page {
        Verdict::OrdinaryIfItStays
    } else {
        Verdict::Ordinary
    }
}

/// The Mac this runs on, with `front` in front.
pub(super) struct Mac<'a> {
    pub front: &'a FrontAppInfo,
}

impl Screen for Mac<'_> {
    type Handle = CFRetained<AXUIElement>;

    fn is_secure_input_on(&self) -> bool {
        ax::is_secure_event_input_enabled()
    }

    fn is_locked(&self) -> bool {
        is_screen_locked()
    }

    fn focus(&self, at_most: Duration) -> Focus {
        let (pid, element) = ax::keyboard_focus(at_most);
        // An app in front is asked for its element anyway.
        let element = element.filter(|_| pid != Some(self.front.pid));
        Focus {
            pid,
            element: element.map(|element| describe(&element)),
        }
    }

    fn other_app(&self, pid: libc::pid_t) -> OtherApp {
        autoreleasepool(|_| {
            let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid);
            OtherApp {
                bundle_id: app
                    .as_ref()
                    .and_then(|app| app.bundleIdentifier())
                    .map(|id| id.to_string()),
                name: app
                    .and_then(|app| app.localizedName())
                    .map(|name| name.to_string())
                    .filter(|name| !name.trim().is_empty()),
                is_in_front: frontmost_pid() == Some(pid),
            }
        })
    }

    fn is_password_window_open(&self) -> bool {
        is_password_window_open()
    }

    fn focused_in_front(&self) -> Option<Self::Handle> {
        ax::focused_element_for_app(self.front.pid, self.front.is_electron)
    }

    fn takes_passwords(&self, element: &Self::Handle) -> bool {
        ax::is_element_secure(element)
    }

    fn describe(&self, element: &Self::Handle) -> Element {
        describe(element)
    }
}

pub(super) fn describe(element: &AXUIElement) -> Element {
    // The app writes the role. The log gets it only when it looks like one.
    let role = ax::copy_string_attribute(element, "AXRole").filter(|role| {
        role.len() <= 40
            && role.starts_with("AX")
            && role.bytes().all(|b| b.is_ascii_alphanumeric())
    });
    let in_chromium = ax::copy_string_attribute(element, "ChromeAXNodeId").is_some();
    Element {
        takes_passwords: ax::is_element_secure(element),
        is_editable: ax::is_attribute_settable(element, "AXSelectedText"),
        in_chromium,
        // Every browser engine gives its elements the id the page has for them, or an empty one.
        in_web_page: in_chromium || ax::copy_string_attribute(element, "AXDOMIdentifier").is_some(),
        role,
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSessionCopyCurrentDictionary() -> *mut CFDictionary;
    fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> *mut CFArray;
}

fn is_screen_locked() -> bool {
    // SAFETY: No arguments. The caller owns what a Copy function returns.
    NonNull::new(unsafe { CGSessionCopyCurrentDictionary() })
        .map(|session| unsafe { CFRetained::from_raw(session) })
        .is_some_and(|session| is_set(&session, "CGSSessionScreenIsLocked"))
}

/// Reads which apps have a window on the screen, and nothing else of the windows.
fn is_password_window_open() -> bool {
    const ON_SCREEN_ONLY: u32 = 1;
    // SAFETY: 0 is no window. The caller owns what a Copy function returns.
    let Some(windows) = NonNull::new(unsafe { CGWindowListCopyWindowInfo(ON_SCREEN_ONLY, 0) })
        .map(|windows| unsafe { CFRetained::from_raw(windows) })
    else {
        return false;
    };
    let mut owners: Vec<libc::pid_t> = (0..windows.len())
        .filter_map(|index| {
            // SAFETY: The index is in range, and the list holds CF objects.
            let window = unsafe { &*windows.value_at_index(index as isize).cast::<CFType>() };
            let window = window.downcast_ref::<CFDictionary>()?;
            value(window, "kCGWindowOwnerPID")?
                .downcast_ref::<CFNumber>()?
                .as_i32()
        })
        .collect();
    owners.sort_unstable();
    owners.dedup();
    autoreleasepool(|_| {
        owners.into_iter().any(|pid| {
            NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
                .and_then(|app| app.bundleIdentifier())
                .is_some_and(|id| SYSTEM_DIALOGS.contains(&id.to_string().as_str()))
        })
    })
}

fn value<'a>(of: &'a CFDictionary, key: &str) -> Option<&'a CFType> {
    let key = CFString::from_str(key);
    // SAFETY: The dictionary has CF objects for keys and values, and keeps the value alive.
    unsafe {
        of.value(std::ptr::from_ref::<CFString>(&key).cast())
            .cast::<CFType>()
            .as_ref()
    }
}

fn is_set(of: &CFDictionary, key: &str) -> bool {
    value(of, key).is_some_and(|value| {
        value
            .downcast_ref::<CFBoolean>()
            .map(|set| set.value())
            .or_else(|| Some(value.downcast_ref::<CFNumber>()?.as_i32()? != 0))
            .unwrap_or(false)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const FRONT: libc::pid_t = 100;
    const PANEL: libc::pid_t = 300;

    fn app(bundle_id: &str, is_electron: bool) -> FrontAppInfo {
        FrontAppInfo {
            pid: FRONT,
            bundle_id: Some(bundle_id.to_owned()),
            app_name: "Front".to_owned(),
            is_electron,
        }
    }

    fn chat_app() -> FrontAppInfo {
        app("com.example.chat", true)
    }

    fn one_password() -> OtherApp {
        OtherApp {
            bundle_id: Some("com.1password.1password".to_owned()),
            name: Some("1Password".to_owned()),
            is_in_front: false,
        }
    }

    fn element(role: &str) -> Element {
        Element {
            role: Some(role.to_owned()),
            is_editable: matches!(role, "AXTextArea" | "AXTextField"),
            ..Element::default()
        }
    }

    fn password() -> Element {
        Element {
            takes_passwords: true,
            ..element("AXTextField")
        }
    }

    /// A made-up Mac with secure input on, turned on by nobody knows whom. Each look at the
    /// focused element takes the next one of `elements`, and the last one stays. `focuses` is the
    /// same for the keyboard.
    struct Fake {
        secure_input: bool,
        locked: bool,
        password_window: bool,
        other_app: OtherApp,
        focuses: RefCell<Vec<Focus>>,
        elements: RefCell<Vec<Option<Element>>>,
        asked: Cell<u32>,
        waited: Cell<Duration>,
    }

    fn next<T: Clone>(of: &RefCell<Vec<T>>) -> T {
        let mut of = of.borrow_mut();
        if of.len() > 1 {
            of.remove(0)
        } else {
            of[0].clone()
        }
    }

    impl Fake {
        fn new(element: Option<Element>) -> Self {
            Self {
                secure_input: true,
                locked: false,
                password_window: false,
                other_app: OtherApp::default(),
                focuses: RefCell::new(vec![Focus {
                    pid: Some(FRONT),
                    element: None,
                }]),
                elements: RefCell::new(vec![element]),
                asked: Cell::new(0),
                waited: Cell::new(Duration::ZERO),
            }
        }

        fn then(self, element: Element) -> Self {
            self.elements.borrow_mut().push(Some(element));
            self
        }

        /// The chat app is in front with a chat box, and a window of `other` has the keyboard.
        fn under(other: OtherApp, element: Option<Element>) -> Self {
            Self {
                other_app: other,
                ..Self::new(Some(self::element("AXTextArea")))
                    .with_keyboard_in(Some(PANEL), element)
            }
        }

        fn with_keyboard_in(self, pid: Option<libc::pid_t>, element: Option<Element>) -> Self {
            self.focuses.replace(vec![Focus { pid, element }]);
            self
        }

        fn look(&self, front: &FrontAppInfo) -> Option<SecretField> {
            look(self, front, false).0
        }
    }

    impl Screen for Fake {
        type Handle = Element;

        fn is_secure_input_on(&self) -> bool {
            self.secure_input
        }

        fn is_locked(&self) -> bool {
            self.asked.set(self.asked.get() + 1);
            self.locked
        }

        fn focus(&self, _at_most: Duration) -> Focus {
            self.asked.set(self.asked.get() + 1);
            next(&self.focuses)
        }

        fn other_app(&self, pid: libc::pid_t) -> OtherApp {
            assert_eq!(pid, PANEL);
            self.other_app.clone()
        }

        fn is_password_window_open(&self) -> bool {
            self.password_window
        }

        fn focused_in_front(&self) -> Option<Element> {
            next(&self.elements)
        }

        fn takes_passwords(&self, element: &Element) -> bool {
            element.takes_passwords
        }

        fn describe(&self, element: &Element) -> Element {
            element.clone()
        }

        fn wait(&self, time: Duration) {
            self.waited.set(self.waited.get() + time);
        }
    }

    #[test]
    fn with_secure_input_off_only_the_element_counts_and_nothing_else_is_asked() {
        for (element, secret) in [
            (Some(element("AXTextArea")), false),
            (None, false),
            (Some(password()), true),
        ] {
            let mut mac = Fake::new(element);
            mac.secure_input = false;
            mac.password_window = true;
            let found = mac.look(&chat_app());
            assert_eq!(found.is_some(), secret);
            assert!(found.is_none_or(|field| field.certain && field.blocked_by.is_none()));
            assert_eq!(mac.asked.get(), 0);
            assert_eq!(mac.waited.get(), Duration::ZERO);
        }
    }

    #[test]
    fn a_text_of_an_app_that_marks_its_password_fields_is_ordinary_whoever_holds_secure_input() {
        for front in ["com.apple.Notes", "com.apple.MobileSMS", "com.apple.mail"] {
            for role in ["AXTextArea", "AXTextField", "AXComboBox"] {
                let mac = Fake::new(Some(element(role)));
                assert_eq!(mac.look(&app(front, false)), None, "{front} {role}");
                assert_eq!(mac.waited.get(), Duration::ZERO, "the paste waited");
            }
        }
    }

    #[test]
    fn a_text_in_safari_is_ordinary_once_the_page_had_time_to_say_otherwise() {
        let safari = app("com.apple.Safari", false);
        let page = |of: Element| Element {
            in_web_page: true,
            ..of
        };
        for role in ["AXTextArea", "AXTextField"] {
            let mac = Fake::new(Some(page(element(role))));
            assert_eq!(mac.look(&safari), None, "{role}");
            assert_eq!(mac.waited.get(), SETTLE);
        }
        let mac = Fake::new(Some(page(element("AXTextField")))).then(page(password()));
        assert!(mac.look(&safari).unwrap().certain);
    }

    #[test]
    fn a_marked_field_is_a_password_field() {
        for front in [chat_app(), app("com.apple.Safari", false)] {
            let field = Fake::new(Some(password())).look(&front).unwrap();
            assert!(field.certain);
            assert_eq!(field.why, SecretWhy::SaysSo);
            assert_eq!(field.blocked_by, None);
        }
    }

    #[test]
    fn a_chat_box_in_a_chromium_app_is_ordinary_whoever_holds_secure_input() {
        let mac = Fake::new(Some(element("AXTextArea")));
        assert_eq!(mac.look(&chat_app()), None);
        assert_eq!(mac.waited.get(), SETTLE);
        // The paste comes right after another look.
        assert_eq!(look(&mac, &chat_app(), true).0, None);
        assert_eq!(mac.waited.get(), SETTLE);

        // A browser is no Electron app: its page says that Chromium shows it.
        let mac = Fake::new(Some(Element {
            in_chromium: true,
            in_web_page: true,
            ..element("AXTextArea")
        }));
        assert_eq!(mac.look(&app("com.google.Chrome", false)), None);
    }

    #[test]
    fn a_page_that_tells_of_its_password_field_late_is_believed() {
        let mac = Fake::new(Some(element("AXTextArea"))).then(password());
        let field = mac.look(&chat_app()).unwrap();
        assert!(field.certain);
        assert_eq!(field.why, SecretWhy::SaysSo);
    }

    #[test]
    fn a_one_line_field_in_a_chromium_app_stays_in_doubt_and_nobody_is_blamed_for_it() {
        // It may be a password that is shown, which Chromium does not mark.
        let field = Fake::new(Some(element("AXTextField")))
            .look(&chat_app())
            .unwrap();
        assert!(!field.certain);
        assert_eq!(field.why, SecretWhy::NotMarked);
        assert_eq!(field.holder, InputHolder::Unknown);
        assert_eq!(field.blocked_by.as_deref(), Some(BLOCKED_BY_UNKNOWN));
    }

    #[test]
    fn an_app_without_an_accessibility_tree_is_asked_again_and_stays_in_doubt() {
        for unbuilt in [None, Some(element("AXScrollArea"))] {
            let mac = Fake::new(unbuilt.clone());
            let field = mac.look(&chat_app()).unwrap();
            assert!(!field.certain);
            assert_eq!(field.why, SecretWhy::ElementUnknown);
            assert_eq!(mac.waited.get(), ASK_AGAIN * u32::from(ASK_AGAIN_TIMES));
            assert!(mac.waited.get() < BUDGET);

            // The tree gets there while it is asked.
            let mac = Fake::new(unbuilt).then(element("AXTextArea"));
            assert_eq!(mac.look(&chat_app()), None);
        }
    }

    #[test]
    fn a_terminal_stays_in_doubt_because_an_app_behind_it_may_hold_secure_input() {
        for id in [
            "com.apple.Terminal",
            "com.googlecode.iterm2",
            "com.mitchellh.ghostty",
            "co.zeit.hyper",
        ] {
            let front = app(id, id == "co.zeit.hyper");
            let field = Fake::new(Some(element("AXTextArea"))).look(&front).unwrap();
            assert!(!field.certain, "{id}");
            assert_eq!(field.why, SecretWhy::Terminal);
            assert_eq!(field.blocked_by.as_deref(), Some(BLOCKED_BY_UNKNOWN));
        }
    }

    #[test]
    fn an_app_that_draws_its_own_fields_stays_in_doubt() {
        let drawn = Element {
            is_editable: true,
            ..element("AXGroup")
        };
        let field = Fake::new(Some(drawn))
            .look(&app("com.example.drawn", false))
            .unwrap();
        assert!(!field.certain);
        assert_eq!(field.why, SecretWhy::NotMarked);
    }

    #[test]
    fn a_floating_panel_with_the_keyboard_is_a_password_field_and_is_named() {
        // The app in front still tells of its own text, which has no keyboard now.
        for unmarked in [None, Some(element("AXTextField"))] {
            let field = Fake::under(one_password(), unmarked)
                .look(&chat_app())
                .unwrap();
            assert!(field.certain);
            assert_eq!(field.why, SecretWhy::OtherWindow);
            assert_eq!(field.holder, InputHolder::OtherApp);
            assert_eq!(field.blocked_by.as_deref(), Some("1Password"));
        }
        let field = Fake::under(one_password(), Some(password()))
            .look(&chat_app())
            .unwrap();
        assert!(field.certain);
        assert_eq!(field.why, SecretWhy::SaysSo);
    }

    #[test]
    fn changing_apps_during_a_look_makes_no_password_field_for_good() {
        // The keyboard has gone ahead to the app that comes to the front.
        let mac = Fake::under(
            OtherApp {
                is_in_front: true,
                ..one_password()
            },
            Some(element("AXTextArea")),
        );
        assert!(!mac.look(&chat_app()).unwrap().certain);

        // The keyboard is still in the app the user left.
        let mac = Fake::under(one_password(), None);
        mac.focuses.borrow_mut().push(Focus {
            pid: Some(FRONT),
            element: None,
        });
        assert_eq!(mac.look(&chat_app()), None);
    }

    #[test]
    fn a_password_window_of_the_system_with_the_keyboard_is_a_password_field_for_good() {
        // It is not the app in front, and its element says nothing or nothing useful.
        for id in SYSTEM_DIALOGS {
            for unmarked in [None, Some(element("AXTextField"))] {
                let window = OtherApp {
                    bundle_id: Some(id.to_owned()),
                    ..OtherApp::default()
                };
                let mac = Fake::under(window, unmarked);
                let field = mac.look(&chat_app()).unwrap();
                assert!(field.certain, "{id}");
                assert_eq!(field.why, SecretWhy::SystemDialog);
                assert_eq!(field.holder, InputHolder::System);
                assert_eq!(field.blocked_by.as_deref(), Some(BLOCKED_BY_SYSTEM));
                assert_eq!(mac.waited.get(), Duration::ZERO);
            }
        }

        let mut mac = Fake::new(Some(element("AXTextArea")));
        mac.locked = true;
        let field = mac.look(&chat_app()).unwrap();
        assert!(field.certain);
        assert_eq!(field.why, SecretWhy::SystemDialog);
    }

    #[test]
    fn a_password_window_that_hides_the_keyboard_from_accessibility_is_found_by_its_window() {
        let mut mac = Fake::new(Some(element("AXTextArea"))).with_keyboard_in(None, None);
        mac.password_window = true;
        let field = mac.look(&chat_app()).unwrap();
        assert!(field.certain);
        assert_eq!(field.why, SecretWhy::SystemDialog);

        // One that was left open does not matter while the chat box has the keyboard.
        let mut mac = Fake::new(Some(element("AXTextArea")));
        mac.password_window = true;
        assert_eq!(mac.look(&chat_app()), None);
    }

    #[test]
    fn a_look_that_cannot_see_the_keyboard_stays_in_doubt() {
        let field = Fake::new(Some(element("AXTextArea")))
            .with_keyboard_in(None, None)
            .look(&chat_app())
            .unwrap();
        assert!(!field.certain);
        assert_eq!(field.why, SecretWhy::FocusUnknown);
        assert_eq!(field.blocked_by.as_deref(), Some(BLOCKED_BY_UNKNOWN));
    }

    #[test]
    fn asking_this_mac_about_its_lock_and_its_password_windows_is_quick() {
        for (what, ask) in [
            ("lock", is_screen_locked as fn() -> bool),
            ("password window", is_password_window_open),
        ] {
            let _ = ask();
            let started = Instant::now();
            let answer = ask();
            let took = started.elapsed();
            println!("{what}: {answer}, in {took:?}");
            assert!(took < BUDGET, "{what} took {took:?}");
        }
    }
}
