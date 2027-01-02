//! UI Automation, as every reader of other apps uses it.

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement,
};
use windows::core::Interface;

use crate::windows::front_app::{foreground_thread_and_pid, is_focused_control_password};
use std::marker::PhantomData;

/// When UI Automation gives up on an app that does not answer. No dictation waits that long: every
/// read is on a thread of its own.
const GIVE_UP_AFTER_MS: u32 = 500;

/// COM on this thread, for as long as it lives. Whoever holds interfaces drops them before it.
pub struct Com(PhantomData<*const ()>);

impl Com {
    pub fn start() -> Option<Self> {
        // SAFETY: Standard COM setup, undone in `drop`.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .ok()?;
        Some(Self(PhantomData))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: `start` succeeded on this thread.
        unsafe { CoUninitialize() }
    }
}

/// UI Automation with a time limit on every question. The caller holds a `Com`.
pub fn automation(_com: &Com) -> Option<IUIAutomation> {
    // SAFETY: COM runs on this thread.
    let automation: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.ok()?;
    if let Ok(limits) = automation.cast::<IUIAutomation2>() {
        // SAFETY: A live interface of this thread.
        unsafe {
            let _ = limits.SetConnectionTimeout(GIVE_UP_AFTER_MS);
            let _ = limits.SetTransactionTimeout(GIVE_UP_AFTER_MS);
        }
    }
    Some(automation)
}

/// The process of the app in front.
pub fn front_pid() -> Option<u32> {
    foreground_thread_and_pid().map(|(_, pid)| pid)
}

/// The focused element, unless it takes a password or does not say that it does not.
pub fn focused_element(automation: &IUIAutomation) -> Option<IUIAutomationElement> {
    let (thread_id, _) = foreground_thread_and_pid()?;
    if is_focused_control_password(thread_id) {
        return None;
    }
    // SAFETY: A live interface of this thread.
    let element = unsafe { automation.GetFocusedElement() }.ok()?;
    (!is_secret(&element)).then_some(element)
}

pub fn is_secret(element: &IUIAutomationElement) -> bool {
    // SAFETY: A live interface of this thread.
    unsafe { element.CurrentIsPassword() }.map_or(true, |is_password| is_password.as_bool())
}
