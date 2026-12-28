use crate::table::Module;
use inflect_core::{PROVIDER_PRESETS, ProviderConfig, SecretRef, find_provider_preset};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize)]
struct Chosen {
    preset: String,
    model: Option<String>,
    key: Option<SecretRef>,
}

pub const PROVIDERS: &[&str] = &[
    r#"{"id":"openai","name":"OpenAI","kind":{"OpenAiCompatible":{"base_url":"https://api.openai.com/v1","model":"gpt-4.1-mini","key":"provider.openai"}}}"#,
    r#"{"id":"local","name":"Here","kind":{"LocalLlama":{"model":"writer-1"}}}"#,
    r#"{"id":"groq","name":"Groq","kind":{"OpenAiCompatible":{"base_url":"https://api.groq.com/openai/v1","model":"llama-3.3-70b-versatile","key":"provider.groq"}}}"#,
    r#"{"id":"mine","name":"Mine","kind":{"OpenAiCompatible":{"base_url":"http://127.0.0.1:1/v1","model":"m","key":null}}}"#,
    r#"{"id":"anthropic","name":"Anthropic","kind":{"Anthropic":{"model":"m","key":"provider.anthropic"}}}"#,
    r#"{"id":"gemini","name":"Google Gemini","kind":{"Gemini":{"model":"m","key":"provider.gemini"}}}"#,
    r#"{"id":"chatgpt","name":"ChatGPT","kind":{"ChatGpt":{"model":"m","key":"provider.chatgpt"}}}"#,
];

pub fn cases(module: &mut Module) {
    let files: Vec<String> = PROVIDERS.iter().map(ToString::to_string).collect();
    module.saved::<ProviderConfig>("saved", &files, 20_000);
    let configs = module.values::<ProviderConfig>(PROVIDERS, 5_000);
    module.case("key", configs.clone(), |config| config.kind.key().cloned());
    let addresses = PROVIDER_PRESETS.iter().map(|preset| preset.to_config(None, None));
    module.case("own_search", configs.into_iter().chain(addresses), |config| {
        config.kind.own_search()
    });
    module.case("presets", [true], |_| {
        let presets = PROVIDER_PRESETS.iter().map(|p| {
            json!({"id": p.id, "name": p.name, "base_url": p.base_url,
                "default_model": p.default_model, "requires_api_key": p.requires_api_key})
        });
        presets.collect::<Vec<_>>()
    });
    let texts = module.some_texts(500);
    module.case("protocol", texts.iter().cloned(), |id| {
        find_provider_preset(id).map(|preset| preset.protocol())
    });
    let mut random = module.random();
    let chosen: Vec<Chosen> = (0..5_000)
        .map(|_| Chosen {
            preset: random.pick(PROVIDER_PRESETS).id.to_owned(),
            model: random.one_in(2).then(|| random.pick(&texts).clone()),
            key: random.one_in(2).then(|| SecretRef(random.pick(&texts).clone())),
        })
        .collect();
    module.case("config", chosen, |c| {
        find_provider_preset(&c.preset).map(|p| p.to_config(c.model.clone(), c.key.clone()))
    });
}
