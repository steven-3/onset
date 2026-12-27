//! The settings of a provider, the key that they name and the file of a model on this Mac.
//! A service of its own address is only asked when the key or the model is wrong, so nothing leaves
//! this Mac.

use super::llm_http::plain_verdict;
use crate::table::Module;
use crate::texts::Random;
use crate::wire::{Reply, Server, plain};
use inflect_core::{InflectError, ModelId, ProviderConfig, ProviderId, ProviderKind, Result, SecretRef, SecretStore};
use open_llm::{ProviderBuildOptions, build_provider_with_options, test_connection_with_options};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize)]
struct Work {
    config: ProviderConfig,
    models: String,
    asks: bool,
}

/// The name of a key says what is kept there.
struct Kept;

impl SecretStore for Kept {
    fn get(&self, key: &SecretRef) -> Result<Option<String>> {
        match key.as_str() {
            "missing" => Ok(None),
            "locked" => Err(InflectError::Llm("the keychain is locked".to_owned())),
            "blank" => Ok(Some(" \n".to_owned())),
            other => Ok(Some(format!(" sk-{other}\n"))),
        }
    }
    fn set(&self, _: &SecretRef, _: &str) -> Result<()> { Ok(()) }
    fn delete(&self, _: &SecretRef) -> Result<()> { Ok(()) }
}

const MODELS: &[&str] = &["there", "there.gguf", "bare", "both", "both.gguf", "gone", "gone.gguf", "", "  ", " there ", "folder", "folder/deep", "../models/there", "/nowhere/x", ".", "é"];

fn work(random: &mut Random, server: &Server, models: &str) -> Work {
    let key = SecretRef::new(*random.pick(&["fine", "missing", "locked", "blank"]));
    let bad = key.as_str() != "fine";
    let model = random.mostly(&["m"], &["", " ", " m "]).to_string();
    let (kind, asks) = match random.below(6) {
        0 | 1 => (ProviderKind::LocalLlama { model: ModelId::new(*random.pick(MODELS)) }, false),
        2 => {
            let reply = Reply::new(*random.pick(&[200, 401, 404]), "{}");
            let base_url = if random.one_in(5) { (*random.pick(&["", "http://example.com", "nonsense"])).to_owned() } else { server.script(move |_, _| reply.clone()) };
            (ProviderKind::OpenAiCompatible { base_url, model, key: (!random.one_in(5)).then_some(key) }, true)
        }
        3 => { let asks = bad || model.trim().is_empty(); (ProviderKind::Anthropic { model, key }, asks) }
        4 => { let asks = bad || model.trim().is_empty(); (ProviderKind::Gemini { model, key }, asks) }
        _ => (ProviderKind::ChatGpt { model, key }, true),
    };
    Work { config: ProviderConfig { id: ProviderId::new("p"), name: "P".to_owned(), kind }, models: models.to_owned(), asks }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let server = Server::start();
    let models = std::env::temp_dir().canonicalize().unwrap().join(format!("onset-compare-factory-{}", std::process::id()));
    std::fs::create_dir_all(models.join("folder")).unwrap();
    for name in ["there.gguf", "bare", "both", "both.gguf", "é.gguf"] { std::fs::write(models.join(name), "x").unwrap() }
    let folder = models.to_str().unwrap().to_owned();
    let some: Vec<Work> = (0..600).map(|_| work(&mut random, &server, &folder)).collect();
    module.case("build", some, |work| {
        let options = ProviderBuildOptions { models_dir: Some(work.models.clone().into()), ..Default::default() };
        let made = match &work.config.kind {
            ProviderKind::LocalLlama { model } => open_llm::factory::inside::model_path(model, work.models.as_ref()).map(|path| path.to_str().unwrap().to_owned()),
            _ => build_provider_with_options(&work.config, &Kept, &options).map(|provider| provider.id().as_str().to_owned()),
        };
        let verdict = work.asks.then(|| plain_verdict(&test_connection_with_options(&work.config, &Kept, &options, Duration::from_secs(5))));
        json!({"made": made.unwrap_or_else(|why| plain(&why.to_string())), "verdict": verdict})
    });
    std::fs::remove_dir_all(models).unwrap();
}
