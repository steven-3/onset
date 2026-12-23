//! What stands before the cursor: the rules and the time limit, without the Windows calls.

use std::sync::mpsc::{SyncSender, TryRecvError, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

/// How long a finished dictation waits for the app to tell what stands before the cursor.
pub const CURSOR_BUDGET: Duration = Duration::from_millis(30);

/// `WM_GETTEXT` copies an edit control's text from its start, so the text behind a cursor further
/// in than this is not read at all.
pub const MAX_EDIT_UNITS: usize = 64 * 1024;

const POLL_INTERVAL: Duration = Duration::from_millis(1);

/// What a field told.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub enum BeforeCaret {
    /// This character is right before the cursor.
    Char(char),
    /// No character to follow: the start of the text or of a line, or selected text.
    Nothing,
    /// The field did not tell.
    Unknown,
}

/// The selection of a field, as UI Automation gives it. `None` stands for an app that did not
/// answer, or not in time.
pub trait CaretRange {
    fn is_empty(&self) -> Option<bool>;
    fn starts_a_line(&self) -> Option<bool>;
    /// Moves the start back by one character. `false` at the start of the text.
    fn reach_back(&mut self) -> Option<bool>;
    /// The first two UTF-16 units of the range, the most one character takes.
    fn first_two_units(&self) -> Option<Vec<u16>>;
}

pub fn before_caret(range: &mut impl CaretRange) -> BeforeCaret {
    ask(range).unwrap_or(BeforeCaret::Unknown)
}

fn ask(range: &mut impl CaretRange) -> Option<BeforeCaret> {
    // At the start of a paragraph Chromium can count back into the one before it, with no line
    // break in between.
    if !range.is_empty()? || range.starts_a_line()? || !range.reach_back()? {
        return Some(BeforeCaret::Nothing);
    }
    let mut units = range.first_two_units()?;
    // Some fields count UTF-16 units, and the first step back lands inside an emoji.
    if matches!(units[..], [0xdc00..=0xdfff]) && range.reach_back()? {
        units = range.first_two_units()?;
    }
    last_char(&units).map(BeforeCaret::Char)
}

/// The last whole character in `units`. Half of one at either end is left out.
pub fn last_char(units: &[u16]) -> Option<char> {
    char::decode_utf16(units.iter().copied())
        .filter_map(Result::ok)
        .last()
}

/// Whether `EM_GETSEL` counts in the text that `WM_GETTEXT` gives. A rich edit control counts its
/// line breaks differently.
pub fn is_plain_edit(class_name: &str) -> bool {
    let class_name = class_name.trim();
    class_name.eq_ignore_ascii_case("Edit")
        || class_name
            .get(..19)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("WindowsForms10.EDIT"))
}

/// How many units of an edit control's text to read for the selection from `start` to `end`.
pub fn edit_units_to_read(start: u32, end: u32) -> Option<usize> {
    let units = end as usize;
    (start == end && (1..=MAX_EDIT_UNITS).contains(&units)).then_some(units)
}

struct Question {
    until: Instant,
    answer: SyncSender<Option<char>>,
}

/// Reads on one thread of its own, so an app that hangs holds up that thread and never the
/// dictation. While it hangs, every read ends with "not known" when its time is up.
pub struct CursorReader {
    questions: SyncSender<Question>,
}

