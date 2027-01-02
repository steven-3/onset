//! The part of a text field a dictation is looked for in, cut out without the Windows calls.

use inflect_core::FieldText;
use std::ops::Range;

/// UI Automation has no positions, only text from one place to another. So a position is how much
/// text stands before it, and in a field with more than this before the cursor nothing is looked
/// for.
pub const LONGEST: usize = 20_000;

/// How much to read from the start of the field for what is in `range`. One more unit tells
/// whether the field goes on.
pub fn units_to_read(range: &Range<usize>) -> Option<usize> {
    (range.end <= 2 * LONGEST).then_some(range.end + 1)
}

/// What is in `range`, of `read`: what `units_to_read` asked for.
pub fn part(read: &[u16], range: Range<usize>, cursor: Option<usize>) -> FieldText {
    let end = range.end.min(read.len());
    let start = range.start.min(end);
    FieldText {
        // Half a character at an end stays one unit long, so that the positions are right.
        text: String::from_utf16_lossy(&read[start..end]),
        start,
        at_end: read.len() <= range.end,
        cursor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(field: &str, range: Range<usize>) -> FieldText {
        let field: Vec<u16> = field.encode_utf16().collect();
        let units = units_to_read(&range).unwrap().min(field.len());
        part(&field[..units], range, None)
    }

    #[test]
    fn a_part_says_where_it_starts_and_whether_the_field_goes_on() {
        let middle = read("Hello Katelyn, hi", 6..13);
        assert_eq!((middle.text.as_str(), middle.start), ("Katelyn", 6));
        assert!(!middle.at_end);

        let end = read("Hello Katelyn", 6..13);
        assert_eq!(end.text, "Katelyn");
        assert!(end.at_end);

        let past = read("Hello", 9..20);
        assert_eq!((past.text.as_str(), past.start), ("", 5));
        assert!(past.at_end);
    }

    #[test]
    fn half_a_character_keeps_the_positions() {
        let cut = read("💡 lamp", 1..7);
        assert_eq!(cut.text.encode_utf16().count(), 6);
        assert!(cut.text.ends_with(" lamp"));
    }

    #[test]
    fn a_very_long_field_is_not_read() {
        assert_eq!(units_to_read(&(0..2 * LONGEST + 1)), None);
    }
}
