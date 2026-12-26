//! Puts a likely word where the text has something that sounds like it and is not right as it is.

use super::pick::Kind;
use super::sound::{DISTANCES, Distances, ONES, Phone};
use super::{Likely, Part, Way, parts, phones, sound, word_phones};
use crate::fillers::is_auxiliary;
use crate::known_names::{is_about_software, may_be_a_name};
use crate::learn::{
    is_function_word, is_ordinary, is_somebodys_name, names_sound_alike, plain_letters,
};

/// The most words a run may have. "Hope it's top and six" has five.
const MAX_RUN: usize = 9;

struct Token<'a> {
    /// The word without the punctuation around it, and without "'s".
    word: &'a str,
    start: usize,
    end: usize,
    phones: Vec<Phone>,
    /// The kinds of the first two consonants from here on.
    opening: u8,
    digits: String,
    ends_sentence: bool,
    /// A comma, a bracket or a quotation mark stands between it and the next word, so the two are
    /// no one name.
    set_apart: bool,
    starts_sentence: bool,
    /// The recognizer may have made it up: no ordinary English word, no number, no name everybody
    /// knows and no abbreviation.
    unusual: bool,
    /// People are called this, or everybody knows the name: it was heard right.
    known: bool,
}

impl Token<'_> {
    /// It stands for somebody or something with a name of its own.
    fn is_a_name(&self) -> bool {
        self.known || (self.has_capital() && (self.unusual || !self.starts_sentence))
    }

    fn is_last_of(&self, run: &[Self]) -> bool {
        run.last().is_some_and(|last| last.start == self.start)
    }

    fn has_capital(&self) -> bool {
        self.word.starts_with(char::is_uppercase)
    }
}

/// `words[at]` in place of the tokens from `from` to `to`.
struct Swap {
    at: usize,
    from: usize,
    to: usize,
    /// How far the sound is from the word's, as a part of what the word weighs.
    away: f32,
}

pub(super) fn put_right(
    text: &str,
    words: &[Likely],
    taught: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let tokens = tokens(text);
    if tokens.is_empty() || words.is_empty() {
        return None;
    }
    let mut swaps: Vec<Swap> = Vec::new();
    let mut taken: Vec<(usize, usize)> = (0..tokens.len())
        .filter(|&at| (tokens[at].unusual || tokens[at].known) && taught(tokens[at].word))
        .map(|at| (at, at + 1))
        .collect();
    let code = words.iter().filter(|w| w.kind() == Kind::Code).count();
    let software = code > 2
        || tokens
            .iter()
            .any(|t| is_about_software(t.word) || MORE_SOFTWARE.contains(&&*t.word.to_lowercase()));
    for (at, likely) in words.iter().enumerate() {
        let mut best: Vec<Swap> = Vec::new();
        for way in &likely.ways {
            for (from, to, away) in runs_like(way, &tokens, &DISTANCES) {
                let run = &tokens[from..to];
                // "Kurt is here" spells "Kurtis", and is about Kurt.
                let two = run.len() > 1 && run.iter().any(|t| t.known && !t.is_last_of(run));
                if two && way.words.len() == 1 && !run.iter().all(Token::is_a_name) {
                    continue;
                }
                if drops_a_no(way, run) {
                    continue;
                }
                if reads(run, likely.text()) {
                    if !is_written(text, run, likely.text()) && restyles(likely, way, run) {
                        best.push(Swap {
                            at,
                            from,
                            to,
                            away: 0.0,
                        });
                    } else {
                        // Right as it is. Nothing else may go there.
                        taken.push((from, to));
                    }
                } else if sounds_meant(likely, way, run, away)
                    && !(likely.kind() == Kind::Known
                        && (names_somebody(&tokens, from) || run[0].has_capital() && !software))
                {
                    best.push(Swap { at, from, to, away });
                }
            }
        }
        swaps.extend(best);
    }
    // The nearest sound first, and of two that are as near the longer one.
    swaps.sort_by(|a, b| {
        a.away
            .total_cmp(&b.away)
            .then_with(|| (b.to - b.from).cmp(&(a.to - a.from)))
            .then_with(|| words[b.at].text().len().cmp(&words[a.at].text().len()))
            .then_with(|| a.at.cmp(&b.at))
    });
    let mut chosen: Vec<Swap> = Vec::new();
    for swap in swaps {
        let free = |from: usize, to: usize| swap.to <= from || to <= swap.from;
        if taken.iter().all(|&(from, to)| free(from, to))
            && chosen.iter().all(|c| free(c.from, c.to))
        {
            chosen.push(swap);
        }
    }
    if chosen.is_empty() {
        return None;
    }
    chosen.sort_by_key(|swap| swap.from);
    let mut out = String::with_capacity(text.len() + 16);
    let mut done = 0;
    for swap in &chosen {
        out.push_str(&text[done..tokens[swap.from].start]);
        out.push_str(words[swap.at].text());
        done = tokens[swap.to - 1].end;
    }
    out.push_str(&text[done..]);
    (out != text).then_some(out)
}

