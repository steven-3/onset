use super::WorkerProcess;
use super::pipe::WorkerStdin;
use crate::http::remaining_or_expired;
use inflect_core::{InflectError, LlmCancel, Result};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub(super) struct WorkerSlot {
    pub(super) state: Mutex<WorkerSlotState>,
    pub(super) available: Condvar,
    next_request_id: AtomicU64,
}

pub(super) struct WorkerSlotState {
    pub(super) busy: bool,
    pub(super) unloading: usize,
    pub(super) worker: Option<WorkerProcess>,
    pub(super) live_pid: Option<u32>,
    pub(super) live_stdin: Option<Arc<WorkerStdin>>,
    pub(super) unload_gen: u64,
    #[cfg(test)]
    pub(super) waiters: usize,
}

pub(super) struct WorkerGuard<'a> {
    slot: &'a WorkerSlot,
    pub(super) worker: Option<WorkerProcess>,
    pub(super) unload_gen: u64,
}

struct UnloadGuard<'a> {
    slot: &'a WorkerSlot,
}

impl Drop for UnloadGuard<'_> {
    fn drop(&mut self) {
        let mut state = self.slot.state.lock().unwrap_or_else(|e| e.into_inner());
        state.unloading -= 1;
        self.slot.available.notify_all();
    }
}

impl WorkerSlot {
    pub(super) fn new() -> Self {
        Self {
            state: Mutex::new(WorkerSlotState {
                busy: false,
                unloading: 0,
                worker: None,
                live_pid: None,
                live_stdin: None,
                unload_gen: 0,
                #[cfg(test)]
                waiters: 0,
            }),
            available: Condvar::new(),
            next_request_id: AtomicU64::new(1),
        }
    }

    pub(super) fn next_request_id(&self) -> u64 {
        self.next_request_id.fetch_add(1, Ordering::Relaxed)
    }

    pub(super) fn lock_until(
        &self,
        deadline: Instant,
        cancel: Option<&LlmCancel>,
    ) -> Result<WorkerGuard<'_>> {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let start_gen = state.unload_gen;
        loop {
            if cancel.is_some_and(LlmCancel::is_cancelled) {
                return Err(InflectError::Llm(
                    "local llama request cancelled".to_owned(),
                ));
            }
            if state.unload_gen != start_gen {
                return Err(InflectError::Llm("local llama worker unloaded".to_owned()));
            }
            let remaining = remaining_or_expired(deadline)?;
            if !state.busy && state.unloading == 0 {
                state.busy = true;
                let worker = state.worker.take();
                return Ok(WorkerGuard {
                    slot: self,
                    worker,
                    unload_gen: start_gen,
                });
            }
            #[cfg(test)]
            {
                state.waiters += 1;
            }
            (state, _) = self
                .available
                .wait_timeout(state, remaining)
                .unwrap_or_else(|e| e.into_inner());
            #[cfg(test)]
            {
                state.waiters -= 1;
            }
        }
    }

    pub(super) fn register_live_worker(
        &self,
        expected_gen: u64,
        pid: u32,
        stdin: Arc<WorkerStdin>,
    ) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.unload_gen != expected_gen {
            return false;
        }
        state.live_pid = Some(pid);
        state.live_stdin = Some(stdin);
        true
    }

    pub(super) fn clear_live_worker(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.live_pid = None;
        state.live_stdin = None;
    }

    pub(super) fn unload(&self) {
        let proc = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.unload_gen = state.unload_gen.wrapping_add(1);
            state.unloading += 1;
            self.available.notify_all();

            let deadline = Instant::now() + Duration::from_millis(500);
            while state.busy {
                if let Some(stdin) = state.live_stdin.as_ref() {
                    stdin.try_close();
                }
                #[cfg(unix)]
                if let Some(pid) = state.live_pid.take() {
                    unsafe {
                        libc::kill(pid as libc::pid_t, libc::SIGKILL);
                    }
                }
                #[cfg(windows)]
                if let Some(pid) = state.live_pid.take() {
                    let _ = inflect_core::windows_helper::terminate_process(pid);
                }
                let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                    state.unloading -= 1;
                    self.available.notify_all();
                    return;
                };
                (state, _) = self
                    .available
                    .wait_timeout(state, remaining)
                    .unwrap_or_else(|e| e.into_inner());
            }

            let proc = state.worker.take();
            state.live_pid = None;
            state.live_stdin = None;
            proc
        };
        let _finish = UnloadGuard { slot: self };
        if let Some(mut proc) = proc {
            proc.shutdown();
        }
    }
}

impl WorkerGuard<'_> {
    pub(super) fn is_unloaded(&self) -> bool {
        self.slot
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .unload_gen
            != self.unload_gen
    }

    pub(super) fn check_alive(&mut self) {
        if let Some(existing) = self.worker.as_mut() {
            let mut state = self.slot.state.lock().unwrap_or_else(|e| e.into_inner());
            if !existing.is_alive() {
                state.live_pid = None;
                state.live_stdin = None;
                drop(state);
                self.worker = None;
            }
        }
    }

    pub(super) fn kill_and_reap(&mut self) {
        if let Some(mut dead) = self.worker.take() {
            self.slot.clear_live_worker();
            dead.kill_and_reap();
        }
    }
}

impl Drop for WorkerGuard<'_> {
    fn drop(&mut self) {
        let stale_worker = {
            let mut state = self.slot.state.lock().unwrap_or_else(|e| e.into_inner());
            if state.unload_gen != self.unload_gen {
                state.live_pid = None;
                state.live_stdin = None;
                self.worker.take()
            } else {
                state.worker = self.worker.take();
                if state.worker.is_none() {
                    state.live_pid = None;
                    state.live_stdin = None;
                }
                state.busy = false;
                self.slot.available.notify_all();
                return;
            }
        };
        if let Some(mut worker) = stale_worker {
            worker.shutdown();
        }
        let mut state = self.slot.state.lock().unwrap_or_else(|e| e.into_inner());
        state.busy = false;
        self.slot.available.notify_all();
    }
}
