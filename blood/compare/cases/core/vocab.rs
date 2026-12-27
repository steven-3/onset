use crate::table::Module;
use inflect_core::{LearnedWord, VocabEntry};

pub fn cases(module: &mut Module) {
    let entries = [
        r#"{"id":"vocab-1","term":"Marc","heard_as":["mark","marque"],"source":"Learned","enabled":true,"hits":3,"in_names":["mark"]}"#,
        r#"{"id":"vocab-2","term":"Grok","heard_as":[],"source":"Manual","enabled":false,"hits":0}"#,
    ]
    .map(str::to_owned);
    module.saved::<VocabEntry>("entry", &entries, 20_000);
    let learned = r#"{"entry_id":"vocab-1","term":"Marc","heard":"mark","created":true}"#;
    module.saved::<LearnedWord>("learned", &[learned.to_owned()], 5_000);
}
