<!-- Generated from docs/parity.toml. Do not edit directly; edit docs/parity.toml and run `make parity-gen`. -->

# Onset: Mac and Windows, feature by feature

One row per thing a user can see or do. Each side says how far it is and how that was checked.

## How to read it

- **done**: built and checked the way the row says.
- **partial**: some of it works. The row says what is missing.
- **not started**: no code for it on that side.
- **shared**: the code is the same Rust on both sides, so the row only lists what the platform adds.
- **not applicable**: not relevant on that platform.

"Under Wine" means the Windows programs ran under Wine in a Linux VM (`make check-windows-wine`). Wine is not Windows. **Nothing in the Windows column has run on a real Windows machine yet.** No real key press, no real microphone, no real paste into a real app. A row moves to "on Windows" only after that.

## How to keep it true

- A commit that changes what a user sees or does updates its row in `docs/parity.toml` and regenerates `docs/PARITY.md` (`make parity-gen`) in the same commit.
- A feature that lands on one side only gets its row at once, with the other side as "not started".
- Every merge into `main` runs `make gate`. The gate checks both sides.
- The Mac column was first filled in from the code on `main` at `4f47e08` by the Windows session. The Mac session corrects it.

## Dictation

| Feature | Mac | Checked how (Mac) | Windows | Checked how (Windows) |
|---|---|---|---|---|
| Hold the key, speak, release, text arrives | done | Live dictation check (`apps/macos/Checks/Dictation.swift`), with a WAV file and no key press. Real use: unchecked | partial: works under Wine with a simulated key and audio from a file | Wine step 6c: simulated Right Ctrl, WAV audio, exact transcript in a test text box |
| Default shortcut | done: Right Option by default (`HotkeyBinding::default`, `crates/inflect-core/src/settings.rs`). The owner's MacBook is set to Right Command | Unit test of the default in `settings.rs` | partial: Right Ctrl. Ctrl+Win to be judged on a real keyboard | Listener tests run as Windows programs under Wine; probe in Wine step 6b |
| Double tap to lock, press again to stop | done | Key logic tests (`inflect-platform/tests/hotkey_state.rs`) and engine tests (`engine_runtime.rs`). The Mac listener: unchecked | partial: shared key logic plus the Windows listener, no end-to-end run | Unit tests, also run under Wine |
| Esc cancels | done | Key logic tests (`hotkey_state.rs`). The Mac listener: unchecked | partial: same as above | Unit tests, also run under Wine |
| Record your own shortcut | done | Walkthrough check (`apps/macos/Checks/Walkthrough.swift`) | partial: the binding is validated and stored, set with `inflect config`. No screen | Unit tests |
| Microphone capture | done | unchecked | partial: capture code builds for Windows and has never heard a microphone | Not checked. Wine runs feed a WAV file |
| Microphone closes when the dictation ends | done (`ba8a4c5`) | Test in the audio crate (`inflect-audio`, `mic.rs`) | shared | The same audio crate test, run under Wine |
| Choose a microphone | done | unchecked | not started | |
| Speech to text on this machine | done | Benchmarks (`scripts/hillclimb`) and the live dictation check | partial: CPU only, needs AVX2 | Wine step 5 with the real model, and step 6c |
| Rewrite modes with the built-in language model | done | Benchmarks (`scripts/hillclimb`) | partial: the helper loads and answers under Wine. Not run through the app | Wine step 5 |
| Clean mode (filler, stutter and false-start removal) | done: default mode, rules only, shown in menu bar and Modes | Text rules tests (`inflect-text`), Behavior check (`apps/macos/Checks/Behavior.swift`), live dictation check | not started: to be confirmed by the Windows maintainers | |
| Raw mode (unlisted verbatim transcript) | done: unlisted since Casual replaced it; selectable via `inflect config set mode raw` and `--mode raw` | CLI tests (`crates/inflect-cli/tests/cli_e2e.rs`) and engine tests | not started: to be confirmed by the Windows maintainers | |
| App styles: the app the words go to picks Professional (mail), Casual (messages, team chat) or Prompt (terminals, code editors, AI assistants). On by default | done: Settings > General has the switch, each rule's style and switch, and Add an app. The mode bar also offers Prompt. The recording bar names the applied style after delivery | Engine tests (`engine_runtime.rs`): a rule picks the style, one event per dictation, History keeps it, the rewrite ahead and the priming use it, Raw wins, off is main's path, a password field switches rules off and reaches no model, a late look leaves the selected mode, the style gives way at the paste when the words go to another app, a rule's style never reaches a provider that is not the local kind. Rule table against 90 contexts (`fixtures/styles/routing.tsv`) and the review's 38 (`fixtures/styles/review/routing.tsv`). Style sets through the real model (`scripts/styles/score.sh`). Behavior checks cover the four mode buttons and style confirmation. With T3 Code in front, a WAV dictation chose Prompt and delivered a three-item list to a private clipboard. Insertion into T3 Code remains unchecked | partial: the shared engine and rule table, with Windows app ids, exe names and browser titles. No settings screen: `inflect config set app_styles.enabled false` turns it off, and rules are edited in the settings file | Windows-shaped contexts built with `build_app_context` drive the table (`inflect-platform/tests/windows_app_styles.rs`). Not run under Wine |
| Cancel a rewrite in progress | done (`daee6d1`) | Tests in `inflect-llm` and `inflect-engine` | done under Wine. A cancel that arrives while a request is still being written gives the helper 100 ms to take it, then ends the helper | Cancel tests run as Windows programs under Wine, five of them against the real helper and model |
| Rewrite with a cloud provider and an API key | done | Wire tests (`inflect-llm/tests/*_wire.rs`) | partial: keys go to Windows Credential Manager. No screen to enter one | Unit tests |
| App-aware formatting | partial: in progress | | not started. The focused app is known: executable name, app name, window title | Unit tests on the lookup |
| Smart formatting: spoken lists, numbers, quotes and spelled-out words written as meant | done, off by default. A "Smart formatting" switch in Settings | unchecked | partial: the shared engine does it. Set with `inflect config set smart_formatting true`. No screen | Shared tests, also run as Windows programs under Wine. Not run through the app |
| Vocabulary and "Fix a word" | done | Live and walkthrough checks (word editor) and the live dictation check. "Fix a word": unchecked | partial: `inflect vocab` works. No screen, no correction prompt | Wine step 2 |