/// The runs of tokens whose sound is near to `way`: where they start and end, and how far they are.
/// One for each start at most.
fn runs_like(way: &Way, tokens: &[Token], away: &Distances) -> Vec<(usize, usize, f32)> {
    let goal = &way.phones;
    let weight: f32 = goal.iter().map(|p| p.weight()).sum();
    let limit = weight * farthest(weight);
    let opening = sound::opening(goal.iter().copied());
    // The cost of having heard the first n sounds of the goal and nothing else. What is over the
    // limit stays over it, so only the cells up to the last one within it are worked out.
    let mut first_row = vec![f32::MAX; goal.len() + 1];
    first_row[0] = 0.0;
    let mut first_near = 0;
    for (n, phone) in goal.iter().enumerate() {
        let cost = first_row[n] + phone.weight();
        if cost > limit {
            break;
        }
        first_row[n + 1] = cost;
        first_near = n + 1;
    }
    let mut row = first_row.clone();
    let mut found = Vec::new();
    for from in 0..tokens.len() {
        if tokens[from].phones.is_empty() || tokens[from].opening & opening == 0 {
            continue;
        }
        row.copy_from_slice(&first_row);
        let mut near = Some(first_near);
        let mut best: Option<(usize, f32)> = None;
        for (to, token) in tokens.iter().enumerate().skip(from).take(MAX_RUN) {
            for heard in &token.phones {
                near = near.and_then(|last| hear(*heard, goal, &mut row, last, limit, away));
            }
            if near.is_none() {
                break;
            }
            let cost = row[goal.len()];
            if cost <= limit && best.is_none_or(|(_, least)| cost < least) {
                best = Some((to + 1, cost));
            }
            if token.ends_sentence || token.set_apart {
                break;
            }
        }
        if let Some((to, cost)) = best {
            found.push((from, to, cost / weight));
        }
    }
    found
}

/// Works one more sound into `row`, whose cells after `last` are over the limit. Gives the last cell
/// that is still within it.
fn hear(
    heard: Phone,
    goal: &[Phone],
    row: &mut [f32],
    last: usize,
    limit: f32,
    away: &Distances,
) -> Option<usize> {
    let away = &away[heard as usize];
    let more = heard.weight();
    let mut corner = row[0];
    row[0] += more;
    let mut near = (row[0] <= limit).then_some(0);
    for (n, phone) in goal.iter().enumerate() {
        if n > last && row[n] > limit {
            break;
        }
        let cost = (corner + away[*phone as usize])
            .min(row[n] + phone.weight())
            .min(row[n + 1] + more);
        corner = row[n + 1];
        row[n + 1] = cost;
        if cost <= limit {
            near = Some(n + 1);
        }
    }
    near
}

/// Nothing farther than this is looked at: the widest limit in `sounds_meant` for a word of that
/// weight.
fn farthest(weight: f32) -> f32 {
    match weight {
        w if w >= 7.0 => 0.42,
        w if w >= 5.0 => 0.36,
        w if w >= 4.0 => 0.3,
        _ => 0.25,
    }
}

/// With "node.js" on the screen "there is no JS file" would say the opposite.
fn drops_a_no(way: &Way, run: &[Token]) -> bool {
    run.iter().any(|token| {
        let word = token.word.to_lowercase();
        matches!(&*word, "no" | "not" | "nor" | "never" | "none") && !way.words.contains(&word)
    })
}

