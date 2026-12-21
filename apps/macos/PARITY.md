# Onset for macOS

## Native render coverage

Follow [SHELL.md](SHELL.md) to generate the screen captures under `apps/macos/.audit/scenarios-v4`. The renderer uses the app’s SwiftUI views and AppKit recording bar. It captures an offscreen window in light and dark appearances at 1× in sRGB. macOS supplies the title bar, traffic lights, and panel shadow in a live window.

| Capture | What to check |
|---|---|
| `typical/menu` | The Pitch menu, shortcut, modes, model, microphone, and recent dictations share one background. Click a recent entry to copy its full text. |
| `worst/menu` | Long names and transcripts keep the beginning of the text. Times distinguish similar previews. Hover to read the full text. |
| `fresh/menu` and `microphone/menu` | First use asks for the microphone. A denial directs the user to System Settings. Pause is disabled until Onset can record. |
| `typical/pills` and `engine/error` | Both recording modes have Cancel, a waveform, a timer, and Stop. Processing and delivery each show one message. An error stays at the same height. Hover or use the accessibility label for the full message. |
| `typical/history` | Each day groups transcripts by time. Expand an entry to see its actions, recording duration, and measured delivery time when available. |
| `typical/general`, `compact-general`, `compact-privacy` and `compact-settings` | Settings uses the same neutral selection fill as the sidebar. At 824 × 564, check the sound switch, unload timer and both footers. |
| `fresh/setup-welcome` and `fresh/setup-access` | The welcome screen offers both delivery choices. The next screen aligns the two permission icons and gives one instruction for the current permission. |
| `downloading`, `failed`, and `rejected` | Check download progress, retry controls, and the provider’s error message. |

The windows use warm charcoal and off-white. The muted violet marks primary actions and active recording. A high-contrast neutral outline marks keyboard focus. Disabled controls fade. The shortcut cap uses monospaced system type. Pitch and the status templates come from the two SVG masters in `Artwork`.

## Data behind the captures

The Rust catalog and default settings feed the renderer. The scenario stores provide example records and simulated permissions, downloads, and provider responses. The stress case includes mixed scripts, emoji, and 1,000 entries.

The optional WAV fixture supplies measured levels, a transcript, duration, and delivery timing. The recording bar draws round strokes from the last 1.2 seconds of RMS levels. Silence produces short marks. With no measurements, the bar says **Listening…** and History omits the waveform. The app keeps levels only for the latest matching history ID in memory.

A successful paste names the app when the engine supplies a nonsecure destination. An unknown destination shows **Text inserted**. Clipboard delivery shows **Copied to clipboard**. The insertion example uses a named scenario record. The WAV check verifies clipboard delivery only.

## Device checks

The demo exercises local keyboard events and the setup flow. The focus check uses a second app with a real text editor. Neither check establishes that a global shortcut or insertion works in another app. Use an unlocked Mac with a microphone, Accessibility permission, and VoiceOver for those checks.
