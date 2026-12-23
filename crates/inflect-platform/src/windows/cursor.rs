//! Asks the focused field for the character before the cursor, first through UI Automation, then
//! with messages if it is a plain edit control. What it reads is the user's text: it is never
//! logged, and never kept past the answer.

use crate::windows::cursor_logic::{
    BeforeCaret, CaretRange, CursorReader, before_caret, edit_units_to_read, is_plain_edit,
    last_char,
};
use crate::windows::front_app::{FocusedControl, foreground_thread_and_pid};
use crate::windows::front_app_logic::is_win32_password_edit;
use std::hint::black_box;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationCacheRequest,
    IUIAutomationTextPattern, IUIAutomationTextRange, TextPatternRangeEndpoint_End,
    TextPatternRangeEndpoint_Start, TextUnit_Character, TextUnit_Line, UIA_IsPasswordPropertyId,
    UIA_TextPatternId,
};
use windows::core::Interface;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Globalization::{CP_ACP, CPINFO, GetCPInfo};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsWindowUnicode, SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT, SendMessageTimeoutW, WM_GETTEXT,
};

const EM_GETSEL: u32 = 0x00B0;
const EM_GETPASSWORDCHAR: u32 = 0x00D2;

/// When UI Automation gives up on an app that does not answer. The dictation went ahead long
/// before. An app asked for the first time may need more than the dictation waits, and is then
/// ready for the next one.
const GIVE_UP_AFTER_MS: u32 = 500;

fn reader() -> &'static CursorReader {
    static READER: OnceLock<CursorReader> = OnceLock::new();
    READER.get_or_init(|| {
        CursorReader::start(|| {
            let automation = Automation::new();
            move |until| look(automation.as_ref(), until)
        })
    })
}

/// Loads UI Automation ahead of the first read. Asks no app.
pub fn warm() {
    reader();
}

/// The character right before the cursor in the focused field of the app in front. `None` when
/// nothing is there, when text is selected, in a password field, or when the app has not told
/// within `budget`.
pub fn char_before_cursor(budget: Duration) -> Option<char> {
    reader().read(budget)
}

fn look(automation: Option<&Automation>, until: Instant) -> Option<char> {
    let (thread_id, pid) = foreground_thread_and_pid()?;
    // Nothing is pasted into Onset's own windows, and asking them could hold up their thread.
    // SAFETY: Passive query for this process's own ID.
    if pid == unsafe { GetCurrentProcessId() } {
        return None;
    }
    let control = FocusedControl::of_thread(thread_id);
    if control
        .as_ref()
        .is_some_and(|control| is_win32_password_edit(&control.class_name, control.style))
    {
        return None;
    }
    let told = automation.map_or(BeforeCaret::Unknown, |automation| automation.ask(until));
    match told {
        BeforeCaret::Char(c) => Some(c),
        BeforeCaret::Nothing => None,
        BeforeCaret::Unknown => control
            .filter(|control| is_plain_edit(&control.class_name))
            .and_then(|control| char_before_edit_cursor(control.hwnd, until)),
    }
}

fn time_left(until: Instant) -> Option<Duration> {
    let left = until.saturating_duration_since(Instant::now());
    (!left.is_zero()).then_some(left)
}

struct Automation {
    automation: IUIAutomation,
    /// Brings the password mark and the text along with the focused field, in one question.
    wanted: IUIAutomationCacheRequest,
}