/// Whether `run` is what the recognizer made of `likely`.
fn sounds_meant(likely: &Likely, way: &Way, run: &[Token], away: f32) -> bool {
    let weight: f32 = way.phones.iter().map(|p| p.weight()).sum();
    let heard_digits: String = run.iter().map(|t| t.digits.as_str()).collect();
    if !is_part_of(&heard_digits, &way.digits) {
        return false;
    }
    // "Python 3.14" is another version than 3.14.1, and was heard whole.
    if heard_digits != way.digits
        && run
            .iter()
            .any(|t| !t.digits.is_empty() && t.word.contains('.'))
    {
        return false;
    }
    // A word that is a part of the term was heard right: "kiln" for "kiln-photos.zip".
    let term = plain(likely.text());
    let is_part = |heard: &str| heard.len() >= 4 && heard != term && term.ends_with(heard);
    let mut unusual = false;
    for token in run.iter().filter(|t| t.unusual) {
        let heard = plain(token.word);
        // And a recognizer does not lose the start of a word and write the rest without a mistake.
        if likely.kind() != Kind::Code && !way.words.contains(&heard) && is_part(&heard) {
            return false;
        }
        unusual |= !way.words.contains(&heard);
    }
    let several = run.len() > 1;
    // "The average is five point six": the verb belongs to the sentence.
    let verb = |t: &Token| is_auxiliary(&t.word.to_lowercase());
    if several
        && run
            .iter()
            .any(|t| verb(t) && !way.words.contains(&t.word.to_lowercase()))
    {
        return false;
    }
    if is_somebody_else(likely, way, run) || !every_part_is_heard(likely, way, run) {
        return false;
    }
    // The word itself is in the run, with something beside it that belongs to the sentence.
    if several
        && run
            .iter()
            .any(|t| t.unusual && t.word.eq_ignore_ascii_case(likely.text()))
    {
        return false;
    }
    // "GPT Astra" is no "GPT-6.3": a number leaves something of itself.
    if heard_digits.is_empty() && !way.digits.is_empty() && away > 0.2 {
        return false;
    }
    if likely.kind() == Kind::Known {
        // Nothing says that it is about this name now, so only a word that does not exist and
        // sounds nearly like it is one.
        return unusual
            && weight >= 2.5
            && away <= 0.15
            && !run.iter().any(|t| may_be_a_name(t.word));
    }
    // Measured on 2,620 sentences read from books, each with twelve windows that had nothing to do
    // with it: with these limits about one sentence in a thousand has something put in.
    let limit = if unusual {
        // The recognizer wrote a word that does not exist, so it was guessing.
        match weight {
            w if w >= 5.0 => 0.36,
            w if w >= 4.0 => 0.3,
            w if w >= 3.0 => 0.25,
            _ => 0.05,
        }
    } else if several {
        // Only ordinary words. The longer the run, the less likely it is that they sound like a
        // name by chance, and a number that is right makes it less likely still.
        match weight {
            w if w >= 7.0 && !heard_digits.is_empty() => 0.42,
            // The parts of an identifier are mostly ordinary words themselves, so "fetchSession" is
            // near to "the session".
            _ if likely.kind() == Kind::Code => 0.15,
            w if w >= 7.0 => 0.34,
            w if w >= 5.0 => 0.25,
            w if w >= 4.0 => 0.1,
            _ => return false,
        }
    } else {
        // One ordinary word is right, unless it has the capital of a name inside a sentence.
        let capital = run[0].word.starts_with(char::is_uppercase) && !run[0].starts_sentence;
        if !capital || weight < 3.0 {
            return false;
        }
        0.12
    };
    away <= limit
}

/// More words of a dictation about software: a capital inside it is a product's more often than a
/// person's.
const MORE_SOFTWARE: &[&str] = &[
    "api",
    "cluster",
    "container",
    "deployment",
    "domain",
    "env",
    "folder",
    "hosted",
    "hosting",
    "logs",
    "pipeline",
    "pod",
    "pods",
    "production",
    "staging",
];

