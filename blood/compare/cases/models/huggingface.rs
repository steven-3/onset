use crate::table::Module;
use crate::texts::{changed_json, Random};
use crate::wire::{Reply, Seen, Server, Told};
use inflect_core::{InflectError, ModelKind, ModelSource};
use open_models::huggingface::{HuggingFaceCandidate, HuggingFaceClient, parse_huggingface_ref, resolve_download_url};
use open_models::GgufInspection;
use serde::{Deserialize, Serialize};
use serde_json::json;

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ABOUT: &str = r#"{"id":"acme/demo-gguf","sha":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","gated":false,"private":false,"disabled":false,"pipeline_tag":"automatic-speech-recognition","tags":["gguf","license:apache-2.0"],"cardData":{"license":"apache-2.0","license_name":"Acme","library_name":"transcribe.cpp","language":["en","es"]}}"#;
const TREE: &str = r#"[{"type":"file","path":"README.md","size":1200},{"type":"directory","path":"quant.gguf","size":0},{"type":"file","path":"demo-Q4_K_M.gguf","size":12345,"lfs":{"oid":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789ABCDEF","size":12345}},{"type":"file","path":"quant/demo Q8é.GGUF","size":23456,"lfs":{"oid":"fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210","size":23457}},{"type":"file","path":"a.gguf","size":5}]"#;
const FOUND: &str = r#"[{"id":"acme/qwen-mini-gguf","downloads":5000,"likes":42,"private":false,"gated":false,"pipeline_tag":"text-generation","tags":["gguf","license:apache-2.0"]},{"id":"secret/private-hit","downloads":9999,"likes":1,"private":true,"gated":false,"tags":["gguf"]},{"id":"gated/model-gguf","downloads":100,"likes":2,"private":false,"gated":"auto","tags":["gguf"]}]"#;
const CANDIDATE: &str = r#"{"repo":"Acme/Demo.gguf","revision":"aaaa","filename":"quant/Demo Q8.gguf","size_bytes":5,"sha256":"ab","download_url":"https://huggingface.co/x","license":"unknown","languages":["en"]}"#;
const INSPECTION: &str = r#"{"version":3,"tensor_count":1,"kv_count":2,"kv_read":2,"truncated":false,"architecture":"whisper","name":"Whisper","general_type":"model","file_type":1,"license":"mit","languages":["nl"],"streaming":true,"word_timestamps":true,"kind":"Speech","reason":"it is"}"#;

#[derive(Serialize, Deserialize)]
struct Asked {
    base: String,
    input: String,
    limit: usize,
}

#[derive(Serialize, Deserialize)]
struct Chosen {
    candidate: HuggingFaceCandidate,
    inspection: GgufInspection,
    kind: ModelKind,
}

