pub mod anthropic;
pub mod factory;
pub mod gemini;
pub mod http;
#[cfg(feature = "local-llama")]
mod line_reader;
pub mod local;
pub mod openai;
#[cfg(all(any(windows, test), feature = "local-llama"))]
#[doc(hidden)]
pub mod windows_helper;
#[cfg(feature = "local-llama")]
pub mod worker_protocol;

pub use anthropic::{ANTHROPIC_VERSION, AnthropicProvider, DEFAULT_ANTHROPIC_BASE_URL};
pub use factory::{
    ProviderBuildOptions, build_provider, build_provider_with_options, list_models,
    test_connection, test_connection_with_options,
};
pub use gemini::{DEFAULT_GEMINI_BASE_URL, GeminiProvider};
pub use http::{ConnectionVerdict, RemoteModel};
pub use inflect_core::{PROVIDER_PRESETS, ProviderPreset, ProviderProtocol, find_provider_preset};
pub use local::{
    APPLE_MODEL_UNAVAILABLE, LocalLlamaOptions, LocalLlamaProvider, WORKER_BINARY_ENV,
    WORKER_BINARY_NAME,
};
pub use openai::OpenAiCompatibleProvider;
