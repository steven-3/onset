pub mod adapters;
pub mod engine;
pub mod helper;
pub mod history_store;
pub mod log;
pub mod runtime;
pub mod settings_store;
pub mod storage;
pub mod vocab_store;

pub use adapters::{
    AUDIO_WAV_ENV, EngineAdapters, LlmProviderFactory, ModelRepository, RealLlmProviderFactory,
    RealModelRepository,
};
pub use engine::{Engine, HelperPids, ModelList, PolishRun, TranscriptionRun};
pub use helper::{
    AgendaEvent, AgendaItem, AgendaLink, AgendaOffset, AgendaReminder, AgendaZone, HelperAlert,
    HelperAttempt, HelperDesk, HelperItem, HelperLink, HelperMark, HelperNews, HelperOrders,
    HelperRefusal, HelperRow, HelperScreen, HelperServerView, HelperStanding, HelperStep,
    HelperView, ShotOf, TalkDone, TalkOrder, agenda_span, helper_refusal_line,
    helper_restart_pause_ms, helper_standing_line,
};
pub use history_store::{HistoryQuery, HistoryStore};
pub use inflect_llm::{ChatGptEndpoints, ChatGptState, ChatGptStatus, ConnectionVerdict};
pub use inflect_models::{
    ClassificationKind, DiskUsage, DownloadCancel, GgufInspection, HuggingFaceCandidate,
    HuggingFaceRepo, HuggingFaceSearchResult,
};
pub use log::{LogMode, UpdateStep, rotated_log_path};
pub use runtime::NoAnswer;
#[doc(hidden)]
pub use runtime::learning::follow_pasted_field;
pub use settings_store::SettingsStore;
pub use vocab_store::VocabStore;

/// The menu "Language" for a speech model that lists `model_languages`, when `choice` is what the
/// settings hold and this computer's first language stands in for no choice.
pub fn language_menu(
    choice: Option<&str>,
    model_languages: &[String],
) -> inflect_core::LanguageMenu {
    let computer = inflect_platform::first_language();
    inflect_core::language_menu(choice, computer.as_deref(), model_languages)
}
