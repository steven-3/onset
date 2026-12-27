use crate::table::Module;
use inflect_core::{
    DeliveryOutcome, FieldText, HotkeyBinding, HotkeyEvent, InflectError, LiveText, LlmResponse,
    ScreenText, SttOptions,
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Screen {
    window_title: Option<String>,
    before: String,
    after: String,
    pieces: Vec<String>,
}

pub fn cases(module: &mut Module) {
    let one = |text: &str| [text.to_owned()];
    let options = [
        r#"{"language":"en","hints":["Marc"],"names":["Grok"],"word_timings":true,"without_slips":true,"live_preview":true}"#.to_owned(),
        r#"{"language":null,"hints":[],"word_timings":false}"#.to_owned(),
    ];
    module.saved::<SttOptions>("stt_options", &options, 5_000);
    module.saved::<LiveText>("live_text", &one(r#"{"revision":3,"shown":"a b","settled":null}"#), 5_000);
    let response = r#"{"text":"A.","infer_ms":80,"prompt_tokens":12,"completion_tokens":null}"#;
    module.saved::<LlmResponse>("llm_response", &one(response), 5_000);
    module.saved::<HotkeyEvent>("hotkey_event", &[r#"{"kind":"DoubleTap","at_ms":12}"#.to_owned(), r#"{"kind":"PasteLast","at_ms":1}"#.to_owned(), r#"{"kind":"TalkDown","at_ms":1}"#.to_owned()], 2_000);
    module.saved::<DeliveryOutcome>("outcome", &one(r#""RefusedSecureInput""#), 1_000);
    let texts = module.some_texts(1_000);
    let mut random = module.random();
    let screens: Vec<Screen> = (0..3_000)
        .map(|_| {
            let mut some = || if random.one_in(2) { String::new() } else { random.pick(&texts).clone() };
            let (title, before, after) = (some(), some(), some());
            Screen {
                window_title: (!title.is_empty()).then_some(title),
                before,
                after,
                pieces: (0..random.below(3)).map(|_| random.pick(&texts).clone()).collect(),
            }
        })
        .collect();
    module.case("shown", screens, |s| {
        let text = ScreenText {
            app_name: String::new(),
            window_title: s.window_title.clone(),
            before_cursor: s.before.clone(),
            after_cursor: s.after.clone(),
            pieces: s.pieces.clone(),
        };
        let field = FieldText { text: s.before.clone(), ..FieldText::default() };
        format!("{text:?} {} {field:?}", text.is_empty())
    });
    let bindings = [
        r#"{"modifiers":["Control"],"key":"Space"}"#,
        r#"{"modifiers":["Shift"],"key":"A"}"#,
        r#"{"modifiers":["RightOption"],"key":null}"#,
        r#"{"modifiers":[],"key":"Escape"}"#,
    ];
    // What `HotkeyListener::validate_binding` does.
    module.case("validate", module.values::<HotkeyBinding>(&bindings, 3_000), |binding| {
        let why = binding.validate().err()?;
        Some(InflectError::Deliver(format!("invalid hotkey binding: {why}")))
    });
}
