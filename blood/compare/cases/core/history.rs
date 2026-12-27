use crate::core_style::App;
use crate::table::Module;
use inflect_core::{HistoryEntry, Rewrite, checked_latency_ms};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Times {
    end_ms: u64,
    start_ms: u64,
}

/// Entries as every version wrote them, down to the first, and one of a later version.
pub const ENTRIES: &[&str] = &[
    r#"{"id":"dictation-1","created_at":1780000000000,"raw_text":"um hello\nthere","final_text":"Hello there 👋.","mode":"casual","model":"m-1","app":{"bundle_id":"com.apple.mail","app_name":"Mail","window_title":"Inbox \"3\"","is_secure_field":false},"audio_ms":1200,"timings":{"key_down_to_first_sample_ms":40,"stt_ms":90,"polish_ms":3,"deliver_ms":12,"release_to_insert_ms":140},"status":{"not_pasted":"secure_field"},"sensitive":true,"blocked_by":"An app","style":{"style":"casual","rule":"chat","app_changed":true},"rewrite":{"outcome":{"refused":"too_long"},"service":true},"made":{"version":"0.2.0 nightly 202612270100","microphone":{"kind":"built_in","sample_rate":48000},"language":"en"}}"#,
    r#"{"id":"dictation-2","created_at":1780000000001,"raw_text":"a","final_text":"A.","mode":"clean","model":"m-1","app":null,"audio_ms":0,"timings":{"key_down_to_first_sample_ms":null,"stt_ms":null,"polish_ms":null,"deliver_ms":null,"release_to_insert_ms":null},"status":"cancelled","rewrite":{"outcome":"used"},"made":{"version":""}}"#,
    r#"{"id":"dictation-3","created_at":0,"raw_text":"","final_text":"","mode":"raw","model":"","app":{"bundle_id":null,"app_name":"","window_title":null,"is_secure_field":true},"audio_ms":1,"timings":{}}"#,
    r#"{"id":"dictation-4","created_at":5,"raw_text":"a","final_text":"A","mode":"raw","model":"m","app":null,"audio_ms":1,"timings":{"stt_ms":4},"status":{"not_pasted":"delivery_failed"},"rewrite":{"outcome":{"halved":[1,{"a":2}]},"by":"x"}}"#,
];

pub fn cases(module: &mut Module) {
    let files: Vec<String> = ENTRIES.iter().map(ToString::to_string).collect();
    module.saved::<HistoryEntry>("saved", &files, 40_000);
    let mut random = module.random();
    let times: Vec<Times> = (0..20_000)
        .map(|_| {
            let start_ms = random.next() >> random.below(64);
            let apart = *random.pick(&[0, 1, 599_999, 600_000, 600_001, 1 << 40]);
            let end_ms = if random.one_in(4) { start_ms.saturating_sub(apart) } else { start_ms.saturating_add(apart) };
            Times { end_ms, start_ms }
        })
        .collect();
    module.case("latency", times, |t| checked_latency_ms(t.end_ms, t.start_ms));
    let outcomes = ["\"used\"", "\"partly_used\"", "\"no_model\"", "{\"refused\":\"why\"}", "\"too_slow\"", "\"model_error\"", "\"still_loading\""];
    let rewrites = outcomes.map(|o| serde_json::from_str::<Rewrite>(&format!("{{\"outcome\":{o}}}")).unwrap());
    module.case("fell_back", rewrites, |rewrite| rewrite.outcome.fell_back().map(str::to_owned));
    let ids = ["com.apple.mail".to_owned()];
    let apps: Vec<App> = (0..500).map(|_| App::some(&mut random, &ids, &ids)).collect();
    module.case("secret_field", apps, |app| {
        app.context().secret_field().as_ref().map(crate::core_secret_field::as_json)
    });
}
