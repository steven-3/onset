use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize, Clone)]
pub struct Asked {
    pub system: String,
    pub user: String,
    pub max_tokens: u32,
    pub temperature: f32,
    /// After how many passes of all requests somebody cancels this one.
    pub cancel_after: Option<usize>,
}

/// Requests to one helper, one after the other.
#[derive(Serialize, Deserialize, Clone)]
pub struct Script {
    pub template: Option<String>,
    pub cannot_step_back: bool,
    pub context: u32,
    pub batch: usize,
    pub asks: Vec<Asked>,
}

pub fn answers(script: &Script) -> Value {
    let model = LlamaModel { template: script.template.clone(), cannot_step_back: script.cannot_step_back };
    let mut ctx = LlamaContext::new(&model);
    let mut batch = LlamaBatch::new(script.batch, 1);
    let mut cached = Vec::new();
    let cancelled = Arc::new(AtomicU64::new(0));
    let mut all = Vec::new();
    for (i, ask) in script.asks.iter().enumerate() {
        let id = i as u64 + 1;
        let (up_to, after) = (Arc::clone(&cancelled), ask.cancel_after);
        ctx.after = Some(Box::new(move |passes| {
            if after == Some(passes) {
                up_to.store(id, Ordering::Release);
            }
        }));
        ctx.passes.clear();
        let mut out = Vec::new();
        let result = run_completion(
            id,
            &cancelled,
            &model,
            &mut ctx,
            &mut batch,
            script.template.as_deref(),
            &ask.system,
            &ask.user,
            ask.max_tokens,
            ask.temperature,
            script.context,
            script.batch,
            Instant::now() + Duration::from_secs(60),
            &mut cached,
            &mut out,
        );
        let events: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
        let last = events.last();
        let done = last.filter(|event| event["type"] == "done");
        all.push(json!({
            "pieces": events.iter().filter(|event| event["type"] == "token").map(|event| event["text"].clone()).collect::<Vec<_>>(),
            "done": done.map(|event| json!([event["prompt_tokens"], event["completion_tokens"]])),
            "cancelled": last.is_some_and(|event| event["type"] == "cancelled"),
            "failure": result.err(),
            "passes": ctx.passes.clone(),
        }));
    }
    json!(all)
}

#[derive(Serialize, Deserialize)]
pub struct Picks {
    pub temperature: f32,
    pub seed: u64,
    pub scores: Vec<Vec<u32>>,
}

pub fn picks(it: &Picks) -> Vec<i32> {
    let mut sampler = FastSampler::new(it.temperature, it.seed);
    it.scores.iter().map(|row| sampler.sample(&row.iter().map(|&bits| f32::from_bits(bits)).collect::<Vec<_>>()).0).collect()
}

pub fn drafts(source: &[i32], emitted: &[i32], cursor: Option<usize>, most: usize, place: u8) -> Value {
    let tokens = |all: &[i32]| all.iter().map(|&token| LlamaToken(token)).collect::<Vec<_>>();
    let place = [Place::After, Place::Before, Place::Unknown][usize::from(place)];
    let source = tokens(source);
    let (draft, cursor) = propose_draft(&source, &tokens(emitted), cursor, most, place);
    json!([draft.iter().map(|token| token.0).collect::<Vec<_>>(), cursor])
}

/// The texts that come out as the bytes come in.
pub fn texts(parts: &[Vec<u8>]) -> Vec<String> {
    let mut waiting = Vec::new();
    parts
        .iter()
        .map(|part| {
            waiting.extend_from_slice(part);
            take_valid_utf8_prefix(&mut waiting).unwrap_or_default()
        })
        .collect()
}

pub fn windows(n: usize) -> [usize; 3] {
    [next_draft_window(n, true), next_draft_window(n, false), first_draft_window(n)]
}

pub fn place(model: &[u8], transcript: &[u8]) -> String {
    format!("{:?}", place_after(model, transcript))
}

pub fn transcript_in(user: &str) -> &str {
    extract_transcript_inner(user)
}
