//! How much memory the Mac has, and the system's own word on whether it is short. The system
//! calls when that changes, so nothing here runs in between.

use inflect_core::MemoryPressure;
use std::ffi::{CStr, c_void};
use std::ptr;

type Changed = Box<dyn Fn(MemoryPressure) + Send + Sync>;

const PRESSURE_NORMAL: usize = 0x01;
const PRESSURE_WARN: usize = 0x02;
const PRESSURE_CRITICAL: usize = 0x04;
/// `QOS_CLASS_UTILITY`.
const UTILITY: isize = 0x11;

// libdispatch is part of libSystem, which every program links.
unsafe extern "C" {
    static _dispatch_source_type_memorypressure: c_void;
    fn dispatch_get_global_queue(identifier: isize, flags: usize) -> *mut c_void;
    fn dispatch_source_create(
        kind: *const c_void,
        handle: usize,
        mask: usize,
        queue: *mut c_void,
    ) -> *mut c_void;
    fn dispatch_source_get_data(source: *mut c_void) -> usize;
    fn dispatch_source_set_event_handler_f(
        source: *mut c_void,
        handler: extern "C" fn(*mut c_void),
    );
    fn dispatch_source_set_cancel_handler_f(
        source: *mut c_void,
        handler: extern "C" fn(*mut c_void),
    );
    fn dispatch_source_cancel(source: *mut c_void);
    fn dispatch_set_context(object: *mut c_void, context: *mut c_void);
    fn dispatch_resume(object: *mut c_void);
    fn dispatch_release(object: *mut c_void);
}

fn sysctl<T: Default>(name: &CStr) -> Option<T> {
    let mut value = T::default();
    let mut size = size_of::<T>();
    // SAFETY: the system writes at most `size` bytes into `value` and says how many it wrote.
    let failed = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            ptr::from_mut(&mut value).cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    } != 0;
    (!failed && size == size_of::<T>()).then_some(value)
}

pub fn total_bytes() -> Option<u64> {
    sysctl::<u64>(c"hw.memsize").filter(|&bytes| bytes > 0)
}

/// What the system says now. A source reports only changes.
fn pressure_now() -> MemoryPressure {
    pressure(
        sysctl::<i32>(c"kern.memorystatus_vm_pressure_level").map_or(1, |level| level as usize),
    )
}

fn pressure(bits: usize) -> MemoryPressure {
    if bits & PRESSURE_CRITICAL != 0 {
        MemoryPressure::Critical
    } else if bits & PRESSURE_WARN != 0 {
        MemoryPressure::Short
    } else {
        MemoryPressure::Normal
    }
}

struct Context {
    source: *mut c_void,
    changed: Changed,
}

/// Watches until it is dropped.
pub struct Watch(*mut c_void);

// SAFETY: a dispatch source may be used and released from any thread.
unsafe impl Send for Watch {}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: `self.0` is the live source `watch` made. The cancel handler frees the
        // context once no event handler runs any more.
        unsafe {
            dispatch_source_cancel(self.0);
            dispatch_release(self.0);
        }
    }
}

extern "C" fn on_event(context: *mut c_void) {
    // SAFETY: the context lives until the cancel handler, which runs after the last event.
    let context = unsafe { &*context.cast::<Context>() };
    // SAFETY: the source is live while its handler runs.
    let bits = unsafe { dispatch_source_get_data(context.source) };
    (context.changed)(pressure(bits));
}

extern "C" fn on_cancel(context: *mut c_void) {
    // SAFETY: made by `Box::into_raw` in `watch`, and freed only here.
    drop(unsafe { Box::from_raw(context.cast::<Context>()) });
}

pub fn watch(changed: Changed) -> Option<Watch> {
    let now = pressure_now();
    if now != MemoryPressure::Normal {
        changed(now);
    }
    // SAFETY: plain libdispatch calls. The handlers and the context are set before the source
    // is resumed, and stay valid until it is cancelled.
    unsafe {
        let source = dispatch_source_create(
            &raw const _dispatch_source_type_memorypressure,
            0,
            PRESSURE_NORMAL | PRESSURE_WARN | PRESSURE_CRITICAL,
            dispatch_get_global_queue(UTILITY, 0),
        );
        if source.is_null() {
            return None;
        }
        let context = Box::into_raw(Box::new(Context { source, changed }));
        dispatch_set_context(source, context.cast());
        dispatch_source_set_event_handler_f(source, on_event);
        dispatch_source_set_cancel_handler_f(source, on_cancel);
        dispatch_resume(source);
        Some(Watch(source))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    #[test]
    fn the_mac_says_how_much_memory_it_has() {
        assert!(total_bytes().unwrap() >= 4 << 30);
    }

    #[test]
    fn the_worst_that_is_said_counts() {
        assert_eq!(pressure(0), MemoryPressure::Normal);
        assert_eq!(pressure(1), MemoryPressure::Normal);
        assert_eq!(pressure(1 | 2), MemoryPressure::Short);
        assert_eq!(pressure(2 | 4), MemoryPressure::Critical);
    }

    #[test]
    fn a_watch_that_ends_lets_go_of_what_it_would_have_called() {
        let held = Arc::new(AtomicUsize::new(0));
        let kept = held.clone();
        let watch = watch(Box::new(move |_| {
            kept.fetch_add(1, Ordering::SeqCst);
        }))
        .expect("a memory pressure source");
        assert_eq!(Arc::strong_count(&held), 2);
        drop(watch);
        let deadline = Instant::now() + Duration::from_secs(5);
        while Arc::strong_count(&held) > 1 {
            assert!(Instant::now() < deadline, "the callback was never freed");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
