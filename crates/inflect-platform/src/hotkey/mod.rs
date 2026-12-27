pub mod state;
pub mod tap_select;

pub use state::{
    CompiledBinding, CompiledShortcuts, DispatchDecision, HotkeyConfig, HotkeyStateMachine,
    KeyEventKind, KeyInput, ModifierState, PhysicalKey,
};

use inflect_core::{
    HotkeyBinding, HotkeyEvent, HotkeyListener, HotkeyTapCheck, HotkeyTapHooks, HotkeyTapStats,
    Result,
};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::sync::Arc;

#[derive(Debug, Default)]
pub struct PlatformHotkeyListener {
    #[cfg(target_os = "macos")]
    inner: crate::macos::hotkey::MacosHotkeyListener,
    #[cfg(target_os = "windows")]
    inner: crate::windows::hotkey::WindowsHotkeyListener,
}

impl PlatformHotkeyListener {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn with_config(config: HotkeyConfig) -> Self {
        #[cfg(target_os = "macos")]
        {
            Self {
                inner: crate::macos::hotkey::MacosHotkeyListener::with_config(config),
            }
        }
        #[cfg(target_os = "windows")]
        {
            Self {
                inner: crate::windows::hotkey::WindowsHotkeyListener::with_config(config),
            }
        }
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn start_with_timestamps(
        &mut self,
        binding: &HotkeyBinding,
        callback: Arc<dyn Fn(HotkeyEvent, u64) + Send + Sync>,
    ) -> Result<()> {
        self.inner.start_with_timestamps(binding, callback)
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn is_listen_only(&self) -> Option<bool> {
        self.inner.is_listen_only()
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn reenable_count(&self) -> u64 {
        self.inner.reenable_count()
    }

    #[cfg(any(target_os = "macos", target_os = "windows"))]
    pub fn received_event(&self) -> bool {
        self.inner.received_event()
    }

    pub fn active_layout_has_altgr() -> bool {
        #[cfg(target_os = "windows")]
        {
            crate::windows::active_layout_has_altgr()
        }
        #[cfg(not(target_os = "windows"))]
        {
            false
        }
    }
}

impl HotkeyListener for PlatformHotkeyListener {
    fn start(
        &mut self,
        binding: &HotkeyBinding,
        callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
    ) -> Result<()> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.inner.start(binding, callback)
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::hotkey_start(binding, callback)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = (binding, callback);
            Err(inflect_core::InflectError::not_implemented(
                "inflect-platform::hotkey::start",
            ))
        }
    }

    fn update_binding(&mut self, binding: &HotkeyBinding) -> Result<()> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.inner.update_binding(binding)
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::hotkey_update_binding(binding)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = binding;
            Err(inflect_core::InflectError::not_implemented(
                "inflect-platform::hotkey::update_binding",
            ))
        }
    }

    fn set_paste_last(&mut self, binding: Option<&HotkeyBinding>) -> Result<()> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.inner.set_paste_last(binding)
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = binding;
            Ok(())
        }
    }

    // Only the Mac app offers it so far.
    #[cfg(target_os = "macos")]
    fn set_talk(&mut self, binding: Option<&HotkeyBinding>) -> Result<()> {
        self.inner.set_talk(binding)
    }

    fn validate_binding(&self, binding: &HotkeyBinding) -> Result<()> {
        #[cfg(target_os = "windows")]
        {
            self.inner.validate_binding(binding)
        }
        #[cfg(not(target_os = "windows"))]
        {
            CompiledBinding::compile(binding)
                .map(|_| ())
                .map_err(|err| {
                    inflect_core::InflectError::Deliver(format!("invalid hotkey binding: {err}"))
                })
        }
    }

    fn stop(&mut self) -> Result<()> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.inner.stop()
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::hotkey_stop()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            Err(inflect_core::InflectError::not_implemented(
                "inflect-platform::hotkey::stop",
            ))
        }
    }

    fn tap_stats(&self) -> HotkeyTapStats {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.inner.tap_stats()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            HotkeyTapStats::default()
        }
    }

    fn set_tap_hooks(&mut self, hooks: HotkeyTapHooks) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.inner.set_tap_hooks(hooks);
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = hooks;
        }
    }

    fn ensure_active(&mut self) -> Result<HotkeyTapCheck> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.inner.ensure_active()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Ok(HotkeyTapCheck::AlreadyEnabled)
        }
    }
}
