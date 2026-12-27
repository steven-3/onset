use crate::table::Module;
use inflect_core::{Mode, ModeId};
use serde_json::json;

pub const MODES: &[&str] = &[
    r#"{"id":"raw","name":"Raw","kind":"Raw","polish":"Rules"}"#,
    r#"{"id":"professional","name":"Professional","kind":"Professional","polish":{"Llm":"local"}}"#,
    r#"{"id":"mode-1","name":"Mail \"to\" them","kind":{"Custom":{"instructions":"Write\nshort."}},"polish":{"Llm":"local"}}"#,
    r#"{"id":"mode-2","name":"Mine","kind":{"Custom":{"instructions":"Say it as a pirate"}},"polish":{"Llm":"groq"}}"#,
    r#"{"id":"casual","name":"Casual","kind":"Casual","polish":"Rules"}"#,
    r#"{"id":"prompt","name":"Prompt","kind":"Prompt","polish":"Rules"}"#,
    r#"{"id":"clean","name":"Clean","kind":"Clean","polish":"Rules"}"#,
];

pub fn cases(module: &mut Module) {
    let files: Vec<String> = MODES.iter().map(ToString::to_string).collect();
    module.saved::<Mode>("saved", &files, 20_000);
    module.case("needs", module.values::<Mode>(MODES, 10_000), |mode| {
        json!({"instructions": mode.needs_instructions_followed(), "model": mode.needs_local_model()})
    });
    module.case("built_in", [true], |_| Mode::built_in());
    let ids: Vec<ModeId> = module.some_texts(1_000).into_iter().map(ModeId).collect();
    module.case("by_id", ids, Mode::built_in_by_id);
}
