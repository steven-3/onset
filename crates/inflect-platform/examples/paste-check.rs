#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn main() {
    eprintln!("paste-check requires macOS or Windows");
}

#[cfg(target_os = "macos")]
fn main() -> std::process::ExitCode {
    macos_impl::main()
}

#[cfg(target_os = "windows")]
fn main() -> std::process::ExitCode {
    windows_impl::main()
}

#[cfg(target_os = "macos")]
mod macos_impl {
    use block2::RcBlock;
    use inflect_core::{
        DeliveryOutcome, FrontApp, InflectError, PasteBehavior, PermissionKind, PermissionState,
        Permissions, TextInjector,
    };
    use inflect_platform::macos::inject::{
        PasteboardSnapshot, read_pasteboard_text, write_pasteboard_text,
    };
    use inflect_platform::{
        InsertionStrategy, PlatformFrontApp, PlatformPermissions, PlatformTextInjector,
        monotonic_now_ns,
    };
    use objc2::rc::autoreleasepool;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, MainThreadOnly, sel};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSEventMask, NSMenu,
        NSMenuItem, NSPasteboard, NSSecureTextField, NSTextDidChangeNotification, NSTextView,
        NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{
        NSDate, NSDefaultRunLoopMode, NSNotification, NSNotificationCenter, NSPoint, NSRect,
        NSSize, NSString,
    };
    use std::env;
    use std::io::{self, BufRead, BufReader, Write};
    use std::process::{Child, Command, ExitCode, Stdio};
    use std::ptr::NonNull;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::thread;
    use std::time::{Duration, Instant};

    #[derive(Clone, Copy)]
    enum Mode {
        Single(InsertionStrategy),
        Compare,
    }

    pub fn main() -> ExitCode {
        let args: Vec<String> = env::args().skip(1).collect();
        if args.first().map(String::as_str) == Some("--receiver") {
            return run_receiver(false);
        }
        if args.first().map(String::as_str) == Some("--receiver-secure") {
            return run_receiver(true);
        }

        let mut runs: usize = 20;
        let mut mode = Mode::Single(InsertionStrategy::PasteShortcut);
        let mut restore_delay_ms: u64 = 180;

        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--runs" => {
                    let Some(val) = iter.next().and_then(|s| s.parse::<usize>().ok()) else {
                        eprintln!("invalid --runs value");
                        return ExitCode::FAILURE;
                    };
                    runs = val.max(1);
                }
                "--restore-delay-ms" => {
                    let Some(val) = iter.next().and_then(|s| s.parse::<u64>().ok()) else {
                        eprintln!("invalid --restore-delay-ms value");
                        return ExitCode::FAILURE;
                    };
                    restore_delay_ms = val;
                }
                "--strategy" => {
                    let Some(raw) = iter.next().map(String::as_str) else {
                        eprintln!("missing value for --strategy");
                        return ExitCode::FAILURE;
                    };
                    mode = match raw {
                        "paste" => Mode::Single(InsertionStrategy::PasteShortcut),
                        "ax" => Mode::Single(InsertionStrategy::AccessibilitySelectedTextOnly),
                        "ax-fallback" => {
                            Mode::Single(InsertionStrategy::AccessibilitySelectedTextWithFallback)
                        }
                        "menu" => Mode::Single(InsertionStrategy::AccessibilityPasteMenu),
                        "compare" => Mode::Compare,
                        other => {
                            eprintln!(
                                "unknown strategy '{other}' (expected paste|ax|ax-fallback|menu|compare)"
                            );
                            return ExitCode::FAILURE;
                        }
                    };
                }
                "--help" | "-h" => {
                    println!(
                        "usage: paste-check [--runs 20] [--strategy paste|ax|ax-fallback|menu|compare] [--restore-delay-ms 180]"
                    );
                    return ExitCode::SUCCESS;
                }
                other => {
                    eprintln!("unknown argument: {other}");
                    return ExitCode::FAILURE;
                }
            }
        }

        let restore_delay = Duration::from_millis(restore_delay_ms);

        let base_injector = PlatformTextInjector::new().with_restore_delay(restore_delay);
        match inflect_platform::macos::inject::verify_private_pasteboard_restore(
            Duration::from_millis(40),
        ) {
            Ok(()) => println!(
                "private pasteboard snapshot/transient/restore check: PASS (rich types + rapid reuse + user-copy guard)"
            ),
            Err(err) => {
                eprintln!("private pasteboard check: FAIL ({err})");
                return ExitCode::FAILURE;
            }
        }
        measure_private_pasteboard_hot_path(runs);

        // Phase 2: Check live macOS privacy and secure input preconditions.
        let perms = PlatformPermissions::new();
        let ax_state = perms.check(PermissionKind::Accessibility);
        let input_state = perms.check(PermissionKind::InputMonitoring);
        let post_ok = inflect_platform::macos::permissions::can_post_events();
        let secure_input = inflect_platform::macos::ax::is_secure_event_input_enabled();

        let mut blocked = false;
        if secure_input {
            let err = base_injector.deliver("blocked check", &PasteBehavior::default());
            println!("secure input active: deliver() returned {err:?}");
            println!(
                "BLOCKED: macOS secure input is currently active (e.g. lock screen, SecurityAgent, or Secure Keyboard Entry)."
            );
            blocked = true;
        }

        if ax_state != PermissionState::Granted && !post_ok {
            if !secure_input {
                let err = base_injector.deliver("blocked check", &PasteBehavior::default());
                println!("accessibility denied: deliver() returned {err:?}");
            }
            println!(
                "BLOCKED: missing Accessibility permission (AXIsProcessTrusted=false, CGPreflightPostEventAccess=false, InputMonitoring={input_state:?})."
            );
            if let Some(host) = responsible_host_app() {
                println!(
                    "Grant Accessibility (Device Control and Data Access on macOS 27.2) to: {host}"
                );
            }
            println!(
                "Open settings with: cargo run -p inflect-platform --example permissions -- --open accessibility"
            );
            blocked = true;
        }

        if blocked {
            return ExitCode::FAILURE;
        }

        // Preserve the operator's real clipboard around the entire check.
        let original_clipboard = autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            PasteboardSnapshot::capture(&board)
        });

        let exit = match mode {
            Mode::Single(strategy) => run_single_strategy(strategy, runs, restore_delay),
            Mode::Compare => run_compare(runs, restore_delay),
        };

        autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            original_clipboard.restore(&board);
        });

        exit
    }

    struct ReceiverHandle {
        child: Child,
        stdin: std::process::ChildStdin,
        lines_rx: mpsc::Receiver<String>,
        pid: i32,
    }

    impl ReceiverHandle {
        fn spawn(secure: bool) -> Result<Self, String> {
            let exe = env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
            let flag = if secure {
                "--receiver-secure"
            } else {
                "--receiver"
            };
            let mut child = Command::new(exe)
                .arg(flag)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
                .map_err(|e| format!("failed to spawn receiver: {e}"))?;

            let stdin = child.stdin.take().ok_or("missing child stdin")?;
            let stdout = child.stdout.take().ok_or("missing child stdout")?;
            let (tx, rx) = mpsc::channel::<String>();

            thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            });

            let deadline = Instant::now() + Duration::from_secs(6);
            let mut pid = None;
            while Instant::now() < deadline {
                let rem = deadline.saturating_duration_since(Instant::now());
                match rx.recv_timeout(rem) {
                    Ok(line) if line.starts_with("READY ") => {
                        pid = line["READY ".len()..].trim().parse::<i32>().ok();
                        break;
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }

            let Some(pid) = pid else {
                let _ = child.kill();
                let _ = child.wait();
                return Err("receiver window did not become active/key within 6s".to_owned());
            };

            Ok(Self {
                child,
                stdin,
                lines_rx: rx,
                pid,
            })
        }

        fn send_cmd(&mut self, cmd: &str) -> Result<(), String> {
            writeln!(self.stdin, "{cmd}").map_err(|e| format!("write to receiver failed: {e}"))?;
            self.stdin
                .flush()
                .map_err(|e| format!("flush to receiver failed: {e}"))
        }

        fn wait_line_prefix(&self, prefix: &str, timeout: Duration) -> Result<String, String> {
            let deadline = Instant::now() + timeout;
            while Instant::now() < deadline {
                let rem = deadline.saturating_duration_since(Instant::now());
                match self.lines_rx.recv_timeout(rem) {
                    Ok(line) if line.starts_with(prefix) => return Ok(line),
                    Ok(_) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err("receiver exited unexpectedly".to_owned());
                    }
                }
            }
            Err(format!("timed out waiting for '{prefix}'"))
        }

        fn clear(&mut self) -> Result<(), String> {
            self.send_cmd("CLEAR")?;
            self.wait_line_prefix("CLEARED", Duration::from_secs(2))?;
            Ok(())
        }
    }

    impl Drop for ReceiverHandle {
        fn drop(&mut self) {
            let _ = self.send_cmd("QUIT");
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if let Ok(Some(_)) = self.child.try_wait() {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    struct StrategyStats {
        name: &'static str,
        runs: usize,
        errors: usize,
        restore_failures: usize,
        deliver_ms: Vec<f64>,
        arrive_ms: Vec<f64>,
    }

    impl StrategyStats {
        fn new(name: &'static str, capacity: usize) -> Self {
            Self {
                name,
                runs: 0,
                errors: 0,
                restore_failures: 0,
                deliver_ms: Vec::with_capacity(capacity),
                arrive_ms: Vec::with_capacity(capacity),
            }
        }

        fn print(&self) {
            println!("\n=== {} ({} runs) ===", self.name, self.runs);
            println!(
                "errors={} restore_failures={}",
                self.errors, self.restore_failures
            );
            if !self.deliver_ms.is_empty() {
                let (p50, p95, min, max) = summarize(&self.deliver_ms);
                println!(
                    "deliver() call latency:  median={p50:.2} ms  p95={p95:.2} ms  range={min:.2}..{max:.2} ms"
                );
            }
            if !self.arrive_ms.is_empty() {
                let (p50, p95, min, max) = summarize(&self.arrive_ms);
                println!(
                    "end-to-end arrival:      median={p50:.2} ms  p95={p95:.2} ms  range={min:.2}..{max:.2} ms"
                );
            }
        }
    }

    fn run_one_iteration(
        receiver: &mut ReceiverHandle,
        injector: &PlatformTextInjector,
        run_idx: usize,
        stats: &mut StrategyStats,
        check_restore: bool,
    ) {
        stats.runs += 1;
        if let Err(err) = receiver.clear() {
            eprintln!("run {run_idx}: clear failed: {err}");
            stats.errors += 1;
            return;
        }

        let sentinel = format!("inflect-sentinel-{run_idx}-{}", stats.name);
        autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            let _ = write_pasteboard_text(&board, &sentinel, false);
        });

        let payload = format!("Onset delivery check #{run_idx} ({})", stats.name);
        let behavior = PasteBehavior {
            paste_at_cursor: true,
            restore_clipboard: check_restore,
        };

        let start_ns = monotonic_now_ns();
        let deliver_res = injector.deliver(&payload, &behavior);
        let after_deliver_ns = monotonic_now_ns();
        let deliver_call_ms = after_deliver_ns.saturating_sub(start_ns) as f64 / 1_000_000.0;

        match deliver_res {
            Ok(DeliveryOutcome::Pasted) => {}
            other => {
                eprintln!(
                    "run {run_idx} ({}): unexpected deliver result: {other:?}",
                    stats.name
                );
                stats.errors += 1;
                injector.wait_for_pending_restore();
                return;
            }
        }

        match receiver.wait_line_prefix("ARRIVED ", Duration::from_secs(2)) {
            Ok(line) => {
                let rest = &line["ARRIVED ".len()..];
                let mut parts = rest.splitn(2, ' ');
                let arrived_ns = parts
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                let text = parts.next().unwrap_or("");
                if text != payload {
                    eprintln!(
                        "run {run_idx} ({}): text mismatch: got={text:?} expected={payload:?}",
                        stats.name
                    );
                    stats.errors += 1;
                } else {
                    let arrive_ms = arrived_ns.saturating_sub(start_ns) as f64 / 1_000_000.0;
                    stats.deliver_ms.push(deliver_call_ms);
                    stats.arrive_ms.push(arrive_ms);
                }
            }
            Err(err) => {
                eprintln!("run {run_idx} ({}): {err}", stats.name);
                stats.errors += 1;
            }
        }

        injector.wait_for_pending_restore();
        if check_restore {
            let restored = autoreleasepool(|_| {
                let board = NSPasteboard::generalPasteboard();
                read_pasteboard_text(&board)
            });
            if restored.as_deref() != Some(sentinel.as_str()) {
                eprintln!(
                    "run {run_idx} ({}): clipboard restore mismatch: got={restored:?} expected={sentinel:?}",
                    stats.name
                );
                stats.restore_failures += 1;
            }
        }
    }

    fn run_single_strategy(
        strategy: InsertionStrategy,
        runs: usize,
        restore_delay: Duration,
    ) -> ExitCode {
        let mut receiver = match ReceiverHandle::spawn(false) {
            Ok(r) => r,
            Err(err) => {
                eprintln!("FAIL: {err}");
                return ExitCode::FAILURE;
            }
        };

        // Allow WindowServer focus to settle on receiver.
        thread::sleep(Duration::from_millis(120));

        let front = PlatformFrontApp::new();
        match front.current() {
            Ok(Some(ctx)) => {
                println!(
                    "receiver frontmost app (pid={}): name={:?} bundle_id={:?} window_title={:?} secure={}",
                    receiver.pid,
                    ctx.app_name,
                    ctx.bundle_id,
                    ctx.window_title,
                    ctx.is_secure_field
                );
                if ctx.is_secure_field {
                    eprintln!("FAIL: normal text view unexpectedly reported is_secure_field=true");
                    return ExitCode::FAILURE;
                }
            }
            other => {
                eprintln!("FAIL: front app check returned {other:?}");
                return ExitCode::FAILURE;
            }
        }

        let injector = PlatformTextInjector::new()
            .with_strategy(strategy)
            .with_restore_delay(restore_delay);
        let label = strategy_label(strategy);

        // 1 unmeasured warmup run.
        let mut warmup = StrategyStats::new("warmup", 1);
        run_one_iteration(&mut receiver, &injector, 0, &mut warmup, true);

        let mut stats = StrategyStats::new(label, runs);
        for i in 1..=runs {
            run_one_iteration(&mut receiver, &injector, i, &mut stats, true);
        }
        stats.print();

        // Check PasteBehavior { paste_at_cursor: false, restore_clipboard: false }.
        let copy_only = injector.deliver(
            "clipboard only check",
            &PasteBehavior {
                paste_at_cursor: false,
                restore_clipboard: false,
            },
        );
        let board_after_copy = autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            read_pasteboard_text(&board)
        });
        let copy_ok = copy_only == Ok(DeliveryOutcome::CopiedToClipboard)
            && board_after_copy.as_deref() == Some("clipboard only check");
        println!(
            "clipboard-only behavior check: {}",
            if copy_ok { "PASS" } else { "FAIL" }
        );

        // Check PasteBehavior { paste_at_cursor: true, restore_clipboard: false }.
        let _ = receiver.clear();
        let no_restore_text = "paste without restore";
        let no_restore = injector.deliver(
            no_restore_text,
            &PasteBehavior {
                paste_at_cursor: true,
                restore_clipboard: false,
            },
        );
        let arrived_no_restore = receiver.wait_line_prefix("ARRIVED ", Duration::from_secs(2));
        injector.wait_for_pending_restore();
        let board_after_no_restore = autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            read_pasteboard_text(&board)
        });
        let no_restore_ok = no_restore == Ok(DeliveryOutcome::Pasted)
            && arrived_no_restore.is_ok_and(|l| l.ends_with(no_restore_text))
            && (strategy == InsertionStrategy::AccessibilitySelectedTextOnly
                || board_after_no_restore.as_deref() == Some(no_restore_text));
        println!(
            "paste-without-restore check:   {}",
            if no_restore_ok { "PASS" } else { "FAIL" }
        );

        drop(receiver);

        // Check secure text field detection & refusal in separate receiver window.
        let secure_ok = verify_secure_text_field(&injector);
        println!(
            "secure text field refusal:     {}",
            if secure_ok { "PASS" } else { "FAIL" }
        );

        if stats.errors == 0 && stats.restore_failures == 0 && copy_ok && no_restore_ok && secure_ok
        {
            println!("\nPASS");
            ExitCode::SUCCESS
        } else {
            println!("\nFAIL");
            ExitCode::FAILURE
        }
    }

    fn run_compare(runs_per_side: usize, restore_delay: Duration) -> ExitCode {
        let mut receiver = match ReceiverHandle::spawn(false) {
            Ok(r) => r,
            Err(err) => {
                eprintln!("FAIL: {err}");
                return ExitCode::FAILURE;
            }
        };
        thread::sleep(Duration::from_millis(120));

        let strategies = [
            InsertionStrategy::PasteShortcut,
            InsertionStrategy::AccessibilitySelectedTextOnly,
            InsertionStrategy::AccessibilityPasteMenu,
        ];
        let injectors: Vec<PlatformTextInjector> = strategies
            .iter()
            .map(|&s| {
                PlatformTextInjector::new()
                    .with_strategy(s)
                    .with_restore_delay(restore_delay)
            })
            .collect();
        let mut stats: Vec<StrategyStats> = strategies
            .iter()
            .map(|&s| StrategyStats::new(strategy_label(s), runs_per_side))
            .collect();

        // Warmup each side once.
        for (idx, inj) in injectors.iter().enumerate() {
            let mut w = StrategyStats::new(strategy_label(strategies[idx]), 1);
            run_one_iteration(&mut receiver, inj, 0, &mut w, true);
        }

        // Interleave A, B, C, A, B, C to eliminate drift/load bias.
        for run in 1..=runs_per_side {
            for idx in 0..injectors.len() {
                run_one_iteration(&mut receiver, &injectors[idx], run, &mut stats[idx], true);
            }
        }

        let mut all_ok = true;
        for s in &stats {
            s.print();
            if s.errors > 0 || s.restore_failures > 0 {
                all_ok = false;
            }
        }
        if all_ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }

    fn verify_secure_text_field(injector: &PlatformTextInjector) -> bool {
        let Ok(_secure_receiver) = ReceiverHandle::spawn(true) else {
            return false;
        };
        thread::sleep(Duration::from_millis(150));

        let front = PlatformFrontApp::new();
        let ctx = front.current().ok().flatten();
        let detected_secure = ctx.as_ref().is_some_and(|c| c.is_secure_field);

        let sentinel = "must-not-be-overwritten-by-secure-refusal";
        autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            let _ = write_pasteboard_text(&board, sentinel, false);
        });

        let delivery = injector.deliver("secret attempt", &PasteBehavior::default());
        let refused = matches!(delivery, Err(InflectError::Deliver(_)));
        let board_untouched = autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            read_pasteboard_text(&board).as_deref() == Some(sentinel)
        });

        detected_secure && refused && board_untouched
    }

    fn strategy_label(strategy: InsertionStrategy) -> &'static str {
        match strategy {
            InsertionStrategy::PasteShortcut => "paste-shortcut",
            InsertionStrategy::AccessibilitySelectedTextWithFallback => "ax-with-fallback",
            InsertionStrategy::AccessibilitySelectedTextOnly => "ax-selected-text",
            InsertionStrategy::AccessibilityPasteMenu => "ax-paste-menu",
        }
    }

    fn measure_private_pasteboard_hot_path(runs: usize) {
        autoreleasepool(|_| {
            let board = NSPasteboard::pasteboardWithUniqueName();
            let _ = write_pasteboard_text(&board, "previous user clipboard value", false);

            // Warmup once.
            let snap = PasteboardSnapshot::capture(&board);
            let _ = write_pasteboard_text(&board, "warmup text", true);
            snap.restore(&board);

            let mut capture_write_ms = Vec::with_capacity(runs);
            let mut restore_ms = Vec::with_capacity(runs);
            let mut verified = 0_usize;

            for i in 0..runs {
                let sentinel = format!("previous user clipboard value #{i}");
                let _ = write_pasteboard_text(&board, &sentinel, false);
                let payload = format!(
                    "The quick brown fox jumps over the lazy dog during dictation run #{i}."
                );

                let t0 = monotonic_now_ns();
                let snapshot = PasteboardSnapshot::capture(&board);
                let written = write_pasteboard_text(&board, &payload, true);
                let t1 = monotonic_now_ns();

                let wrote_ok = written.is_ok()
                    && read_pasteboard_text(&board).as_deref() == Some(payload.as_str());

                let t2 = monotonic_now_ns();
                snapshot.restore(&board);
                let t3 = monotonic_now_ns();

                let restored_ok =
                    read_pasteboard_text(&board).as_deref() == Some(sentinel.as_str());
                if wrote_ok && restored_ok {
                    verified += 1;
                    capture_write_ms.push(t1.saturating_sub(t0) as f64 / 1_000_000.0);
                    restore_ms.push(t3.saturating_sub(t2) as f64 / 1_000_000.0);
                }
            }

            if !capture_write_ms.is_empty() {
                let (p50, p95, min, max) = summarize(&capture_write_ms);
                let (rp50, rp95, rmin, rmax) = summarize(&restore_ms);
                println!(
                    "private pasteboard snapshot+write ({verified}/{runs} verified): median={p50:.3} ms  p95={p95:.3} ms  range={min:.3}..{max:.3} ms"
                );
                println!(
                    "private pasteboard restore ({verified}/{runs} verified):        median={rp50:.3} ms  p95={rp95:.3} ms  range={rmin:.3}..{rmax:.3} ms"
                );
            }
        });
    }

    fn summarize(values: &[f64]) -> (f64, f64, f64, f64) {
        let mut sorted = values.to_vec();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let len = sorted.len();
        let median = if len.is_multiple_of(2) {
            (sorted[len / 2 - 1] + sorted[len / 2]) / 2.0
        } else {
            sorted[len / 2]
        };
        let p95_idx = ((len as f64 * 0.95).ceil() as usize)
            .saturating_sub(1)
            .min(len - 1);
        (median, sorted[p95_idx], sorted[0], sorted[len - 1])
    }

    fn run_receiver(secure: bool) -> ExitCode {
        let Some(mtm) = MainThreadMarker::new() else {
            eprintln!("receiver must run on main thread");
            return ExitCode::FAILURE;
        };

        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

        // Standard App + Edit -> Paste (Cmd+V) menu bar.
        let main_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Main"));

        let app_item = NSMenuItem::new(mtm);
        let app_submenu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("App"));
        app_item.setSubmenu(Some(&app_submenu));
        main_menu.addItem(&app_item);

        let edit_item = NSMenuItem::new(mtm);
        let edit_submenu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str("Edit"));
        // SAFETY: `paste:` is the standard AppKit responder selector.
        let paste_item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str("Paste"),
                Some(sel!(paste:)),
                &NSString::from_str("v"),
            )
        };
        edit_submenu.addItem(&paste_item);
        edit_item.setSubmenu(Some(&edit_submenu));
        main_menu.addItem(&edit_item);
        app.setMainMenu(Some(&main_menu));

        let frame = NSRect::new(NSPoint::new(200.0, 200.0), NSSize::new(360.0, 96.0));
        // SAFETY: Valid rect, style mask, and backing store on the main thread.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Titled,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        window.setTitle(&NSString::from_str(if secure {
            "Onset Secure Check"
        } else {
            "Onset Paste Check"
        }));

        let view_frame = NSRect::new(NSPoint::new(12.0, 12.0), NSSize::new(336.0, 72.0));
        let mut text_view: Option<objc2::rc::Retained<NSTextView>> = None;
        let arrived_this_round = Arc::new(AtomicBool::new(false));
        let mut _observer_guard: Option<
            objc2::rc::Retained<
                objc2::runtime::ProtocolObject<dyn objc2_foundation::NSObjectProtocol>,
            >,
        > = None;

        if secure {
            let field = NSSecureTextField::initWithFrame(NSSecureTextField::alloc(mtm), view_frame);
            if let Some(content) = window.contentView() {
                content.addSubview(&field);
            }
            window.makeKeyAndOrderFront(None);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
            window.makeFirstResponder(Some(&field));
        } else {
            let editor = NSTextView::initWithFrame(NSTextView::alloc(mtm), view_frame);
            editor.setRichText(false);
            editor.setString(&NSString::from_str(""));
            if let Some(content) = window.contentView() {
                content.addSubview(&editor);
            }

            let editor_for_block = editor.clone();
            let arrived_for_block = Arc::clone(&arrived_this_round);
            let block = RcBlock::new(move |_notif: NonNull<NSNotification>| {
                let ts = monotonic_now_ns();
                let current = editor_for_block.string().to_string();
                if !current.is_empty() && !arrived_for_block.swap(true, Ordering::AcqRel) {
                    let mut out = io::stdout().lock();
                    let _ = writeln!(out, "ARRIVED {ts} {current}");
                    let _ = out.flush();
                }
            });
            // SAFETY: `NSTextDidChangeNotification` is a static AppKit notification name.
            let notif_name = unsafe { NSTextDidChangeNotification };
            let center = NSNotificationCenter::defaultCenter();
            let obj_ref: &AnyObject = editor.as_ref();
            // SAFETY: Observing `editor` on the current (main) thread synchronously.
            let token = unsafe {
                center.addObserverForName_object_queue_usingBlock(
                    Some(notif_name),
                    Some(obj_ref),
                    None,
                    &block,
                )
            };
            _observer_guard = Some(token);

            window.makeKeyAndOrderFront(None);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
            window.makeFirstResponder(Some(&editor));
            text_view = Some(editor);
        }

        let commands = Arc::new(Mutex::new(Vec::<String>::new()));
        let quit = Arc::new(AtomicBool::new(false));
        let commands_bg = Arc::clone(&commands);
        let quit_bg = Arc::clone(&quit);
        thread::spawn(move || {
            let stdin = io::stdin();
            for line in stdin.lock().lines().map_while(Result::ok) {
                let trimmed = line.trim().to_owned();
                if trimmed == "QUIT" {
                    quit_bg.store(true, Ordering::Release);
                    break;
                }
                commands_bg
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(trimmed);
            }
            quit_bg.store(true, Ordering::Release);
        });

        let mut ready_sent = false;
        let start = Instant::now();
        // SAFETY: `NSDefaultRunLoopMode` is a static Foundation constant.
        let mode = unsafe { NSDefaultRunLoopMode };

        while !quit.load(Ordering::Acquire) {
            if !ready_sent {
                if !app.isActive() && start.elapsed() < Duration::from_secs(2) {
                    #[allow(deprecated)]
                    app.activateIgnoringOtherApps(true);
                    window.makeKeyAndOrderFront(None);
                }
                if app.isActive() && window.isKeyWindow() {
                    ready_sent = true;
                    let mut out = io::stdout().lock();
                    let _ = writeln!(out, "READY {}", std::process::id());
                    let _ = out.flush();
                }
            }

            let pending: Vec<String> = {
                let mut guard = commands.lock().unwrap_or_else(|e| e.into_inner());
                std::mem::take(&mut *guard)
            };
            for cmd in pending {
                if cmd == "CLEAR"
                    && let Some(editor) = &text_view
                {
                    editor.setString(&NSString::from_str(""));
                    arrived_this_round.store(false, Ordering::Release);
                    let mut out = io::stdout().lock();
                    let _ = writeln!(out, "CLEARED");
                    let _ = out.flush();
                }
            }

            if let Some(editor) = &text_view
                && !arrived_this_round.load(Ordering::Acquire)
            {
                let current = editor.string().to_string();
                if !current.is_empty() && !arrived_this_round.swap(true, Ordering::AcqRel) {
                    let ts = monotonic_now_ns();
                    let mut out = io::stdout().lock();
                    let _ = writeln!(out, "ARRIVED {ts} {current}");
                    let _ = out.flush();
                }
            }

            let until = NSDate::dateWithTimeIntervalSinceNow(0.005);
            if let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                NSEventMask::Any,
                Some(&until),
                mode,
                true,
            ) {
                app.sendEvent(&event);
            }
        }

        ExitCode::SUCCESS
    }

    fn responsible_host_app() -> Option<String> {
        let mut pid = std::process::id();
        let mut fallback = None;
        for _ in 0..16 {
            if pid <= 1 {
                break;
            }
            let output = Command::new("ps")
                .args(["-o", "ppid=,comm=", "-p", &pid.to_string()])
                .output()
                .ok()?;
            let line = String::from_utf8_lossy(&output.stdout);
            let trimmed = line.trim();
            let mut parts = trimmed.splitn(2, char::is_whitespace);
            let ppid: u32 = parts.next()?.trim().parse().ok()?;
            let comm = parts.next()?.trim();
            if let Some(app_end) = comm.find(".app/") {
                return Some(comm[..app_end + 4].to_owned());
            }
            if fallback.is_none() && pid != std::process::id() {
                fallback = Some(comm.to_owned());
            }
            if ppid == pid {
                break;
            }
            pid = ppid;
        }
        fallback
    }
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use inflect_core::{DeliveryOutcome, FrontApp, InflectError, PasteBehavior};
    use inflect_platform::PlatformFrontApp;
    use inflect_platform::windows::WindowsTextInjector;
    use inflect_platform::windows::clipboard::{
        ClipboardGuard, capture_clipboard_snapshot, clipboard_sequence_number, read_clipboard_text,
        register_format, restore_clipboard_snapshot,
    };
    use inflect_platform::windows::clipboard_logic::{
        CAN_INCLUDE_IN_HISTORY_FORMAT, CAN_UPLOAD_TO_CLOUD_FORMAT, CF_UNICODETEXT,
        ClipboardContent, ClipboardSnapshot, EXCLUDE_FROM_MONITOR_FORMAT, PASTEBOARD_ENV,
        encode_utf16_clipboard, private_pasteboard_path, read_private_pasteboard,
    };
    use inflect_platform::windows::cursor;
    use inflect_platform::windows::cursor_logic::CURSOR_BUDGET;
    use inflect_platform::windows::input_logic::ELEVATED_TARGET_ERROR;
    use std::cell::RefCell;
    use std::env;
    use std::io::{self, BufRead, BufReader, Write};
    use std::mem::{size_of, zeroed};
    use std::process::{Child, Command, ExitCode, Stdio};
    use std::ptr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Performance::{
        QueryPerformanceCounter, QueryPerformanceFrequency,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EN_CHANGE,
        ES_AUTOVSCROLL, ES_MULTILINE, ES_PASSWORD, GUITHREADINFO, GWL_STYLE, GetForegroundWindow,
        GetGUIThreadInfo, GetMessageW, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, MSG, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage,
        RegisterClassW, SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowLongW, SetWindowTextW,
        ShowWindow, TranslateMessage, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_SETTEXT, WM_USER,
        WNDCLASSW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    const WM_CLEAR_TEXT: u32 = WM_USER + 1;
    const WM_READ_TEXT: u32 = WM_USER + 2;
    const WM_MAKE_PASSWORD: u32 = WM_USER + 3;
    const WM_HANG: u32 = WM_USER + 4;
    const EM_SETSEL: u32 = 0x00B1;
    const HANG: Duration = Duration::from_millis(1500);
    const PROBE_OWNER_FORMAT: &str = "app.onset.paste-check.owner";
    const NEUTRAL_CUSTOM_FORMAT: &str = "ThirdParty.Custom.Bin";

    fn qpc_now_ns() -> Result<u64, String> {
        let mut freq = 0i64;
        let mut count = 0i64;
        if unsafe { QueryPerformanceFrequency(&mut freq) } == 0 || freq <= 0 {
            return Err("QueryPerformanceFrequency failed".to_owned());
        }
        if unsafe { QueryPerformanceCounter(&mut count) } == 0 || count < 0 {
            return Err("QueryPerformanceCounter failed".to_owned());
        }
        let ns = (u128::from(count as u64) * 1_000_000_000u128) / u128::from(freq as u64);
        u64::try_from(ns).map_err(|_| "QPC timestamp overflowed u64".to_owned())
    }

    fn escape_wire_text(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for ch in text.chars() {
            match ch {
                '\\' => out.push_str(r"\\"),
                '\r' => out.push_str(r"\r"),
                '\n' => out.push_str(r"\n"),
                other => out.push(other),
            }
        }
        out
    }

    fn unescape_wire_text(wire: &str) -> Result<String, String> {
        let mut out = String::with_capacity(wire.len());
        let mut chars = wire.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('\\') => out.push('\\'),
                    Some('r') => out.push('\r'),
                    Some('n') => out.push('\n'),
                    Some(other) => {
                        return Err(format!("invalid escape sequence '\\{other}' in wire text"));
                    }
                    None => return Err("dangling escape at end of wire text".to_owned()),
                }
            } else {
                out.push(ch);
            }
        }
        Ok(out)
    }

    fn probe_owner_format_id() -> u32 {
        static FMT: AtomicU32 = AtomicU32::new(0);
        let cached = FMT.load(Ordering::Relaxed);
        if cached != 0 {
            return cached;
        }
        let id = register_format(PROBE_OWNER_FORMAT);
        if id != 0 {
            FMT.store(id, Ordering::Relaxed);
        }
        id
    }

    struct ProbeClipboardState {
        last_known_seq: AtomicU32,
        touched: AtomicBool,
    }

    impl ProbeClipboardState {
        fn new(initial_seq: u32) -> Self {
            Self {
                last_known_seq: AtomicU32::new(initial_seq),
                touched: AtomicBool::new(false),
            }
        }

        fn note_written(&self) {
            self.touched.store(true, Ordering::Release);
            self.last_known_seq
                .store(clipboard_sequence_number(), Ordering::Release);
        }
    }

    fn write_probe_text(text: &str, state: &ProbeClipboardState) -> Result<(), String> {
        let utf16 = encode_utf16_clipboard(text).map_err(|e| e.to_string())?;
        let owner_fmt = probe_owner_format_id();
        {
            let guard = ClipboardGuard::open().map_err(|e| e.to_string())?;
            guard.empty().map_err(|e| e.to_string())?;
            guard
                .set_format_bytes(CF_UNICODETEXT, &utf16)
                .map_err(|e| e.to_string())?;
            if owner_fmt != 0 {
                guard
                    .set_format_bytes(owner_fmt, &std::process::id().to_le_bytes())
                    .map_err(|e| e.to_string())?;
            }
        }
        state.note_written();
        Ok(())
    }

    fn note_known_seq(state: &ProbeClipboardState) {
        state.note_written();
    }

    struct ClipboardRestoreGuard {
        snapshot: ClipboardSnapshot,
        state: Arc<ProbeClipboardState>,
    }

    impl ClipboardRestoreGuard {
        fn capture() -> Result<Self, String> {
            let snapshot = capture_clipboard_snapshot()
                .map_err(|e| format!("failed to capture original clipboard safely: {e}"))?;
            if !snapshot.should_restore() {
                return Err(
                    "aborting paste-check: existing clipboard content could not be captured safely"
                        .to_owned(),
                );
            }
            let seq = clipboard_sequence_number();
            Ok(Self {
                snapshot,
                state: Arc::new(ProbeClipboardState::new(seq)),
            })
        }

        fn state(&self) -> Arc<ProbeClipboardState> {
            Arc::clone(&self.state)
        }
    }

    impl Drop for ClipboardRestoreGuard {
        fn drop(&mut self) {
            if !self.state.touched.load(Ordering::Acquire) {
                return;
            }
            let Ok(guard) = ClipboardGuard::open() else {
                eprintln!(
                    "paste-check: clipboard busy on exit; leaving clipboard untouched instead of clobbering"
                );
                return;
            };
            let current_seq = clipboard_sequence_number();
            let seq_matches = current_seq == self.state.last_known_seq.load(Ordering::Acquire);
            let owner_fmt = probe_owner_format_id();
            let expected_pid = std::process::id().to_le_bytes();
            let has_probe_owner = owner_fmt != 0
                && guard
                    .read_format_bytes(owner_fmt)
                    .is_some_and(|b| b.get(..4) == Some(expected_pid.as_slice()));
            let has_onset_gen = matches!(guard.content(), ClipboardContent::Paste(_));

            if seq_matches || has_probe_owner || has_onset_gen {
                let _ = inflect_platform::windows::input_logic::ClipboardLock::restore_snapshot(
                    &guard,
                    &self.snapshot,
                );
            } else {
                eprintln!(
                    "paste-check: clipboard changed externally during run; skipping exit restore to preserve user copy"
                );
            }
        }
    }

    pub fn main() -> ExitCode {
        let args: Vec<String> = env::args().skip(1).collect();
        if args.first().map(String::as_str) == Some("--receiver") {
            return run_receiver();
        }
        if args.first().map(String::as_str) == Some("--read-pasteboard") {
            return run_read_pasteboard();
        }
        if args.first().map(String::as_str) == Some("--check-uipi") {
            return run_uipi_probe();
        }

        let mut runs: usize = 20;
        let mut restore_delay_ms: u64 = 250;

        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            match arg.as_str() {
                "--runs" => {
                    let Some(val) = iter.next().and_then(|s| s.parse::<usize>().ok()) else {
                        eprintln!("invalid --runs value");
                        return ExitCode::FAILURE;
                    };
                    runs = val.max(1);
                }
                "--restore-delay-ms" => {
                    let Some(val) = iter.next().and_then(|s| s.parse::<u64>().ok()) else {
                        eprintln!("invalid --restore-delay-ms value");
                        return ExitCode::FAILURE;
                    };
                    restore_delay_ms = val;
                }
                "--help" | "-h" => {
                    println!(
                        "usage: paste-check [--runs 20] [--restore-delay-ms 250 | --check-uipi | --read-pasteboard]"
                    );
                    return ExitCode::SUCCESS;
                }
                other => {
                    eprintln!("unknown argument: {other}");
                    return ExitCode::FAILURE;
                }
            }
        }

        let restore_delay = Duration::from_millis(restore_delay_ms);
        let restore_guard = match ClipboardRestoreGuard::capture() {
            Ok(guard) => guard,
            Err(err) => {
                eprintln!("FAIL: {err}");
                return ExitCode::FAILURE;
            }
        };
        let last_seq = restore_guard.state();

        if let Err(err) = verify_clipboard_snapshot_and_markers(&last_seq) {
            eprintln!("clipboard snapshot/markers check: FAIL ({err})");
            return ExitCode::FAILURE;
        }
        println!(
            "clipboard snapshot/exclusion/restore check: PASS (text + neutral custom format + Win+V markers)"
        );

        let mut receiver = match ReceiverHandle::spawn() {
            Ok(r) => r,
            Err(err) => {
                eprintln!("FAIL: {err}");
                return ExitCode::FAILURE;
            }
        };
        thread::sleep(Duration::from_millis(120));

        if let Err(err) = receiver.ensure_focused() {
            eprintln!("FAIL: {err}");
            return ExitCode::FAILURE;
        }

        let front = PlatformFrontApp::new();
        match front.current() {
            Ok(Some(ctx)) => {
                println!(
                    "receiver frontmost app (pid={}): name={:?} bundle_id={:?} window_title={:?} secure={}",
                    receiver.pid,
                    ctx.app_name,
                    ctx.bundle_id,
                    ctx.window_title,
                    ctx.is_secure_field
                );
                if ctx.is_secure_field {
                    eprintln!(
                        "FAIL: normal EDIT control unexpectedly reported is_secure_field=true"
                    );
                    return ExitCode::FAILURE;
                }
            }
            other => {
                eprintln!("FAIL: front app check returned {other:?}");
                return ExitCode::FAILURE;
            }
        }

        let injector = WindowsTextInjector::new()
            .with_restore_delay(restore_delay)
            .with_allow_self_target(true);

        let mut warmup_errors = 0usize;
        let mut warmup_restore_failures = 0usize;
        let mut unused_deliver = Vec::new();
        let mut unused_arrive = Vec::new();
        if let Err(err) = run_one_iteration(
            &mut receiver,
            &injector,
            &last_seq,
            0,
            &mut warmup_errors,
            &mut warmup_restore_failures,
            &mut unused_deliver,
            &mut unused_arrive,
        ) {
            eprintln!("FAIL (warmup aborted): {err}");
            return ExitCode::FAILURE;
        }

        let mut errors = 0usize;
        let mut restore_failures = 0usize;
        let mut deliver_ms = Vec::with_capacity(runs);
        let mut arrive_ms = Vec::with_capacity(runs);
        for i in 1..=runs {
            if let Err(err) = run_one_iteration(
                &mut receiver,
                &injector,
                &last_seq,
                i,
                &mut errors,
                &mut restore_failures,
                &mut deliver_ms,
                &mut arrive_ms,
            ) {
                eprintln!("FAIL (aborted at run {i}): {err}");
                return ExitCode::FAILURE;
            }
        }

        println!("\n=== windows paste-shortcut ({runs} runs) ===");
        println!("errors={errors} restore_failures={restore_failures}");
        if !deliver_ms.is_empty() {
            let (p50, p95, min, max) = summarize(&deliver_ms);
            println!(
                "deliver() call latency:  median={p50:.2} ms  p95={p95:.2} ms  range={min:.2}..{max:.2} ms"
            );
        }
        if !arrive_ms.is_empty() {
            let (p50, p95, min, max) = summarize(&arrive_ms);
            println!(
                "end-to-end arrival:      median={p50:.2} ms  p95={p95:.2} ms  range={min:.2}..{max:.2} ms"
            );
        }

        let multiline_ok = match verify_multiline_paste(&mut receiver, &injector, &last_seq) {
            Ok(()) => true,
            Err(err) => {
                eprintln!("multiline paste check error: {err}");
                false
            }
        };
        println!(
            "multiline CRLF paste check:    {}",
            if multiline_ok { "PASS" } else { "FAIL" }
        );

        let rapid_ok = match verify_rapid_back_to_back(&mut receiver, &injector, &last_seq) {
            Ok(()) => true,
            Err(err) => {
                eprintln!("rapid back-to-back check error: {err}");
                false
            }
        };
        println!(
            "rapid back-to-back restore:    {}",
            if rapid_ok { "PASS" } else { "FAIL" }
        );

        let user_copy_ok = match verify_user_copy_guard(&mut receiver, &injector, &last_seq) {
            Ok(()) => true,
            Err(err) => {
                eprintln!("user-copy guard check error: {err}");
                false
            }
        };
        println!(
            "user-copy sequence guard:      {}",
            if user_copy_ok { "PASS" } else { "FAIL" }
        );

        let copy_ok = verify_clipboard_only(&injector, &last_seq);
        println!(
            "clipboard-only behavior check: {}",
            if copy_ok { "PASS" } else { "FAIL" }
        );

        let no_restore_ok = match verify_paste_without_restore(&mut receiver, &injector, &last_seq)
        {
            Ok(()) => true,
            Err(err) => {
                eprintln!("paste-without-restore check error: {err}");
                false
            }
        };
        println!(
            "paste-without-restore check:   {}",
            if no_restore_ok { "PASS" } else { "FAIL" }
        );

        // Last: it writes into the field past the ARRIVED lines the checks above read.
        let cursor_ok = match verify_char_before_cursor(&mut receiver, &front) {
            Ok(()) => true,
            Err(err) => {
                eprintln!("character before the cursor check error: {err}");
                false
            }
        };
        println!(
            "character before the cursor:   {}",
            if cursor_ok { "PASS" } else { "FAIL" }
        );

        if errors == 0
            && restore_failures == 0
            && multiline_ok
            && rapid_ok
            && user_copy_ok
            && copy_ok
            && no_restore_ok
            && cursor_ok
        {
            println!("\nPASS");
            ExitCode::SUCCESS
        } else {
            println!("\nFAIL");
            ExitCode::FAILURE
        }
    }

    fn verify_clipboard_snapshot_and_markers(last_seq: &ProbeClipboardState) -> Result<(), String> {
        let custom_fmt = register_format(NEUTRAL_CUSTOM_FORMAT);
        if custom_fmt == 0 {
            return Err("RegisterClipboardFormatW failed for neutral test format".to_owned());
        }
        let owner_fmt = probe_owner_format_id();
        let orig_text = "original clipboard text - keep intact";
        let orig_bytes = vec![0xDE, 0xAD, 0xBE, 0xEF, 0x42];

        {
            let guard = ClipboardGuard::open().map_err(|e| e.to_string())?;
            guard.empty().map_err(|e| e.to_string())?;
            guard
                .set_format_bytes(custom_fmt, &orig_bytes)
                .map_err(|e| e.to_string())?;
            let orig_utf16 = encode_utf16_clipboard(orig_text).map_err(|e| e.to_string())?;
            guard
                .set_format_bytes(CF_UNICODETEXT, &orig_utf16)
                .map_err(|e| e.to_string())?;
            if owner_fmt != 0 {
                guard
                    .set_format_bytes(owner_fmt, &std::process::id().to_le_bytes())
                    .map_err(|e| e.to_string())?;
            }
        }
        note_known_seq(last_seq);

        let snapshot = capture_clipboard_snapshot().map_err(|e| e.to_string())?;
        inflect_platform::windows::clipboard::write_clipboard_text("temporary dictated text", true)
            .map_err(|e| e.to_string())?;
        note_known_seq(last_seq);

        {
            let guard = ClipboardGuard::open().map_err(|e| e.to_string())?;
            if guard.read_text().as_deref() != Some("temporary dictated text") {
                return Err("temporary text was not written".to_owned());
            }
            for (marker, expected_dword) in [
                (EXCLUDE_FROM_MONITOR_FORMAT, 1u32),
                (CAN_INCLUDE_IN_HISTORY_FORMAT, 0u32),
                (CAN_UPLOAD_TO_CLOUD_FORMAT, 0u32),
            ] {
                let fmt_id = register_format(marker);
                if !guard.has_format(fmt_id) {
                    return Err(format!("missing clipboard exclusion format '{marker}'"));
                }
                let bytes = guard.read_format_bytes(fmt_id).unwrap_or_default();
                if bytes.get(..4) != Some(&expected_dword.to_ne_bytes()) {
                    return Err(format!("expected {marker}={expected_dword}, got {bytes:?}"));
                }
            }
        }

        restore_clipboard_snapshot(&snapshot).map_err(|e| e.to_string())?;
        note_known_seq(last_seq);

        {
            let guard = ClipboardGuard::open().map_err(|e| e.to_string())?;
            if guard.read_text().as_deref() != Some(orig_text) {
                return Err("original clipboard text was not restored".to_owned());
            }
            let restored_custom = guard.read_format_bytes(custom_fmt).unwrap_or_default();
            if restored_custom.get(..orig_bytes.len()) != Some(orig_bytes.as_slice()) {
                return Err(format!(
                    "neutral custom binary format mismatch: got {restored_custom:?}"
                ));
            }
            let restored_ids: Vec<u32> = guard
                .enumerate_formats()
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|f| f.id)
                .collect();
            let custom_pos = restored_ids.iter().position(|&id| id == custom_fmt);
            let text_pos = restored_ids.iter().position(|&id| id == CF_UNICODETEXT);
            if !matches!((custom_pos, text_pos), (Some(c), Some(t)) if c < t) {
                return Err(format!(
                    "restored format order changed: custom_pos={custom_pos:?} text_pos={text_pos:?}"
                ));
            }
        }

        Ok(())
    }

    fn verify_multiline_paste(
        receiver: &mut ReceiverHandle,
        injector: &WindowsTextInjector,
        last_seq: &ProbeClipboardState,
    ) -> Result<(), String> {
        receiver.clear()?;
        let sentinel = "multiline-original-sentinel";
        write_probe_text(sentinel, last_seq)?;
        receiver.ensure_focused()?;

        let input = "first line\nsecond line\r\nthird line";
        let expected = "first line\r\nsecond line\r\nthird line";
        let res = injector.deliver(input, &PasteBehavior::default());
        note_known_seq(last_seq);
        if res != Ok(DeliveryOutcome::Pasted) {
            injector.wait_for_pending_restore();
            note_known_seq(last_seq);
            return Err(format!("unexpected deliver result: {res:?}"));
        }

        let (_, arrived_text) = receiver.wait_arrived(Duration::from_secs(2))?;
        injector.wait_for_pending_restore();
        note_known_seq(last_seq);

        if arrived_text != expected {
            return Err(format!(
                "multiline text mismatch: got={arrived_text:?} expected={expected:?}"
            ));
        }
        let restored = read_clipboard_text().ok().flatten();
        if restored.as_deref() != Some(sentinel) {
            return Err(format!(
                "multiline restore mismatch: got={restored:?} expected={sentinel:?}"
            ));
        }
        Ok(())
    }

    fn verify_rapid_back_to_back(
        receiver: &mut ReceiverHandle,
        injector: &WindowsTextInjector,
        last_seq: &ProbeClipboardState,
    ) -> Result<(), String> {
        let sentinel = "rapid-original-sentinel";
        write_probe_text(sentinel, last_seq)?;
        let behavior = PasteBehavior::default();
        receiver.clear()?;

        let first = "first rapid dictation";
        let second = "second rapid dictation";
        let expected = format!("{first}{second}");

        receiver.ensure_focused()?;
        if injector.deliver(first, &behavior) != Ok(DeliveryOutcome::Pasted) {
            return Err("first rapid deliver did not paste".to_owned());
        }
        note_known_seq(last_seq);
        let (_, after_first) = receiver.wait_arrived(Duration::from_secs(2))?;
        if after_first != first {
            return Err(format!(
                "first rapid arrival mismatch: got={after_first:?} expected={first:?}"
            ));
        }

        receiver.ensure_focused()?;
        if injector.deliver(second, &behavior) != Ok(DeliveryOutcome::Pasted) {
            return Err("second rapid deliver did not paste".to_owned());
        }
        note_known_seq(last_seq);
        let (_, after_second) = receiver.wait_arrived(Duration::from_secs(2))?;
        if after_second != expected {
            return Err(format!(
                "second rapid arrival mismatch: got={after_second:?} expected={expected:?}"
            ));
        }

        injector.wait_for_pending_restore();
        note_known_seq(last_seq);

        // Read back the edit box after restore settles to confirm exact text landed once.
        let final_text = receiver.read_text()?;
        if final_text != expected {
            return Err(format!(
                "final rapid edit text mismatch: got={final_text:?} expected={expected:?}"
            ));
        }
        let restored = read_clipboard_text().ok().flatten();
        if restored.as_deref() != Some(sentinel) {
            return Err(format!(
                "rapid original clipboard mismatch: got={restored:?} expected={sentinel:?}"
            ));
        }
        Ok(())
    }

    fn verify_user_copy_guard(
        receiver: &mut ReceiverHandle,
        injector: &WindowsTextInjector,
        last_seq: &ProbeClipboardState,
    ) -> Result<(), String> {
        receiver.clear()?;
        write_probe_text("before-user-copy", last_seq)?;
        receiver.ensure_focused()?;
        if injector.deliver("temp before user copy", &PasteBehavior::default())
            != Ok(DeliveryOutcome::Pasted)
        {
            return Err("deliver failed before simulated user copy".to_owned());
        }
        write_probe_text("user copied this", last_seq)?;
        let _ = receiver.wait_arrived(Duration::from_secs(1));
        injector.wait_for_pending_restore();
        note_known_seq(last_seq);
        let current = read_clipboard_text().ok().flatten();
        if current.as_deref() != Some("user copied this") {
            return Err(format!(
                "user copy was clobbered: got={current:?} expected=Some(\"user copied this\")"
            ));
        }
        Ok(())
    }

    fn verify_clipboard_only(
        injector: &WindowsTextInjector,
        last_seq: &ProbeClipboardState,
    ) -> bool {
        let payload = "clipboard only check";
        if let Some(board_name) = env::var(PASTEBOARD_ENV)
            .ok()
            .filter(|name| !name.trim().is_empty())
        {
            // Compare the real clipboard sequence number without writing to the system clipboard.
            let seq_before = clipboard_sequence_number();
            let outcome = injector.deliver(
                payload,
                &PasteBehavior {
                    paste_at_cursor: false,
                    restore_clipboard: false,
                },
            );
            if outcome != Ok(DeliveryOutcome::CopiedToClipboard) {
                return false;
            }
            let Some(path) = private_pasteboard_path(&env::temp_dir(), &board_name) else {
                return false;
            };
            let private_ok =
                read_private_pasteboard(&path).ok().flatten().as_deref() == Some(payload);
            let real_untouched = clipboard_sequence_number() == seq_before;
            return private_ok && real_untouched;
        }

        if write_probe_text("before-copy-only", last_seq).is_err() {
            return false;
        }
        let outcome = injector.deliver(
            payload,
            &PasteBehavior {
                paste_at_cursor: false,
                restore_clipboard: false,
            },
        );
        note_known_seq(last_seq);
        if outcome != Ok(DeliveryOutcome::CopiedToClipboard) {
            return false;
        }

        let Ok(guard) = ClipboardGuard::open() else {
            return false;
        };
        let text_ok = guard.read_text().as_deref() == Some(payload);
        let hist_id = register_format(CAN_INCLUDE_IN_HISTORY_FORMAT);
        let not_excluded = !guard.has_format(hist_id);
        text_ok && not_excluded
    }

    fn verify_paste_without_restore(
        receiver: &mut ReceiverHandle,
        injector: &WindowsTextInjector,
        last_seq: &ProbeClipboardState,
    ) -> Result<(), String> {
        receiver.clear()?;
        receiver.ensure_focused()?;
        let payload = "paste without restore";
        let res = injector.deliver(
            payload,
            &PasteBehavior {
                paste_at_cursor: true,
                restore_clipboard: false,
            },
        );
        note_known_seq(last_seq);
        if res != Ok(DeliveryOutcome::Pasted) {
            return Err(format!("unexpected deliver result: {res:?}"));
        }
        let (_, arrived_text) = receiver.wait_arrived(Duration::from_secs(2))?;
        injector.wait_for_pending_restore();
        note_known_seq(last_seq);
        if arrived_text != payload {
            return Err(format!(
                "arrived text mismatch: got={arrived_text:?} expected={payload:?}"
            ));
        }
        let board = read_clipboard_text().ok().flatten();
        if board.as_deref() != Some(payload) {
            return Err(format!(
                "clipboard text mismatch: got={board:?} expected={payload:?}"
            ));
        }
        Ok(())
    }

    fn verify_char_before_cursor(
        receiver: &mut ReceiverHandle,
        front: &PlatformFrontApp,
    ) -> Result<(), String> {
        const PLENTY: Duration = Duration::from_secs(10);
        for (text, start, end, expected) in [
            ("", 0, 0, None),
            ("The lamp is on.", 15, 15, Some('.')),
            ("The lamp is on.", 0, 0, None),
            ("The lamp is on.", 4, 4, Some(' ')),
            ("The lamp is on.", 4, 8, None),
            ("Lamp 💡", 7, 7, Some('💡')),
            ("One.\r\nTwo.", 6, 6, Some('\n')),
        ] {
            receiver.put(text, start, end);
            receiver.ensure_focused()?;
            let before = cursor::char_before_cursor(PLENTY);
            // The start of a line is nothing to follow, whichever way the field tells it.
            let same = before == expected || (expected == Some('\n') && before.is_none());
            if !same {
                return Err(format!(
                    "{text:?} from {start} to {end}: got={before:?} expected={expected:?}"
                ));
            }
        }

        // As a dictation asks, with its time limit.
        receiver.put("The lamp is on.", 15, 15);
        let mut told = 0;
        let mut longest = Duration::ZERO;
        const ASKED: usize = 20;
        for _ in 0..ASKED {
            let started = Instant::now();
            let before = cursor::char_before_cursor(CURSOR_BUDGET);
            longest = longest.max(started.elapsed());
            told += usize::from(before == Some('.'));
        }
        println!(
            "character before the cursor: {told} of {ASKED} in time, longest {:.1} ms",
            longest.as_secs_f64() * 1000.0
        );
        let (app, before) = front
            .current_and_char_before_cursor()
            .map_err(|e| e.to_string())?;
        if told == 0 || app.is_none() || before.is_some_and(|c| c != '.') {
            return Err(format!("told={told} app={app:?} before={before:?}"));
        }

        receiver.send_cmd("HANG")?;
        receiver.wait_line_prefix("HANGING", Duration::from_secs(2))?;
        let started = Instant::now();
        for _ in 0..3 {
            if let Some(before) = cursor::char_before_cursor(CURSOR_BUDGET) {
                return Err(format!("a hung app told {before:?}"));
            }
        }
        let waited = started.elapsed();
        println!(
            "character before the cursor: a hung app held up 3 reads for {:.1} ms",
            waited.as_secs_f64() * 1000.0
        );
        // Far more than three time limits, and far less than the app hangs.
        if waited > HANG / 3 {
            return Err(format!("a hung app held up the read for {waited:?}"));
        }
        thread::sleep(HANG);
        let deadline = Instant::now() + PLENTY;
        while cursor::char_before_cursor(PLENTY) != Some('.') {
            if Instant::now() > deadline {
                return Err("no answer after the app came back".to_owned());
            }
        }

        receiver.send_cmd("PASSWORD")?;
        receiver.wait_line_prefix("PASSWORD_ON", Duration::from_secs(2))?;
        let before = cursor::char_before_cursor(PLENTY);
        let (app, looked) = front
            .current_and_char_before_cursor()
            .map_err(|e| e.to_string())?;
        if before.is_some() || looked.is_some() || !app.is_some_and(|app| app.is_secure_field) {
            return Err("a password field was read or not recognized".to_owned());
        }
        Ok(())
    }

    fn run_read_pasteboard() -> ExitCode {
        let Ok(name) = env::var(PASTEBOARD_ENV) else {
            eprintln!("{PASTEBOARD_ENV} is not set");
            return ExitCode::FAILURE;
        };
        let Some(path) = private_pasteboard_path(&env::temp_dir(), &name) else {
            eprintln!("{PASTEBOARD_ENV} is empty");
            return ExitCode::FAILURE;
        };
        match read_private_pasteboard(&path) {
            Ok(Some(text)) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Ok(None) => {
                eprintln!("no pasteboard file at {}", path.display());
                ExitCode::FAILURE
            }
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        }
    }

    fn run_uipi_probe() -> ExitCode {
        let restore_guard = match ClipboardRestoreGuard::capture() {
            Ok(guard) => guard,
            Err(err) => {
                eprintln!("FAIL: {err}");
                return ExitCode::FAILURE;
            }
        };
        let last_seq = restore_guard.state();
        let sentinel = "before-uipi-probe";
        if let Err(err) = write_probe_text(sentinel, &last_seq) {
            eprintln!("FAIL: {err}");
            return ExitCode::FAILURE;
        }

        println!("Focus an elevated (Administrator) window within 3 seconds...");
        thread::sleep(Duration::from_secs(3));

        let injector = WindowsTextInjector::new();
        let payload = "onset uipi elevated fallback check";
        match injector.deliver(payload, &PasteBehavior::default()) {
            Err(InflectError::Deliver(msg)) if msg == ELEVATED_TARGET_ERROR => {
                let on_clip_before_fallback = read_clipboard_text().ok().flatten();
                if on_clip_before_fallback.as_deref() != Some(sentinel) {
                    eprintln!(
                        "UIPI check: FAIL (injector wrote clipboard on elevated error; got {on_clip_before_fallback:?})"
                    );
                    return ExitCode::FAILURE;
                }
                // Mirror inflect-engine's single clipboard-only fallback write.
                let fallback = injector.deliver(
                    payload,
                    &PasteBehavior {
                        paste_at_cursor: false,
                        restore_clipboard: false,
                    },
                );
                note_known_seq(&last_seq);
                if fallback != Ok(DeliveryOutcome::CopiedToClipboard) {
                    eprintln!("UIPI check: FAIL (engine fallback copy returned {fallback:?})");
                    return ExitCode::FAILURE;
                }
                let on_clip = read_clipboard_text().ok().flatten();
                if on_clip.as_deref() == Some(payload) {
                    println!(
                        "UIPI check: PASS (returned {msg:?} without double-writing; fallback copied text once)"
                    );
                    ExitCode::SUCCESS
                } else {
                    eprintln!(
                        "UIPI check: FAIL (fallback copy succeeded, but clipboard was {on_clip:?})"
                    );
                    ExitCode::FAILURE
                }
            }
            other => {
                eprintln!(
                    "UIPI check: FAIL (expected Err(Deliver({ELEVATED_TARGET_ERROR:?})), got {other:?})"
                );
                ExitCode::FAILURE
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_one_iteration(
        receiver: &mut ReceiverHandle,
        injector: &WindowsTextInjector,
        last_seq: &ProbeClipboardState,
        run_idx: usize,
        errors: &mut usize,
        restore_failures: &mut usize,
        deliver_ms: &mut Vec<f64>,
        arrive_ms: &mut Vec<f64>,
    ) -> Result<(), String> {
        receiver.clear()?;
        let sentinel = format!("inflect-win-sentinel-{run_idx}");
        write_probe_text(&sentinel, last_seq)?;
        receiver.ensure_focused()?;

        let payload = format!("Onset delivery check #{run_idx}");
        let start_ns = qpc_now_ns()?;
        let deliver_res = injector.deliver(&payload, &PasteBehavior::default());
        let after_deliver_ns = qpc_now_ns()?;
        note_known_seq(last_seq);
        let deliver_call_ms = after_deliver_ns
            .checked_sub(start_ns)
            .ok_or_else(|| "QPC clock went backwards during deliver()".to_owned())?
            as f64
            / 1_000_000.0;

        match deliver_res {
            Ok(DeliveryOutcome::Pasted) => {}
            other => {
                eprintln!("run {run_idx}: unexpected deliver result: {other:?}");
                *errors += 1;
                injector.wait_for_pending_restore();
                note_known_seq(last_seq);
                return Ok(());
            }
        }

        match receiver.wait_arrived(Duration::from_secs(2)) {
            Ok((arrived_ns, text)) => {
                if text != payload {
                    eprintln!("run {run_idx}: text mismatch: got={text:?} expected={payload:?}");
                    *errors += 1;
                } else if let Some(delta_ns) = arrived_ns.checked_sub(start_ns) {
                    deliver_ms.push(deliver_call_ms);
                    arrive_ms.push(delta_ns as f64 / 1_000_000.0);
                } else {
                    eprintln!(
                        "run {run_idx}: arrival timestamp {arrived_ns} preceded send timestamp {start_ns}"
                    );
                    *errors += 1;
                }
            }
            Err(err) => {
                eprintln!("run {run_idx}: {err}");
                *errors += 1;
            }
        }

        injector.wait_for_pending_restore();
        note_known_seq(last_seq);
        let restored = read_clipboard_text().ok().flatten();
        if restored.as_deref() != Some(sentinel.as_str()) {
            eprintln!(
                "run {run_idx}: clipboard restore mismatch: got={restored:?} expected={sentinel:?}"
            );
            *restore_failures += 1;
        }
        Ok(())
    }

    fn summarize(values: &[f64]) -> (f64, f64, f64, f64) {
        let mut sorted = values.to_vec();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let len = sorted.len();
        let median = if len.is_multiple_of(2) {
            (sorted[len / 2 - 1] + sorted[len / 2]) / 2.0
        } else {
            sorted[len / 2]
        };
        let p95_idx = ((len as f64 * 0.95).ceil() as usize)
            .saturating_sub(1)
            .min(len - 1);
        (median, sorted[p95_idx], sorted[0], sorted[len - 1])
    }

    struct ReceiverHandle {
        child: Child,
        stdin: std::process::ChildStdin,
        lines_rx: mpsc::Receiver<String>,
        pid: u32,
        hwnd: usize,
        edit_hwnd: usize,
    }

    impl ReceiverHandle {
        fn spawn() -> Result<Self, String> {
            let exe = env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
            let mut child = Command::new(exe)
                .arg("--receiver")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
                .map_err(|e| format!("failed to spawn receiver: {e}"))?;

            let stdin = child.stdin.take().ok_or("missing child stdin")?;
            let stdout = child.stdout.take().ok_or("missing child stdout")?;
            let (tx, rx) = mpsc::channel::<String>();

            thread::spawn(move || {
                let reader = BufReader::new(stdout);
                for line in reader.lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            });

            let deadline = Instant::now() + Duration::from_secs(6);
            let mut ready: Option<(u32, usize, usize)> = None;
            while Instant::now() < deadline {
                let rem = deadline.saturating_duration_since(Instant::now());
                match rx.recv_timeout(rem) {
                    Ok(line) if line.starts_with("READY ") => {
                        let mut parts = line["READY ".len()..].split_whitespace();
                        let pid = parts.next().and_then(|s| s.parse::<u32>().ok());
                        let hwnd = parts.next().and_then(|s| s.parse::<usize>().ok());
                        let edit_hwnd = parts.next().and_then(|s| s.parse::<usize>().ok());
                        if let (Some(pid), Some(hwnd), Some(edit_hwnd)) = (pid, hwnd, edit_hwnd) {
                            ready = Some((pid, hwnd, edit_hwnd));
                        }
                        break;
                    }
                    Ok(line) if line.starts_with("FOCUS_FAILED") => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(format!(
                            "Windows refused to bring receiver window to front ({line})"
                        ));
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }

            let Some((pid, hwnd, edit_hwnd)) = ready else {
                let _ = child.kill();
                let _ = child.wait();
                return Err("receiver window did not become ready and focused within 6s".to_owned());
            };

            Ok(Self {
                child,
                stdin,
                lines_rx: rx,
                pid,
                hwnd,
                edit_hwnd,
            })
        }

        fn ensure_focused(&self) -> Result<(), String> {
            let fg_hwnd = unsafe { GetForegroundWindow() };
            if fg_hwnd.is_null() || (fg_hwnd as usize) != self.hwnd {
                return Err(format!(
                    "receiver window is not in front (expected hwnd={:#x}, actual={:#x})",
                    self.hwnd, fg_hwnd as usize
                ));
            }
            let mut fg_pid = 0u32;
            let fg_thread = unsafe { GetWindowThreadProcessId(fg_hwnd, &mut fg_pid) };
            if fg_pid != self.pid {
                return Err(format!(
                    "foreground window belongs to pid {fg_pid}, expected receiver pid {}",
                    self.pid
                ));
            }
            let mut gui: GUITHREADINFO = unsafe { zeroed() };
            gui.cbSize = size_of::<GUITHREADINFO>() as u32;
            if unsafe { GetGUIThreadInfo(fg_thread, &mut gui) } == 0
                || (gui.hwndFocus as usize) != self.edit_hwnd
            {
                return Err(format!(
                    "receiver EDIT control does not have focus (expected hwnd={:#x}, actual={:#x})",
                    self.edit_hwnd, gui.hwndFocus as usize
                ));
            }
            Ok(())
        }

        fn send_cmd(&mut self, cmd: &str) -> Result<(), String> {
            writeln!(self.stdin, "{cmd}").map_err(|e| format!("write to receiver failed: {e}"))?;
            self.stdin
                .flush()
                .map_err(|e| format!("flush to receiver failed: {e}"))
        }

        fn wait_line_prefix(&self, prefix: &str, timeout: Duration) -> Result<String, String> {
            let deadline = Instant::now() + timeout;
            while Instant::now() < deadline {
                let rem = deadline.saturating_duration_since(Instant::now());
                match self.lines_rx.recv_timeout(rem) {
                    Ok(line) if line.starts_with(prefix) => return Ok(line),
                    Ok(_) => {}
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err("receiver exited unexpectedly".to_owned());
                    }
                }
            }
            Err(format!("timed out waiting for '{prefix}'"))
        }

        fn wait_arrived(&self, timeout: Duration) -> Result<(u64, String), String> {
            let line = self.wait_line_prefix("ARRIVED ", timeout)?;
            let rest = &line["ARRIVED ".len()..];
            let (ts_raw, wire_text) = rest
                .split_once(' ')
                .ok_or_else(|| format!("malformed ARRIVED line: {line:?}"))?;
            let arrived_ns = ts_raw
                .parse::<u64>()
                .map_err(|err| format!("malformed ARRIVED timestamp {ts_raw:?}: {err}"))?;
            let text = unescape_wire_text(wire_text)?;
            Ok((arrived_ns, text))
        }

        fn read_text(&mut self) -> Result<String, String> {
            self.send_cmd("READ")?;
            let line = self.wait_line_prefix("TEXT ", Duration::from_secs(2))?;
            unescape_wire_text(&line["TEXT ".len()..])
        }

        /// Writes `text` into the field and selects from `start` to `end`.
        fn put(&self, text: &str, start: usize, end: isize) {
            let edit = self.edit_hwnd as HWND;
            let text = to_wide(text);
            unsafe {
                SendMessageW(edit, WM_SETTEXT, 0, text.as_ptr() as isize);
                SendMessageW(edit, EM_SETSEL, start, end);
            }
        }

        fn clear(&mut self) -> Result<(), String> {
            self.send_cmd("CLEAR")?;
            self.wait_line_prefix("CLEARED", Duration::from_secs(2))?;
            Ok(())
        }
    }

    impl Drop for ReceiverHandle {
        fn drop(&mut self) {
            let _ = self.send_cmd("QUIT");
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if let Ok(Some(_)) = self.child.try_wait() {
                    return;
                }
                thread::sleep(Duration::from_millis(10));
            }
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    struct ReceiverState {
        edit_hwnd: HWND,
        clearing: bool,
    }

    thread_local! {
        static RECEIVER_STATE: RefCell<ReceiverState> = const {
            RefCell::new(ReceiverState {
                edit_hwnd: ptr::null_mut(),
                clearing: false,
            })
        };
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn read_edit_text(hwnd: HWND) -> String {
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }

    unsafe extern "system" fn receiver_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_COMMAND => {
                let code = ((wparam >> 16) & 0xFFFF) as u32;
                if code == EN_CHANGE {
                    RECEIVER_STATE.with(|cell| {
                        let state = cell.borrow();
                        if !state.edit_hwnd.is_null() && !state.clearing {
                            let text = read_edit_text(state.edit_hwnd);
                            if !text.is_empty()
                                && let Ok(ts) = qpc_now_ns()
                            {
                                let escaped = escape_wire_text(&text);
                                let mut out = io::stdout().lock();
                                let _ = writeln!(out, "ARRIVED {ts} {escaped}");
                                let _ = out.flush();
                            }
                        }
                    });
                }
                0
            }
            WM_CLEAR_TEXT => {
                RECEIVER_STATE.with(|cell| {
                    let mut state = cell.borrow_mut();
                    state.clearing = true;
                    if !state.edit_hwnd.is_null() {
                        let empty = [0u16; 1];
                        unsafe {
                            SetWindowTextW(state.edit_hwnd, empty.as_ptr());
                            SetFocus(state.edit_hwnd);
                        }
                    }
                    state.clearing = false;
                });
                let mut out = io::stdout().lock();
                let _ = writeln!(out, "CLEARED");
                let _ = out.flush();
                0
            }
            WM_READ_TEXT => {
                let text = RECEIVER_STATE.with(|cell| {
                    let state = cell.borrow();
                    if state.edit_hwnd.is_null() {
                        String::new()
                    } else {
                        read_edit_text(state.edit_hwnd)
                    }
                });
                let escaped = escape_wire_text(&text);
                let mut out = io::stdout().lock();
                let _ = writeln!(out, "TEXT {escaped}");
                let _ = out.flush();
                0
            }
            WM_MAKE_PASSWORD => {
                RECEIVER_STATE.with(|cell| {
                    let edit = cell.borrow().edit_hwnd;
                    unsafe {
                        let style = GetWindowLongW(edit, GWL_STYLE);
                        SetWindowLongW(edit, GWL_STYLE, style | ES_PASSWORD);
                    }
                });
                println!("PASSWORD_ON");
                0
            }
            WM_HANG => {
                println!("HANGING");
                thread::sleep(HANG);
                0
            }
            WM_CLOSE => {
                unsafe {
                    DestroyWindow(hwnd);
                }
                0
            }
            WM_DESTROY => {
                unsafe {
                    PostQuitMessage(0);
                }
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        }
    }

    fn run_receiver() -> ExitCode {
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let class_name = to_wide("OnsetPasteCheckWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(receiver_wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name.as_ptr(),
            ..unsafe { std::mem::zeroed() }
        };
        if unsafe { RegisterClassW(&wc) } == 0 {
            eprintln!("RegisterClassW failed");
            return ExitCode::FAILURE;
        }

        let title = to_wide("Onset Paste Check");
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                160,
                160,
                420,
                160,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            eprintln!("CreateWindowExW failed");
            return ExitCode::FAILURE;
        }

        let edit_class = to_wide("EDIT");
        let empty = [0u16; 1];
        let edit_hwnd = unsafe {
            CreateWindowExW(
                0,
                edit_class.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE | (ES_MULTILINE as u32) | (ES_AUTOVSCROLL as u32),
                12,
                12,
                380,
                96,
                hwnd,
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };
        if edit_hwnd.is_null() {
            eprintln!("CreateWindowExW(EDIT) failed");
            return ExitCode::FAILURE;
        }

        RECEIVER_STATE.with(|cell| {
            let mut state = cell.borrow_mut();
            state.edit_hwnd = edit_hwnd;
            state.clearing = false;
        });

        unsafe {
            ShowWindow(hwnd, SW_SHOW);
        }

        let mut msg: MSG = unsafe { std::mem::zeroed() };
        let focus_deadline = Instant::now() + Duration::from_millis(500);
        let mut focused = false;
        while Instant::now() < focus_deadline {
            let fg_ok = unsafe { SetForegroundWindow(hwnd) } != 0;
            if fg_ok {
                unsafe {
                    SetFocus(edit_hwnd);
                }
            }
            while unsafe { PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if unsafe { GetForegroundWindow() } == hwnd && unsafe { GetFocus() } == edit_hwnd {
                focused = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }

        if !focused {
            let mut out = io::stdout().lock();
            let _ = writeln!(out, "FOCUS_FAILED");
            let _ = out.flush();
            unsafe {
                DestroyWindow(hwnd);
            }
            return ExitCode::FAILURE;
        }

        let hwnd_bits = hwnd as usize;
        thread::spawn(move || {
            let stdin = io::stdin();
            for line in stdin.lock().lines().map_while(Result::ok) {
                let target = hwnd_bits as HWND;
                match line.trim() {
                    "CLEAR" => unsafe {
                        PostMessageW(target, WM_CLEAR_TEXT, 0, 0);
                    },
                    "READ" => unsafe {
                        PostMessageW(target, WM_READ_TEXT, 0, 0);
                    },
                    "PASSWORD" => unsafe {
                        PostMessageW(target, WM_MAKE_PASSWORD, 0, 0);
                    },
                    "HANG" => unsafe {
                        PostMessageW(target, WM_HANG, 0, 0);
                    },
                    "QUIT" => {
                        unsafe {
                            PostMessageW(target, WM_CLOSE, 0, 0);
                        }
                        break;
                    }
                    _ => {}
                }
            }
            unsafe {
                PostMessageW(hwnd_bits as HWND, WM_CLOSE, 0, 0);
            }
        });

        {
            let mut out = io::stdout().lock();
            let _ = writeln!(
                out,
                "READY {} {} {}",
                std::process::id(),
                hwnd as usize,
                edit_hwnd as usize
            );
            let _ = out.flush();
        }

        while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        ExitCode::SUCCESS
    }
}
