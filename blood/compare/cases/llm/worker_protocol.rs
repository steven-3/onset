use crate::table::Module;
use open_llm::worker_protocol::{WorkerEvent, WorkerRequest};

pub fn cases(module: &mut Module) {
    let files = |list: &[&str]| -> Vec<String> { list.iter().map(ToString::to_string).collect() };
    let requests = [
        r#"{"cmd":"complete","id":1,"system_prompt":"Edit.","user_prompt":"so \u00e9 \"x\"","max_tokens":1024,"temperature":0.2,"timeout_ms":900}"#,
        r#"{"cmd":"cancel","id":18446744073709551615}"#,
        r#"{"cmd":"shutdown"}"#,
    ];
    module.saved::<WorkerRequest>("request", &files(&requests), 10_000);
    let events = [
        r#"{"type":"ready","load_ms":5}"#,
        r#"{"type":"token","text":"a\n"}"#,
        r#"{"type":"done","infer_ms":5,"prompt_tokens":null,"completion_tokens":7}"#,
        r#"{"type":"cancelled"}"#,
        r#"{"type":"error","message":"no"}"#,
    ];
    module.saved::<WorkerEvent>("event", &files(&events), 10_000);
}
