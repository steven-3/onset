/// `text` with the first `heard` in it replaced by `meant`, for "Fix a word". One that stands on
/// its own goes before one inside another word. `None` when `heard` is not in `text`.
pub fn fix_word(text: &str, heard: &str, meant: &str) -> Option<String> {
    let (heard, meant) = (heard.trim(), meant.trim());
    let joins = |left: Option<char>, right: Option<char>| {
        left.is_some_and(char::is_alphanumeric) && right.is_some_and(char::is_alphanumeric)
    };
    let stands_alone = |at: usize| {
        let (before, after) = (&text[..at], &text[at + heard.len()..]);
        !joins(before.chars().next_back(), heard.chars().next())
            && !joins(heard.chars().next_back(), after.chars().next())
    };
    if heard.is_empty() {
        return None;
    }
    let places = || text.match_indices(heard).map(|(at, _)| at);
    // Chinese and Japanese put nothing between words, so there the first one has to do.
    let at = places()
        .find(|&at| stands_alone(at))
        .or_else(|| places().next())?;
    Some([&text[..at], meant, &text[at + heard.len()..]].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. A short word is replaced inside a longer one, and Onset learns a word nobody corrected.
    // 2. A word beside a sign, or in a language without spaces, is not found.
    #[test]
    fn the_word_itself_is_replaced_before_a_part_of_another_one() {
        for (text, heard, meant, fixed) in [
            ("The partner has art", "art", "Aart", "The partner has Aart"),
            (
                "An artist sells art.",
                " art ",
                " Aart ",
                "An artist sells Aart.",
            ),
            (
                "Annas and Anna's cat",
                "Anna",
                "Hanna",
                "Annas and Hanna's cat",
            ),
            (
                "tell dana, dana knows",
                "dana",
                "Dayna",
                "tell Dayna, dana knows",
            ),
            ("Übung macht Bung", "Bung", "Bong", "Übung macht Bong"),
            ("use C++ and C", "C++", "Rust", "use Rust and C"),
            ("我在北京工作", "北京", "南京", "我在南京工作"),
            ("a partner", "art", "Aart", "a pAartner"),
        ] {
            assert_eq!(fix_word(text, heard, meant).as_deref(), Some(fixed));
        }
        assert_eq!(fix_word("The partner", "Dana", "Dayna"), None);
        assert_eq!(fix_word("The partner", " ", "Dayna"), None);
    }
}