/// "Hi Quinn", "Dear Mr. Kwan": the word at `at` is somebody.
fn names_somebody(tokens: &[Token], at: usize) -> bool {
    at > 0
        && matches!(
            &*tokens[at - 1].word.to_lowercase(),
            "hi" | "hello"
                | "hey"
                | "dear"
                | "mr"
                | "mrs"
                | "ms"
                | "miss"
                | "dr"
                | "aunt"
                | "uncle"
                | "thanks"
                | "best"
                | "regards"
        )
}

/// How far the sound of `heard` is from `goal`, as a part of what `goal` weighs.
fn apart(heard: &[Phone], goal: &[Phone]) -> f32 {
    let weight: f32 = goal.iter().map(|p| p.weight()).sum();
    let mut row = vec![0.0; goal.len() + 1];
    for (n, phone) in goal.iter().enumerate() {
        row[n + 1] = row[n] + phone.weight();
    }
    for phone in heard {
        hear(*phone, goal, &mut row, goal.len(), f32::MAX, &DISTANCES);
    }
    row[goal.len()] / weight.max(0.1)
}

/// The window names Jonas, and somebody spoke of Jonah. A name that people have was heard right
/// unless it is said just as the one in the window ("Caitlin", "Kaitlyn"). Another word with a
/// capital must sound nearly like it.
fn is_somebody_else(likely: &Likely, way: &Way, run: &[Token]) -> bool {
    if likely.kind() != Kind::Name || !way.digits.is_empty() {
        return false;
    }
    let differs = |token: &Token, word: &str| {
        let nearly = || !token.known && apart(&token.phones, &word_phones(word)) <= 0.15;
        is_another_form(token.word, word) || !(names_sound_alike(token.word, word) || nearly())
    };
    if run.len() == way.words.len() {
        return run
            .iter()
            .zip(&way.words)
            .any(|(token, word)| token.is_a_name() && differs(token, word));
    }
    // "Jonah is late" with "Jonas" in the window. "Raghu Nathan" are the halves of one name.
    way.words.len() == 1 && run.iter().any(|t| t.known) && !run.iter().all(Token::is_a_name)
}

/// "Ivanov" and "Ivanova", "Henrik" and "Henrike" are two people.
fn is_another_form(one: &str, other: &str) -> bool {
    let (one, other) = (plain(one), plain(other));
    let open = |name: &str| name.ends_with(['a', 'i', 'o', 'u']);
    // "Christian" and "Christin", "Cristiana" and "Cristina".
    if open(&one) != open(&other) || one.contains("ia") != other.contains("ia") {
        return true;
    }
    let (short, long) = if one.len() < other.len() {
        (one, other)
    } else {
        (other, one)
    };
    short.len() > 5
        && long
            .strip_prefix(&*short)
            .is_some_and(|rest| matches!(rest, "e" | "le" | "ne"))
}

/// A right number does not make up for a name nobody said ("it took five point six seconds"), and
/// two words of an identifier not for the third ("use the store" is no `useAuthStore`).
fn every_part_is_heard(likely: &Likely, way: &Way, run: &[Token]) -> bool {
    let is_number = |word: &str| word == "point" || sound::is_number_word(word);
    if likely.kind() == Kind::Code && run.len() > 1 {
        let mut words = way.words.iter().filter(|w| w.len() > 2 && !is_number(w));
        return words.all(|word| {
            let goal = word_phones(word);
            (0..run.len()).any(|at| {
                let article = matches!(&*run[at].word.to_lowercase(), "the" | "a" | "an" | "of");
                let two = run.get(at + 1).map(|next| {
                    let both = run[at].phones.iter().chain(&next.phones);
                    both.copied().collect::<Vec<_>>()
                });
                !article && apart(&run[at].phones, &goal) <= PART
                    || two.is_some_and(|both| apart(&both, &goal) <= PART)
                    || run[at].word.eq_ignore_ascii_case(word)
            })
        });
    }
    let name = way.words.iter().take_while(|w| !is_number(w)).count();
    if way.digits.is_empty() || name == 0 {
        return true;
    }
    let goal = phones(way.words[..name].iter().map(String::as_str));
    let mut heard = Vec::new();
    for token in run {
        let letters = token.word.contains(|c: char| c.is_alphabetic());
        if !token.digits.is_empty() && (!letters || is_number(&token.word.to_lowercase())) {
            break;
        }
        heard.extend_from_slice(&token.phones);
        // "VX9" holds both.
        if apart(&heard, &goal) <= PART || !token.digits.is_empty() {
            return true;
        }
    }
    false
}

