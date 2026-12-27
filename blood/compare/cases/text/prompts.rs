use crate::table::Module;
use crate::text_accept::{MODES, formatting, mode};
use crate::text_vocab::{other_spelling, vocabulary_for};
use crate::texts;

use inflect_core::{AppContext, Mode, Transcript, VocabEntry};
use open_text::prompts::{PromptPair, build_dictation_prompt, build_mode_prompt, build_piece_prompt};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Asked {
    text: String,
    mode: String,
    instructions: String,
    app: String,
    formatting: u8,
    entries: Vec<VocabEntry>,
}

#[derive(Serialize, Deserialize)]
struct Dictated {
    text: String,
    names: Vec<String>,
}

#[derive(Serialize)]
pub struct Pair {
    system: String,
    user: String,
}

pub fn pair(pair: PromptPair) -> Pair {
    Pair { system: pair.system, user: pair.user }
}

impl Asked {
    fn mode(&self) -> Mode {
        let mut out = Mode::clean();
        out.kind = mode(&self.mode);
        if let inflect_core::ModeKind::Custom { instructions } = &mut out.kind {
            instructions.clone_from(&self.instructions);
        }
        out
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut found = module.literals().to_vec();
    found.extend(texts::fixtures());
    let all = texts::with_changed_copies(found, 12_000, &mut random);
    let mut asked: Vec<Asked> = all
        .iter()
        .map(|text| Asked {
            text: text.clone(),
            mode: (*random.pick(MODES)).to_owned(),
            instructions: if random.one_in(3) { random.pick(&all[..2_000]).clone() } else { " Write it as a poem. ".to_owned() },
            app: (*random.pick(&["", " ", "Slack", " Mail ", "Zed"])).to_owned(),
            formatting: random.below(3) as u8,
            entries: if text.len() > 5_000 {
                Vec::new()
            } else if random.one_in(12) {
                (0..12).flat_map(|_| vocabulary_for(text, &mut random)).collect()
            } else {
                vocabulary_for(text, &mut random)
            },
        })
        .collect();
    // The request names only the first ways a term may be heard.
    for it in &mut asked {
        for entry in &mut it.entries {
            let more = if random.one_in(4) { random.below(5) } else { 0 };
            entry.heard_as.extend((0..more).map(|n| format!("{} {n}", entry.term.to_lowercase())));
        }
    }
    let dictated: Vec<Dictated> = all
        .iter()
        .map(|text| {
            let words: Vec<&str> = text.split(' ').collect();
            let many = if random.one_in(9) { 30 } else { 5 };
            let names = (0..random.below(many)).map(|_| {
                let from = random.below(words.len());
                let to = (from + 1 + random.below(2)).min(words.len());
                let name = other_spelling(&words[from..to].concat(), &mut random);
                if random.one_in(5) { format!(" {name} ") } else { name }
            });
            Dictated { names: names.collect(), text: text.clone() }
        })
        .collect();
    module.case("piece", asked.iter().map(|it| Asked { entries: Vec::new(), text: it.text.clone(), mode: it.mode.clone(), instructions: it.instructions.clone(), app: String::new(), formatting: it.formatting }).collect::<Vec<_>>(), |it| {
        pair(build_piece_prompt(&it.mode(), &it.text, formatting(it.formatting)).unwrap())
    });
    module.case("mode", asked, |it| {
        let transcript = Transcript { text: it.text.clone(), segments: Vec::new(), language: None, audio_ms: 0, infer_ms: 0 };
        let app = AppContext { app_name: it.app.clone(), ..AppContext::default() };
        pair(build_mode_prompt(&it.mode(), &transcript, Some(&app), &it.entries, formatting(it.formatting)).unwrap())
    });
    module.case("dictation", dictated, |it| pair(build_dictation_prompt(&it.text, &it.names)));
}
