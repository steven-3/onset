use crate::hotkey::state::{
    CompiledBinding, CompiledShortcuts, HotkeyConfig, HotkeyStateMachine, KeyEventKind, KeyInput,
    ModifierState, PhysicalKey,
};
use crate::hotkey::tap_select::{TapSignals, select_tap};
use crate::macos::clock::{
    ResolvedEventTime, epoch_now_ms, monotonic_now_ns, resolve_cg_event_time,
};
use crate::macos::keycodes::{decode_modifiers, is_physical_key_down, keycode_to_physical};
use inflect_core::{
    HotkeyBinding, HotkeyEvent, HotkeyEventKind, HotkeyTapCheck, HotkeyTapHooks, HotkeyTapKind,
    HotkeyTapStats, InflectError, PermissionKind, Result,
};
use objc2_core_foundation::{
    CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource, CFRunLoopSourceContext,
    kCFRunLoopCommonModes,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventMask, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType,
};
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{self, NonNull};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const INFLECT_EVENT_MARKER: i64 = 0x0049_4E46_4C45_4354;

type TimestampedCallback = Arc<dyn Fn(HotkeyEvent, u64) + Send + Sync>;

struct SendRunLoop(CFRetained<CFRunLoop>);
// SAFETY: `CFRunLoopStop` and `CFRunLoopWakeUp` are documented by Apple as thread-safe.
unsafe impl Send for SendRunLoop {}

struct SendMachPort(CFRetained<CFMachPort>);
// SAFETY: `CFMachPortIsValid`, `CGEventTapIsEnabled`, and `CGEventTapEnable` are thread-safe.
unsafe impl Send for SendMachPort {}

struct SendRunLoopSource(CFRetained<CFRunLoopSource>);
// SAFETY: `CFRunLoopSourceSignal` is documented by Apple as thread-safe.
unsafe impl Send for SendRunLoopSource {}

struct SharedBinding {
    compiled: Mutex<CompiledShortcuts>,
    generation: AtomicU64,
}

impl SharedBinding {
    fn change(&self, edit: impl FnOnce(&mut CompiledShortcuts)) {
        edit(&mut self.compiled.lock().unwrap_or_else(|err| err.into_inner()));
        self.generation.fetch_add(1, Ordering::Release);
    }
}

fn compile(binding: &HotkeyBinding) -> Result<CompiledBinding> {
    CompiledBinding::compile(binding)
        .map_err(|err| InflectError::Deliver(format!("invalid hotkey binding: {err}")))
}

struct LoopExitState {
    stop_requested: AtomicBool,
    exited: Mutex<bool>,
    exited_cv: Condvar,
}

impl LoopExitState {
    fn new() -> Self {
        Self {
            stop_requested: AtomicBool::new(false),
            exited: Mutex::new(false),
            exited_cv: Condvar::new(),
        }
    }
}

struct LoopExitGuard(Arc<LoopExitState>);

impl Drop for LoopExitGuard {
    fn drop(&mut self) {
        let mut exited = self.0.exited.lock().unwrap_or_else(|e| e.into_inner());
        *exited = true;
        self.0.exited_cv.notify_all();
    }
}

struct ReadyTap {
    run_loop: SendRunLoop,
    tap: SendMachPort,
    hook_source: SendRunLoopSource,
    tap_kind: HotkeyTapKind,
}

struct TapContext {
    tap: CFRetained<CFMachPort>,
    hook_source: CFRetained<CFRunLoopSource>,
    tap_kind: HotkeyTapKind,
    swallow_enabled: bool,
    state_machine: HotkeyStateMachine,
    shared_binding: Arc<SharedBinding>,
    local_generation: u64,
    callback: TimestampedCallback,
    signals: Arc<TapSignals>,
    hooks: HotkeyTapHooks,
    startup_ready: Option<(mpsc::SyncSender<Result<ReadyTap>>, ReadyTap)>,
    exit_state: Arc<LoopExitState>,
}