/// How far a part of a term may be from what was heard for it.
const PART: f32 = 0.55;

/// Whether the words in `run`, which are those of `likely`, are to be written as on the screen.
fn restyles(likely: &Likely, way: &Way, run: &[Token]) -> bool {
    match likely.kind() {
        Kind::Name => true,
        // `known_names` knows when these letters are the name and when they are words.
        Kind::Rare | Kind::Known => false,
        // "The refresh token" can be the thing or `refreshToken`. Three words in the order of an
        // identifier are no accident, and neither is a word that English does not have.
        Kind::Code => {
            way.words.len() >= 3
                || !way.digits.is_empty()
                || run.iter().any(|t| t.unusual)
                || way.words.iter().any(|w| !is_ordinary(w))
        }
    }
}

/// Whether `run` has the letters and digits of `term`, whatever stands between them.
fn reads(run: &[Token], term: &str) -> bool {
    let heard: String = run.iter().map(|t| plain(t.word)).collect();
    heard == plain(term)
}

/// The letters and digits of `text`, in lower case.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn is_written(text: &str, run: &[Token], term: &str) -> bool {
    text[run[0].start..run[run.len() - 1].end] == *term
}

/// Whether `part` is `whole` with digits left out: a recognizer misses one, but does not hear
/// another.
fn is_part_of(part: &str, whole: &str) -> bool {
    let mut whole = whole.chars();
    part.chars().all(|c| whole.any(|w| w == c))
}

fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut out: Vec<Token> = Vec::new();
    let mut starts_sentence = true;
    let mut at = 0;
    for chunk in text.split_inclusive(char::is_whitespace) {
        let start = at;
        at += chunk.len();
        let new_line = chunk.ends_with('\n');
        let chunk = chunk.trim_end();
        let inner = chunk.trim_start_matches(|c: char| !c.is_alphanumeric());
        let word = inner.trim_end_matches(|c: char| !c.is_alphanumeric());
        let ends_sentence =
            new_line || inner[word.len()..].contains(['.', '!', '?', ':', ';', '…']);
        const APART: [char; 9] = [',', '(', ')', '[', ']', '"', '“', '”', '…'];
        if chunk[..chunk.len() - inner.len()].contains(APART)
            && let Some(last) = out.last_mut()
        {
            last.set_apart = true;
        }
        if word.is_empty() {
            if ends_sentence && let Some(last) = out.last_mut() {
                last.ends_sentence = true;
                starts_sentence = true;
            }
            continue;
        }
        let word_start = start + (chunk.len() - inner.len());
        let owner = ["'s", "’s", "'S"].iter().find_map(|s| word.strip_suffix(s));
        // "it's" is no owner.
        let base = owner
            .filter(|base| !is_function_word(&base.to_lowercase()))
            .unwrap_or(word);
        let lower = plain_letters(base);
        let digits: String = if let Some(n) = ONES.iter().position(|w| *w == lower) {
            n.to_string()
        } else {
            base.chars().filter(char::is_ascii_digit).collect()
        };
        let abbreviation = base.chars().all(char::is_uppercase);
        let contraction = word.contains(['\'', '’']) && owner.is_none();
        let known = is_somebodys_name(&lower);
        out.push(Token {
            word: base,
            start: word_start,
            end: word_start + base.len(),
            phones: heard_phones(base),
            opening: 0,
            unusual: digits.is_empty()
                && !contraction
                && !abbreviation
                && lower.len() >= 3
                && !is_ordinary(&lower)
                && !known
                && !is_function_word(&lower)
                && !base.contains(['\'', '’']),
            known,
            digits,
            ends_sentence,
            set_apart: inner[word.len()..].contains(APART),
            starts_sentence,
        });
        starts_sentence = ends_sentence;
    }
    for at in 0..out.len() {
        out[at].opening = sound::opening(out[at..].iter().flat_map(|t| t.phones.iter().copied()));
    }
    out
}