impl Automation {
    fn new() -> Option<Self> {
        // SAFETY: Standard COM setup. This thread keeps COM for as long as it runs, and every
        // interface below stays on it.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            if let Ok(limits) = automation.cast::<IUIAutomation2>() {
                let _ = limits.SetConnectionTimeout(GIVE_UP_AFTER_MS);
                let _ = limits.SetTransactionTimeout(GIVE_UP_AFTER_MS);
            }
            let wanted = automation.CreateCacheRequest().ok()?;
            wanted.AddProperty(UIA_IsPasswordPropertyId).ok()?;
            wanted.AddPattern(UIA_TextPatternId).ok()?;
            Some(Self { automation, wanted })
        }
    }

    fn ask(&self, until: Instant) -> BeforeCaret {
        self.ask_for_caret(until)
            .map_or(BeforeCaret::Unknown, |caret| match caret {
                Some(mut caret) => before_caret(&mut caret),
                None => BeforeCaret::Nothing,
            })
    }

    /// The caret or the selection of the focused field. `Some(None)` for a password field and for
    /// several selections.
    fn ask_for_caret(&self, until: Instant) -> Option<Option<UiaRange>> {
        time_left(until)?;
        // SAFETY: Calls on live interfaces of this thread.
        unsafe {
            let field = self
                .automation
                .GetFocusedElementBuildCache(&self.wanted)
                .ok()?;
            if field.CachedIsPassword().ok()?.as_bool() {
                return Some(None);
            }
            let text: IUIAutomationTextPattern =
                field.GetCachedPatternAs(UIA_TextPatternId).ok()?;
            time_left(until)?;
            let selected = text.GetSelection().ok()?;
            match selected.Length().ok()? {
                0 => None,
                1 => Some(Some(UiaRange {
                    range: selected.GetElement(0).ok()?,
                    until,
                })),
                _ => Some(None),
            }
        }
    }
}

struct UiaRange {
    range: IUIAutomationTextRange,
    until: Instant,
}

impl CaretRange for UiaRange {
    fn is_empty(&self) -> Option<bool> {
        time_left(self.until)?;
        // SAFETY: A live interface of this thread, here and below.
        let length = unsafe {
            self.range.CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                &self.range,
                TextPatternRangeEndpoint_End,
            )
        };
        Some(length.ok()? == 0)
    }

    fn starts_a_line(&self) -> Option<bool> {
        time_left(self.until)?;
        let line = unsafe { self.range.Clone() }.ok()?;
        unsafe { line.ExpandToEnclosingUnit(TextUnit_Line) }.ok()?;
        time_left(self.until)?;
        let to_line_start = unsafe {
            line.CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                &self.range,
                TextPatternRangeEndpoint_Start,
            )
        };
        Some(to_line_start.ok()? >= 0)
    }

    fn reach_back(&mut self) -> Option<bool> {
        time_left(self.until)?;
        let moved = unsafe {
            self.range
                .MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1)
        };
        Some(moved.ok()? != 0)
    }

    fn first_two_units(&self) -> Option<Vec<u16>> {
        time_left(self.until)?;
        Some(unsafe { self.range.GetText(2) }.ok()?.to_vec())
    }
}

fn char_before_edit_cursor(hwnd: HWND, until: Instant) -> Option<char> {
    // SAFETY: Passive query; `hwnd` may be gone by now, which reads as "not Unicode".
    if unsafe { IsWindowUnicode(hwnd) } == 0 && !one_byte_is_one_char() {
        return None;
    }
    if send(hwnd, EM_GETPASSWORDCHAR, 0, 0, until)? != 0 {
        return None;
    }
    let (mut start, mut end) = (0u32, 0u32);
    // Windows copies the two numbers back from the other process.
    send(
        hwnd,
        EM_GETSEL,
        (&raw mut start) as usize,
        (&raw mut end) as isize,
        until,
    )?;
    let units = edit_units_to_read(start, end)?;
    let mut text = vec![0u16; units + 1];
    let copied = send(
        hwnd,
        WM_GETTEXT,
        text.len(),
        text.as_mut_ptr() as isize,
        until,
    );
    let before = (copied == Some(units))
        .then(|| last_char(&text[units.saturating_sub(2)..units]))
        .flatten();
    text.fill(0);
    black_box(&text);
    before
}

/// An edit control without Unicode counts bytes.
fn one_byte_is_one_char() -> bool {
    let mut info = CPINFO::default();
    // SAFETY: `info` is valid writable storage.
    unsafe { GetCPInfo(CP_ACP, &mut info) != 0 && info.MaxCharSize == 1 }
}

/// Sends a message to a window of another process, for at most the time left.
fn send(hwnd: HWND, message: u32, wparam: usize, lparam: isize, until: Instant) -> Option<usize> {
    let left = time_left(until)?;
    let mut answer = 0usize;
    // SAFETY: The pointers in `wparam` and `lparam`, if the message takes any, are valid for the
    // sizes the message gives. The system copies between the processes, and only while this call
    // waits.
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            message,
            wparam,
            lparam,
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            (left.as_millis() as u32).max(1),
            &mut answer,
        )
    };
    (sent != 0).then_some(answer)
}
