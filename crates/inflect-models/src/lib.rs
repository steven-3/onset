pub mod catalog;
pub mod download;
pub mod gguf;
pub mod huggingface;
pub mod store;

pub use catalog::{
    builtin_catalog, builtin_catalog_by_kind, find_catalog_model, recommended_llm_model,
    recommended_speech_model,
};
pub use download::{DownloadCancel, DownloadOutcome, ModelDownloader, RETRY_DELAYS, SpaceShort};
pub use gguf::{
    ClassificationConfidence, ClassificationKind, GgufInspection, inspect_gguf_bytes,
    inspect_gguf_file, inspect_remote_gguf,
};
pub use huggingface::{
    HuggingFaceCandidate, HuggingFaceClient, HuggingFaceRef, HuggingFaceRepo,
    HuggingFaceSearchResult, parse_huggingface_ref, resolve_download_url,
};
pub use store::{DiskUsage, ModelStore};