/// The sounds of one word of the text, which can be a number or "VX9".
fn heard_phones(word: &str) -> Vec<Phone> {
    if word
        .chars()
        .all(|c| c.is_lowercase() || matches!(c, '\'' | '’'))
    {
        return word_phones(&word.replace(['\'', '’'], ""));
    }
    let mut out = Vec::new();
    for part in parts(word) {
        match part {
            Part::Word(w) => out.extend(word_phones(&w.to_lowercase())),
            Part::Letters(letters) => out.extend(sound::spelled_out(letters)),
            Part::Number(number) => {
                for (at, piece) in number.split('.').enumerate() {
                    if at > 0 {
                        out.extend(word_phones("point"));
                    }
                    out.extend(phones(sound::number_words(piece)));
                }
            }
            Part::Dot => out.extend(word_phones("dot")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::nearby::Nearby;
    use inflect_core::ScreenText;

    fn with(screen: &str) -> Nearby {
        let screen = ScreenText {
            pieces: vec![screen.to_owned()],
            ..ScreenText::default()
        };
        Nearby::new(Some(&screen), &[])
    }

    #[test]
    fn a_name_and_its_version_come_back() {
        let near = with("Assistant   Opus 5.6   High effort");
        for (heard, right) in [
            ("Hope it's top and six agents.", "Opus 5.6 agents."),
            ("Use opus 5.6 for that.", "Use Opus 5.6 for that."),
            ("Use open us 5.6 for that.", "Use Opus 5.6 for that."),
        ] {
            assert_eq!(
                near.put_right(heard, |_| false).as_deref(),
                Some(right),
                "{heard}"
            );
        }
        for heard in [
            "I hope it's not too late.",
            "Use Opus 5.2 for that.",
            "Stop and fix the top six items.",
            "Use Opus 5.6 for that.",
        ] {
            assert_eq!(near.put_right(heard, |_| false), None, "{heard}");
        }
    }

    #[test]
    fn what_the_recognizer_knows_stays() {
        let near = with("Gemini 4   ChatGPT   GPT-6.3   Python 3.14.1   T3 Code   MacBook Pro");
        for heard in [
            "We went to Germany and Spain.",
            "I like GPT 6.2 for that.",
            "The code is ready.",
            "The page with GPT Astra.",
            "It needs Python 3.14 to run.",
        ] {
            assert_eq!(near.put_right(heard, |_| false), None, "{heard}");
        }
        for (heard, right) in [
            ("I use T three code now.", "I use T3 Code now."),
            ("On my macbook pro.", "On my MacBook Pro."),
        ] {
            assert_eq!(
                near.put_right(heard, |_| false).as_deref(),
                Some(right),
                "{heard}"
            );
        }
    }

    #[test]
    fn names_are_spelled_as_on_the_screen() {
        let near = with("From: Kaitlyn Meyers\nTo: Siobhan, Priyanka Raghunathan");
        for (heard, right) in [
            ("Hi Caitlin, thanks.", "Hi Kaitlyn, thanks."),
            ("Ask Shivon to call me.", "Ask Siobhan to call me."),
            ("This is Katelyn's desk.", "This is Kaitlyn's desk."),
        ] {
            assert_eq!(
                near.put_right(heard, |_| false).as_deref(),
                Some(right),
                "{heard}"
            );
        }
        assert_eq!(near.put_right("She was a certain age.", |_| false), None);
    }

    #[test]
    fn a_name_onset_knows_is_put_right_without_a_window() {
        let near = Nearby::without_a_window();
        for (heard, right) in [
            ("Deploy it on vercell again.", "Deploy it on Vercel again."),
            ("The kubernettes logs.", "The Kubernetes logs."),
        ] {
            assert_eq!(
                near.put_right(heard, |_| false).as_deref(),
                Some(right),
                "{heard}"
            );
        }
        for heard in [
            "We went to Verona and Vermont.",
            "Mrs. Griffin packed a bushel basket.",
            "Der Verkehr war heute sehr dicht, wir kamen zu spät.",
            "Open the air table.",
        ] {
            assert_eq!(near.put_right(heard, |_| false), None, "{heard}");
        }
    }

    fn stays(near: &Nearby, said: &[&str]) {
        for heard in said {
            assert_eq!(near.put_right(heard, |_| false), None, "{heard}");
        }
    }

    #[test]
    fn a_number_does_not_bring_a_name_nobody_said() {
        let near = with("Opus 5.6   Haiku 4.9   Qwen3.5 is running   From: Marcus Webb");
        stays(
            &near,
            &[
                "The average is five point six.",
                "It took five point six seconds.",
                "The rate went up to 5.6 percent.",
                "The top is five point six inches.",
                "We closed at five point six.",
                "It costs four point nine.",
                "It costs 4.9 euros.",
                "It is three point five meters long.",
                "We ran three point five miles.",
                "The markers were dry.",
            ],
        );
        for (heard, right) in [
            ("Hope it's top and six agents.", "Opus 5.6 agents."),
            ("Use open us 5.6 for that.", "Use Opus 5.6 for that."),
            ("Try hi coo four point nine.", "Try Haiku 4.9."),
            ("Load quen 3.5 now.", "Load Qwen3.5 now."),
            ("Ask marcus web about it.", "Ask Marcus Webb about it."),
        ] {
            let got = near.put_right(heard, |_| false);
            assert_eq!(got.as_deref(), Some(right), "{heard}");
        }
    }

    #[test]
    fn somebody_with_a_similar_name_is_somebody_else() {
        for (screen, said) in [
            (
                "From: Jonas Keller",
                &[
                    "Jonah is late again.",
                    "I think Jonah is right.",
                    "Jonah Keller called.",
                ][..],
            ),
            ("From: Lukas Brandt", &["Luca is on his way."]),
            ("To: Niklas", &["Nicola is here."]),
            ("To: Kerstin", &["I asked Karsten to send it."]),
            (
                "To: Stefan",
                &["Steffen signed it.", "Ask Steffi to sign it."],
            ),
            ("To: Ivanov", &["Please ask Mrs. Ivanova."]),
            ("To: Bjarne", &["Ask Bjorn for it."]),
            ("To: Henrik", &["Ask Henrike for it."]),
            ("To: Mikkel", &["Ask Mikaela for it."]),
            ("To: Christin", &["Ask Christian for it."]),
            ("To: Kurtis", &["I think Kurt is here."]),
        ] {
            stays(&with(screen), said);
        }
    }

    #[test]
    fn nobody_is_written_as_a_tool() {
        let near = Nearby::without_a_window();
        stays(
            near,
            &[
                "Hi Quinn, can we meet on Friday?",
                "Hi Collin, the keys are at the front desk.",
                "Dear Mr. Kwan, thank you for your letter.",
                "I talked about Vercelli with my sister yesterday.",
                "Tell Quinn I said hello.",
                "Ask Quinn to look at the server.",
                "Hi Vercelo, the server is down.",
                "I met Vercelo at the market.",
            ],
        );
        for name in include_str!("../../data/peoples_names.txt").lines() {
            let (first, rest) = name.split_at(1);
            let said = format!("I asked {}{rest} about the server.", first.to_uppercase());
            assert_eq!(near.put_right(&said, |_| false), None);
        }
    }

    #[test]
    fn a_no_is_not_the_start_of_a_name() {
        let near = with("Upgrade node.js and node.js types, then ask Novak");
        stays(
            &near,
            &[
                "There is no JS file in the folder.",
                "We want no JS on this page.",
                "There is no vac in the closet.",
            ],
        );
        let said = "We run it in node JS here.";
        assert!(near.put_right(said, |_| false).is_some());
    }

    #[test]
    fn an_identifier_is_said_whole() {
        let near = with("const useAuthStore = create(); fetchUserList();");
        stays(
            &near,
            &[
                "Use the store near the office.",
                "Fetch the list from the table.",
            ],
        );
    }

    #[test]
    fn code_is_written_as_code() {
        let near = with("const useAuthStore = create(); refreshToken(); invoice_0423.pdf");
        for (heard, right) in [
            ("Rename use auth store.", "Rename useAuthStore."),
            ("Send invoice 0423.pdf.", "Send invoice_0423.pdf."),
        ] {
            assert_eq!(
                near.put_right(heard, |_| false).as_deref(),
                Some(right),
                "{heard}"
            );
        }
        assert_eq!(near.put_right("The refresh token is old.", |_| false), None);
    }
}