struct RunningTap {
    run_loop: SendRunLoop,
    tap: SendMachPort,
    hook_source: SendRunLoopSource,
    exit_state: Arc<LoopExitState>,
    thread: JoinHandle<()>,
    binding: HotkeyBinding,
    shared_binding: Arc<SharedBinding>,
    callback: TimestampedCallback,
    tap_kind: HotkeyTapKind,
    signals: Arc<TapSignals>,
}

pub struct MacosHotkeyListener {
    config: HotkeyConfig,
    running: Option<RunningTap>,
    paste_last: Option<CompiledBinding>,
    talk: Option<CompiledBinding>,
    hooks: HotkeyTapHooks,
}

impl std::fmt::Debug for MacosHotkeyListener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacosHotkeyListener")
            .field("config", &self.config)
            .field("running", &self.running.is_some())
            .finish()
    }
}

impl Default for MacosHotkeyListener {
    fn default() -> Self {
        Self::new()
    }
}

impl MacosHotkeyListener {
    pub fn new() -> Self {
        Self {
            config: HotkeyConfig::default(),
            running: None,
            paste_last: None,
            talk: None,
            hooks: HotkeyTapHooks::default(),
        }
    }

    pub fn with_config(config: HotkeyConfig) -> Self {
        Self {
            config,
            running: None,
            paste_last: None,
            talk: None,
            hooks: HotkeyTapHooks::default(),
        }
    }

    pub fn set_tap_hooks(&mut self, hooks: HotkeyTapHooks) {
        self.hooks = hooks;
    }

    pub fn start(
        &mut self,
        binding: &HotkeyBinding,
        callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
    ) -> Result<()> {
        self.start_with_timestamps(binding, Arc::new(move |ev, _ts_ns| callback(ev)))
    }

    pub fn start_with_timestamps(
        &mut self,
        binding: &HotkeyBinding,
        callback: TimestampedCallback,
    ) -> Result<()> {
        let compiled = CompiledShortcuts {
            hold: compile(binding)?,
            paste_last: self.paste_last,
            talk: self.talk,
        };
        let initial_sm = HotkeyStateMachine::from_compiled(compiled, self.config);

        if !objc2_core_graphics::CGPreflightListenEventAccess()
            && !crate::macos::ax::is_accessibility_trusted()
        {
            return Err(InflectError::Permission(PermissionKind::InputMonitoring));
        }

        self.stop()?;

        let wants_swallow = compiled.may_swallow();
        let shared_binding = Arc::new(SharedBinding {
            compiled: Mutex::new(compiled),
            generation: AtomicU64::new(0),
        });
        let signals = Arc::new(TapSignals::new());
        let exit_state = Arc::new(LoopExitState::new());

        let shared_for_thread = Arc::clone(&shared_binding);
        let cb_for_thread = Arc::clone(&callback);
        let signals_for_thread = Arc::clone(&signals);
        let exit_for_thread = Arc::clone(&exit_state);
        let hooks_for_thread = self.hooks.clone();

        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<ReadyTap>>(1);

        let thread = thread::Builder::new()
            .name("inflect-hotkey".to_owned())
            .spawn(move || {
                run_tap_thread(
                    initial_sm,
                    wants_swallow,
                    shared_for_thread,
                    cb_for_thread,
                    signals_for_thread,
                    exit_for_thread,
                    hooks_for_thread,
                    ready_tx,
                );
            })
            .map_err(|err| InflectError::Io(format!("failed to spawn hotkey thread: {err}")))?;

        match ready_rx.recv() {
            Ok(Ok(ready)) => {
                self.running = Some(RunningTap {
                    run_loop: ready.run_loop,
                    tap: ready.tap,
                    hook_source: ready.hook_source,
                    exit_state,
                    thread,
                    binding: binding.clone(),
                    shared_binding,
                    callback,
                    tap_kind: ready.tap_kind,
                    signals,
                });
                Ok(())
            }
            Ok(Err(err)) => {
                let _ = thread.join();
                Err(err)
            }
            Err(_) => {
                let _ = thread.join();
                Err(InflectError::Io(
                    "hotkey listener thread exited before starting".to_owned(),
                ))
            }
        }
    }

