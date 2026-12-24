//! The text field a dictation was pasted into, read again while the user may correct a name in it.
//!
//! The app tells when its text, its cursor or the focus changes (`AXObserver`), so nothing is
//! asked of it while nothing happens. Every read asks first whether the same field still has the
//! focus, reads only the range it is given, and gives up when its time is over.

use crate::macos::{ax, front_app};
use inflect_core::{AppContext, FieldNews, FieldRead, FieldText, PastedField};
use objc2_app_kit::NSWorkspace;
use objc2_application_services::{AXError, AXObserver, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{
    CFNumber, CFRange, CFRetained, CFRunLoop, CFString, kCFRunLoopDefaultMode,
};
use std::cell::Cell;
use std::ffi::c_void;
use std::ops::Range;
use std::ptr::{self, NonNull};
use std::time::{Duration, Instant};

// `AXNotificationConstants.h`. The Rust bindings leave these out.
const VALUE_CHANGED: &str = "AXValueChanged";
const CURSOR_MOVED: &str = "AXSelectedTextChanged";
const FIELD_GONE: &str = "AXUIElementDestroyed";
const FOCUS_MOVED: &str = "AXFocusedUIElementChanged";
const APP_LEFT: &str = "AXApplicationDeactivated";

/// The most one read may take, all its questions to the app together.
const READ_BUDGET: Duration = Duration::from_millis(150);
/// The most one question may take while the notifications are asked for.
const OBSERVE_TIMEOUT_SECS: f32 = 0.1;

/// What the app told since the last wait. The callback writes it on the thread that waits.
#[derive(Default)]
struct News {
    changed: Cell<bool>,
    focus: Cell<bool>,
    left: Cell<bool>,
}

pub struct AxPastedField {
    element: CFRetained<AXUIElement>,
    pid: libc::pid_t,
    is_electron: bool,
    /// Off only for a test, whose window never comes to the front.
    needs_focus: bool,
    /// The app told that the user left it or that the field is gone. The system can name the app
    /// as the one in front for a moment longer.
    is_left: bool,
    observer: Option<CFRetained<AXObserver>>,
    // The observer holds a pointer to it.
    news: Box<News>,
}

/// The field with the focus in the app in front, if that is still `app`.
pub fn pasted_field(app: &AppContext) -> Option<Box<dyn PastedField>> {
    let info = front_app::frontmost_app_info()?;
    if info.bundle_id != app.bundle_id || ax::is_secure_event_input_enabled() {
        return None;
    }
    let element = ax::focused_element_for_app(info.pid, info.is_electron)?;
    if ax::is_element_secure(&element) {
        return None;
    }
    let mut field = AxPastedField::of(element, info.pid);
    field.is_electron = info.is_electron;
    field.needs_focus = true;
    Some(Box::new(field))
}

impl AxPastedField {
    /// `element` whether or not it has the focus. Apps go through `pasted_field`.
    pub fn of(element: CFRetained<AXUIElement>, pid: libc::pid_t) -> Self {
        let news = Box::<News>::default();
        let observer = observe(&element, pid, &news);
        Self {
            element,
            pid,
            is_electron: false,
            needs_focus: false,
            is_left: false,
            observer,
            news,
        }
    }

    /// Whether the app tells about changes.
    pub fn is_told(&self) -> bool {
        self.observer.is_some()
    }

    fn is_in_front(&self) -> bool {
        !self.is_left && (!self.needs_focus || front_pid() == Some(self.pid))
    }

    fn has_focus(&self) -> bool {
        !self.needs_focus
            || ax::focused_element_for_app(self.pid, self.is_electron)
                .is_some_and(|focused| *focused == *self.element)
    }

    fn string(&self, range: Range<usize>) -> Option<String> {
        if range.is_empty() {
            return Some(String::new());
        }
        let mut wanted = CFRange {
            location: range.start as isize,
            length: range.len() as isize,
        };
        // SAFETY: `wanted` is a `CFRange`, the type named.
        let wanted =
            unsafe { AXValue::new(AXValueType::CFRange, NonNull::from(&mut wanted).cast()) }?;
        ax::copy_parameterized_string(&self.element, "AXStringForRange", &wanted)
    }

    fn length_in_markers(&self) -> Option<usize> {
        let whole = ax::copy_parameterized_value(
            &self.element,
            "AXTextMarkerRangeForUIElement",
            &self.element,
        )?;
        let length =
            ax::copy_parameterized_value(&self.element, "AXLengthForTextMarkerRange", &whole)?;
        usize::try_from(length.downcast::<CFNumber>().ok()?.as_i64()?).ok()
    }

    fn text(&self, range: Range<usize>, deadline: Instant) -> Option<FieldText> {
        // Zero would mean the system's own wait, which is seconds.
        let may_wait = || {
            let left = deadline.saturating_duration_since(Instant::now());
            (!left.is_zero()).then(|| ax::set_messaging_timeout(&self.element, left.as_secs_f32()))
        };
        may_wait()?;
        let length = ax::copy_attribute_value(&self.element, "AXNumberOfCharacters")?
            .downcast::<CFNumber>()
            .ok()?
            .as_i64()?;
        let mut length = usize::try_from(length).ok()?;
        may_wait()?;
        let selected = selected_range(&self.element);
        let start = range.start.min(length);
        may_wait()?;
        let mut end = range.end.min(length);
        let mut text = self.string(start..end);
        if text.is_none() {
            // Chromium counts the breaks between paragraphs in the length and not in a range, and
            // reads nothing of a range that goes past the end. Its text markers count as it reads.
            may_wait()?;
            length = self.length_in_markers()?;
            end = range.end.min(length);
            may_wait()?;
            text = self.string(start.min(end)..end);
        }
        Some(FieldText {
            text: text?,
            start,
            at_end: end == length,
            cursor: selected
                .filter(|s| s.length == 0)
                .map(|s| s.location as usize),
        })
    }
}

impl PastedField for AxPastedField {
    fn cursor(&mut self) -> Option<usize> {
        ax::set_messaging_timeout(&self.element, READ_BUDGET.as_secs_f32());
        selected_range(&self.element)
            .filter(|s| s.length == 0)
            .map(|s| s.location as usize)
    }

    fn read(&mut self, range: Range<usize>) -> FieldRead {
        let deadline = Instant::now() + READ_BUDGET;
        if !self.is_in_front()
            || ax::is_secure_event_input_enabled()
            || !self.has_focus()
            || ax::is_element_secure(&self.element)
        {
            return FieldRead::Left;
        }
        self.text(range, deadline)
            .map_or(FieldRead::Unreadable, FieldRead::Text)
    }

    fn read_after_leaving(&mut self, range: Range<usize>) -> Option<FieldText> {
        if !self.is_in_front()
            || ax::is_secure_event_input_enabled()
            || ax::is_element_secure(&self.element)
        {
            return None;
        }
        self.text(range, Instant::now() + READ_BUDGET)
    }

    fn is_back(&mut self) -> bool {
        if front_pid() != Some(self.pid) || !self.has_focus() {
            return false;
        }
        self.is_left = false;
        self.news.left.set(false);
        self.news.focus.set(false);
        true
    }

    fn wait(&mut self, at_most: Duration) -> FieldNews {
        if self.observer.is_none() {
            std::thread::sleep(at_most);
        } else {
            let deadline = Instant::now() + at_most;
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                // SAFETY: A constant of CoreFoundation.
                let mode = unsafe { kCFRunLoopDefaultMode };
                // Comes back after the first thing the app tells.
                CFRunLoop::run_in_mode(mode, left.as_secs_f64(), true);
                let news = &self.news;
                if news.changed.get() || news.focus.get() || news.left.get() || left.is_zero() {
                    break;
                }
            }
        }
        let changed = self.news.changed.take();
        // An app can move the focus without the user: within a field, or away and back.
        let focus_moved = self.news.focus.take() && !self.has_focus();
        self.is_left |= self.news.left.take();
        if focus_moved || !self.is_in_front() {
            FieldNews::Left
        } else if changed {
            FieldNews::Changed
        } else {
            FieldNews::Nothing
        }
    }
}