/// The body in place of the good one, and how it arrives.
fn reply(random: &mut Random, good: &str, bodies: &[String]) -> Reply {
    let body = if random.one_in(3) { random.pick(bodies).clone() } else { good.to_owned() };
    let status = *random.mostly(&[200], &[201, 299, 401, 403, 404, 429, 500, 503]);
    let mut reply = Reply::new(status, body).sent(random);
    if random.one_in(30) {
        reply.body.insert(reply.body.len() / 2, 0xff);
    }
    reply
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let links = module.some_texts(20_000);
    module.case("parse", links.clone(), |text| Told::new(parse_huggingface_ref(text), Vec::new()));

    let words: Vec<String> = links.iter().take(300).cloned().collect();
    let good = ["acme/demo", "main", "a/b c.gguf", "https://example.com/m.gguf", "/m/x.gguf"].map(str::to_owned);
    let text = |random: &mut Random, at: usize| if random.one_in(3) { random.pick(&words).clone() } else { good[at].clone() };
    let sources: Vec<ModelSource> = (0..20_000).map(|n| match n % 5 {
        0 => ModelSource::Url { url: text(&mut random, 3) },
        1 => ModelSource::LocalFile { path: text(&mut random, 4).into() },
        _ => ModelSource::HuggingFace { repo: text(&mut random, 0), revision: text(&mut random, 1), filename: text(&mut random, 2) },
    }).collect();
    module.case("download_url", sources, |source| Told::new(resolve_download_url(source), Vec::new()));

    let mut candidates: Vec<HuggingFaceCandidate> = module.values(&[CANDIDATE], 6_000);
    for candidate in &mut candidates {
        if random.one_in(2) { candidate.filename = random.pick(&["a.GGUF", "x/y.gguf", "é/Ü.gguf", ".gguf", "a.gguf/", "", "a--b__c.gguf"]).to_string() }
    }
    let inspections: Vec<GgufInspection> = module.values(&[INSPECTION], 2_000);
    let chosen: Vec<Chosen> = candidates.into_iter().map(|candidate| Chosen {
        candidate,
        inspection: random.pick(&inspections).clone(),
        kind: *random.pick(&[ModelKind::Speech, ModelKind::Llm, ModelKind::Speaker]),
    }).collect();
    module.case("specs", chosen, |it| {
        let of_file = it.candidate.to_model_spec_with_inspection(&it.inspection).map_err(|why| why.to_string());
        json!({
            "id": it.candidate.model_id(), "plain": it.candidate.to_model_spec(it.kind), "of": it.candidate.to_model_spec_of(it.kind, &it.inspection),
            "of_file": of_file.as_ref().ok(), "why": of_file.as_ref().err(),
        })
    });

    let server = Server::start();
    let own = module.literals().to_vec();
    let abouts = changed_json(&[ABOUT.to_owned()], &own, 500, &mut random);
    let trees = changed_json(&[TREE.to_owned()], &own, 500, &mut random);
    let founds = changed_json(&[FOUND.to_owned()], &own, 500, &mut random);
    let asked: Vec<Asked> = (0..700).map(|_| {
        let (about, tree) = (reply(&mut random, ABOUT, &abouts), reply(&mut random, TREE, &trees));
        let hops = *random.mostly(&[0], &[1, 2, 10, 11, 12]);
        let base = server.script(move |seen: &Seen, before| {
            // As the site does for a repository with a new name.
            if before < hops { return Reply::new(307, "moved").header("location", "{here}/api/models/new/name") }
            if seen.path.contains("/tree/") { tree.clone() } else { about.clone() }
        });
        let input = random.mostly(&["acme/demo-gguf", "https://huggingface.co/acme/demo-gguf/blob/main/quant/demo%20Q8%C3%A9.GGUF"], &["hf.co/acme/demo-gguf/tree/refs%2Fpr%2F1", "acme/demo-gguf/resolve/v 1/none.gguf", "acme/demo-gguf/blob/main/README.md", "", "acme"]).to_string();
        Asked { base, input, limit: 0 }
    }).collect();
    let mut found = 0;
    for it in &asked {
        found += usize::from(HuggingFaceClient::with_base_url(&it.base).lookup(&it.input).is_ok());
        server.seen(&it.base);
    }
    assert!((150..600).contains(&found), "{found} are found");
    module.case("lookup", asked, |it| Told::new(HuggingFaceClient::with_base_url(format!("{}//", it.base)).lookup(&it.input), server.seen(&it.base)));

    let queries: Vec<Asked> = (0..400).map(|_| {
        let reply = reply(&mut random, FOUND, &founds);
        Asked { base: server.script(move |_, _| reply.clone()), input: random.pick(&words).clone(), limit: *random.pick(&[0, 1, 20, 50, 51, usize::MAX]) }
    }).collect();
    module.case("search", queries, |it| Told::new(HuggingFaceClient::with_base_url(&it.base).search(&it.input, it.limit), server.seen(&it.base)));

    // More than one answer may hold.
    let big = [10 * 1024 * 1024 - 1, 10 * 1024 * 1024, 10 * 1024 * 1024 + 1].map(|size| {
        let mut body = b"[]".to_vec();
        body.resize(size, b' ');
        Asked { base: server.script(move |_, _| Reply::new(200, body.clone())), input: "x".to_owned(), limit: 5 }
    });
    module.case("huge", big, |it| Told::new(HuggingFaceClient::with_base_url(&it.base).search(&it.input, it.limit), server.seen(&it.base)));
    module.case("nobody", ["http://127.0.0.1:1".to_owned()], |base| Told::new(HuggingFaceClient::with_base_url(base).lookup(&format!("a/{SHA}")).map(|_| ()).map_err(|why: InflectError| why), Vec::new()));
}