    pub fn update_binding(&mut self, binding: &HotkeyBinding) -> Result<()> {
        let hold = compile(binding)?;
        if let Some(running) = self.running.as_mut() {
            running.binding = binding.clone();
            running
                .shared_binding
                .change(|shortcuts| shortcuts.hold = hold);
        }
        Ok(())
    }

    pub fn set_paste_last(&mut self, binding: Option<&HotkeyBinding>) -> Result<()> {
        let paste_last = binding.map(compile).transpose()?;
        self.paste_last = paste_last;
        if let Some(running) = &self.running {
            running
                .shared_binding
                .change(|shortcuts| shortcuts.paste_last = paste_last);
        }
        Ok(())
    }

    pub fn set_talk(&mut self, binding: Option<&HotkeyBinding>) -> Result<()> {
        let talk = binding.map(compile).transpose()?;
        self.talk = talk;
        if let Some(running) = &self.running {
            running
                .shared_binding
                .change(|shortcuts| shortcuts.talk = talk);
        }
        Ok(())
    }

    pub fn stop(&mut self) -> Result<()> {
        if let Some(running) = self.running.take() {
            stop_run_loop(
                &running.run_loop.0,
                &running.hook_source.0,
                &running.exit_state,
                running.thread,
            );
        }
        Ok(())
    }

    /// Verifies that the event tap is still valid and enabled (for example after
    /// wake from sleep or session activation), re-enabling or recreating it if
    /// needed, and triggers held-state reconciliation on the tap thread. If the
    /// tap must be rebuilt while the old state machine was active, emits a
    /// synthetic `Up` so an active recording session cannot stick.
    pub fn ensure_active(&mut self) -> Result<HotkeyTapCheck> {
        let Some(running) = self.running.as_ref() else {
            return Ok(HotkeyTapCheck::NotRunning);
        };

        let port_ok = !running.thread.is_finished() && running.tap.0.is_valid();
        if port_ok {
            if CGEvent::tap_is_enabled(&running.tap.0) {
                running.signals.request_reconcile();
                running.hook_source.0.signal();
                running.run_loop.0.wake_up();
                return Ok(HotkeyTapCheck::AlreadyEnabled);
            }
            CGEvent::tap_enable(&running.tap.0, true);
            if CGEvent::tap_is_enabled(&running.tap.0) {
                let count = running.signals.record_reenable();
                running.signals.request_reconcile();
                running.hook_source.0.signal();
                running.run_loop.0.wake_up();
                return Ok(HotkeyTapCheck::Reenabled { count });
            }
        }

        let old_signals = Arc::clone(&running.signals);
        let binding = running.binding.clone();
        let callback = Arc::clone(&running.callback);
        self.stop()?;
        emit_release_if_active(&old_signals, &callback);
        self.start_with_timestamps(&binding, callback)?;
        let tap_kind = self
            .running
            .as_ref()
            .map(|r| r.tap_kind)
            .unwrap_or(HotkeyTapKind::ListenOnly);
        Ok(HotkeyTapCheck::Recreated { tap_kind })
    }

    pub fn is_listen_only(&self) -> Option<bool> {
        self.running
            .as_ref()
            .map(|r| r.tap_kind == HotkeyTapKind::ListenOnly)
    }

    pub fn received_event(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| r.signals.received_event())
    }

    pub fn reenable_count(&self) -> u64 {
        self.running
            .as_ref()
            .map_or(0, |r| r.signals.reenable_count())
    }

    pub fn tap_stats(&self) -> HotkeyTapStats {
        match self.running.as_ref() {
            Some(running) => HotkeyTapStats {
                tap_kind: Some(running.tap_kind),
                received_event: running.signals.received_event(),
                reenable_count: running.signals.reenable_count(),
            },
            None => HotkeyTapStats::default(),
        }
    }
}

