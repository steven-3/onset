//! The space between a dictation and the text already in the field. Every app follows this rule.

/// Marks that belong to the word behind them.
const OPENING: &str = "([{\"'“‘/@#";
/// Marks that belong to the word before them.
const CLOSING: &str = ".,;:!?%…)]}”’»。、，．！？：；）］｝」』】》";

/// Whether a space goes in front of `text` when it is written right behind `before`, the last
/// character before the cursor. `None` stands for an empty field, selected text, or a field that
/// cannot be read: nothing is added then.
pub fn needs_space_before(before: Option<char>, text: &str) -> bool {
    let (Some(before), Some(first)) = (before, text.chars().next()) else {
        return false;
    };
    let open = before.is_whitespace()
        || is_no_text(before)
        || OPENING.contains(before)
        || is_written_without_spaces(before);
    !open && !first.is_whitespace() && !CLOSING.contains(first)
}

/// Editors keep a zero-width character in an empty line, and an object replacement character
/// stands for a picture or a widget. Neither says that a word ends here.
fn is_no_text(c: char) -> bool {
    c.is_control() || matches!(c, '\u{200b}' | '\u{2060}' | '\u{feff}' | '\u{fffc}')
}

/// Thai, Lao, Burmese, Khmer, Chinese and Japanese put no spaces between words.
fn is_written_without_spaces(c: char) -> bool {
    matches!(
        c,
        '\u{0e00}'..='\u{0eff}'
            | '\u{1000}'..='\u{109f}'
            | '\u{1780}'..='\u{17ff}'
            | '\u{2e80}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{ff00}'..='\u{ffef}'
            | '\u{20000}'..='\u{3ffff}'
    )
}

#[cfg(test)]
mod tests {
    use super::needs_space_before;

    #[track_caller]
    fn spaced(before: char, text: &str) {
        assert!(
            needs_space_before(Some(before), text),
            "{before:?} + {text:?}"
        );
    }

    #[track_caller]
    fn joined(before: char, text: &str) {
        assert!(
            !needs_space_before(Some(before), text),
            "{before:?} + {text:?}"
        );
    }

    #[test]
    fn words_behind_words_or_a_finished_sentence_get_a_space() {
        for before in [
            '.', ',', '?', ')', ':', 'a', 'é', '7', '”', '’', '-', '한', '😀',
        ] {
            spaced(before, "And the lamp too.");
        }
        for text in [
            "\"Quoted\" words",
            "(an aside)",
            "- a point",
            "'cause",
            "42",
            "/help",
        ] {
            spaced('.', text);
        }
    }

    #[test]
    fn nothing_known_before_the_cursor_adds_nothing() {
        assert!(!needs_space_before(None, "And the lamp too."));
    }

    #[test]
    fn white_space_and_line_breaks_are_space_enough() {
        for before in [' ', '\n', '\r', '\t', '\u{a0}', '\u{2028}', '\u{2029}'] {
            joined(before, "And the lamp too.");
        }
    }

    #[test]
    fn a_mark_no_text_stands_for_counts_as_an_empty_place() {
        // Editors keep a zero-width character in an empty line, and an object replacement
        // character stands for a picture or a widget.
        for before in ['\u{200b}', '\u{2060}', '\u{feff}', '\u{fffc}', '\0'] {
            joined(before, "And the lamp too.");
        }
    }

    #[test]
    fn an_opening_mark_keeps_its_word() {
        for before in "([{\"'“‘/@#".chars() {
            joined(before, "lamp");
        }
    }

    #[test]
    fn scripts_written_without_spaces_stay_without() {
        for before in ['灯', 'の', 'カ', '。', '！', 'ไ', 'ລ', 'မ', 'ខ'] {
            joined(before, "ランプ");
        }
    }

    #[test]
    fn a_closing_mark_joins_what_it_closes() {
        for text in [
            ".",
            ", and more",
            "; so",
            ": this",
            "!",
            "?",
            ") too",
            "] too",
            "} too",
            "” she said",
            "’s",
            "» fin",
            "…",
            "% of it",
            "。",
            "、",
            "」",
        ] {
            joined('a', text);
        }
    }

    #[test]
    fn text_that_brings_its_own_break_or_is_empty_gets_nothing() {
        for text in ["\n- a point", "\r\nNext", " already", ""] {
            joined('.', text);
        }
    }
}
