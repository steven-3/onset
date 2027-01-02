//! The text field a dictation was pasted into, read again while the user may correct a name in it.
//!
//! It asks the app about once a second instead of being told: Windows would tell on a thread of its
//! own, for every letter, and not every app does. Every read asks first whether the same field
//! still has the focus and takes no password. Engine-side this runs on the `inflect-learn` thread,
//! so an app that hangs holds up that thread and no dictation.

use crate::windows::field_logic::{LONGEST, part, units_to_read};
use crate::windows::front_app::front_app_current;
use crate::windows::uia::{self, Com};
use inflect_core::{AppContext, FieldNews, FieldRead, FieldText, PastedField};
use std::ops::Range;
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationTextRange,
    TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, UIA_TextPatternId,
};

/// The most one read may take. An app that has not answered by then is asked nothing more.
const READ_BUDGET: Duration = Duration::from_millis(150);

pub struct UiaPastedField {
    element: IUIAutomationElement,
    text: IUIAutomationTextPattern,
    automation: IUIAutomation,
    pid: u32,
    is_left: bool,
    // Last: the interfaces go before it.
    _com: Com,
}

/// The field with the focus in the app in front, if that is still `app`.
pub fn pasted_field(app: &AppContext) -> Option<Box<dyn PastedField>> {
    let pid = uia::front_pid().filter(|&pid| pid != std::process::id())?;
    let front = front_app_current().ok().flatten()?;
    if front.is_secure_field || front.bundle_id != app.bundle_id {
        return None;
    }
    let com = Com::start()?;
    let automation = uia::automation(&com)?;
    let element = uia::focused_element(&automation)?;
    // SAFETY: A live interface of this thread.
    let text: IUIAutomationTextPattern =
        unsafe { element.GetCurrentPatternAs(UIA_TextPatternId) }.ok()?;
    (uia::front_pid() == Some(pid)).then(|| {
        Box::new(UiaPastedField {
            element,
            text,
            automation,
            pid,
            is_left: false,
            _com: com,
        }) as Box<dyn PastedField>
    })
}

impl UiaPastedField {
    fn is_in_front(&self) -> bool {
        uia::front_pid() == Some(self.pid)
    }

    /// `None` when a password field has the focus, or nobody says what has it.
    fn has_focus(&self) -> Option<bool> {
        let focused = uia::focused_element(&self.automation)?;
        // SAFETY: Live interfaces of this thread, here and below.
        let same = unsafe { self.automation.CompareElements(&focused, &self.element) };
        Some(same.ok()?.as_bool())
    }

    fn cursor_until(&self, deadline: Instant) -> Option<usize> {
        let in_time = || (Instant::now() < deadline).then_some(());
        unsafe {
            in_time()?;
            let selected = self.text.GetSelection().ok()?;
            if selected.Length().ok()? != 1 {
                return None;
            }
            let caret = selected.GetElement(0).ok()?;
            in_time()?;
            let length = caret.CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                &caret,
                TextPatternRangeEndpoint_End,
            );
            if length.ok()? != 0 {
                return None;
            }
            in_time()?;
            let before = self.text.DocumentRange().ok()?;
            before
                .MoveEndpointByRange(
                    TextPatternRangeEndpoint_End,
                    &caret,
                    TextPatternRangeEndpoint_Start,
                )
                .ok()?;
            in_time()?;
            let units = text_of(&before, LONGEST + 1)?.len();
            (units <= LONGEST).then_some(units)
        }
    }

    fn part(&self, range: Range<usize>) -> Option<FieldText> {
        let deadline = Instant::now() + READ_BUDGET;
        let units = units_to_read(&range)?;
        let cursor = self.cursor_until(deadline);
        if Instant::now() >= deadline {
            return None;
        }
        let whole = unsafe { self.text.DocumentRange() }.ok()?;
        Some(part(&text_of(&whole, units)?, range, cursor))
    }
}

fn text_of(range: &IUIAutomationTextRange, units: usize) -> Option<Vec<u16>> {
    // SAFETY: A live interface of this thread.
    let text = unsafe { range.GetText(i32::try_from(units).ok()?) }.ok()?;
    Some(text.iter().copied().take(units).collect())
}

impl PastedField for UiaPastedField {
    fn cursor(&mut self) -> Option<usize> {
        if !self.is_in_front() || uia::is_secret(&self.element) {
            return None;
        }
        self.cursor_until(Instant::now() + READ_BUDGET)
    }

    fn read(&mut self, range: Range<usize>) -> FieldRead {
        if !self.is_in_front() || self.has_focus() != Some(true) || uia::is_secret(&self.element) {
            self.is_left = true;
            return FieldRead::Left;
        }
        self.part(range)
            .map_or(FieldRead::Unreadable, FieldRead::Text)
    }

    fn read_after_leaving(&mut self, range: Range<usize>) -> Option<FieldText> {
        let may_read = self.is_in_front()
            // Nothing is read while a password field has the focus.
            && uia::focused_element(&self.automation).is_some()
            && !uia::is_secret(&self.element);
        may_read.then(|| self.part(range)).flatten()
    }

    fn is_back(&mut self) -> bool {
        self.is_left = !self.is_in_front() || self.has_focus() != Some(true);
        !self.is_left
    }

    fn wait(&mut self, at_most: Duration) -> FieldNews {
        if !self.is_left {
            thread::sleep(at_most);
        }
        self.is_left |= !self.is_in_front();
        if self.is_left {
            FieldNews::Left
        } else {
            FieldNews::Nothing
        }
    }
}