impl Drop for MacosHotkeyListener {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

fn stop_run_loop(
    run_loop: &CFRunLoop,
    hook_source: &CFRunLoopSource,
    exit_state: &LoopExitState,
    thread: JoinHandle<()>,
) {
    exit_state.stop_requested.store(true, Ordering::Release);
    let mut exited = exit_state.exited.lock().unwrap_or_else(|e| e.into_inner());
    while !*exited {
        hook_source.signal();
        run_loop.stop();
        run_loop.wake_up();
        let (next, _) = exit_state
            .exited_cv
            .wait_timeout(exited, Duration::from_millis(5))
            .unwrap_or_else(|e| e.into_inner());
        exited = next;
    }
    drop(exited);
    let _ = thread.join();
}

fn emit_release_if_active(signals: &TapSignals, callback: &TimestampedCallback) -> bool {
    if signals.is_shortcut_active() {
        signals.set_shortcut_active(false);
        let now_uptime_ns = monotonic_now_ns();
        let now_epoch_ms = epoch_now_ms();
        callback(
            HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: now_epoch_ms,
            },
            now_uptime_ns,
        );
        true
    } else {
        false
    }
}

#[allow(clippy::too_many_arguments)]
fn run_tap_thread(
    state_machine: HotkeyStateMachine,
    wants_swallow: bool,
    shared_binding: Arc<SharedBinding>,
    callback: TimestampedCallback,
    signals: Arc<TapSignals>,
    exit_state: Arc<LoopExitState>,
    hooks: HotkeyTapHooks,
    ready_tx: mpsc::SyncSender<Result<ReadyTap>>,
) {
    let _exit_guard = LoopExitGuard(Arc::clone(&exit_state));

    let event_mask: CGEventMask = (1_u64 << CGEventType::KeyDown.0)
        | (1_u64 << CGEventType::KeyUp.0)
        | (1_u64 << CGEventType::FlagsChanged.0);

    let mut ctx_slot: Box<Option<TapContext>> = Box::new(None);
    let user_info = (&mut *ctx_slot as *mut Option<TapContext>).cast::<c_void>();

    let accessibility_trusted = crate::macos::ax::is_accessibility_trusted();
    let listen_event_access = objc2_core_graphics::CGPreflightListenEventAccess();
    let Some(selected) = select_tap(
        wants_swallow,
        accessibility_trusted,
        listen_event_access,
        |kind| {
            let options = match kind {
                HotkeyTapKind::Active => CGEventTapOptions::Default,
                HotkeyTapKind::ListenOnly => CGEventTapOptions::ListenOnly,
            };
            // SAFETY: `tap_callback` matches `CGEventTapCallBack` and `user_info` outlives the tap.
            unsafe {
                CGEvent::tap_create(
                    CGEventTapLocation::SessionEventTap,
                    CGEventTapPlacement::HeadInsertEventTap,
                    options,
                    event_mask,
                    Some(tap_callback),
                    user_info,
                )
            }
        },
    ) else {
        let _ = ready_tx.send(Err(missing_tap_permission_error()));
        return;
    };

    let tap = selected.tap;
    let tap_kind = selected.kind;
    let swallow_enabled = selected.swallow_enabled;

    let Some(tap_source) = CFMachPort::new_run_loop_source(None, Some(&tap), 0) else {
        tap.invalidate();
        let _ = ready_tx.send(Err(InflectError::Io(
            "failed to create CFRunLoopSource for event tap".to_owned(),
        )));
        return;
    };

    let mut hook_source_ctx = CFRunLoopSourceContext {
        version: 0,
        info: user_info,
        retain: None,
        release: None,
        copyDescription: None,
        equal: None,
        hash: None,
        schedule: None,
        cancel: None,
        perform: Some(hook_source_perform),
    };
    // SAFETY: `user_info` points to `ctx_slot`, which outlives `hook_source` (invalidated before drop).
    let Some(hook_source) = (unsafe { CFRunLoopSource::new(None, 0, &mut hook_source_ctx) }) else {
        tap_source.invalidate();
        tap.invalidate();
        let _ = ready_tx.send(Err(InflectError::Io(
            "failed to create CFRunLoopSource for hotkey hooks".to_owned(),
        )));
        return;
    };

    let Some(run_loop) = CFRunLoop::current() else {
        hook_source.invalidate();
        tap_source.invalidate();
        tap.invalidate();
        let _ = ready_tx.send(Err(InflectError::Io(
            "failed to obtain current CFRunLoop".to_owned(),
        )));
        return;
    };

    let ready_payload = ReadyTap {
        run_loop: SendRunLoop(run_loop.clone()),
        tap: SendMachPort(tap.clone()),
        hook_source: SendRunLoopSource(hook_source.clone()),
        tap_kind,
    };

    *ctx_slot = Some(TapContext {
        tap: tap.clone(),
        hook_source: hook_source.clone(),
        tap_kind,
        swallow_enabled,
        state_machine,
        shared_binding,
        local_generation: 0,
        callback,
        signals,
        hooks,
        startup_ready: Some((ready_tx, ready_payload)),
        exit_state,
    });

    // SAFETY: `kCFRunLoopCommonModes` is a valid static CoreFoundation mode string.
    let mode = unsafe { kCFRunLoopCommonModes };
    run_loop.add_source(Some(&tap_source), mode);
    run_loop.add_source(Some(&hook_source), mode);
    CGEvent::tap_enable(&tap, true);

    // Signal the v0 source before entering `CFRunLoop::run()` so `startup_ready`
    // is sent from inside the running loop and `stop()` can never race ahead of
    // `CFRunLoop::run()`.
    hook_source.signal();
    CFRunLoop::run();
    cleanup_tap(&tap, &tap_source, &hook_source);
    drop(ctx_slot);
}

