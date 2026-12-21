//! Shows a standard Windows message box on a thread of its own. A box runs its own message loop
//! until it is answered, and the window thread has to go on hiding the bar and answering setup.

use crate::first_run::Dialog;
use crate::observer::{QueuedEvent, UiMailbox};
use crate::presenter::AppEvent;
use crate::process::to_wide;
use std::ptr;
use std::sync::Arc;
use std::thread;
use std::time::Instant;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDOK, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND,
    MB_TOPMOST, MB_YESNO, MessageBoxW,
};
use windows_sys::core::w;

/// Shows `dialog` and pushes `AppEvent::DialogClosed` when it is answered.
pub(crate) fn show(dialog: Dialog, mailbox: Arc<UiMailbox>, origin: Instant) {
    let answer = move |mailbox: &UiMailbox, dialog, yes| {
        mailbox.push(QueuedEvent {
            event: AppEvent::DialogClosed { dialog, yes },
            at: origin.elapsed(),
        });
    };
    let shown = dialog.clone();
    let shown_mailbox = Arc::clone(&mailbox);
    let spawned = thread::Builder::new()
        .name("inflect-dialog".to_owned())
        .spawn(move || {
            let text = to_wide(&shown.text());
            // Above the other windows, so that nobody misses it.
            let mut flags = MB_TOPMOST;
            flags |= if shown.is_question() {
                MB_YESNO | MB_ICONQUESTION
            } else if shown.is_warning() {
                MB_OK | MB_ICONWARNING
            } else {
                MB_OK | MB_ICONINFORMATION
            };
            if shown.takes_focus() {
                flags |= MB_SETFOREGROUND;
            }
            // SAFETY: NUL-terminated text and title, and no owner window.
            let button = unsafe { MessageBoxW(ptr::null_mut(), text.as_ptr(), w!("Onset"), flags) };
            // Zero means that Windows could not show it.
            let yes = (button != 0).then_some(matches!(button, IDYES | IDOK));
            answer(&shown_mailbox, shown, yes);
        });
    if spawned.is_err() {
        answer(&mailbox, dialog, None);
    }
}
