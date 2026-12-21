use inflect_core::{DeliveryOutcome, PasteBehavior, Result, TextInjector};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::time::Duration;

#[cfg(target_os = "macos")]
pub use crate::macos::inject::InsertionStrategy;

#[derive(Debug, Default)]
pub struct PlatformTextInjector {
    #[cfg(target_os = "macos")]
    inner: crate::macos::inject::MacosTextInjector,
    #[cfg(target_os = "windows")]
    inner: crate::windows::inject::WindowsTextInjector,
}

impl PlatformTextInjector {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(target_os = "macos")]
    pub fn with_strategy(mut self, strategy: InsertionStrategy) -> Self {
        self.inner = self.inner.with_strategy(strategy);
        self
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn with_restore_delay(mut self, delay: Duration) -> Self {
        self.inner = self.inner.with_restore_delay(delay);
        self
    }

    #[cfg(target_os = "macos")]
    pub fn strategy(&self) -> InsertionStrategy {
        self.inner.strategy()
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn wait_for_pending_restore(&self) {
        self.inner.wait_for_pending_restore();
    }
}

impl TextInjector for PlatformTextInjector {
    fn deliver(&self, text: &str, behavior: &PasteBehavior) -> Result<DeliveryOutcome> {
        #[cfg(target_os = "macos")]
        {
            self.inner.deliver(text, behavior)
        }
        #[cfg(target_os = "windows")]
        {
            self.inner.deliver(text, behavior)
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::inject_deliver(text, behavior)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = (text, behavior);
            Err(inflect_core::InflectError::not_implemented(
                "inflect-platform::inject::deliver",
            ))
        }
    }
}
