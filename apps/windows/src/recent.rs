//! The recent dictations part of the tray menu: what each item says and which one may be chosen.
//! The words come from dictation, so they are cleaned, cut and escaped here before they reach a
//! menu item, and the words of a dictation kept from a password field never do.

use crate::tray_model::{TrayCommand, TrayMenuItem};
use inflect_core::{HistoryEntry, HistoryStatus, NotPastedReason};
use std::time::Duration;

/// How many dictations the menu lists, newest first, as on the Mac.
pub const RECENT_COUNT: usize = 2;

/// The most characters of a dictation's words, or of a mode's name, that its item shows, the
/// ellipsis included.
pub const PREVIEW_MAX_CHARS: usize = 40;

/// How long opening the menu waits for a fresh read of History when no dictation is in progress.
/// A read takes the newest lines from the end of History's file and is done in milliseconds. It
/// waits longer only when History's thread is busy saving or tidying, or another Onset process
/// holds History's lock. Then the menu opens after this wait with the list read before.
pub const MENU_READ_WAIT: Duration = Duration::from_millis(200);

const LOADING: &str = "Loading recent dictations…";
const UNREADABLE: &str = "Could not read recent dictations";
const HISTORY_OFF: &str = "History is off";
const FIRST_DICTATION: &str = "Your first dictation will appear here.";
const COPIED_DICTATIONS: &str = "Dictations will be copied to the clipboard.";
const KEPT_FROM_PASSWORD_FIELD: &str = "Kept from a password field";
const NO_WORDS: &str = "No words";

/// One dictation as the menu shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentEntry {
    pub created_at: u64,
    pub status: HistoryStatus,
    /// The words choosing the item copies. `None` for a dictation kept from a password field.
    words: Option<String>,
}

impl RecentEntry {
    /// Keeps what the menu shows and copies of `entry`, so a choice copies the words it showed
    /// without asking History again. The words of a dictation kept from a password field are
    /// dropped here, so no menu text, copy or other string made from this can hold them. A NUL
    /// goes too: the clipboard takes no text with one, and no speech model writes one on purpose.
    pub fn new(entry: HistoryEntry) -> Self {
        let words = (!kept_from_password_field(&entry)).then(|| entry.final_text.replace('\0', ""));
        Self {
            created_at: entry.created_at,
            status: entry.status,
            words,
        }
    }
}

/// What the recent part shows, as History gave it when it was last read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecentList {
    /// History is off in settings.
    Off,
    /// The newest dictations, newest first.
    Entries {
        entries: Vec<RecentEntry>,
        paste_at_cursor: bool,
    },
    /// History could not be read.
    Unreadable,
}

/// Whether a password field was part of the dictation. The menu never shows or copies its words.
pub fn kept_from_password_field(entry: &HistoryEntry) -> bool {
    entry.sensitive || entry.status == HistoryStatus::NotPasted(NotPastedReason::SecureField)
}

/// The words choosing the item at `slot` of the `list` the menu showed copies, or `None` when its
/// item was disabled. While a dictation is in progress the clipboard is the dictation's, so
/// nothing is copied, even for an item chosen before the dictation started.
pub fn text_to_copy(
    list: Option<&RecentList>,
    slot: usize,
    session_in_progress: bool,
) -> Option<&str> {
    let Some(RecentList::Entries { entries, .. }) = list else {
        return None;
    };
    let words = entries
        .get(slot)
        .filter(|_| slot < RECENT_COUNT)?
        .words
        .as_deref()?;
    (!session_in_progress && !one_line_preview(words).is_empty()).then_some(words)
}

/// How long opening the menu waits for a fresh read of History. While a dictation is in progress
/// it does not wait, so Stop shows at once: the menu asks for a read and shows the list it has.
pub fn menu_read_wait(session_in_progress: bool) -> Duration {
    if session_in_progress {
        Duration::ZERO
    } else {
        MENU_READ_WAIT
    }
}