## Delivering the text

| Feature | Mac | Checked how (Mac) | Windows | Checked how (Windows) |
|---|---|---|---|---|
| Paste at the cursor | done | unchecked. The focus check keeps focus in another app; it does not paste | partial: pastes into test windows under Wine | Wine steps 6a and 6c. No real app yet |
| Put the old clipboard back | done | Clipboard check (`apps/macos/Checks/Clipboard.swift`) | done under Wine | Unit tests and Wine step 6a |
| Copy only, when pasting is off or fails | done | Live dictation check (copy only) and engine tests (`engine_runtime.rs`) | done under Wine | Unit tests. The copy retries for one second if another program holds the clipboard |
| Refuse to paste into a password field | done | Engine tests with a faked secure field (`engine_runtime.rs`). The macOS detection: unchecked | partial: classic password boxes only. Browsers and modern apps need UI Automation | Unit tests |
| Refuse a target that cannot take text | partial: no general guard | | partial: the taskbar is refused. Elevated windows get a copy instead. The desktop is not handled | Unit tests. Class names not confirmed on Windows 11 |
| Keep every dictation in History, delivered or not | done: delivered, not pasted, refused for a password field, and cancelled (a cancelled dictation is transcribed afterwards). No limit by default. Every Onset process on the machine shares one History | Engine tests (`inflect-engine/tests/stores.rs`, `engine_runtime.rs`), two-process tests (`history_processes.rs`), the live dictation check (History data) and the behavior check | partial: the shared engine keeps History in `%LOCALAPPDATA%\Onset\history.jsonl`. The tray menu shows the two newest entries. No History window | The engine and its tests type-check for Windows (`make check-windows`). Under Wine, step 6c reads the two newest back through the tray menu after Onset.exe saves them, and one another process appended. The engine's own History tests have not run under Wine |
| History retention window (`history.retention_days`) | done: Settings > Privacy & storage > Keep dictations for (Don’t save, 1/7/30/90 days, Forever) | Engine store tests (`inflect-engine/tests/stores.rs`) and Settings coverage check (`apps/macos/Checks/Behavior.swift`) | not started: to be confirmed by the Windows maintainers | |

