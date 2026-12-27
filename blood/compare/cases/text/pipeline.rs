use crate::table::Module;
use crate::text_accept::{MODES, edited, formatting, mode, test_texts};
use crate::text_accept_cuts::talked;
use crate::text_letter::{ACCOUNTS, mails};
use crate::text_vocab::{other_spelling, strings, vocabulary_for};
use crate::texts::{self, Random};

use inflect_core::{CodePlace, Mode, ModeKind, ScreenText, VocabEntry};
use open_text::accept::{ModelRewrite, cuts_from_model, edit_from_dictation_model, rewrite_from_model};
use open_text::known_names::names_to_know;
use open_text::letter::{Letter, lay_out_letter};
use open_text::nearby::Nearby;
use open_text::own_name::OwnName;
use open_text::pieces::{fit_between, pieces};
use open_text::pipeline::{
    Spoken, is_command_line, polish_for_place, polish_with_matcher, polish_with_rules, prepare_for_model, prepare_for_place, prompt_draft_for_place,
    smart_rules_fired,
};
use open_text::vocab::{VocabMatchResult, VocabMatcher};
use serde::{Deserialize, Serialize};

const PLACES: [CodePlace; 3] = [CodePlace::Prose, CodePlace::Code, CodePlace::Terminal];
const ALL_MODES: [&str; 6] = ["raw", "clean", "professional", "casual", "prompt", "custom"];

/// A dictation and all that is known of it.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Said {
    text: String,
    /// A model has left out already what was taken back.
    meant: bool,
    mode: String,
    formatting: u8,
    place: u8,
    entries: Vec<VocabEntry>,
    apps: Vec<String>,
    /// What the window shows, or nothing for no window.
    shown: Vec<String>,
    account: String,
    to_mail: bool,
    /// Which model is asked: 0 none, 1 the built-in one, piece by piece, 2 one made for dictation, 3 a service for all of it.
    model: u8,
    /// What it answers, in the order it is asked.
    answers: Vec<String>,
}

#[derive(Serialize)]
struct Polished {
    text: String,
    ids: Vec<String>,
    prepared: String,
    prepared_ids: Vec<String>,
    command: bool,
}

fn ids(found: &VocabMatchResult) -> Vec<String> {
    found.matched_ids.iter().map(|id| id.as_str().to_owned()).collect()
}

impl Said {
    fn mode(&self) -> Mode {
        Mode { kind: mode(&self.mode), ..Mode::clean() }
    }

    fn place(&self) -> CodePlace {
        PLACES[usize::from(self.place)]
    }

