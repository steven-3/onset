//! Apple's on-device model, which writes the Prompt mode where a Mac has it. It is chosen before
//! an installed language model: it needs no download, and its first line can be trusted. A Mac
//! that cannot run it says so when the helper starts, and the installed model takes over.

use super::EngineActor;
use inflect_core::{
    LlmProvider, Mode, ModeKind, PolishBackend, ProviderConfig, ProviderId, ProviderKind,
};
use inflect_llm::APPLE_MODEL_UNAVAILABLE;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The user may switch Apple Intelligence on, or its model may still be on its way.
const LOOK_AGAIN: Duration = Duration::from_secs(600);

#[derive(Default)]
pub(super) struct AppleModel {
    provider: Option<Arc<dyn LlmProvider>>,
    /// Its helper is ready.
    pub(super) loaded: bool,
    /// This Mac could not run the model. Not asked for again before then.
    missing_until: Option<Instant>,
}

impl AppleModel {
    pub fn is_in_use(&self) -> bool {
        self.provider.is_some()
    }

    pub fn worker_pid(&self) -> Option<u32> {
        self.provider.as_ref()?.worker_pid()
    }

    pub fn take(&mut self) -> Option<Arc<dyn LlmProvider>> {
        self.loaded = false;
        self.provider.take()
    }
}

/// `error` is this Mac saying that it has no such model, rather than a request that failed.
pub(super) fn is_missing(error: &str) -> bool {
    error.contains(APPLE_MODEL_UNAVAILABLE)
}

impl EngineActor {
    /// Apple's model, for a mode it writes: Prompt, on the built-in model.
    pub(super) fn apple_model_for(&mut self, mode: &Mode) -> Option<Arc<dyn LlmProvider>> {
        if !self.may_use_apple(mode) {
            return None;
        }
        if self.apple.provider.is_none() {
            self.apple.provider = self.llm_factory.build_apple();
        }
        self.apple.provider.clone()
    }

    pub(super) fn may_use_apple(&self, mode: &Mode) -> bool {
        let is_local =
            |config: &ProviderConfig| matches!(config.kind, ProviderKind::LocalLlama { .. });
        let built_in = match &mode.polish {
            PolishBackend::Llm(id) => {
                *id == ProviderId::local()
                    && self
                        .settings
                        .providers
                        .iter()
                        .find(|p| p.id == *id)
                        .is_none_or(is_local)
            }
            PolishBackend::Rules => false,
        };
        built_in
            && matches!(mode.kind, ModeKind::Prompt)
            && self
                .apple
                .missing_until
                .is_none_or(|until| Instant::now() >= until)
    }

    /// The installed model is loaded instead, for the dictation under way.
    pub(super) fn handle_apple_model_missing(&mut self) {
        self.apple.missing_until = Some(Instant::now() + LOOK_AGAIN);
        if let Some(apple) = self.apple.take() {
            apple.unload();
        }
        if self.active_meta.is_some() {
            self.warm_local_llm_if_active();
        }
    }
}
