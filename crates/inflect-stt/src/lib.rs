pub mod framing;
pub mod loudness;
#[cfg(feature = "native")]
pub mod native;
pub mod protocol;
pub mod proxy;
pub mod transcribe_cpp;
pub mod vad;
#[cfg(any(windows, test))]
#[doc(hidden)]
pub mod windows_helper;

#[cfg(feature = "native")]
pub use native::{NativeBackend, NativeConfig, NativeSttEngine, warm_up_in_process};
pub use proxy::{INFLECT_STT_WORKER_ENV, ProxySttEngine, WorkerConfig, resolve_worker_path};
pub use transcribe_cpp::{ExecutionMode, TranscribeCppEngine};