fn cleanup_tap(tap: &CFMachPort, tap_source: &CFRunLoopSource, hook_source: &CFRunLoopSource) {
    CGEvent::tap_enable(tap, false);
    hook_source.invalidate();
    tap_source.invalidate();
    tap.invalidate();
}

fn missing_tap_permission_error() -> InflectError {
    let listen_ok = objc2_core_graphics::CGPreflightListenEventAccess();
    let ax_ok = crate::macos::ax::is_accessibility_trusted();
    if !listen_ok && !ax_ok {
        InflectError::Permission(PermissionKind::InputMonitoring)
    } else if !listen_ok {
        InflectError::Deliver(
            "event tap creation failed (listen_event_access=false, accessibility_trusted=true)"
                .to_owned(),
        )
    } else if !ax_ok {
        InflectError::Deliver(
            "event tap creation failed (listen_event_access=true, accessibility_trusted=false)"
                .to_owned(),
        )
    } else {
        InflectError::Deliver("event tap creation failed despite granted permissions".to_owned())
    }
}

fn try_refresh_binding(
    shared: &SharedBinding,
    local_generation: &mut u64,
    state_machine: &mut HotkeyStateMachine,
    signals: &TapSignals,
    tap_kind: HotkeyTapKind,
    swallow_enabled: &mut bool,
) {
    let current_gen = shared.generation.load(Ordering::Acquire);
    if current_gen != *local_generation
        && let Ok(guard) = shared.compiled.try_lock()
    {
        let shortcuts = *guard;
        state_machine.apply_compiled(shortcuts);
        signals.set_shortcut_active(state_machine.is_active());
        *swallow_enabled = tap_kind == HotkeyTapKind::Active && shortcuts.may_swallow();
        *local_generation = current_gen;
    }
}

fn reconcile_tap_context(ctx: &mut TapContext) {
    let now_uptime_ns = monotonic_now_ns();
    let now_epoch_ms = epoch_now_ms();
    if let Some(release_ev) = ctx
        .state_machine
        .reconcile_keyboard_state(now_epoch_ms, is_physical_key_down)
    {
        (ctx.callback)(release_ev, now_uptime_ns);
    }
    ctx.signals
        .set_shortcut_active(ctx.state_machine.is_active());
}

