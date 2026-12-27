use crate::table::Module;
use inflect_core::Transcript;

pub const TRANSCRIPT: &str = r#"{"text":" Hello there, you ","segments":[{"text":"Hello","start_ms":0,"end_ms":420,"confidence":0.93},{"text":"there","start_ms":420,"end_ms":800,"confidence":null},{"text":"you","start_ms":810,"end_ms":4294967295}],"language":"en","audio_ms":1200,"infer_ms":80}"#;

pub fn cases(module: &mut Module) {
    module.saved::<Transcript>("saved", &[TRANSCRIPT.to_owned()], 20_000);
}
