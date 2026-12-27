use crate::table::Module;
use inflect_core::InflectError;

pub const ERRORS: &[&str] = &[
    r#"{"Permission":"Microphone"}"#,
    r#"{"Permission":"Accessibility"}"#,
    r#"{"Permission":"InputMonitoring"}"#,
    r#""NoModel""#,
    r#"{"Audio":"no input"}"#,
    r#"{"Stt":"decoder \"stopped\"\n"}"#,
    r#"{"Llm":"too long"}"#,
    r#"{"Deliver":"no field"}"#,
    r#"{"Io":"disk full"}"#,
    r#"{"Network":"timed out"}"#,
    r#"{"NotImplemented":"this"}"#,
];

pub fn cases(module: &mut Module) {
    let files: Vec<String> = ERRORS.iter().map(ToString::to_string).collect();
    module.saved::<InflectError>("saved", &files, 20_000);
    module.case("show", module.values::<InflectError>(ERRORS, 10_000), ToString::to_string);
}