unsafe extern "C-unwind" fn hook_source_perform(info: *mut c_void) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if info.is_null() {
            return;
        }
        // SAFETY: `info` points to `Box<Option<TapContext>>` owned by the runloop thread.
        let slot = unsafe { &mut *(info.cast::<Option<TapContext>>()) };
        let Some(ctx) = slot.as_mut() else {
            return;
        };

        if let Some((ready_tx, ready_payload)) = ctx.startup_ready.take()
            && ready_tx.send(Ok(ready_payload)).is_err()
        {
            if let Some(rl) = CFRunLoop::current() {
                rl.stop();
            }
            return;
        }

        if ctx.exit_state.stop_requested.load(Ordering::Acquire) {
            if let Some(rl) = CFRunLoop::current() {
                rl.stop();
            }
            return;
        }

        if ctx.signals.take_pending_reconcile() {
            reconcile_tap_context(ctx);
        }
        if let Some(unit) = ctx.signals.take_pending_first_event()
            && let Some(cb) = &ctx.hooks.on_first_event
        {
            cb(ctx.tap_kind, unit);
        }
        if let Some(count) = ctx.signals.take_pending_reenable()
            && let Some(cb) = &ctx.hooks.on_reenable
        {
            cb(count);
        }
    }));
}

unsafe extern "C-unwind" fn tap_callback(
    _proxy: CGEventTapProxy,
    event_type: CGEventType,
    event: NonNull<CGEvent>,
    user_info: *mut c_void,
) -> *mut CGEvent {
    let event_ptr = event.as_ptr();
    let result = catch_unwind(AssertUnwindSafe(|| {
        if user_info.is_null() {
            return event_ptr;
        }
        // SAFETY: `user_info` points to `Box<Option<TapContext>>` owned by the runloop thread.
        let slot = unsafe { &mut *(user_info.cast::<Option<TapContext>>()) };
        let Some(ctx) = slot.as_mut() else {
            return event_ptr;
        };

        if event_type == CGEventType::TapDisabledByTimeout
            || event_type == CGEventType::TapDisabledByUserInput
        {
            CGEvent::tap_enable(&ctx.tap, true);
            reconcile_tap_context(ctx);
            ctx.signals.record_reenable();
            ctx.hook_source.signal();
            return event_ptr;
        }

        // SAFETY: CoreGraphics passes a valid `CGEvent` for the duration of the callback.
        let cg_event = unsafe { event.as_ref() };

        if CGEvent::integer_value_field(Some(cg_event), CGEventField::EventSourceUserData)
            == INFLECT_EVENT_MARKER
        {
            return event_ptr;
        }

        let raw_timestamp = CGEvent::timestamp(Some(cg_event));
        let resolved_time = resolve_cg_event_time(raw_timestamp);

        if !ctx.signals.has_received_event() && ctx.signals.record_event(resolved_time.unit) {
            ctx.hook_source.signal();
        }

        try_refresh_binding(
            &ctx.shared_binding,
            &mut ctx.local_generation,
            &mut ctx.state_machine,
            &ctx.signals,
            ctx.tap_kind,
            &mut ctx.swallow_enabled,
        );

        let Some(input) = decode_cg_event(event_type, cg_event, resolved_time) else {
            return event_ptr;
        };

        let decision = ctx.state_machine.handle_checked(input, is_letter_key_held);
        ctx.signals
            .set_shortcut_active(ctx.state_machine.is_active());
        if let Some(hotkey_event) = decision.event {
            (ctx.callback)(hotkey_event, resolved_time.uptime_ns);
        }

        if decision.swallow && ctx.swallow_enabled {
            ptr::null_mut()
        } else {
            event_ptr
        }
    }));

    result.unwrap_or(event_ptr)
}