/// Plain words for a dictation whose text never reached the app, as on the Mac.
pub fn status_label(status: HistoryStatus) -> Option<&'static str> {
    match status {
        HistoryStatus::Delivered => None,
        HistoryStatus::NotPasted(_) => Some("Not pasted"),
        HistoryStatus::Cancelled => Some("Cancelled"),
    }
}

/// The recent part of the menu for `list`, or one disabled line that says why it lists nothing.
/// `None` means no read of History has finished yet. `time` formats a dictation's time from
/// milliseconds since the Unix epoch, with seconds when its second argument is true.
pub fn recent_menu_items(
    list: Option<&RecentList>,
    session_in_progress: bool,
    time: &dyn Fn(u64, bool) -> String,
) -> Vec<TrayMenuItem> {
    let (entries, paste_at_cursor) = match list {
        None => return vec![TrayMenuItem::Note(LOADING.to_owned())],
        Some(RecentList::Off) => return vec![TrayMenuItem::Note(HISTORY_OFF.to_owned())],
        Some(RecentList::Unreadable) => return vec![TrayMenuItem::Note(UNREADABLE.to_owned())],
        Some(RecentList::Entries {
            entries,
            paste_at_cursor,
        }) => (entries, *paste_at_cursor),
    };
    if entries.is_empty() {
        let empty = if paste_at_cursor {
            FIRST_DICTATION
        } else {
            COPIED_DICTATIONS
        };
        return vec![TrayMenuItem::Note(empty.to_owned())];
    }
    let shown = &entries[..entries.len().min(RECENT_COUNT)];
    // Two dictations in the same minute are told apart by their seconds, as on the Mac. Every
    // time zone in use is a whole number of minutes from UTC, so this is the same local minute.
    let seconds = matches!(shown, [a, b] if a.created_at / 60_000 == b.created_at / 60_000);
    shown
        .iter()
        .enumerate()
        .map(|(slot, entry)| {
            let item_time = time(entry.created_at, seconds);
            dictation_item(slot, entry, &item_time, !session_in_progress)
        })
        .collect()
}

/// `choosable` is false while a dictation is in progress: every item then shows disabled.
fn dictation_item(slot: usize, entry: &RecentEntry, time: &str, choosable: bool) -> TrayMenuItem {
    let preview = entry.words.as_deref().map(one_line_preview);
    let (words, status, enabled) = match preview.as_deref() {
        None => (KEPT_FROM_PASSWORD_FIELD, None, false),
        Some("") => (NO_WORDS, status_label(entry.status), false),
        Some(preview) => (preview, status_label(entry.status), choosable),
    };
    let detail: Vec<&str> = status
        .into_iter()
        .chain(Some(time).filter(|time| !time.is_empty()))
        .collect();
    let mut text = escape_mnemonics(words);
    if !detail.is_empty() {
        text.push('\t');
        text.push_str(&escape_mnemonics(&detail.join(" · ")));
    }
    TrayMenuItem::Entry {
        command: TrayCommand::CopyDictation(slot),
        text,
        enabled,
    }
}

/// The words on one line: every run of spaces, tabs and line breaks becomes one space, and other
/// control characters go, since a NUL would end the menu text early, and so do direction
/// controls, which could reverse the text after them. Text longer than `PREVIEW_MAX_CHARS` is cut
/// and ends in an ellipsis. The cut counts `char`s after all that, so it never splits a
/// character, or the UTF-16 surrogate pair it becomes, and leaves no control behind.
pub(crate) fn one_line_preview(text: &str) -> String {
    one_line(text, PREVIEW_MAX_CHARS)
}

/// `one_line_preview` with another limit than `PREVIEW_MAX_CHARS`.
pub(crate) fn one_line(text: &str, max_chars: usize) -> String {
    let line = text
        .split_whitespace()
        .map(|word| {
            word.chars()
                .filter(|&c| !c.is_control() && !is_direction_control(c))
                .collect::<String>()
        })
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if line.chars().count() <= max_chars {
        return line;
    }
    let cut: String = line.chars().take(max_chars - 1).collect();
    // A joiner left at the end would join the ellipsis to the character before it.
    format!(
        "{}…",
        cut.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{200D}')
    )
}

