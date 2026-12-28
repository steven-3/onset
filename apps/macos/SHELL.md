# Run Onset on a Mac

Use an Apple silicon Mac with macOS 14 or newer, the workspace Rust toolchain, Xcode, XcodeGen, CMake and Python 3. These commands run at the repository root.

```sh
export PATH="$HOME/.cargo/bin:$PATH"
apps/macos/build.sh --release
open apps/macos/.build/Build/Products/Release/Onset.app
```

The Release build requires both model workers. Copy Onset.app to Applications on the target Mac before granting permissions. The script verifies a local signature. It does not notarize the app or sign it with Developer ID. Run `apps/macos/build.sh` for the optimized Local build at `apps/macos/.build/Build/Products/Local/Onset.app`. Local can build with a missing worker, but recognition requires `inflect-stt-worker` and local language models require `inflect-llm-worker`. The script also compiles `inflect-apple-worker` from `AppleModel/main.swift`, which asks Apple's on-device model for the Prompt mode. macOS 14 and 15 do not have that model, and Onset then uses the installed one. `onset-helper`, which follows T3 Code, needs [Blood](../../scripts/install-blood.sh). Local builds without it, Release stops.

The app has the engine in Blood, so every build needs [Blood](../../scripts/install-blood.sh). `ONSET_ENGINE=rust` in front of any command here, also of a check, takes the one in Rust, to compare the two. See "Step 7" in [docs/BLOOD.md](../../docs/BLOOD.md).

## Opening and quitting Onset

Opening Onset in Finder, Spotlight, or the Dock shows the workspace after setup. With Launch at login enabled, Onset starts without a window even if you launch it by hand. Click the Dock icon or use Command-Tab to open the workspace. While it is open the menu bar has the Onset, File, Edit, View, Window and Help menus. **Check for Updates…** in the Onset menu answers in a small pop-up. Closing it does not stop a download. Closing the window returns focus to the previous app and leaves the shortcut and menu bar item available. Press Command-Q or choose **Quit** in the Dock or the popover to stop Onset.

## First run

Choose **Paste at cursor** or **Clipboard only** on the first setup screen. Then allow the microphone when macOS asks for permission. To insert at the cursor, grant Accessibility. To copy only, use Input Monitoring if Accessibility is unavailable. Return to Onset after changing permissions. Choose a model and try the shortcut in the test field. In the popover, open the Onset menu to run setup again.

The bundle identifier is `app.onset.mac`. Settings, vocabulary, history and models default to `~/Library/Application Support/Onset`. Onset leaves previous installations alone. The new bundle can require new permission grants. An explicit `INFLECT_HOME` isolates data and skips setup persistence and login registration. `INFLECT_MODELS_DIR` overrides model storage independently.

Hold Right Option and speak, then release to insert. Double-tap for hands-free use. Click the square on the right of the recording bar to finish. Click the cross on the left or press Esc to cancel. Open the menu bar item to switch modes, choose a device, or copy recent text. Pause is available when Onset can record. Command-1 through Command-4 open the first four pages. Command-comma opens Settings. The sidebar shrinks to symbols in a window narrower than 1040 points and with View > Hide Sidebar. Smart formatting in Settings, on by default, writes spoken lists, numbers, quotes and spelled-out words the way they were meant. The recording bar shows the words as heard, so a list appears only in the inserted text. In History, point at a row and click the copy symbol that takes the place of the time, or click the row to open it. The open row has Copy, Fix a word and What you said, which shows the speech as heard. This works for cancelled dictations and ones marked Not pasted too. If a password field was focused, Recent hides the words and opens History. Choose Show hidden words to reveal them. Fix a word teaches a spelling without changing the saved transcript. More, or a right click on any row, provides deletion and Clear history. Correct a name after it was inserted and Onset learns the spelling. The recording bar says so and offers Undo.

The built-in provider picks a recommended installed model unless you select one. Models has one line per group on what it does, whether it is installed, and what happens without it. Connect a service there, then point at a mode in Modes and choose Edit to rewrite with it. Provider keys use the core’s secret store. Save changes before testing a connection. Remote rewrite modes send transcript text to the chosen provider. Speech recognition stays on this Mac.

**Play sounds when recording starts and stops** is on by default in Settings. A rising tone plays after the first microphone sample. A falling tone plays when you stop or cancel. Changes apply at the next sound, even during a recording. If the switch is on and Onset is silent, check the sound effects output, alert volume and interface sound effects in **System Settings > Sound**.

## Processes and artwork