/// While an app keeps typing private, the listener hears modifiers but no letters, so a letter it
/// counts as held may be long gone and must not block the shortcut.
fn is_letter_key_held(key: PhysicalKey) -> bool {
    !crate::macos::ax::is_secure_event_input_enabled() && is_physical_key_down(key)
}

fn decode_cg_event(
    event_type: CGEventType,
    event: &CGEvent,
    resolved_time: ResolvedEventTime,
) -> Option<KeyInput> {
    let keycode =
        CGEvent::integer_value_field(Some(event), CGEventField::KeyboardEventKeycode) as u16;
    let flags = CGEvent::flags(Some(event));
    let modifiers = decode_modifiers(flags);
    let key = keycode_to_physical(keycode);

    let (kind, is_repeat) = match event_type {
        CGEventType::KeyDown => {
            let repeat =
                CGEvent::integer_value_field(Some(event), CGEventField::KeyboardEventAutorepeat)
                    != 0;
            (KeyEventKind::KeyDown, repeat)
        }
        CGEventType::KeyUp => (KeyEventKind::KeyUp, false),
        CGEventType::FlagsChanged => {
            if !key.is_modifier() {
                return None;
            }
            let pressed = modifiers.contains(ModifierState::from_physical_key(key));
            (KeyEventKind::ModifierChanged { pressed }, false)
        }
        _ => return None,
    };

    Some(KeyInput {
        kind,
        key,
        modifiers,
        is_repeat,
        monotonic_ms: resolved_time.uptime_ns / 1_000_000,
        epoch_ms: resolved_time.epoch_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    // Failure modes covered:
    // 1. Binding refresh blocks or advances `local_generation` when the shared binding mutex is contended.
    // 2. Switching between modifier-only and key-combo fails to update `swallow_enabled` on an active tap.
    // 3. Rebuilding a tap while the old state machine was active fails to emit a release (`Up`), or emits a spurious release when idle.
    // 4. Stopping a `CFRunLoop` immediately after start races ahead of `CFRunLoop::run()` and hangs `thread.join()` forever.

    #[test]
    fn nonblocking_binding_refresh_keeps_last_binding_on_contention_and_retries() {
        let initial = CompiledBinding::compile(&HotkeyBinding::right_option()).unwrap();
        let combo =
            CompiledBinding::compile(&HotkeyBinding::parse("Option+Space").unwrap()).unwrap();
        let shared = SharedBinding {
            compiled: Mutex::new(initial.into()),
            generation: AtomicU64::new(0),
        };
        let signals = TapSignals::new();
        signals.set_shortcut_active(true);
        let mut sm = HotkeyStateMachine::from_compiled(initial, HotkeyConfig::default());
        let mut local_gen = 0;
        let mut swallow_enabled = false;

        // Hold lock to simulate contention during a binding change.
        let mut guard = shared.compiled.lock().unwrap();
        *guard = combo.into();
        shared.generation.fetch_add(1, Ordering::Release);

        try_refresh_binding(
            &shared,
            &mut local_gen,
            &mut sm,
            &signals,
            HotkeyTapKind::Active,
            &mut swallow_enabled,
        );
        assert_eq!(local_gen, 0, "must not advance generation on contention");
        assert!(
            sm.is_modifier_only(),
            "must keep last binding on contention"
        );
        assert!(!swallow_enabled);
        assert!(signals.is_shortcut_active());

        drop(guard);

        // Next callback succeeds without blocking, resets active state, and updates swallow_enabled.
        try_refresh_binding(
            &shared,
            &mut local_gen,
            &mut sm,
            &signals,
            HotkeyTapKind::Active,
            &mut swallow_enabled,
        );
        assert_eq!(local_gen, 1);
        assert!(!sm.is_modifier_only());
        assert!(swallow_enabled);
        assert!(!signals.is_shortcut_active());
    }

    #[test]
    fn rebuild_emits_release_only_when_old_state_machine_was_active() {
        let emitted: Arc<Mutex<Vec<HotkeyEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let emitted_cb = Arc::clone(&emitted);
        let cb: TimestampedCallback = Arc::new(move |ev, _ns| {
            emitted_cb.lock().unwrap().push(ev);
        });

        let signals = TapSignals::new();
        assert!(!emit_release_if_active(&signals, &cb));
        assert!(emitted.lock().unwrap().is_empty());

        signals.set_shortcut_active(true);
        assert!(emit_release_if_active(&signals, &cb));
        assert!(!signals.is_shortcut_active());
        assert!(!emit_release_if_active(&signals, &cb));

        let events = emitted.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, HotkeyEventKind::Up);
        assert!(
            epoch_now_ms().abs_diff(events[0].at_ms) < 5_000,
            "synthetic release timestamp must use wall clock, got {}",
            events[0].at_ms
        );
    }

    struct TestLoopCtx {
        ready_tx: Option<mpsc::SyncSender<(SendRunLoop, SendRunLoopSource)>>,
        ready_payload: Option<(SendRunLoop, SendRunLoopSource)>,
        exit_state: Arc<LoopExitState>,
    }

    unsafe extern "C-unwind" fn test_loop_source_perform(info: *mut c_void) {
        if info.is_null() {
            return;
        }
        // SAFETY: `info` points to `Box<Option<TestLoopCtx>>` on the test loop thread.
        let slot = unsafe { &mut *(info.cast::<Option<TestLoopCtx>>()) };
        let Some(ctx) = slot.as_mut() else {
            return;
        };
        if let (Some(tx), Some(payload)) = (ctx.ready_tx.take(), ctx.ready_payload.take())
            && tx.send(payload).is_err()
        {
            if let Some(rl) = CFRunLoop::current() {
                rl.stop();
            }
            return;
        }
        if ctx.exit_state.stop_requested.load(Ordering::Acquire)
            && let Some(rl) = CFRunLoop::current()
        {
            rl.stop();
        }
    }

    #[test]
    fn cf_run_loop_start_and_immediate_stop_never_hangs() {
        let started = Instant::now();
        for _ in 0..50 {
            let exit_state = Arc::new(LoopExitState::new());
            let exit_for_thread = Arc::clone(&exit_state);
            let (ready_tx, ready_rx) = mpsc::sync_channel(1);

            let thread = thread::spawn(move || {
                let _guard = LoopExitGuard(Arc::clone(&exit_for_thread));
                let mut slot: Box<Option<TestLoopCtx>> = Box::new(None);
                let user_info = (&mut *slot as *mut Option<TestLoopCtx>).cast::<c_void>();
                let mut src_ctx = CFRunLoopSourceContext {
                    version: 0,
                    info: user_info,
                    retain: None,
                    release: None,
                    copyDescription: None,
                    equal: None,
                    hash: None,
                    schedule: None,
                    cancel: None,
                    perform: Some(test_loop_source_perform),
                };
                // SAFETY: `slot` outlives `source` (invalidated before drop).
                let source =
                    unsafe { CFRunLoopSource::new(None, 0, &mut src_ctx) }.expect("source");
                let run_loop = CFRunLoop::current().expect("current run loop");
                *slot = Some(TestLoopCtx {
                    ready_tx: Some(ready_tx),
                    ready_payload: Some((
                        SendRunLoop(run_loop.clone()),
                        SendRunLoopSource(source.clone()),
                    )),
                    exit_state: exit_for_thread,
                });
                // SAFETY: `kCFRunLoopCommonModes` is a valid static CoreFoundation mode string.
                let mode = unsafe { kCFRunLoopCommonModes };
                run_loop.add_source(Some(&source), mode);
                source.signal();
                CFRunLoop::run();
                source.invalidate();
                drop(slot);
            });

            let (run_loop, source) = ready_rx.recv().expect("loop ready");
            stop_run_loop(&run_loop.0, &source.0, &exit_state, thread);
        }
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "50 start+immediate-stop cycles took {:?}",
            started.elapsed()
        );
    }
}