    fn spoken<'a>(&self, text: &'a str) -> Spoken<'a> {
        if self.meant { Spoken::Meant(text) } else { Spoken::Heard(text) }
    }

    fn polished(&self) -> Polished {
        let (mode, formatting, place) = (self.mode(), formatting(self.formatting), self.place());
        let matcher = VocabMatcher::compile(&self.entries);
        let said = self.spoken(&self.text);
        let polished = polish_for_place(said, &mode, &matcher, formatting, place).unwrap();
        let prepared = prepare_for_place(said, &mode, &matcher, formatting, place);
        Polished {
            ids: ids(&polished),
            text: polished.text,
            prepared_ids: ids(&prepared),
            prepared: prepared.text,
            command: is_command_line(said, &mode, formatting, place),
        }
    }

    /// The way of a dictation through the engine, as `written_by_rules` and `Draft` in `runtime/rewrite.rs` have it. `answer` gives what the model writes
    /// for a text.
    fn written(&self, mut answer: impl FnMut(&str, usize) -> String) -> [String; 2] {
        let (mode, formatting, place) = (self.mode(), formatting(self.formatting), self.place());
        let kind = &mode.kind;
        let names = names_to_know(&self.apps);
        let screen = (!self.shown.is_empty()).then(|| ScreenText { pieces: self.shown.clone(), ..ScreenText::default() });
        let nearby = Nearby::new(screen.as_ref(), &names);
        let matcher = VocabMatcher::compile(&self.entries).with_apps(&self.apps).with_words_shown(&nearby);
        let own = OwnName::from_account(&self.account);
        let is_read = !matches!(kind, ModeKind::Raw) && self.formatting != 2;
        let named = if is_read { nearby.put_right(&self.text, |word| matcher.reads(word)) } else { None };
        let text = named.as_deref().unwrap_or(&self.text);
        let owned = own.as_ref().filter(|_| !matches!(kind, ModeKind::Raw)).and_then(|own| own.put_right(text, self.to_mail));
        let text = owned.as_deref().unwrap_or(text);
        let said = self.spoken(text);
        if matches!(kind, ModeKind::Prompt) {
            let (draft, _) = prompt_draft_for_place(said, &mode, &matcher, formatting, place).unwrap();
            let rules = draft.text();
            if self.model == 0 {
                return [rules, String::new()];
            }
            let wrote = answer(&rules, 0);
            let rewrite = draft.with_answers(self.model > 1, self.model == 3, |_| Some(&wrote));
            return [rules, rewrite.text];
        }
        let mut rules = polish_for_place(said, &mode, &matcher, formatting, place).unwrap().text;
        let letter = (matches!(kind, ModeKind::Professional) && self.formatting != 2).then(|| Letter::read(&rules, self.to_mail, own.as_ref()));
        if let Some(letter) = &letter {
            rules = letter.write(letter.body());
        }
        let taken = |edit: ModelRewrite, rules: &str| match edit {
            ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => text,
            ModelRewrite::Refused(_) => rules.to_owned(),
        };
        let edited = match self.model {
            0 => return [rules, String::new()],
            3 => {
                let source = prepare_for_place(said, &mode, &matcher, formatting, place).text;
                let edit = rewrite_from_model(&source, &answer(&source, 0), &rules, kind, open_formatting(self.formatting));
                lay_out_letter(&matcher.apply_with_hits(&taken(edit, &rules)).text, self.to_mail, own.as_ref())
            }
            _ => {
                let body = letter.as_ref().map_or(rules.as_str(), Letter::body);
                let mut out = String::new();
                for (at, piece) in pieces(body).iter().enumerate() {
                    let wrote = answer(piece.text, at);
                    let edit = if self.model == 2 {
                        edit_from_dictation_model(piece.text, &wrote, &self.shown)
                    } else {
                        cuts_from_model(piece.text, &wrote, kind)
                    };
                    out += &fit_between(piece.text, &taken(edit, piece.text));
                    out += piece.gap;
                }
                let after = matcher.apply_with_hits(&out).text;
                letter.map_or(after.clone(), |letter| letter.write(&after))
            }
        };
        [rules, edited]
    }
}

fn open_formatting(number: u8) -> open_text::Formatting {
    formatting(number)
}

/// Every text of the fixtures and of the tests of the crate. A line of the scoreboard says first what it is.
fn fixtures() -> Vec<String> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/inflect-text/tests");
    let mut tests: Vec<_> = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.is_file()).collect();
    tests.sort();
    let said = tests.iter().flat_map(|path| strings(&std::fs::read_to_string(path).unwrap())).filter(|text| text.contains(' '));
    let mut all = texts::fixtures();
    all.extend(said);
    all.sort();
    all.dedup();
    all.into_iter()
        .map(|text| text.strip_prefix("said: ").or(text.strip_prefix("want: ")).map_or(text.clone(), str::to_owned))
        .collect()
}

/// Dictations of one to five sentences that somebody wrote, with talk between the words.
fn made(module: &Module, n: usize, random: &mut Random) -> Vec<String> {
    let mut sentences: Vec<String> = fixtures().into_iter().filter(|text| text.contains(' ') && text.len() < 400).collect();
    sentences.extend(test_texts().into_iter().filter(|text| text.contains(' ') && text.len() < 400));
    let mut all: Vec<String> = talked(module, n / 5).into_iter().map(|edit| edit.raw).collect();
    all.extend(mails(n / 5, random));
    while all.len() < n {
        let parts: Vec<String> = (0..1 + random.below(5))
            .map(|_| {
                let times = random.below(3);
                edited(random.pick(&sentences), times, random)
            })
            .collect();
        all.push(parts.join(random.mostly(&[" "], &["\n", ", ", "\n\n"])));
    }
    all
}

