use inflect_core::ComputerMemory;
#[cfg(target_os = "macos")]
use inflect_core::MemoryPressure;

/// This computer's memory. Only the Mac reports it so far. Elsewhere models leave memory after
/// some idle minutes, as they always did.
#[derive(Debug, Default)]
pub struct PlatformMemory;

impl PlatformMemory {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(target_os = "macos")]
impl ComputerMemory for PlatformMemory {
    fn total_bytes(&self) -> Option<u64> {
        crate::macos::memory::total_bytes()
    }

    fn watch(&self, changed: Box<dyn Fn(MemoryPressure) + Send + Sync>) -> Option<Box<dyn Send>> {
        crate::macos::memory::watch(changed).map(|watch| Box::new(watch) as Box<dyn Send>)
    }
}

#[cfg(not(target_os = "macos"))]
impl ComputerMemory for PlatformMemory {}
