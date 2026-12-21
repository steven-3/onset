#![cfg(target_os = "windows")]

use inflect_core::{
    HotkeyBinding, HotkeyEvent, HotkeyEventKind, HotkeyListener, HotkeyTapKind, Modifier,
};
use inflect_platform::PlatformHotkeyListener;
use inflect_platform::windows::hotkey_logic::ACCEPT_INJECTED_ENV;
use inflect_platform::windows::keycodes::{VK_LCONTROL, VK_LSHIFT, VK_RCONTROL, VK_SPACE};
use std::mem::size_of;
use std::sync::{Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
};

const EVENT_TIMEOUT: Duration = Duration::from_secs(2);
const QUIET_WINDOW: Duration = Duration::from_millis(150);

static LIVE_INPUT_LOCK: Mutex<()> = Mutex::new(());

struct LiveTestEnv {
    _lock: MutexGuard<'static, ()>,
    prev_accept_injected: Option<String>,
    held_keys: Vec<(u16, bool)>,
}

impl LiveTestEnv {
    fn enter() -> Self {
        let lock = LIVE_INPUT_LOCK
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        let prev_accept_injected = std::env::var(ACCEPT_INJECTED_ENV).ok();
        // SAFETY: serialized by `LIVE_INPUT_LOCK` while these ignored live tests run.
        unsafe {
            std::env::set_var(ACCEPT_INJECTED_ENV, "1");
        }
        Self {
            _lock: lock,
            prev_accept_injected,
            held_keys: Vec::new(),
        }
    }

    fn key_down(&mut self, vk: u32, extended: bool) {
        let vk16 = vk as u16;
        send_key_input(vk16, extended, false);
        self.held_keys.push((vk16, extended));
    }

    fn key_up(&mut self, vk: u32, extended: bool) {
        let vk16 = vk as u16;
        send_key_input(vk16, extended, true);
        if let Some(pos) = self
            .held_keys
            .iter()
            .rposition(|&(k, ext)| k == vk16 && ext == extended)
        {
            self.held_keys.remove(pos);
        }
    }
}

impl Drop for LiveTestEnv {
    fn drop(&mut self) {
        while let Some((vk, extended)) = self.held_keys.pop() {
            let _ = try_send_key_input(vk, extended, true);
        }
        // SAFETY: serialized by `LIVE_INPUT_LOCK`.
        unsafe {
            match &self.prev_accept_injected {
                Some(prev) => std::env::set_var(ACCEPT_INJECTED_ENV, prev),
                None => std::env::remove_var(ACCEPT_INJECTED_ENV),
            }
        }
    }
}

fn try_send_key_input(vk: u16, extended: bool, key_up: bool) -> u32 {
    let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) as u16 };
    let mut flags = 0_u32;
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if key_up {
        flags |= KEYEVENTF_KEYUP;
    }
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) }
}

fn send_key_input(vk: u16, extended: bool, key_up: bool) {
    let sent = try_send_key_input(vk, extended, key_up);
    assert_eq!(
        sent, 1,
        "SendInput failed for vk=0x{vk:02X} extended={extended} up={key_up}"
    );
}

fn recv_expected_kind(rx: &mpsc::Receiver<HotkeyEvent>, expected: HotkeyEventKind) -> HotkeyEvent {
    let ev = rx
        .recv_timeout(EVENT_TIMEOUT)
        .unwrap_or_else(|err| panic!("timed out waiting for {expected:?}: {err}"));
    assert_eq!(ev.kind, expected, "unexpected event kind: {ev:?}");
    assert!(ev.at_ms > 0, "expected non-zero epoch timestamp: {ev:?}");
    ev
}

fn drain_extra_events(rx: &mpsc::Receiver<HotkeyEvent>) -> Vec<HotkeyEvent> {
    let deadline = Instant::now() + QUIET_WINDOW;
    let mut extras = Vec::new();
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(remaining) {
            Ok(ev) => extras.push(ev),
            Err(_) => break,
        }
    }
    extras
}

#[test]
#[ignore = "requires a real interactive Windows desktop session"]
fn live_hold_and_release_emits_exact_down_and_up() {
    let mut env = LiveTestEnv::enter();
    let (tx, rx) = mpsc::channel::<HotkeyEvent>();
    let mut listener = PlatformHotkeyListener::new();
    let binding = HotkeyBinding::modifier_only(Modifier::RightControl);

    listener
        .start(
            &binding,
            Box::new(move |ev| {
                let _ = tx.send(ev);
            }),
        )
        .expect("listener start failed");

    let health = listener.windows_health();
    assert!(health.keyboard_hook_live);
    assert_eq!(listener.tap_stats().tap_kind, Some(HotkeyTapKind::Active));

    env.key_down(VK_RCONTROL, true);
    let down = recv_expected_kind(&rx, HotkeyEventKind::Down);
    std::thread::sleep(Duration::from_millis(120));
    env.key_up(VK_RCONTROL, true);
    let up = recv_expected_kind(&rx, HotkeyEventKind::Up);

    assert!(up.at_ms >= down.at_ms);
    let extras = drain_extra_events(&rx);
    assert!(extras.is_empty(), "unexpected extra events: {extras:?}");

    let stats = listener.tap_stats();
    assert!(stats.received_event);
    assert_eq!(stats.reenable_count, 0);

    listener.stop().expect("listener stop failed");
    let after_stop = drain_extra_events(&rx);
    assert!(
        after_stop.is_empty(),
        "unexpected events after stop: {after_stop:?}"
    );
}