impl CursorReader {
    /// `prepare` runs once on the new thread and gives the function that reads a field until the
    /// given time.
    pub fn start<L>(prepare: impl FnOnce() -> L + Send + 'static) -> Self
    where
        L: FnMut(Instant) -> Option<char>,
    {
        let (questions, asked) = sync_channel::<Question>(1);
        // Without the thread nothing takes the questions, and every read is "not known".
        let _ = thread::Builder::new()
            .name("inflect-cursor".to_owned())
            .spawn(move || {
                let mut look = prepare();
                for Question { until, answer } in asked {
                    // Nobody waits for an answer to a question that an earlier app held up.
                    if Instant::now() < until {
                        let _ = answer.try_send(look(until));
                    }
                }
            });
        Self { questions }
    }

    pub fn read(&self, budget: Duration) -> Option<char> {
        let until = Instant::now() + budget;
        let (answer, answered) = sync_channel(1);
        self.questions.try_send(Question { until, answer }).ok()?;
        loop {
            match answered.try_recv() {
                Ok(before) => return before,
                Err(TryRecvError::Disconnected) => return None,
                Err(TryRecvError::Empty) => {}
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            // Windows rounds the timeout of a channel up to its 15.6 ms clock. A sleep has a
            // timer of its own.
            thread::sleep(left.min(POLL_INTERVAL));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, mpsc};

    /// A field that counts one UTF-16 unit as a character when `by_unit` is set, as a classic edit
    /// control does, and whole characters otherwise.
    struct Field {
        text: Vec<u16>,
        start: usize,
        end: usize,
        line_starts: Vec<usize>,
        by_unit: bool,
        /// How many calls the app answers before it falls silent.
        answers: AtomicUsize,
        most_read: AtomicUsize,
    }

    impl Field {
        fn new(text: &str, cursor: usize) -> Self {
            Self {
                text: text.encode_utf16().collect(),
                start: cursor,
                end: cursor,
                line_starts: vec![0],
                by_unit: false,
                answers: AtomicUsize::new(usize::MAX),
                most_read: AtomicUsize::new(0),
            }
        }

        fn answer<T>(&self, value: T) -> Option<T> {
            self.answers
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok()
                .then_some(value)
        }
    }

    impl CaretRange for Field {
        fn is_empty(&self) -> Option<bool> {
            self.answer(self.start == self.end)
        }

        fn starts_a_line(&self) -> Option<bool> {
            self.answer(self.line_starts.contains(&self.start))
        }

        fn reach_back(&mut self) -> Option<bool> {
            let inside_a_char = |at: usize| (0xdc00..=0xdfff).contains(&self.text[at]);
            let moved = self.start > 0;
            if moved {
                self.start -= 1;
                if !self.by_unit && inside_a_char(self.start) {
                    self.start -= 1;
                }
            }
            self.answer(moved)
        }

        fn first_two_units(&self) -> Option<Vec<u16>> {
            let units = self.text[self.start..self.end]
                .iter()
                .copied()
                .take(2)
                .collect::<Vec<_>>();
            self.most_read
                .fetch_max(self.end - self.start, Ordering::SeqCst);
            self.answer(units)
        }
    }

    #[test]
    fn a_field_tells_the_character_before_the_cursor() {
        for (text, cursor, expected) in [
            ("The lamp is on.", 15, BeforeCaret::Char('.')),
            ("The lamp is on.", 3, BeforeCaret::Char('e')),
            ("The lamp is on.", 4, BeforeCaret::Char(' ')),
            ("Lamp 💡", 7, BeforeCaret::Char('💡')),
            ("One.\nTwo.", 5, BeforeCaret::Char('\n')),
            ("The lamp is on.", 0, BeforeCaret::Nothing),
            ("", 0, BeforeCaret::Nothing),
        ] {
            for by_unit in [false, true] {
                let mut field = Field::new(text, cursor);
                field.by_unit = by_unit;
                assert_eq!(
                    before_caret(&mut field),
                    expected,
                    "{text:?} at {cursor}, by unit: {by_unit}"
                );
                assert!(field.most_read.load(Ordering::SeqCst) <= 2);
            }
        }
    }

    #[test]
    fn selected_text_and_the_start_of_a_line_are_nothing_to_follow() {
        let mut selected = Field::new("The lamp is on.", 15);
        selected.start = 4;
        assert_eq!(before_caret(&mut selected), BeforeCaret::Nothing);
        assert_eq!(selected.most_read.load(Ordering::SeqCst), 0);

        // Two paragraphs with no line break between them.
        let mut next_line = Field::new("One.Two.", 4);
        next_line.line_starts.push(4);
        assert_eq!(before_caret(&mut next_line), BeforeCaret::Nothing);
    }

    #[test]
    fn an_app_that_stops_answering_leaves_it_unknown() {
        for answers in 0..4 {
            let mut field = Field::new("The lamp is on.", 15);
            field.answers = AtomicUsize::new(answers);
            assert_eq!(before_caret(&mut field), BeforeCaret::Unknown);
        }
    }

    #[test]
    fn a_place_without_text_is_unknown() {
        struct Picture;
        impl CaretRange for Picture {
            fn is_empty(&self) -> Option<bool> {
                Some(true)
            }
            fn starts_a_line(&self) -> Option<bool> {
                Some(false)
            }
            fn reach_back(&mut self) -> Option<bool> {
                Some(true)
            }
            fn first_two_units(&self) -> Option<Vec<u16>> {
                Some(Vec::new())
            }
        }
        assert_eq!(before_caret(&mut Picture), BeforeCaret::Unknown);
    }

    #[test]
    fn half_a_character_is_left_out() {
        let lamp: Vec<u16> = "💡".encode_utf16().collect();
        assert_eq!(last_char(&lamp), Some('💡'));
        assert_eq!(last_char(&[lamp[1], b'.'.into()]), Some('.'));
        assert_eq!(last_char(&[b'.'.into(), lamp[0]]), Some('.'));
        assert_eq!(last_char(&[lamp[1]]), None);
        assert_eq!(last_char(&[]), None);
    }

    #[test]
    fn only_a_plain_edit_control_is_read_by_messages() {
        for class_name in ["Edit", "EDIT", "WindowsForms10.EDIT.app.0.141b42a_r8_ad1"] {
            assert!(is_plain_edit(class_name), "{class_name}");
        }
        for class_name in [
            "RichEdit20W",
            "RICHEDIT50W",
            "RichEditD2DPT",
            "WindowsForms10.RichEdit20W.app.0",
            "Scintilla",
            "Chrome_RenderWidgetHostHWND",
            "ComboBox",
            "",
        ] {
            assert!(!is_plain_edit(class_name), "{class_name}");
        }
    }

    #[test]
    fn an_edit_control_is_read_up_to_the_cursor_and_not_when_that_is_far() {
        assert_eq!(edit_units_to_read(0, 0), None);
        assert_eq!(edit_units_to_read(15, 15), Some(15));
        assert_eq!(edit_units_to_read(3, 15), None);
        let far = MAX_EDIT_UNITS as u32;
        assert_eq!(edit_units_to_read(far, far), Some(MAX_EDIT_UNITS));
        assert_eq!(edit_units_to_read(far + 1, far + 1), None);
    }

    const PLENTY: Duration = Duration::from_secs(10);

    #[test]
    fn a_read_gives_what_the_field_told() {
        let reader = CursorReader::start(|| |_| Some('.'));
        assert_eq!(reader.read(PLENTY), Some('.'));
        assert_eq!(reader.read(PLENTY), Some('.'));
        let reader = CursorReader::start(|| |_| None);
        assert_eq!(reader.read(PLENTY), None);
    }

    #[test]
    fn a_hung_app_costs_the_time_limit_and_its_late_answer_reaches_nobody() {
        let (let_go, hung) = mpsc::channel::<()>();
        let looks = Arc::new(AtomicUsize::new(0));
        let counted = looks.clone();
        let reader = CursorReader::start(move || {
            move |_| match counted.fetch_add(1, Ordering::SeqCst) {
                0 => {
                    let _ = hung.recv();
                    Some('a')
                }
                _ => Some('b'),
            }
        });

        // The first question hangs, the second waits behind it, the third finds no room.
        for _ in 0..3 {
            let started = Instant::now();
            assert_eq!(reader.read(CURSOR_BUDGET), None);
            // Generous, for a machine under load. The app would have hung for ever.
            assert!(started.elapsed() < Duration::from_secs(5));
        }

        let_go.send(()).unwrap();
        let deadline = Instant::now() + PLENTY;
        let mut answer = None;
        while answer.is_none() && Instant::now() < deadline {
            answer = reader.read(PLENTY);
        }
        assert_eq!(answer, Some('b'), "the reader works again");
        assert_eq!(
            looks.load(Ordering::SeqCst),
            2,
            "a question whose time is up is not taken to the app"
        );
    }

    #[test]
    fn no_time_left_means_not_known() {
        let reader = CursorReader::start(|| |_| Some('.'));
        assert_eq!(reader.read(Duration::ZERO), None);
    }
}