## What you see

| Feature | Mac | Checked how (Mac) | Windows | Checked how (Windows) |
|---|---|---|---|---|
| Recording bar | done: under the notch, waveform, timer, Cancel, Stop | Behavior check (`apps/macos/Checks/Behavior.swift`) | partial: waveform, timer, Stop. No Cancel button. Look not yet approved by the user | Rendered on the Mac. Shown and hidden under Wine (step 6c) |
| Live words in the bar | done, off by default: the "Live words keep up while you talk" switch in Settings > General. On, the words appear while the user speaks, about every 400 ms, and the bar shows the whole take on two lines. A preview decodes at most 1.25 s, so a release in the middle of speech waits 5 to 16 ms more for one at the median, and 12 to 46 ms more in the slowest tenth (46 to 142 ms when previews decoded all the pending speech). Off, the words appear at pauses and a release waits nothing more. With Parakeet and a vocabulary they appear at pauses, with Whisper only at release | Live dictation check (every live text must reach the visible bar), behavior check, engine test that only the setting and a bar that shows live words ask for previews, tests with the real model (`crates/inflect-stt/tests/live_preview.rs`), live text beside interrupted passes (`proxy_failures.rs`). Settings row rendered in the typical scenario | partial: the Windows bar shows only the waveform, timer and Stop. Its observer does not say it shows live words (`EngineObserver::shows_live_text`), so the shared engine asks the helper for no previews even with `live_words` on, and the words decoded at pauses reach an empty `on_partial_text` in `apps/windows/src/observer.rs` | Shared engine tests on the Mac. Windows lint (`make check-windows`). Never shown on a Windows bar |
| Wider two-line bar | done (`810692a`) | Behavior check | not started | |
| Menu bar popup: shortcut, modes, model, microphone, recent dictations | done | Behavior check (menu placement; recent dictations hide words from a password field and label cancelled ones). The rest of its contents: unchecked | partial: a tray icon with Stop, Pause or Resume, Start Onset when I sign in, Open log folder, Quit, and the two newest dictations with their status ("Not pasted", "Cancelled") and time. Choosing one copies its words. One kept from a password field shows "Kept from a password field" and the time, and is disabled. History off and an empty History each get a line saying so. No shortcut, mode, model or microphone items | Presenter, tray model and recent list tests (`recent.rs`, `recent_reader.rs`, `tray_model.rs`). Wine step 6c opens the menu by posting the tray icon's callback and chooses items with keys posted to the menu. With a real dictation and a different one another process appended to History, each place copies its own exact words. A dictation kept from a password field, appended next, is listed first, disabled, and copies nothing. Another process cannot read a menu's text under Wine, so the item text is checked in the pictures `06c-tray-menu.png` and `06c-tray-menu-sensitive.png` only. Wine has no real tray, so the icon and a real click on it are unseen. The status labels, History off, an empty History and the disabled items during a dictation: tests only |
| Pause and resume dictation | done | unchecked | done under Wine | Presenter tests |
| History window | done | Live dictation check (History data). Behavior check: paging, a dictation saved while a row is open, deleting a search hit, pictures of the page. The open window: unchecked | not started | |
| Settings window | done | unchecked | not started. `inflect config` only | Wine step 2 |
| First-run setup and permissions | done | Walkthrough check | partial: microphone consent is read. No setup screen | Wine step 4 |
| Download and manage models | done | Live check (`apps/macos/Checks/Live.swift`, catalog) | partial: `inflect models` only | Wine step 1 |
| Manage modes | done | Live check (custom mode) | partial: `inflect modes` only | |
| Sounds at start and stop | partial: the switch is saved, but nothing plays | | not started | |
| Error and notice messages | done | unchecked | partial: shown in the bar. Shortcut failure and second-launch hint covered | Presenter tests |

