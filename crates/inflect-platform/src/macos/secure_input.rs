//! Whether the focused field takes secret text.
//!
//! macOS tells apps that typing is private with one switch, secure input. It counts for the whole
//! session: a password manager, a terminal or a browser window in the background turns it on for
//! every app, and one that forgets to turn it off leaves it on. So it only starts the questions:
//! who turned it on, which app has the keyboard, and what the focused element says it is.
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
use crate::macos::front_app::FrontAppInfo;
use inflect_core::copy::{BLOCKED_BY_SYSTEM, BLOCKED_BY_UNKNOWN};
use inflect_core::style::is_terminal;
use inflect_core::{InputHolder, SecretField, SecretWhy};
use objc2::rc::autoreleasepool;
use objc2_app_kit::NSRunningApplication;
use objc2_application_services::AXUIElement;
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType, Type,
};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

/// The most the questions about secure input and the later tries take together. A paste waits for
/// them, and only while secure input is on.
const BUDGET: Duration = Duration::from_millis(200);
/// The wait before an app that did not say what its focused element is gets asked again.
const ASK_AGAIN: Duration = Duration::from_millis(40);
const ASK_AGAIN_TIMES: u8 = 3;
/// How long a Chromium page has to tell that the focus went to a password field. It turns secure
/// input on at once and changes its accessibility tree a moment later.
const SETTLE: Duration = Duration::from_millis(60);

/// Apps that ask for a password on behalf of macOS.
const SYSTEM_DIALOGS: [&str; 3] = [
    "com.apple.SecurityAgent",
    "com.apple.LocalAuthentication.UIAgent",
    "com.apple.loginwindow",
];
/// `loginwindow` is named as the holder for daemons too, long after any dialog, so on its own it
/// means a dialog only while it has the keyboard or the screen is locked.
const LOGIN_WINDOW: &str = "com.apple.loginwindow";

/// Who turned secure input on, as macOS says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Holder {
    pub pid: Option<libc::pid_t>,
    pub bundle_id: Option<String>,
    pub app_name: Option<String>,
    pub screen_locked: bool,
}

/// What the focused element says about itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Element {
    pub role: Option<String>,
    pub takes_passwords: bool,
    /// Text can be put into it, whatever its role is.
    pub is_editable: bool,
    /// It is in a page Chromium shows.
    pub in_chromium: bool,
}

/// The element with the keyboard, asked of the system and not of the app in front: a password
/// manager's panel can have the keyboard without its app coming to the front.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Focus {
    pub pid: Option<libc::pid_t>,
    pub element: Option<Element>,
}

/// The Mac as a look sees it. Tests have their own.
pub(super) trait Screen {
    type Handle;
    fn is_secure_input_on(&self) -> bool;
    /// Asked only while secure input is on.
    fn holder(&self) -> Holder;
    /// Asked only while secure input is on.
    fn focus(&self, at_most: Duration) -> Focus;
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
    /// Chromium keeps typing private itself, so its page may be about to say more.
    OrdinaryIfItStays,
    Secret(SecretField),
}

/// The focused element of the app in front, and why the words may not go there, if they may not.
/// `settled` when another look has just ended: Chromium is not given time again.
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
                let may_tell_soon = matches!(
                    field.why,
                    SecretWhy::ElementUnknown | SecretWhy::FocusUnknown
                );
                if !may_tell_soon || asked_again == ASK_AGAIN_TIMES || left() < ASK_AGAIN {
                    return (Some(field), focused);
                }
                asked_again += 1;
                screen.wait(ASK_AGAIN);
            }
        }
    }
}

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
    let element = focused.map(|element| screen.describe(element));
    judge(front, &screen.holder(), &screen.focus(left), element)
}