Two processes run this executable. The resident process owns the menu bar item, the Rust handle, shortcuts, downloads, updates and the nonactivating AppKit recording bar. The first listening view is prepared offscreen. The prewarmed panel measures 544 × 64 points. The bar in it is 48 points high and as wide as what it shows. Once words come, short phrases use 352 × 48 points, then the bar widens, adds a second line, and keeps its size through recognition corrections. It narrows only when a popup leaves too little room beside it. It waits 150 ms before showing processing. The delivery confirmation lasts 900 ms, a message about trouble and a learned word 4 s. With Reduce Motion the bar changes size at once and its contents fade. The waveform has one round bar for each level the engine reports, 20 a second, and shows the newest 28. The bar and its time are drawn only when a level comes, so a hidden bar does no work. The levels stay in the resident process and are never stored.

The menu bar process registers two mono PCM files with macOS System Sound Services on a serial queue. Both peak at −11 dBFS. The 130 ms start sound rises from A5 to D6. Each note has a short attack and a quiet tail so the cue alone stays below the speech detector’s duration threshold. The 168 ms stop sound falls from A5 to D5. Run `python3 apps/macos/Resources/generate-recording-sounds.py` to regenerate both files.

The window process, started with `--panels`, owns the only Dock and Command-Tab entry, the menu bar menus, the workspace, setup, the popover and the note that "Fix a word" added a word. The two talk over private pipes. The bundle starts as an accessory, so the resident process never shows a Dock icon. macOS gives a menu bar only to the process with the Dock icon, which is why that process also has the window.

The Dock icon never moves between the processes. Moving it with `setActivationPolicy` makes the Dock shrink one icon and grow another for half a second, in either order. The window process therefore lives as long as the resident one. Until something opens it loads no settings, History or SwiftUI views. 60 seconds after the last surface closes it replaces itself with `execv`. That drops what the window left in memory and keeps the pid, the pipes and the Dock icon. If the window process crashes, the resident process starts another one, and after three crashes in a minute it takes the Dock icon itself.

macOS takes about 10 ms to tell one permission. The resident process asks for each once, off its main thread, and keeps the answer. The popover and the windows show what it knew, then ask again without waiting, also each time Onset comes to the front. A dictation asks for the microphone itself.

macOS ignores a request for focus from a process that Launch Services did not start. The window process asks Launch Services to open the app. The resident process then becomes active and yields to the window process.

Speech and language model workers start only when needed. `onset-helper` runs only while a T3 Code is connected under **Buddy**. The resident process owns it ([docs/HELPER.md](../../docs/HELPER.md)). It also reads the calendar and the reminders while they are on. `Agenda.swift` is the only file that touches EventKit. `Screenshot.swift` starts the `screencapture` of macOS when the user asks Onset for one. The demo, the checks and the pictures use the made-up `AgendaSample` and `ScreenshotSample`.

Onset uses the macOS system font. The Dock, menu, in-app and README artwork come from the two Pitch masters. To regenerate them on macOS with librsvg and iconutil, run

```sh
python3 apps/macos/Artwork/generate.py apps/macos/Artwork/pitch.svg apps/macos/Artwork/pitch-16.svg
```

## Isolated checks

