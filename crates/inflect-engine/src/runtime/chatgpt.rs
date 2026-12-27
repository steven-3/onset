//! The user's ChatGPT plan: its sign-in, and the provider that goes with it in the settings.

use super::{EngineActor, EngineMsg};
use crate::engine::Engine;
use inflect_core::{
    CHATGPT_ID, InflectError, PolishBackend, ProviderConfig, ProviderId, ProviderKind, Result,
    find_provider_preset,
};
use inflect_llm::{ChatGptAccount, ChatGptProvider, ChatGptStatus};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// How long getting ready at key down may take. The user is talking meanwhile.
const PREPARE_LIMIT: Duration = Duration::from_secs(10);

/// These run on the caller's thread, which waits for the network. The engine only hands out the
/// account and changes the settings.
impl Engine {
    pub fn chatgpt_status(&self) -> Result<ChatGptStatus> {
        self.chatgpt()?.status()
    }

    /// Returns the page to open in the browser. `chatgpt_status` tells how it goes on. Once the
    /// plan may be used, it is among the providers. `another_account` leaves the known one.
    pub fn start_chatgpt_sign_in(&self, another_account: bool) -> Result<String> {
        let account = self.chatgpt()?;
        let engine = self.try_ask(|engine| Ok(engine.self_tx.clone()))?;
        account.start_sign_in(another_account, move || {
            let _ = engine.send(EngineMsg::Request(Box::new(|engine| {
                let _ = engine.add_chatgpt();
            })));
        })
    }

    pub fn cancel_chatgpt_sign_in(&self) -> Result<()> {
        self.chatgpt()?.cancel_sign_in();
        Ok(())
    }

    /// Ends the sign-in and takes the plan out of the providers. `false` when OpenAI did not
    /// confirm that the sign-in has ended there.
    pub fn disconnect_chatgpt(&self) -> Result<bool> {
        let confirmed = self.chatgpt()?.disconnect();
        self.try_ask(|engine| engine.remove_provider(&ProviderId::new(CHATGPT_ID)))?;
        confirmed
    }

    fn chatgpt(&self) -> Result<Arc<ChatGptAccount>> {
        self.try_ask(|engine| Ok(Arc::clone(&engine.chatgpt)))
    }
}

impl EngineActor {
    fn add_chatgpt(&mut self) -> Result<()> {
        let id = ProviderId::new(CHATGPT_ID);
        if self.settings.providers.iter().any(|it| it.id == id) {
            return Ok(());
        }
        let preset = find_provider_preset(CHATGPT_ID)
            .ok_or_else(|| InflectError::Llm("no preset for ChatGPT".to_owned()))?;
        self.create_provider(preset.to_config(None, None))?;
        Ok(())
    }

    /// The provider when `config` is the ChatGPT plan.
    pub(super) fn chatgpt_provider(
        &self,
        config: &ProviderConfig,
    ) -> Option<Result<ChatGptProvider>> {
        let ProviderKind::ChatGpt { model, .. } = &config.kind else {
            return None;
        };
        let account = Arc::clone(&self.chatgpt);
        Some(ChatGptProvider::new(config.id.clone(), model, account))
    }

    /// The provider was taken out of the settings. Its sign-in ends behind that.
    pub(super) fn end_chatgpt_sign_in(&self) {
        let account = Arc::clone(&self.chatgpt);
        let _ = thread::Builder::new()
            .name("inflect-chatgpt-end".to_owned())
            .spawn(move || account.disconnect());
    }

    /// At key down: a dictation that goes to the plan finds a connection that is open and a token
    /// that works. Sends nothing of the dictation.
    pub(super) fn prepare_chatgpt(&mut self) {
        let writes = match self.dictation_mode(None).polish {
            PolishBackend::Llm(id) => Some(id),
            PolishBackend::Rules => None,
        };
        let is_chatgpt = |id: &ProviderId| {
            self.settings
                .providers
                .iter()
                .any(|it| &it.id == id && matches!(it.kind, ProviderKind::ChatGpt { .. }))
        };
        if !writes
            .iter()
            .chain(&self.settings.fix_slips)
            .any(is_chatgpt)
        {
            return;
        }
        let account = Arc::clone(&self.chatgpt);
        // Not among the threads that quitting waits for: nothing is lost with it.
        let _ = thread::Builder::new()
            .name("inflect-chatgpt-prepare".to_owned())
            .spawn(move || {
                let _ = account.prepare(Instant::now() + PREPARE_LIMIT);
            });
    }
}