## Running the app

| Feature | Mac | Checked how (Mac) | Windows | Checked how (Windows) |
|---|---|---|---|---|
| Install | done: a locally signed app from `apps/macos/build.sh` | unchecked | done under Wine: a per-user setup program from `make windows-installer`, no administrator prompt. It closes a running Onset before an upgrade or uninstall, and keeps settings, history and models unless asked to remove them. `Onset.exe` carries the Onset icon and its version information | Wine step 6d: silent and interactive install, upgrade over a running Onset, uninstall with and without `/PURGE`, and the icon and version strings read from the installed `Onset.exe`. How the Start menu, the Apps list, Explorer, the taskbar and Task Manager show it: unchecked |
| Signed | partial: locally signed: ad hoc unless `CODESIGN_IDENTITY` names an identity. No Developer ID, not notarized (`apps/macos/SHELL.md`) | unchecked | not started. The setup program and the programs are unsigned. Needs a certificate | Not checked. Wine has no SmartScreen, so its warning for an unsigned setup is unseen |
| Stable and Nightly update channels | done: shared Rust core (`inflect-update`) checks Ed25519-signed manifests from GitHub Releases, verifies exact size and SHA-256, and downloads in the background. Settings > General > Updates switches Stable and Nightly, toggles automatic checks, and runs manual checks. Popover and Settings show Update ready with Restart to update | Offline core tests (16 unit tests + signing tool CLI test); two signed dry-run builds via `scripts/release.sh`; real end-to-end Mac upgrade (bundle swap, `CFBundleVersion` and `CDHash` change, rollback copy, relaunch) and 4 refusals (other key, changed zip byte, ad-hoc app, older build); `Behavior.swift` checks for Settings rows, engine round-trip, popover notice, and dictation deferral. Live GitHub Releases upload and notarization: unchecked | partial: core only: `inflect-update` core, `updates.channel` and `updates.auto_check` settings (schema 6), `inflect config` support, and `windows-x64` manifest asset entry from `scripts/release.sh`. No Windows UI or apply wiring yet | `make check-windows` lint clean; `scripts/release.sh` dry-run builds `Onset-Setup-<version>.exe` and adds `windows-x64` to the signed manifest |
| Launch at login | done | unchecked | partial: setup's "Start Onset when I sign in", on by default, writes the `Run` value. The tray menu has the same item with a check mark. It reads the value each time the menu opens, writes or deletes it, and shows unchecked when Windows has Onset turned off in Startup apps, a switch it reads and never writes | Wine step 6d reads setup's value back. Model and presenter tests for what the item shows and does. A test run as a Windows program under Wine writes, reads back and deletes a value of its own with the real calls. The item itself is unseen under Wine. That Windows starts Onset at sign-in, and the format of the Startup apps switch: unchecked |
| Starting it twice | done: handled by macOS | unchecked | done under Wine: the second launch shows a hint and exits | Wine step 6c and tests |
| Quit stops the helpers | done | unchecked | done under Wine | Wine step 6c |
| Unload speech model when idle (`warm.unload_after_idle_secs`) | done: Settings > Privacy & storage > Memory (Keep loaded or unload after 1/5/10/30 minutes) | Engine idle-unload tests (`engine_runtime.rs`) and Settings coverage check (`apps/macos/Checks/Behavior.swift`) | not started: to be confirmed by the Windows maintainers | |
| Logs and `doctor` | done | Diagnostics check (`apps/macos/Checks/diagnostics.sh`) | done under Wine | Wine step 1 |
| GPU speed-up for the models | done | Benchmarks | not started. CPU only | |
| Time from release to text | partial: unchecked: the draft said 1 to 22 ms. The live check measures from the release of the WAV to the clipboard; arrival in an editor is not measured | Live dictation check (`apps/macos/Checks/Dictation.swift`) | not started: not measured. Wine timings say nothing about Windows | |
| Cost while idle | partial: unchecked: the draft said 2 ms of CPU in 31 s, 12 MiB | Idle check (`apps/macos/Checks/idle.sh`) | not started: not measured | |