Use a separate shell for these commands. The legacy model cache below is a read-only fixture for this checkout. Do not install or remove models from that cache. The final live check switches to a temporary folder before its download and deletion. The Rust CLI tests import and remove a model, so run them without the shared model override. A private pasteboard keeps the system clipboard untouched.

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export INFLECT_HOME="$(mktemp -d)"
export INFLECT_PASTEBOARD="app.onset.check.$(uuidgen)"
mkdir -p .audit
env -u INFLECT_MODELS_DIR make check
export INFLECT_MODELS_DIR="$HOME/Library/Application Support/Inflect/models"
apps/macos/Checks/behavior.sh
apps/macos/Checks/live.sh
apps/macos/Checks/idle.sh --live
apps/macos/build.sh --verify-demo --demo --setup --interrupt --keyboard
apps/macos/build.sh --verify-demo --demo --reopen
apps/macos/build.sh --verify-demo --demo --show --update refused
apps/macos/Checks/focus.sh
```

Run one build or timing check at a time. The live check requires installed speech and language models and Hugging Face access. It reads the Rust catalog, tests the local provider, enters a word through the real editor and checks persistence on relaunch. It also creates and deletes a mode, exercises cleanup and tests downloading a small GGUF in isolation. The demo simulates permissions, downloads, Option-Space and dictation. The walkthrough posts local clicks and keys. The behavior check captures sound requests without playing them. It checks the first audio level, stop, cancellation, disabled sounds, a failed start and a double-tap. The focus probe switches to Onset while it is still starting and expects the workspace. It checks that a separate editor keeps its caret during recording and regains it after Command-W. It checks that one process has the Dock icon and the menu bar throughout, waits 60 seconds for the window process to start over, and checks that the workspace stays closed. It also ends the window process by force, quits with one request, and simulates a login launch and activation as another app quits. With `--access` the app checks only the popover and the permissions, and shows no window.

The idle check samples `proc_pid_rusage` 31 times at one-second intervals. Each sample has a line for the resident process and one for the window process. Column four is physical footprint in bytes. Use `--live --show` to include a prior workspace launch and wait for the window process to start over. Use `--verify-demo --remain` to do the same after a whole demo walkthrough. Use `--live` immediately after a Local walkthrough build. For interactive examples, build with `--demo --show`, `--demo --setup --interrupt` or `--demo --record`. Quit each example before the next. The demo never uses the network for updates. `--update` chooses what a check finds: `current`, `offline`, `interrupted`, `refused` or `unwritable`.

### WAV dictation and latency

The fixtures directory must contain `manifest.json`, `dur_10s.wav` and `pause/pause_12s.wav`; the vocabulary case uses `fixtures/vocab-notesector.wav`. These checks use real workers, a private clipboard and isolated homes. Both build Release with walkthrough diagnostics. Finish with a normal build.

```sh
fixtures=/absolute/path/to/spikes/stt/fixtures
export INFLECT_CHECK_TAKE="$PWD/.audit/take.json"
apps/macos/Checks/dictation.sh "$fixtures"
apps/macos/Checks/latency.sh "$fixtures/dur_10s.wav"
apps/macos/build.sh --release
```

The dictation check pads temporary copies with silence, then calls end before EOF. It checks the visible glyph, recording and delivery bar, private clipboard contents and restoration, History, key-down to first sample, release to insertion, worker exit and that no window opened. Results faster than 150 ms can bypass the processing message. The glyph must still report processing. The check rejects more than 10 percent word edits and verifies NoteSector vocabulary. The optional take file records the latest fixture transcript, timing and RMS levels for rendering. It contains no audio.

The latency check measures 20 fresh processes. WindowServer reports the first visible, nontransparent 544 × 64 panel. `begin_ms` starts at the engine call. `pill_ms` starts at the recording callback. Five additional launches each open the menu twice. The results measure window visibility, excluding display scanout. See `apps/macos/.audit/latency.log` and `apps/macos/.audit/dictation.log`.

## Native renders

Use the environment above. To render without a recorded fixture, unset `INFLECT_CHECK_TAKE` first.

```sh
apps/macos/build.sh --render-scenarios .audit/scenarios-v4
apps/macos/build.sh --render-snapshots .audit/snapshots-v4
apps/macos/.build/Build/Products/Local/Onset.app/Contents/MacOS/Onset --contrast
apps/macos/build.sh
```

To see the desktop through the glass, pass a wallpaper file and the pages you want to capture. Each name is a scenario and a picture name separated by a slash. The renderer captures one window with the wallpaper inside it. It never captures another app. Commit your work before you run it.

```sh
if ! pgrep -f '[s]core.py|[i]nflect-(stt|llm)-worker'; then
    heavy sim apps/macos/.build/Build/Products/Local/Onset.app/Contents/MacOS/Onset \
        --render-scenarios .audit/glass --wallpaper "/System/Library/Desktop Pictures/Sonoma.heic" \
        --only typical/history,typical/general
fi
```

The build wrapper changes into `apps/macos`. The native renderer uses the Rust catalog and isolated settings with demo records. The optional take file supplies actual dictation measurements. No model download, permission request or provider secret is needed to render.

| Scenario | What to inspect |
|---|---|
| fresh | No permissions, models, history or words |
| typical | Installed models, populated lists, search, compact workspace, setup trial, listening, paused, clipboard-only and disabled history |
| worst | Mixed scripts, emoji, long selectors, a multi-modifier shortcut and 1,000 history entries |
| no-model | Access granted without a speech model |
| no-language-model | Professional without a language model: the offer in the menu and History, Models, its download and a failed one |
| downloading, failed | Progress, disk space recovery and retry |
| microphone, accessibility, input-monitoring | Each denied permission and its recovery instructions |
| rejected | Saved service with a rejected key |
| engine | Disconnected input with a short message and full error available on hover |

See [PARITY.md](PARITY.md) for the native screen checklist. If you have earlier native captures, compare matching files at their original size with ImageMagick 7. The snapshot filenames keep their original prefix for this script.

```sh
apps/macos/Checks/compare.sh /absolute/path/to/prior-snapshots apps/macos/.audit/snapshots-v4 apps/macos/.audit/comparison-v4
```

## On-device verification

On an unlocked Mac with a microphone, use the installed app to grant the real permissions and try both delivery choices. In Notes, verify one insertion at the original caret and restoration of the previous clipboard. Check Esc during recording, hands-free Stop and Cancel, device removal, and opening the permission pane. With speakers on, start speaking as you press the shortcut. Check that the first word is intact and the start tone adds no words. Verify the switch in both positions. Posted keys and fixture audio cannot establish those results.
