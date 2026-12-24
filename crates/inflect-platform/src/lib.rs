pub mod account;
pub mod front_app;
pub mod hotkey;
pub mod inject;
mod language;
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod memory;
pub mod permissions;
pub mod secrets;
pub mod windows;

pub use front_app::PlatformFrontApp;
pub use hotkey::{
    DispatchDecision, HotkeyConfig, HotkeyStateMachine, KeyEventKind, KeyInput, ModifierState,
    PhysicalKey, PlatformHotkeyListener,
};
#[cfg(target_os = "macos")]
pub use inject::InsertionStrategy;
pub use inject::PlatformTextInjector;
pub use language::first_language;
pub use memory::PlatformMemory;
pub use permissions::PlatformPermissions;
pub use secrets::PlatformSecretStore;

pub fn monotonic_now_ns() -> u64 {
    #[cfg(target_os = "macos")]
    {
        macos::clock::monotonic_now_ns()
    }
    #[cfg(not(target_os = "macos"))]
    {
        use std::sync::OnceLock;
        use std::time::Instant;
        static ORIGIN: OnceLock<Instant> = OnceLock::new();
        ORIGIN.get_or_init(Instant::now).elapsed().as_nanos() as u64
    }
}

pub fn monotonic_now_ms() -> u64 {
    monotonic_now_ns() / 1_000_000
}
