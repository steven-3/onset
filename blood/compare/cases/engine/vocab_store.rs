use crate::engine_storage::{File, Place, Spoil, temporary};
use crate::table::Module;
use crate::texts::changed_json;
use inflect_core::VocabEntry;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;

const FILES: &[&str] = &[
    r#"{"schema_version":1,"entries":[{"id":"vocab-1","term":"Marc","heard_as":["mark","marque"],"source":"Learned","enabled":true,"hits":3,"in_names":["mark"]},{"id":"vocab-2","term":"Grok","heard_as":[],"source":"Manual","enabled":false,"hits":0}]}"#,
    r#"{"schema_version":1,"entries":[{"id":"vocab-1","term":"Marc 👋","heard_as":["mark"],"source":"Learned","enabled":true,"hits":3}],"undone":[{"heard":"mark","term":"Marc","times":2},{"heard":"grock","term":"Grok","times":4294967000}]}"#,
    r#"{"entries":[]}"#,
    r#"{"schema_version":7,"later":{"a":[1]},"undone":[]}"#,
];

#[derive(Serialize, Deserialize, Clone)]
struct Step {
    what: String,
    heard: String,
    term: String,
    entries: Vec<VocabEntry>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Steps {
    place: Place,
    steps: Vec<Step>,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let folder = temporary("vocab");
    let files: Vec<String> = FILES.iter().map(ToString::to_string).collect();
    let words = module.literals().to_vec();
    let entries: Vec<VocabEntry> = ["{\"id\":\"vocab-3\",\"term\":\"Zoë\",\"heard_as\":[\"zoe\"],\"source\":\"Learned\",\"enabled\":true,\"hits\":1}", "{\"id\":\"vocab-4\",\"term\":\"\",\"heard_as\":[],\"source\":\"Manual\",\"enabled\":true,\"hits\":0}"].iter().map(|text| serde_json::from_str(text).unwrap()).collect();
    let mut some = |n: usize, what: &[&str]| -> Vec<Steps> {
        changed_json(&files, &words, n, &mut random)
            .into_iter()
            .map(|text| {
                let mut file = File::new("vocab.json", text);
                if random.one_in(12) { file.mode = *random.pick(&[Some(0), Some(0o644), None]) }
                if random.one_in(12) && !file.text.is_empty() { file.spoiled.push(Spoil { at: random.below(file.text.len()), byte: *random.pick(&[0, 0xff, b' ', b'"']) }) }
                let files = if random.one_in(12) { Vec::new() } else { vec![file] };
                let steps = (0..=random.below(3))
                    .map(|_| Step {
                        what: (*random.pick(what)).to_owned(),
                        heard: (*random.pick(&["mark", "grock", "new"])).to_owned(),
                        term: (*random.pick(&["Marc", "Grok"])).to_owned(),
                        entries: entries[..random.below(3)].to_vec(),
                    })
                    .collect();
                Steps { place: Place { folder: folder.clone(), files, mode: if random.one_in(30) { 0o500 } else { 0o700 } }, steps }
            })
            .collect()
    };
    let (reads, changes) = (some(8_000, &["list", "undone", "put_back"]), some(1_000, &["list", "save", "save_undone", "undone"]));
    let run = |all: &Steps| {
        let store = open_engine::VocabStore::new(all.place.make().join("vocab.json"));
        let said: Vec<String> = all
            .steps
            .iter()
            .map(|step| match step.what.as_str() {
                "list" => all.place.said(store.list()),
                "undone" => store.undone(&step.heard, &step.term).to_string(),
                "put_back" => all.place.said(Ok(store.put_back().iter().map(|(heard, term)| json!({"heard": heard, "term": term})).collect::<Vec<_>>())),
                "save" => all.place.said(store.save(&step.entries).map(|()| true)),
                _ => all.place.said(store.save_undone(&step.entries, &step.heard, &step.term).map(|()| true)),
            })
            .map(|said| said.split(".tmp.").next().unwrap().to_owned())
            .collect();
        json!({"said": said, "left": all.place.left()})
    };
    module.case("read", reads, run);
    module.case("change", changes, run);
    fs::remove_dir_all(&folder).unwrap();
}