/// All that may be known of `text`, at random.
fn known(text: String, random: &mut Random) -> Said {
    let words: Vec<&str> = text.split(' ').collect();
    let shown = (0..if random.one_in(2) { 1 + random.below(5) } else { 0 })
        .map(|_| {
            let from = random.below(words.len());
            let to = (from + 1 + random.below(3)).min(words.len());
            let parts: Vec<String> = words[from..to].iter().map(|word| other_spelling(word, random)).collect();
            parts.join(random.pick(&[" ", "", "."]))
        })
        .collect();
    Said {
        meant: random.one_in(8),
        mode: (*random.pick(MODES)).to_owned(),
        formatting: *random.mostly(&[0, 0, 0, 1], &[2]),
        place: random.below(3) as u8,
        entries: if random.one_in(2) { vocabulary_for(&text, random) } else { Vec::new() },
        apps: (0..random.below(3)).map(|_| (*random.pick(&["Blue Harbor", "Slack", "NoteSector", "Zed", "PostHog"])).to_owned()).collect(),
        shown,
        account: (*random.pick(ACCOUNTS)).to_owned(),
        to_mail: random.one_in(2),
        model: random.below(4) as u8,
        answers: Vec::new(),
        text,
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let fixtures = fixtures();

    // One mode on its own, as most dictations are made: this is the time of a whole dictation.
    let dictations: Vec<String> = fixtures.iter().filter(|text| text.contains(' ')).cloned().collect();
    for name in ALL_MODES {
        module.case(name, dictations.iter().cloned(), |text| {
            polish_with_rules(text, &Mode { kind: mode(name), ..Mode::clean() }, &[], open_formatting(0)).unwrap()
        });
    }

    // Every fixture in every mode, with one of the other places and formattings in turn.
    const OTHERS: [(u8, u8); 4] = [(0, 1), (0, 2), (1, 0), (2, 0)];
    let mut every = Vec::new();
    for (at, text) in fixtures.iter().enumerate() {
        for (n, mode) in ALL_MODES.into_iter().enumerate() {
            for (formatting, place) in [(0, 0), OTHERS[(at + n) % 4]] {
                every.push(Said { text: text.clone(), mode: mode.to_owned(), formatting, place, ..Said::default() });
            }
        }
    }
    module.case("fixtures", every, Said::polished);

    let mut texts = made(module, 30_000, &mut random);
    texts.extend(module.some_texts(10_000));
    // A long text without a word that stays takes both sides seconds.
    texts.retain(|text| text.len() < 6_000);
    let said: Vec<Said> = texts.into_iter().map(|text| known(text, &mut random)).collect();
    module.case("made", said.iter().cloned(), Said::polished);
    module.case("fired", said.iter().take(20_000).cloned(), |said| {
        let matcher = VocabMatcher::compile(&said.entries);
        smart_rules_fired(&said.text, &said.mode(), &matcher).unwrap()
    });
    module.case("by_mode", said.iter().take(10_000).cloned(), |said| {
        let (mode, matcher, formatting) = (said.mode(), VocabMatcher::compile(&said.entries), formatting(said.formatting));
        [
            polish_with_matcher(&said.text, &mode, &matcher, formatting).unwrap(),
            prepare_for_model(&said.text, &mode, &matcher, formatting).text,
        ]
    });
    // With a model whose answers are edits of what it is asked.
    let asked: Vec<Said> = said
        .into_iter()
        .map(|mut said| {
            let mut answers = Vec::new();
            said.written(|source, _| {
                let times = random.below(3);
                let mut wrote = edited(source, times, &mut random);
                if random.one_in(2) {
                    // What a model leaves out.
                    for talk in ["um, ", "like, ", "you know, ", " basically", " really", "I mean, "] {
                        wrote = wrote.replace(talk, "");
                    }
                }
                answers.push(wrote.clone());
                wrote
            });
            said.answers = answers;
            said
        })
        .collect();
    module.case("engine", asked, |said| said.written(|_, at| said.answers[at].clone()));
}