impl Drop for AxPastedField {
    fn drop(&mut self) {
        let Some(observer) = self.observer.take() else {
            return;
        };
        // Taken off the run loop before `news` goes, so no callback can come after it.
        if let Some(run_loop) = CFRunLoop::current() {
            // SAFETY: The observer is valid, and the mode is a constant of CoreFoundation.
            let (source, mode) = unsafe { (observer.run_loop_source(), kCFRunLoopDefaultMode) };
            run_loop.remove_source(Some(&source), mode);
        }
    }
}

fn front_pid() -> Option<libc::pid_t> {
    objc2::rc::autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace()
            .frontmostApplication()
            .map(|app| app.processIdentifier())
    })
}

fn selected_range(element: &AXUIElement) -> Option<CFRange> {
    let selected = ax::copy_attribute_value(element, "AXSelectedTextRange")?
        .downcast::<AXValue>()
        .ok()?;
    let mut range = CFRange {
        location: 0,
        length: 0,
    };
    // SAFETY: `range` is a `CFRange`, the type asked for.
    let is_range =
        unsafe { selected.value(AXValueType::CFRange, NonNull::from(&mut range).cast()) };
    (is_range && range.location >= 0).then_some(range)
}

/// Asks the app to tell this thread about changes in `element`. `None` when it does not tell about
/// its text, and then the caller looks again now and then.
fn observe(element: &AXUIElement, pid: libc::pid_t, news: &News) -> Option<CFRetained<AXObserver>> {
    let mut raw: *mut AXObserver = ptr::null_mut();
    // SAFETY: `raw` is stack storage; on success the system hands over one reference.
    let err = unsafe { AXObserver::create(pid, Some(told), NonNull::from(&mut raw)) };
    if err != AXError::Success {
        return None;
    }
    // SAFETY: Create rule grants ownership of one retain count.
    let observer = unsafe { CFRetained::from_raw(NonNull::new(raw)?) };
    let info = ptr::from_ref(news).cast_mut().cast::<c_void>();
    ax::set_messaging_timeout(element, OBSERVE_TIMEOUT_SECS);
    // SAFETY: Valid pid and standard AX constructor.
    let app = unsafe { AXUIElement::new_application(pid) };
    ax::set_messaging_timeout(&app, OBSERVE_TIMEOUT_SECS);
    let ask = |of: &AXUIElement, what: &str| {
        let what = CFString::from_str(what);
        // SAFETY: `info` points to the field's own `News`, which outlives the observer: `Drop`
        // takes the observer off the run loop first.
        let err = unsafe { observer.add_notification(of, &what, info) };
        err == AXError::Success
    };
    if !ask(element, VALUE_CHANGED) {
        return None;
    }
    ask(element, CURSOR_MOVED);
    ask(element, FIELD_GONE);
    ask(&app, FOCUS_MOVED);
    ask(&app, APP_LEFT);
    let run_loop = CFRunLoop::current()?;
    // SAFETY: The observer is valid, and the mode is a constant of CoreFoundation.
    let (source, mode) = unsafe { (observer.run_loop_source(), kCFRunLoopDefaultMode) };
    run_loop.add_source(Some(&source), mode);
    Some(observer)
}

unsafe extern "C-unwind" fn told(
    _observer: NonNull<AXObserver>,
    _element: NonNull<AXUIElement>,
    what: NonNull<CFString>,
    info: *mut c_void,
) {
    // SAFETY: `info` is the `News` given to `add_notification`, alive while the observer is.
    let Some(news) = (unsafe { info.cast::<News>().as_ref() }) else {
        return;
    };
    // SAFETY: The system passes a valid string for the time of the call.
    let what = unsafe { what.as_ref() }.to_string();
    if what == VALUE_CHANGED || what == CURSOR_MOVED {
        news.changed.set(true);
    } else if what == FOCUS_MOVED {
        news.focus.set(true);
    } else {
        news.left.set(true);
    }
}
