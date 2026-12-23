# Onset for macOS

## Native render coverage

Follow [SHELL.md](SHELL.md) to generate the screen captures under `apps/macos/.audit/scenarios-v4`. The renderer uses the app’s SwiftUI views and AppKit recording bar. It captures an offscreen window in light and dark appearances at 1× in sRGB. The pictures draw the window buttons. macOS supplies them, the title bar and the shadow in a live window.

| Capture | What to check |
|---|---|
| `typical/menu` | State and shortcut, modes, three recent dictations, microphone and model, then Open Onset, Settings and Quit. Click a recent entry to copy its full text. |
| `worst/menu` | Long names and transcripts keep the beginning of the text. Times distinguish similar previews. Hover to read the full text. |
| `fresh/menu` and `microphone/menu` | First use asks for the microphone. A denial directs the user to System Settings. Pause is hidden until Onset can record. |
| `typical/pills` and `engine/error` | Listening shows a small round badge with five bars of the waveform, and it grows into the words. Hands-free adds Cancel and Stop. Processing and delivery each show one message. An error stays at the same height and shows its first sentence. Hover or use the accessibility label for the full message. `--render-motion` draws every state and the steps between them. |
| `typical/history` | A card for each day. The open row has its actions. What you said adds the speech as heard, the recording duration, and the measured delivery time when available. |
| `typical/general`, `compact-general`, `compact-privacy` and `compact-settings` | Groups of rows in cards, with the three tabs beside the title. At 924 × 564, check the sound switch, unload timer and both footers. |
| `fresh/setup-welcome` and `fresh/setup-access` | The welcome screen offers both delivery choices. The next screen aligns the two permission icons and gives one instruction for the current permission. |
| `downloading`, `failed`, and `rejected` | Check download progress, retry controls, and the provider’s error message. |

[DESIGN.md](../../design/DESIGN.md) says how it should look, and `v3-components` and `v3-parts` among the snapshots show every control and part. Pitch and the status templates come from the two SVG masters in `Artwork`.

## Data behind the captures

The Rust catalog and default settings feed the renderer. The scenario stores provide example records and simulated permissions, downloads, and provider responses. The stress case includes mixed scripts, emoji, and 1,000 entries.

The optional WAV fixture supplies measured levels, a transcript, duration, and delivery timing. The pictures of the recording bar use an invented waveform. Silence is drawn as bars 4 points high.

A successful paste names the app when the engine supplies a nonsecure destination. An unknown destination shows **Text inserted**. Clipboard delivery shows **Copied to clipboard**. The insertion example uses a named scenario record. The WAV check verifies clipboard delivery only.

## Device checks

The demo exercises local keyboard events and the setup flow. The focus check uses a second app with a real text editor. Neither check establishes that a global shortcut or insertion works in another app. Use an unlocked Mac with a microphone, Accessibility permission, and VoiceOver for those checks.