/// The rules for a field that is not marked, while secure input is on. In doubt it counts as a
/// password field.
fn judge(
    front: &FrontAppInfo,
    holder: &Holder,
    focus: &Focus,
    in_front: Option<Element>,
) -> Verdict {
    let holder_id = holder.bundle_id.as_deref();
    let is_dialog = |id: Option<&str>| id.is_some_and(|id| SYSTEM_DIALOGS.contains(&id));
    let elsewhere = focus.pid.is_some_and(|pid| pid != front.pid);
    let holder_has_keyboard = holder.pid.is_some() && holder.pid == focus.pid;

    let kind = if is_dialog(holder_id) {
        InputHolder::System
    } else if holder_id.is_some_and(is_terminal) {
        InputHolder::Terminal
    } else if holder.pid == Some(front.pid) {
        InputHolder::AppInFront
    } else if holder.pid.is_some() {
        InputHolder::OtherApp
    } else {
        InputHolder::Unknown
    };
    let element = if elsewhere {
        focus.element.clone()
    } else {
        in_front
    };
    let role = element.as_ref().and_then(|element| element.role.clone());
    let blocked_by = match kind {
        InputHolder::System => BLOCKED_BY_SYSTEM.to_owned(),
        _ => holder
            .app_name
            .clone()
            .unwrap_or_else(|| BLOCKED_BY_UNKNOWN.to_owned()),
    };
    let secret = |certain, why| {
        Verdict::Secret(SecretField {
            certain,
            why,
            holder: kind,
            role: role.clone(),
            blocked_by: Some(blocked_by.clone()),
        })
    };

    if holder.screen_locked || (kind == InputHolder::System && holder_has_keyboard) {
        return secret(true, SecretWhy::SystemDialog);
    }
    if elsewhere {
        if element
            .as_ref()
            .is_some_and(|element| element.takes_passwords)
        {
            return Verdict::Secret(SecretField {
                holder: kind,
                role,
                ..SecretField::password()
            });
        }
        return secret(holder_has_keyboard, SecretWhy::OtherWindow);
    }
    if kind == InputHolder::System && holder_id != Some(LOGIN_WINDOW) {
        // The dialog is open. Whether the keyboard is really not in it, macOS does not promise.
        return secret(false, SecretWhy::SystemDialog);
    }
    if focus.pid.is_none() {
        return secret(false, SecretWhy::FocusUnknown);
    }

    // The app in front has the keyboard.
    let front_is_terminal = front.bundle_id.as_deref().is_some_and(is_terminal);
    let front_holds_it = holder.pid == Some(front.pid);
    if front_is_terminal && front_holds_it {
        return secret(true, SecretWhy::Terminal);
    }
    let is_text = element.as_ref().is_some_and(|element| element.is_editable);
    let is_chromium_text = role.as_deref() == Some("AXTextArea")
        && element
            .as_ref()
            .is_some_and(|element| element.in_chromium || front.is_electron);
    if !front_holds_it && holder.pid.is_some() {
        // Another app in the background.
        return if is_text {
            Verdict::Ordinary
        } else {
            secret(false, SecretWhy::ElementUnknown)
        };
    }
    // The app itself, or nobody knows who.
    if is_chromium_text && !front_is_terminal {
        return Verdict::OrdinaryIfItStays;
    }
    if !is_text {
        return secret(false, SecretWhy::ElementUnknown);
    }
    secret(
        false,
        if front_holds_it {
            SecretWhy::AppInFront
        } else {
            SecretWhy::HolderUnknown
        },
    )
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

    fn holder(&self) -> Holder {
        holder()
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
    let has_text_role = matches!(
        role.as_deref(),
        Some("AXTextField" | "AXTextArea" | "AXComboBox")
    );
    Element {
        takes_passwords: ax::is_element_secure(element),
        is_editable: has_text_role || ax::is_attribute_settable(element, "AXSelectedText"),
        in_chromium: ax::copy_string_attribute(element, "ChromeAXNodeId").is_some(),
        role,
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSessionCopyCurrentDictionary() -> *mut CFDictionary;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IORegistryGetRootEntry(main_port: libc::mach_port_t) -> libc::mach_port_t;
    fn IORegistryEntryCreateCFProperty(
        entry: libc::mach_port_t,
        key: &CFString,
        allocator: *const c_void,
        options: u32,
    ) -> *mut CFType;
    fn IOObjectRelease(object: libc::mach_port_t) -> libc::c_int;
}

/// The process that turned secure input on. macOS keeps it in the session's description, under a
/// name Apple does not document but that has been the same for many years.
const HOLDER_PID: &str = "kCGSSessionSecureInputPID";

fn holder() -> Holder {
    // SAFETY: No arguments. The caller owns what a Copy function returns.
    let session = NonNull::new(unsafe { CGSessionCopyCurrentDictionary() })
        .map(|session| unsafe { CFRetained::from_raw(session) });
    let pid = session
        .as_deref()
        .and_then(|session| number(session, HOLDER_PID))
        .or_else(holder_in_registry);
    let mut holder = Holder {
        pid,
        screen_locked: session
            .as_deref()
            .is_some_and(|session| is_set(session, "CGSSessionScreenIsLocked")),
        ..Holder::default()
    };
    if let Some(pid) = pid {
        autoreleasepool(|_| {
            let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid);
            holder.bundle_id = app
                .as_ref()
                .and_then(|app| app.bundleIdentifier())
                .map(|id| id.to_string());
            holder.app_name = app
                .and_then(|app| app.localizedName())
                .map(|name| name.to_string())
                .filter(|name| !name.trim().is_empty());
        });
    }
    holder
}

/// The same from the IO registry, which has the description of every session. Only the one on
/// the screen has a holder that matters.
fn holder_in_registry() -> Option<libc::pid_t> {
    number(&*session_on_screen()?, HOLDER_PID)
}

fn session_on_screen() -> Option<CFRetained<CFDictionary>> {
    // SAFETY: 0 is the default port. The root entry is released below.
    let root = unsafe { IORegistryGetRootEntry(0) };
    if root == 0 {
        return None;
    }
    let key = CFString::from_static_str("IOConsoleUsers");
    // SAFETY: `root` is a registry entry and `key` a string. The caller owns the property.
    let users =
        NonNull::new(unsafe { IORegistryEntryCreateCFProperty(root, &key, std::ptr::null(), 0) })
            .map(|users| unsafe { CFRetained::from_raw(users) });
    // SAFETY: `root` came from `IORegistryGetRootEntry` and is not used again.
    unsafe { IOObjectRelease(root) };
    let users = users?.downcast::<CFArray>().ok()?;
    (0..users.len()).find_map(|index| {
        // SAFETY: The index is in range, and the registry's arrays hold CF objects.
        let user = unsafe { &*users.value_at_index(index as isize).cast::<CFType>() };
        let user = user.downcast_ref::<CFDictionary>()?;
        is_set(user, "kCGSSessionOnConsoleKey").then(|| user.retain())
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

fn number(of: &CFDictionary, key: &str) -> Option<libc::pid_t> {
    let number = value(of, key)?.downcast_ref::<CFNumber>()?.as_i32()?;
    (number > 0).then_some(number)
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
    const BEHIND: libc::pid_t = 200;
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

    fn held_by(pid: libc::pid_t, bundle_id: &str, name: &str) -> Holder {
        Holder {
            pid: Some(pid),
            bundle_id: Some(bundle_id.to_owned()),
            app_name: Some(name.to_owned()),
            screen_locked: false,
        }
    }

    fn one_password() -> Holder {
        held_by(BEHIND, "com.1password.1password", "1Password")
    }

    fn element(role: &str) -> Element {
        Element {
            role: Some(role.to_owned()),
            takes_passwords: false,
            is_editable: matches!(role, "AXTextArea" | "AXTextField"),
            in_chromium: false,
        }
    }

    fn password() -> Element {
        Element {
            takes_passwords: true,
            ..element("AXTextField")
        }
    }

    /// A made-up Mac. Each look at the focused element takes the next one of `elements`, and the
    /// last one stays.
    struct Fake {
        secure_input: bool,
        holder: Holder,
        focus: Focus,
        elements: RefCell<Vec<Option<Element>>>,
        holder_asked: Cell<u32>,
        waited: Cell<Duration>,
    }

    impl Fake {
        fn new(holder: Holder, element: Option<Element>) -> Self {
            Self {
                secure_input: true,
                holder,
                focus: Focus {
                    pid: Some(FRONT),
                    element: None,
                },
                elements: RefCell::new(vec![element]),
                holder_asked: Cell::new(0),
                waited: Cell::new(Duration::ZERO),
            }
        }

        fn then(self, element: Element) -> Self {
            self.elements.borrow_mut().push(Some(element));
            self
        }

        fn with_keyboard_in(mut self, pid: Option<libc::pid_t>, element: Option<Element>) -> Self {
            self.focus = Focus { pid, element };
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

        fn holder(&self) -> Holder {
            self.holder_asked.set(self.holder_asked.get() + 1);
            self.holder.clone()
        }

        fn focus(&self, _at_most: Duration) -> Focus {
            self.focus.clone()
        }

        fn focused_in_front(&self) -> Option<Element> {
            let mut elements = self.elements.borrow_mut();
            if elements.len() > 1 {
                elements.remove(0)
            } else {
                elements[0].clone()
            }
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
    fn with_secure_input_off_only_the_element_counts_and_nobody_is_asked_for_the_holder() {
        for (element, secret) in [
            (Some(element("AXTextArea")), false),
            (None, false),
            (Some(password()), true),
        ] {
            let mut mac = Fake::new(Holder::default(), element);
            mac.secure_input = false;
            let found = mac.look(&chat_app());
            assert_eq!(found.is_some(), secret);
            assert!(found.is_none_or(|field| field.certain && field.blocked_by.is_none()));
            assert_eq!(mac.holder_asked.get(), 0);
            assert_eq!(mac.waited.get(), Duration::ZERO);
        }
    }

    #[test]
    fn a_text_in_front_is_ordinary_while_another_app_holds_secure_input() {
        for front in [chat_app(), app("com.apple.Notes", false)] {
            for role in ["AXTextArea", "AXTextField"] {
                let mac = Fake::new(one_password(), Some(element(role)));
                assert_eq!(mac.look(&front), None, "{role}");
                assert_eq!(mac.waited.get(), Duration::ZERO, "the paste waited");
            }
        }
        // Terminal keeps it on in the background, and so may the login window for a daemon.
        for holder in [
            held_by(BEHIND, "com.apple.Terminal", "Terminal"),
            held_by(BEHIND, LOGIN_WINDOW, "loginwindow"),
        ] {
            let mac = Fake::new(holder, Some(element("AXTextArea")));
            assert_eq!(mac.look(&chat_app()), None);
        }
    }

    #[test]
    fn a_marked_field_is_a_password_field_whoever_holds_secure_input() {
        for holder in [
            one_password(),
            held_by(FRONT, "com.example.chat", "Chat"),
            Holder::default(),
        ] {
            let field = Fake::new(holder, Some(password()))
                .look(&chat_app())
                .unwrap();
            assert!(field.certain);
            assert_eq!(field.why, SecretWhy::SaysSo);
            assert_eq!(field.blocked_by, None);
        }
    }

    #[test]
    fn a_chat_box_is_ordinary_while_its_own_chromium_app_forgot_secure_input() {
        let mac = Fake::new(
            held_by(FRONT, "com.example.chat", "Chat"),
            Some(element("AXTextArea")),
        );
        assert_eq!(mac.look(&chat_app()), None);
        assert_eq!(mac.waited.get(), SETTLE);

        // A browser is no Electron app: its page says that Chromium shows it.
        let page = Element {
            in_chromium: true,
            ..element("AXTextArea")
        };
        let browser = app("com.google.Chrome", false);
        let mac = Fake::new(held_by(FRONT, "com.google.Chrome", "Chrome"), Some(page));
        assert_eq!(mac.look(&browser), None);

        // Nobody knows who holds it: the app or one behind it, and both are ordinary.
        let mac = Fake::new(Holder::default(), Some(element("AXTextArea")));
        assert_eq!(mac.look(&chat_app()), None);
    }

    #[test]
    fn a_page_that_tells_of_its_password_field_late_is_believed() {
        let mac = Fake::new(
            held_by(FRONT, "com.example.chat", "Chat"),
            Some(element("AXTextArea")),
        )
        .then(password());
        let field = mac.look(&chat_app()).unwrap();
        assert!(field.certain);
        assert_eq!(field.why, SecretWhy::SaysSo);
    }

    #[test]
    fn a_one_line_field_stays_in_doubt_while_its_own_chromium_app_holds_secure_input() {
        // It may be a password that is shown, which Chromium does not mark.
        let mac = Fake::new(
            held_by(FRONT, "com.example.chat", "Chat"),
            Some(element("AXTextField")),
        );
        let field = mac.look(&chat_app()).unwrap();
        assert!(!field.certain);
        assert_eq!(field.why, SecretWhy::AppInFront);
        assert_eq!(field.blocked_by.as_deref(), Some("Chat"));
    }

    #[test]
    fn an_app_without_an_accessibility_tree_is_asked_again_and_stays_in_doubt() {
        for holder in [one_password(), held_by(FRONT, "com.example.chat", "Chat")] {
            for unbuilt in [None, Some(element("AXScrollArea"))] {
                let mac = Fake::new(holder.clone(), unbuilt.clone());
                let field = mac.look(&chat_app()).unwrap();
                assert!(!field.certain);
                assert_eq!(field.why, SecretWhy::ElementUnknown);
                assert_eq!(field.blocked_by, holder.app_name);
                assert_eq!(mac.waited.get(), ASK_AGAIN * u32::from(ASK_AGAIN_TIMES));
                assert!(mac.waited.get() < BUDGET);

                // The tree gets there while it is asked.
                let mac = Fake::new(holder.clone(), unbuilt).then(element("AXTextArea"));
                assert_eq!(mac.look(&chat_app()), None);
            }
        }
    }

    #[test]
    fn a_terminal_that_holds_secure_input_itself_is_a_password_field() {
        for id in [
            "com.apple.Terminal",
            "com.googlecode.iterm2",
            "co.zeit.hyper",
        ] {
            let front = app(id, id == "co.zeit.hyper");
            let mac = Fake::new(held_by(FRONT, id, "Terminal"), Some(element("AXTextArea")));
            let field = mac.look(&front).unwrap();
            assert!(field.certain, "{id}");
            assert_eq!(field.why, SecretWhy::Terminal);
            assert_eq!(field.blocked_by.as_deref(), Some("Terminal"));
        }
    }

    #[test]
    fn an_app_that_draws_its_own_fields_stays_in_doubt_while_it_holds_secure_input() {
        let mac = Fake::new(
            held_by(FRONT, "com.example.drawn", "Drawn"),
            Some(element("AXTextArea")),
        );
        let field = mac.look(&app("com.example.drawn", false)).unwrap();
        assert!(!field.certain);
        assert_eq!(field.why, SecretWhy::AppInFront);
    }

    #[test]
    fn a_floating_panel_with_the_keyboard_is_a_password_field() {
        let holder = held_by(PANEL, "com.1password.1password", "1Password");
        // The app in front still tells of its own text, which has no keyboard now.
        let mac = Fake::new(holder.clone(), Some(element("AXTextArea")))
            .with_keyboard_in(Some(PANEL), Some(element("AXTextField")));
        let field = mac.look(&chat_app()).unwrap();
        assert!(field.certain);
        assert_eq!(field.why, SecretWhy::OtherWindow);
        assert_eq!(field.blocked_by.as_deref(), Some("1Password"));

        let mac = Fake::new(holder, Some(element("AXTextArea")))
            .with_keyboard_in(Some(PANEL), Some(password()));
        let field = mac.look(&chat_app()).unwrap();
        assert!(field.certain);
        assert_eq!(field.why, SecretWhy::SaysSo);

        // The panel of an app that does not hold secure input: a doubt.
        let mac = Fake::new(one_password(), Some(element("AXTextArea")))
            .with_keyboard_in(Some(PANEL), None);
        assert!(!mac.look(&chat_app()).unwrap().certain);
    }

    #[test]
    fn a_password_window_of_the_system_is_a_password_field() {
        let agent = held_by(PANEL, "com.apple.SecurityAgent", "SecurityAgent");
        let mac = Fake::new(agent.clone(), Some(element("AXTextArea")))
            .with_keyboard_in(Some(PANEL), None);
        let field = mac.look(&chat_app()).unwrap();
        assert!(field.certain);
        assert_eq!(field.why, SecretWhy::SystemDialog);
        assert_eq!(field.blocked_by.as_deref(), Some(BLOCKED_BY_SYSTEM));

        // It is open, and macOS says that the keyboard is in the app in front.
        let field = Fake::new(agent, Some(element("AXTextArea")))
            .look(&chat_app())
            .unwrap();
        assert!(!field.certain);

        let locked = Holder {
            screen_locked: true,
            ..held_by(BEHIND, LOGIN_WINDOW, "loginwindow")
        };
        let field = Fake::new(locked, Some(element("AXTextArea")))
            .look(&chat_app())
            .unwrap();
        assert!(field.certain);
    }

    #[test]
    fn a_look_that_cannot_see_the_keyboard_stays_in_doubt() {
        let mac =
            Fake::new(one_password(), Some(element("AXTextArea"))).with_keyboard_in(None, None);
        let field = mac.look(&chat_app()).unwrap();
        assert!(!field.certain);
        assert_eq!(field.why, SecretWhy::FocusUnknown);
        assert_eq!(field.blocked_by.as_deref(), Some("1Password"));
    }

    #[test]
    fn asking_this_mac_for_the_holder_is_quick_and_agrees_with_its_switch() {
        let _ = holder();
        let started = Instant::now();
        let found = holder();
        let took = started.elapsed();
        println!("the holder took {took:?}, in the registry {:?}", {
            let started = Instant::now();
            let _ = holder_in_registry();
            started.elapsed()
        });
        assert!(took < BUDGET);
        println!("a session on the screen: {}", session_on_screen().is_some());
        if !ax::is_secure_event_input_enabled() {
            assert_eq!(found.pid, None);
        }
    }
}
