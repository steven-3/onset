//! Which events are flights. Only a title that is written like one counts. When unsure, it is a
//! plain event, which is told all the same.

/// "Flight to Lisbon", "Flight TP 1234", "✈ LIS → JFK" or "TP1234 LIS-JFK", but not "Book the
/// flight to Lisbon" or "Flight simulator".
pub(super) fn is_flight(title: &str) -> bool {
    let words: Vec<&str> = title
        .split(|c: char| c.is_whitespace() || matches!(c, ':' | ',' | '(' | ')' | '·' | '|'))
        .filter(|word| !word.is_empty())
        .collect();
    let plane = title.contains(['✈', '🛫', '🛬']);
    let words: Vec<&str> = words
        .into_iter()
        .filter(|word| word.chars().any(char::is_alphanumeric) || is_arrow(word))
        .collect();
    if words
        .first()
        .is_some_and(|word| word.eq_ignore_ascii_case("flight"))
    {
        let after = &words[1..];
        // A name of a place stands after "to" and "from", with a capital letter.
        let place = |at: usize| {
            after
                .get(at)
                .is_some_and(|word| word.starts_with(char::is_uppercase))
        };
        return match after.first() {
            Some(word)
                if ["to", "from"]
                    .iter()
                    .any(|it| word.eq_ignore_ascii_case(it)) =>
            {
                place(1)
            }
            _ => has_number(after) || has_route(after),
        };
    }
    let (number, route) = (has_number(&words), has_route(&words));
    if plane {
        number || route
    } else {
        number && route
    }
}

/// "TP1234", or "TP 1234".
fn has_number(words: &[&str]) -> bool {
    let airline = |code: &str| {
        code.len() == 2
            && code
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
            && code.bytes().any(|b| b.is_ascii_uppercase())
    };
    let digits =
        |text: &str| (1..=4).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    words
        .iter()
        .any(|word| word.is_ascii() && word.len() > 2 && airline(&word[..2]) && digits(&word[2..]))
        || words
            .windows(2)
            .any(|pair| airline(pair[0]) && digits(pair[1]))
}

/// "LIS-JFK", "LIS → JFK" or "LIS to JFK".
fn has_route(words: &[&str]) -> bool {
    let airport = |code: &str| code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase());
    words.iter().any(|word| {
        ["-", "–", "→", "/", ">"].iter().any(|between| {
            word.split_once(between)
                .is_some_and(|(from, to)| airport(from) && airport(to))
        })
    }) || words.windows(3).any(|three| {
        airport(three[0]) && (is_arrow(three[1]) || three[1] == "to") && airport(three[2])
    })
}

fn is_arrow(word: &str) -> bool {
    matches!(word, "→" | "-" | "–" | "->" | ">" | "➔" | "➝")
}
