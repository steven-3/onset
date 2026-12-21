//! The recent dictations as the engine's History holds them, read on the recent reader's
//! thread, and the copy of a chosen one, made on the window thread from the words the menu
//! showed.

use crate::menu_reader::MenuSource;
use crate::recent::{RECENT_COUNT, RecentEntry, RecentList};
use inflect_engine::{Engine, HistoryQuery};
use inflect_platform::windows::clipboard::write_clipboard_text;
use inflect_platform::windows::clipboard_logic::{
    PASTEBOARD_ENV, PasteboardTarget, resolve_pasteboard_target, write_private_pasteboard,
};

pub struct EngineRecentSource {
    pub engine: Engine,
}

impl MenuSource for EngineRecentSource {
    type List = RecentList;

    fn read(&self) -> RecentList {
        let settings = self.engine.settings();
        if !settings.history.enabled {
            return RecentList::Off;
        }
        // Only the newest entries. History reads them from the end of its file, so the read
        // costs the same however long History has grown.
        let query = HistoryQuery {
            limit: Some(RECENT_COUNT as u32),
            ..HistoryQuery::default()
        };
        match self.engine.query_history(&query) {
            Ok(entries) => RecentList::Entries {
                entries: entries.into_iter().map(RecentEntry::new).collect(),
                paste_at_cursor: settings.paste.paste_at_cursor,
            },
            Err(_) => RecentList::Unreadable,
        }
    }
}

/// Copies `text` where a dictation that is only copied goes: the clipboard, or for tests the
/// private pasteboard file `INFLECT_PASTEBOARD` names, as the engine and the Mac menu do. Opening
/// a busy clipboard waits at most 100 ms. The copy stays in Windows clipboard history, as Ctrl+C
/// would leave it: the user asked for these words to keep, and a dictation kept from a password
/// field is never copied here. The error names the clipboard's failure, never the words.
pub fn copy_to_clipboard(text: &str) -> inflect_core::Result<()> {
    let board = std::env::var(PASTEBOARD_ENV).ok();
    match resolve_pasteboard_target(&std::env::temp_dir(), board.as_deref(), false) {
        PasteboardTarget::PrivateFile(path) => write_private_pasteboard(&path, text),
        PasteboardTarget::SystemClipboard => write_clipboard_text(text, false).map(|_| ()),
    }
}