/// Unicode's explicit direction marks, embeddings, overrides and isolates (Bidi_Control). Right
/// to left letters and the joiners inside emoji are not among them.
fn is_direction_control(c: char) -> bool {
    matches!(
        c,
        '\u{61C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

/// Doubles every `&`, which a menu would otherwise take as the mark of a keyboard shortcut.
pub(crate) fn escape_mnemonics(text: &str) -> String {
    text.replace('&', "&&")
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_core::{HistoryId, ModeId, ModelId, Timings};

    // Failure modes covered:
    // 1. A dictation kept from a password field (marked sensitive, or not pasted because the
    //    field takes passwords) shows its words in its item, can be chosen, has its words copied,
    //    or still has its words held by the menu's entry, where any later string could pick
    //    them up.
    // 2. A `&` in the words becomes a keyboard-shortcut mark: the menu hides it and underlines the
    //    next letter.
    // 3. Tabs and line breaks split the item or push words into the right-aligned time column;
    //    a NUL or another control character cuts the menu text short.
    // 4. Long words are not cut, are cut without an ellipsis, or are cut inside a character, so
    //    the UTF-16 menu text holds half a surrogate pair.
    // 5. "Not pasted" or "Cancelled" is missing, shows for a delivered dictation, or the time is
    //    missing; a time that could not be formatted leaves a stray separator.
    // 6. Two dictations in the same minute look alike because neither shows its seconds.
    // 7. More than two dictations are listed, they are not in the order History gave them
    //    (newest first), or an item's command points at another dictation's place.
    // 8. History off lists dictations or says nothing; an empty History says nothing or gives the
    //    paste hint when paste at cursor is off; a failed read claims History is empty; no read
    //    yet shows nothing.
    // 9. Words that clean away to nothing leave a blank item that can be chosen.
    // 10. Choosing an ordinary dictation copies the cut words shown instead of all of them.
    // 11. Two old entries that share an id copy the same words from both places, so choosing the
    //     older one copies the newer one's words.
    // 12. While a dictation is in progress, the menu waits on History before it shows Stop, or a
    //     recent dictation can be chosen and written to the clipboard the dictation is using.
    // 13. A NUL in the words makes the copy fail, since the clipboard takes no text with one.
    // 14. A direction control (such as U+202E) in the words reverses the menu text that follows
    //     it, or the cut keeps an opening control and drops the one that closes it.

    fn entry(id: &str, created_at: u64, text: &str) -> HistoryEntry {
        HistoryEntry {
            id: HistoryId::new(id),
            created_at,
            raw_text: text.to_owned(),
            final_text: text.to_owned(),
            mode: ModeId::clean(),
            model: ModelId::new("cohere"),
            app: None,
            audio_ms: 900,
            timings: Timings::default(),
            status: HistoryStatus::Delivered,
            sensitive: false,
            blocked_by: None,
            style: None,
            rewrite: None,
            made: None,
        }
    }

    fn at(hours: u64, minutes: u64, seconds: u64) -> u64 {
        (hours * 3600 + minutes * 60 + seconds) * 1000
    }

    /// A stand-in for the user's clock format: `9:03`, or `9:03:07` with seconds.
    fn clock(ms: u64, seconds: bool) -> String {
        let total = ms / 1000;
        let (h, m, s) = (total / 3600 % 24, total / 60 % 60, total % 60);
        if seconds {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{h}:{m:02}")
        }
    }

    fn listed(entries: Vec<HistoryEntry>) -> RecentList {
        RecentList::Entries {
            entries: entries.into_iter().map(RecentEntry::new).collect(),
            paste_at_cursor: true,
        }
    }

    fn dictation(slot: usize, text: &str, enabled: bool) -> TrayMenuItem {
        TrayMenuItem::Entry {
            command: TrayCommand::CopyDictation(slot),
            text: text.to_owned(),
            enabled,
        }
    }

    #[test]
    fn an_item_shows_its_words_on_one_line_then_its_status_and_time() {
        let list = listed(vec![
            HistoryEntry {
                status: HistoryStatus::Cancelled,
                ..entry("h3", at(10, 42, 5), "Send the\treport\r\nby  Friday\n")
            },
            HistoryEntry {
                status: HistoryStatus::NotPasted(NotPastedReason::DeliveryFailed),
                ..entry("h2", at(9, 51, 0), "Call\u{2028}Sam")
            },
        ]);
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![
                dictation(0, "Send the report by Friday\tCancelled · 10:42", true),
                dictation(1, "Call Sam\tNot pasted · 9:51", true),
            ]
        );

        let delivered = listed(vec![entry("h1", at(9, 3, 0), "Hello.")]);
        assert_eq!(
            recent_menu_items(Some(&delivered), false, &clock),
            vec![dictation(0, "Hello.\t9:03", true)]
        );

        // A time the system could not format leaves the status alone, or nothing after the words.
        let no_clock = |_: u64, _: bool| String::new();
        assert_eq!(
            recent_menu_items(Some(&list), false, &no_clock),
            vec![
                dictation(0, "Send the report by Friday\tCancelled", true),
                dictation(1, "Call Sam\tNot pasted", true),
            ]
        );
        assert_eq!(
            recent_menu_items(Some(&delivered), false, &no_clock),
            vec![dictation(0, "Hello.", true)]
        );
    }

    #[test]
    fn an_ampersand_stays_a_character() {
        let list = listed(vec![entry("h1", at(10, 42, 0), "Tom & Jerry && co")]);
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![dictation(0, "Tom && Jerry &&&& co\t10:42", true)]
        );
    }

    #[test]
    fn control_characters_never_reach_the_menu_text() {
        let list = listed(vec![entry(
            "h1",
            at(10, 42, 0),
            "a\u{0}b\u{1b}c\u{7f} d\u{85}e\u{2029}f\u{b}g",
        )]);
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![dictation(0, "abc d e f g\t10:42", true)]
        );
    }

    #[test]
    fn long_words_are_cut_on_a_character_and_end_in_an_ellipsis() {
        let exactly = "b".repeat(PREVIEW_MAX_CHARS);
        // In UTF-16 the emoji is the pair of units at 38 and 39, so a cut at 39 units would split it.
        let past = format!("{}😀😀 and more", "a".repeat(PREVIEW_MAX_CHARS - 2));
        let at_space = format!("{} next", "c".repeat(PREVIEW_MAX_CHARS - 2));
        let list = listed(vec![
            entry("h3", at(10, 42, 0), &exactly),
            entry("h2", at(10, 41, 0), &past),
        ]);
        let items = recent_menu_items(Some(&list), false, &clock);
        let cut = format!("{}😀…", "a".repeat(PREVIEW_MAX_CHARS - 2));
        assert_eq!(cut.chars().count(), PREVIEW_MAX_CHARS);
        assert_eq!(
            items,
            vec![
                dictation(0, &format!("{exactly}\t10:42"), true),
                dictation(1, &format!("{cut}\t10:41"), true),
            ]
        );

        // A cut that lands on a space does not leave it before the ellipsis.
        let list = listed(vec![entry("h1", at(10, 42, 0), &at_space)]);
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![dictation(
                0,
                &format!("{}…\t10:42", "c".repeat(PREVIEW_MAX_CHARS - 2)),
                true
            )]
        );
    }

    #[test]
    fn a_dictation_kept_from_a_password_field_shows_no_words_and_cannot_be_chosen() {
        let secret = "hunter2 & my PIN is 4321";
        let flagged = HistoryEntry {
            sensitive: true,
            ..entry("h2", at(10, 42, 5), secret)
        };
        let refused = HistoryEntry {
            status: HistoryStatus::NotPasted(NotPastedReason::SecureField),
            ..entry("h1", at(10, 40, 0), secret)
        };
        assert!(kept_from_password_field(&flagged));
        assert!(kept_from_password_field(&refused));

        let list = listed(vec![flagged, refused]);
        assert_eq!(text_to_copy(Some(&list), 0, false), None);
        assert_eq!(text_to_copy(Some(&list), 1, false), None);
        let held = format!("{list:?}");
        assert!(
            !held.contains("hunter2"),
            "the menu's entry still holds the words: {held}"
        );
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![
                dictation(0, "Kept from a password field\t10:42", false),
                dictation(1, "Kept from a password field\t10:40", false),
            ]
        );
    }

    #[test]
    fn choosing_an_ordinary_dictation_copies_all_its_words() {
        let long = format!("{} the end\nsecond line & more", "word ".repeat(30));
        let ordinary = entry("h1", at(10, 42, 0), &long);
        assert!(!kept_from_password_field(&ordinary));
        let list = listed(vec![ordinary]);
        assert_eq!(text_to_copy(Some(&list), 0, false), Some(long.as_str()));
        assert_eq!(text_to_copy(Some(&list), 1, false), None, "no item there");
        assert_eq!(text_to_copy(None, 0, false), None);
        assert_eq!(text_to_copy(Some(&RecentList::Off), 0, false), None);
    }

    #[test]
    fn each_place_copies_its_own_words_when_two_entries_share_an_id() {
        // Builds before ids were unique could give two dictations the same id, as in the store's
        // own test of it.
        let list = listed(vec![
            entry("hist-1-1", 1_001, "Second."),
            entry("hist-1-1", 1_000, "First."),
        ]);
        assert_eq!(text_to_copy(Some(&list), 0, false), Some("Second."));
        assert_eq!(text_to_copy(Some(&list), 1, false), Some("First."));
    }

    #[test]
    fn a_dictation_in_progress_disables_the_items_and_the_menu_does_not_wait() {
        let list = listed(vec![
            HistoryEntry {
                status: HistoryStatus::Cancelled,
                ..entry("h2", at(10, 43, 0), "second")
            },
            entry("h1", at(10, 42, 0), "first"),
        ]);
        assert_eq!(
            recent_menu_items(Some(&list), true, &clock),
            vec![
                dictation(0, "second\tCancelled · 10:43", false),
                dictation(1, "first\t10:42", false),
            ]
        );
        assert_eq!(text_to_copy(Some(&list), 0, true), None);
        assert_eq!(text_to_copy(Some(&list), 1, true), None);
        assert_eq!(
            recent_menu_items(Some(&RecentList::Off), true, &clock),
            vec![TrayMenuItem::Note(HISTORY_OFF.to_owned())]
        );

        assert_eq!(menu_read_wait(true), Duration::ZERO);
        assert_eq!(menu_read_wait(false), MENU_READ_WAIT);
    }

    #[test]
    fn direction_controls_never_reach_the_preview() {
        let controls = "\u{61c}a\u{200e}b\u{200f}c\u{202a}d\u{202b}e\u{202c}f\u{202d}g\u{202e}h\
                        \u{2066}i\u{2067}j\u{2068}k\u{2069}l";
        let paired = "invoice \u{202e}123\u{202c} paid";
        // Right-to-left letters and the joiner inside an emoji are words, not controls.
        let kept = "שלום 👩\u{200d}💻";
        let list = listed(vec![
            entry("h2", at(10, 43, 0), paired),
            entry("h1", at(10, 42, 0), controls),
        ]);
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![
                dictation(0, "invoice 123 paid\t10:43", true),
                dictation(1, "abcdefghijkl\t10:42", true),
            ]
        );
        assert_eq!(text_to_copy(Some(&list), 0, false), Some(paired));

        let list = listed(vec![entry("h1", at(10, 42, 0), kept)]);
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![dictation(0, &format!("{kept}\t10:42"), true)]
        );
    }

    #[test]
    fn a_direction_control_where_the_cut_falls_goes_before_counting() {
        // Counted with the override, the cut would keep it and drop the mark that closes it.
        let text = format!(
            "{}\u{202e}bcdefgh\u{202c} and more",
            "a".repeat(PREVIEW_MAX_CHARS - 2)
        );
        let list = listed(vec![entry("h1", at(10, 42, 0), &text)]);
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![dictation(
                0,
                &format!("{}b…\t10:42", "a".repeat(PREVIEW_MAX_CHARS - 2)),
                true
            )]
        );
    }

    #[test]
    fn a_nul_in_the_words_is_left_out_of_the_copy() {
        let list = listed(vec![
            entry("h2", at(10, 43, 0), "Hello\u{0} world\u{0}"),
            entry("h1", at(10, 42, 0), "\u{0}\u{0}"),
        ]);
        assert_eq!(text_to_copy(Some(&list), 0, false), Some("Hello world"));
        assert_eq!(text_to_copy(Some(&list), 1, false), None);
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![
                dictation(0, "Hello world\t10:43", true),
                dictation(1, "No words\t10:42", false),
            ]
        );
    }

    #[test]
    fn two_dictations_in_one_minute_show_their_seconds() {
        let same = listed(vec![
            entry("h2", at(10, 42, 59), "second"),
            entry("h1", at(10, 42, 5), "first"),
        ]);
        assert_eq!(
            recent_menu_items(Some(&same), false, &clock),
            vec![
                dictation(0, "second\t10:42:59", true),
                dictation(1, "first\t10:42:05", true),
            ]
        );

        let next_minute = listed(vec![
            entry("h2", at(10, 43, 0), "second"),
            entry("h1", at(10, 42, 59), "first"),
        ]);
        assert_eq!(
            recent_menu_items(Some(&next_minute), false, &clock),
            vec![
                dictation(0, "second\t10:43", true),
                dictation(1, "first\t10:42", true),
            ]
        );
    }

    #[test]
    fn only_the_two_newest_are_listed_in_the_order_history_gave() {
        let list = listed(vec![
            entry("h3", at(10, 44, 0), "third"),
            entry("h2", at(10, 43, 0), "second"),
            entry("h1", at(10, 42, 0), "first"),
        ]);
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![
                dictation(0, "third\t10:44", true),
                dictation(1, "second\t10:43", true),
            ]
        );
    }

    #[test]
    fn without_dictations_one_disabled_line_says_why() {
        let empty = |paste_at_cursor| RecentList::Entries {
            entries: Vec::new(),
            paste_at_cursor,
        };
        let cases = [
            (None, LOADING),
            (Some(RecentList::Off), HISTORY_OFF),
            (Some(RecentList::Unreadable), UNREADABLE),
            (Some(empty(true)), FIRST_DICTATION),
            (Some(empty(false)), COPIED_DICTATIONS),
        ];
        for (list, line) in cases {
            assert_eq!(
                recent_menu_items(list.as_ref(), false, &clock),
                vec![TrayMenuItem::Note(line.to_owned())],
                "{list:?}"
            );
        }
        assert_eq!(HISTORY_OFF, "History is off");
        assert_eq!(FIRST_DICTATION, "Your first dictation will appear here.");
        assert_eq!(
            COPIED_DICTATIONS,
            "Dictations will be copied to the clipboard."
        );
    }

    #[test]
    fn words_that_clean_away_leave_a_disabled_item() {
        let list = listed(vec![HistoryEntry {
            status: HistoryStatus::Cancelled,
            ..entry("h1", at(10, 42, 0), " \t\u{0}\r\n ")
        }]);
        assert_eq!(
            recent_menu_items(Some(&list), false, &clock),
            vec![dictation(0, "No words\tCancelled · 10:42", false)]
        );
        assert_eq!(text_to_copy(Some(&list), 0, false), None);
    }
}