#[test]
#[ignore = "requires a real interactive Windows desktop session"]
fn live_rebind_during_hold_emits_release_and_switches_binding() {
    let mut env = LiveTestEnv::enter();
    let (tx, rx) = mpsc::channel::<HotkeyEvent>();
    let mut listener = PlatformHotkeyListener::new();
    let initial = HotkeyBinding::modifier_only(Modifier::RightControl);
    let combo = HotkeyBinding::parse("Control+Shift+Space").unwrap();

    listener
        .start(
            &initial,
            Box::new(move |ev| {
                let _ = tx.send(ev);
            }),
        )
        .expect("listener start failed");

    env.key_down(VK_RCONTROL, true);
    let _ = recv_expected_kind(&rx, HotkeyEventKind::Down);

    // Rebinding while Right Control is held must end the active hold with exactly one Up.
    listener
        .update_binding(&combo)
        .expect("update_binding failed");
    let _ = recv_expected_kind(&rx, HotkeyEventKind::Up);

    env.key_up(VK_RCONTROL, true);
    let after_old_up = drain_extra_events(&rx);
    assert!(
        after_old_up.is_empty(),
        "unexpected events after releasing old binding: {after_old_up:?}"
    );

    // The new combo binding must now emit Down on press and Up on release.
    env.key_down(VK_LCONTROL, false);
    env.key_down(VK_LSHIFT, false);
    env.key_down(VK_SPACE, false);
    let _ = recv_expected_kind(&rx, HotkeyEventKind::Down);

    std::thread::sleep(Duration::from_millis(120));
    env.key_up(VK_SPACE, false);
    let _ = recv_expected_kind(&rx, HotkeyEventKind::Up);
    env.key_up(VK_LSHIFT, false);
    env.key_up(VK_LCONTROL, false);

    let extras = drain_extra_events(&rx);
    assert!(extras.is_empty(), "unexpected extra events: {extras:?}");
    listener.stop().expect("listener stop failed");
}

#[test]
#[ignore = "requires a real interactive Windows desktop session"]
fn live_stop_during_hold_emits_single_release_and_rejects_further_input() {
    let mut env = LiveTestEnv::enter();
    let (tx, rx) = mpsc::channel::<HotkeyEvent>();
    let mut listener = PlatformHotkeyListener::new();
    let binding = HotkeyBinding::modifier_only(Modifier::RightControl);

    listener
        .start(
            &binding,
            Box::new(move |ev| {
                let _ = tx.send(ev);
            }),
        )
        .expect("listener start failed");

    env.key_down(VK_RCONTROL, true);
    let _ = recv_expected_kind(&rx, HotkeyEventKind::Down);

    // Stopping while held must emit exactly one synthetic Up.
    listener.stop().expect("listener stop failed");
    let _ = recv_expected_kind(&rx, HotkeyEventKind::Up);

    env.key_up(VK_RCONTROL, true);
    env.key_down(VK_RCONTROL, true);
    env.key_up(VK_RCONTROL, true);

    let extras = drain_extra_events(&rx);
    assert!(
        extras.is_empty(),
        "listener emitted events after stop: {extras:?}"
    );
}

#[test]
#[ignore = "requires a real interactive Windows desktop session"]
fn live_fifty_start_stop_cycles_stay_clean_and_responsive() {
    let mut env = LiveTestEnv::enter();
    let binding = HotkeyBinding::modifier_only(Modifier::RightControl);
    let mut listener = PlatformHotkeyListener::new();

    for cycle in 0..50_u32 {
        let (tx, rx) = mpsc::channel::<HotkeyEvent>();
        listener
            .start(
                &binding,
                Box::new(move |ev| {
                    let _ = tx.send(ev);
                }),
            )
            .unwrap_or_else(|err| panic!("start failed on cycle {cycle}: {err}"));
        assert!(
            listener.windows_health().keyboard_hook_live,
            "keyboard hook not live on cycle {cycle}"
        );

        if cycle == 49 {
            env.key_down(VK_RCONTROL, true);
            let _ = recv_expected_kind(&rx, HotkeyEventKind::Down);
            env.key_up(VK_RCONTROL, true);
            let _ = recv_expected_kind(&rx, HotkeyEventKind::Up);
            let extras = drain_extra_events(&rx);
            assert!(
                extras.is_empty(),
                "unexpected events on final cycle: {extras:?}"
            );
        }

        listener
            .stop()
            .unwrap_or_else(|err| panic!("stop failed on cycle {cycle}: {err}"));
    }
}
