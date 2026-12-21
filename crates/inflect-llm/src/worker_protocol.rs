use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum WorkerRequest {
    Complete {
        id: u64,
        system_prompt: String,
        user_prompt: String,
        max_tokens: u32,
        temperature: f32,
        timeout_ms: u64,
    },
    Cancel {
        id: u64,
    },
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkerEvent {
    Ready {
        load_ms: u64,
    },
    Token {
        text: String,
    },
    Done {
        infer_ms: u32,
        prompt_tokens: Option<u32>,
        completion_tokens: Option<u32>,
    },
    Cancelled,
    Error {
        message: String,
    },
}
