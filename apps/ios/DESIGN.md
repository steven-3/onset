# Onset for iPhone: build spec

Winner: **native** ("One bar, everywhere"), rebuilt around one idea, "the button becomes the bar". Grafts: the mark that turns into the waveform (signature); violet across the bar while the microphone is open, Undo as its own piece, hold to talk, recovery states and in-place mode choice (talkfirst).

- The drawings ("the board") were an HTML mock-up and are not in the repository. Nothing here has run on an iPhone. Section 16 lists what a device must settle.
- All sizes are points at 402 x 874. "Ours" means the extension's view; iOS draws the backdrop, the globe and about 75 pt below it.
- Values marked (measure) come from third-party measurements. Re-measure on iOS 27 before release.

## 1. Rules that hold everywhere

1. Violet (`accent`) means one thing: the control that opens the microphone, or the one step that gets you there. A bar that is violet from edge to edge means the microphone is open. When the microphone closes, the violet leaves first.
2. Never draw a waveform when nothing is recording. No dotted or dashed lines at any time.
3. The mode name is visible at rest and while listening, in both sizes.
4. One word per action: **Dictate** starts, **Stop** ends, **Cancel** (X) discards. X never means anything else during a dictation.
5. Nothing the user said is lost. Save to History before touching a text field. Delete only text we can prove we typed.
6. Glass is for the bar, Undo, the tab bar and floating buttons. Keys, cards, rows, words and buttons inside the bar are plain fills. Never glass on glass.
7. Keys that work look like they work. They are not dimmed while listening.
8. The keyboard never opens the app without a tap on a button that says so.
9. No em dashes in copy. Use `…` as one character and curly quotes and apostrophes.

## 2. Tokens

Use from `design/tokens.toml` as they are: `canvas`, `panel`, `inset`, `selection`, `divider`, `text`, `secondary`, `muted`, `control_edge`, `accent`, `on_accent`, `action_pressed`, `danger`, `motion.pressed_scale`, `motion.curve_*`, `motion.pointer_*`, `bar.waveform_step`, `bar.waveform_stroke_mac`, `duration_ms.processing_delay`.

Add these. Colour entries need optional `light_alpha` and `dark_alpha`, so extend `scripts/generate-tokens.py`; it also needs an iOS Swift output without AppKit.

```toml
[ios_colors]
key          = { light = 0xFFFFFF, dark = 0xFFFFFF, light_alpha = 0.80, dark_alpha = 0.164 } # (measure)
key_pressed  = { light = 0xFFFFFF, dark = 0xFFFFFF, light_alpha = 1.00, dark_alpha = 0.34 }
bar_control  = { light = 0x000000, dark = 0xFFFFFF, light_alpha = 0.07, dark_alpha = 0.13 }  # plain buttons in a resting bar
live_control = { light = 0xFCFAFF, dark = 0x272237, light_alpha = 0.17, dark_alpha = 0.13 }  # X on violet
live_quiet   = { light = 0xFCFAFF, dark = 0x272237, light_alpha = 0.86, dark_alpha = 0.80 }  # mode name on violet
card_button  = { light = 0xE1DFD9, dark = 0x454340 }

[ios]
key_width = 32.8        # at 402 wide; formula in section 3
key_height = 43.0
key_gap = 6.7
row_gap = 11.0
key_margin = 6.8
key_radius = 7.0
compact_height = 163.0  # ours; 238 with the iOS area
full_height = 260.0     # ours; 335 with the iOS area, the same as Apple's
bar_compact = 48.0
bar_full = 42.0
bar_tall = 76.0
bar_control_compact = 40.0
bar_control_full = 34.0
undo_gap = 8.0
card_radius = 26.0
app_bar = 62.0
app_margin = 21.0
stop_glyph = 14.0
stop_glyph_radius = 4.0

[ios_duration_ms]
flood = 380
morph_open = 300
morph_close = 280
drain = 240
split = 400
size = 420
confirmation = 1500
undo = 8000
hold_threshold = 250
slow_start = 500
no_speech = 8000
reduced = 140
```

Checked contrast: `on_accent` on `accent` is 7.7:1 dark and 6.5:1 light. `muted` on `panel` is 6.7:1 dark and 6.0:1 light. `accent` against the keyboard (approximate backdrop) is 8.2:1 dark and 4.9:1 light.

In the keyboard use system colours for text: `label`, `secondaryLabel`, `separator`. In the app use Onset's tokens.

Font: system font only (`.system`), tracking left to the system.

## 3. Keyboard geometry

Root view: clear, `UIInputView(inputViewStyle: .keyboard)`, `allowsSelfSizing = true`, one height constraint. Do not paint a background or round corners. Set `hasDictationKey = true` in `init`. Show our own globe (long-press list through `handleInputModeList(from:with:)`) only when `needsInputModeSwitchKey` is true at layout time; it then takes the place left of space.

For any width `W`: `key_width = (W - 2 x 6.8 - 9 x 6.7) / 10`. Everything below follows from it. Sizes are never hard-coded to 402.

### Rows, measured from the top of our view

| | Compact (164) | Full (265) |
|---|---|---|
| Bar | y 4, 388.4 x 48, radius 24 | y 3, 388.4 x 42, radius 21 |
| Row 1 | y 63: `123` `.` `,` `?` `!` `’` delete | y 56: q to p |
| Row 2 | y 117: `ABC` space return | y 110: a to l, inset half a key |
| Row 3 | none | y 164: shift, z to m, delete |
| Row 4 | none | y 218: `123`, Compact key, space, return |
| Below | 4 empty | 4 empty |

- The bar's sides line up with the outer keys (6.8 in). It stands 11 above the first row, as far as the rows are apart, and 4 from the top in Compact, 3 in Full.
- Widths: `123`, `#+=`, shift, delete and the Compact key are 44.8. `ABC` in Compact is 92. Return is 92. The five punctuation keys are 48.6. Space takes the rest.
- Key text: letters 24 regular, punctuation 23, function keys 17, `space` 16 in `secondaryLabel`. Keys do not scale with Dynamic Type.
- Fill `key` for every key, no shadow, pressed `key_pressed`.
- Mostly iOS adds 17 pt above our view, and sometimes not, even for the same field. We cannot detect it, and iOS cuts off what is drawn into it. So our own gap above the bar is small and the one below it is large: 21 over 11 with the strip, 4 over 11 without (Compact).

### Changing size

| Trigger | Result |
|---|---|
| `ABC` in Compact | Full, letters |
| `123` in Compact | Full height, numbers layer. Its third row is Compact's punctuation row in the same place |
| Compact key in Full (`rectangle.compress.vertical`, label "Compact keyboard") | Compact |
| Hold the Compact key 500 ms | System keyboard list, so Emoji is one tap away |
| Drag the bar up or down, not starting on Dictate | Follows the finger, settles after 40 pt or a flick over 300 pt/s |

Remember the last size in the extension's own `UserDefaults`; it works without Full Access. First launch opens Compact.

Letters layer is standard QWERTY. Numbers: `1`-`0`; `- / : ; ( ) $ & @ ”`; `#+=` `. , ? ! ’` delete; `ABC`, Compact key, space, return. Symbols: as on Apple's keyboard. Return shows the host's return key label ("search", "send", "go") in 17, or the return symbol by default. If the host's return key type is a primary one, it stays grey: blue belongs to the host.

## 4. The bar at rest

Left to right, inside one glass capsule:

- **Mode button.** 4 from the left, height 40 (34 in Full). Three-shard mark 17.4 x 18, 9 gap, mode name 17 medium (16 in Full), chevrons 12 in `secondaryLabel`. Opens the mode panel.
- **Empty space.** Tapping it starts a hands-free dictation.
- **Dictate.** 4 from the right. 124 x 40, radius 20, fill `accent`, `on_accent` content: `mic.fill` 19 at 16 from its left, "Dictate" 17 semibold at 43. In Full 112 x 34, 16 pt.

Full while there is text to suggest from (`04-full-rest`):

- The mark goes. Mode name and chevrons stay, then a 1 x 20 `separator`.
- Three suggestions share the middle, 16 regular, centred, separators between them. The typed word in quotes comes first when autocorrect would change it. If a suggestion would get less than 68 pt (long mode names), show two.
- Dictate narrows to 56 x 34 with only the microphone. Never replace the microphone with the mark.
- Suggestions go when the field is empty or after 5 s without a key; the full Dictate button returns.

Touch areas (never drawn): the bar owns the whole strip from the top of our view to halfway between bar and first row: 57.5 high in Compact, 50.5 in Full. X and Stop get 56 wide in Compact and 52 in Full. Dictate reaches the screen edge. Nothing overlaps the top letter row, so O and P keep their full area.

### Mode panel (`st-modes-compact`, `st-modes-full`)

Replaces the keys, same keyboard height. Grid of 3 x 2, 8 between the bar and the cells, across and down, each cell 124 wide, 46 high in Compact and 100 in Full. Not in a scroll view: iOS blurs its top edge under the bar. Order: Clean, Casual, Professional, Prompt, Raw, Insert last. The chosen mode has `key_pressed` fill and a check. Compact shows names only, 17 medium. Full adds `mode_example` in 13 on 15, `secondaryLabel`, four lines at most.
Pick a mode, tap the mode button again, or start dictating to close. Choosing a mode while listening is allowed and applies to the whole dictation when it ends.
**Insert last** inserts the newest History text at the cursor. Hidden when History is off or empty, or without Full Access.

## 5. State machine of the bar

One enum, one owner (`BarModel`), one `transition(event)`. The microphone, the text writer and the view only report events. Every state below lists all that is on screen; keys are visible unless noted.

| State | On screen, left to right | Leaves when |
|---|---|---|
| `rest` | Mode, (suggestions), Dictate | Touch down on Dictate, or tap on empty bar: `opening`. Mode: `choosingMode` |
| `opening` | Violet bar. X, the mark stretching into three bars, mode name, Stop | First real audio buffer: `listening`. After 500 ms add "Starting…" beside the three bars. After 3 s or an error: `notice(cannotRecord)` or the matching notice |
| `listening(handsFree)` | Violet bar. X 40, waveform, mode name 15 medium, Stop 40 | Stop or tap on the waveform: `finishing`. X: `cancelled`. Any typing key: words kept, `rest`, then the key types. No word for 8 s: `notice(nothingHeard)`. 30 s of silence after words, or 5 minutes in all: `finishing`. Interruption: `finishing(interrupted)` |
| `listening(holding)` | Violet bar. "Slide to cancel" with chevron, waveform, dark circle with microphone under the finger | Lift: `finishing`. Finger 80 pt left: `cancelled`. From 20 pt the label follows at 0.6 of the finger's distance |
| `listening(inBar)` | Violet bar 76 high. X, a 7-bar meter with mode name, two lines of live words, Stop | As `handsFree` |
| `finishing` | Glass bar. Mark. After 150 ms also "Rewriting…" and **Keep as spoken** | Clean text ready: `inserted`. Keep as spoken: words stay, `rest`. Field changed: `notice(wordsSafe)`. Rewriter over 2 s or failing: use the rules-only text |
| `inserted` | **Undo** piece, 8 gap, bar with check, "Text inserted", Dictate | After 1.5 s: `undoable`. Touch on Dictate: `opening` |
| `undoable` | **Undo** piece, 8 gap, bar with mode and Dictate | Undo: exact spoken words return, `rest`. Any key, cursor move, field change or 8 s: `rest`. With VoiceOver 20 s |
| `cancelled` | **Restore** piece, bar with X, "Cancelled", Dictate; after 1.5 s mode replaces the message | Restore: spoken words return, `rest`. Any key or 8 s: `rest` |
| `choosingMode` | Bar as before, mode panel in place of the keys | Choice, second tap on mode, or start of a dictation |
| `notice(kind)` | Glass bar: icon, title, one line, one button (section 7) | Its button, its cause ending, or the first typing key |
| `fullAccessSteps` | X, "Turn on Full Access", **Open Settings**; three steps in place of the keys | X, or Full Access found on when the keyboard next appears |

Rules:

- **Tap and hold are one gesture.** Capture opens at touch down. Lift before 250 ms: hands-free. Later: lifting finishes.
- Starting from `inserted` or `undoable` closes the earlier Undo. Only the newest dictation can be undone.
- Shift, `123`, `ABC`, the Compact key and the mode button are not typing keys. They never end a dictation. The size can change while listening.
- A key pressed during a dictation inserts at once. The words stay as spoken. The cleaned text goes to History.
- If the host field is emptied while our words are in it, treat it as sent: stop, save, insert nothing.
- The keyboard being hidden or the app switching ends the recording, saves to History, and removes nothing. If the same document returns, show `notice(wordsSafe)`.
- If the page or process stops answering for 1 s, close the microphone, finish with the words we have.

### Sizes in the violet bar

X and Stop: 40 circles, 4 from the ends (34 in Full). X fill `live_control`, glyph 16. Stop fill `on_accent`, glyph a 14 square, radius 4, in `accent`. Waveform from 16 after X to 12 before the mode name. The mode name is right-aligned, 16 before Stop, `live_quiet`, 15 medium.

Tall bar: keyboard grows by 28 in Compact and 34 in Full. Bar 76 high, radius 26. X and Stop 40, 8 from the ends, centred. Text column from 60 to 60. Meter 13 high and mode name 13 medium on top; live words 17 medium on 21, two lines, newest at the bottom.

Undo piece: 98 x 48 (90 x 42 in Full), Restore 112 (102). `arrow.uturn.backward` 17, 6 gap, 17 medium.

If "Text inserted" does not fit (narrow phones, long translations), show the check alone (`ViewThatFits`).

## 6. Waveform and the mark

- Bars 3 wide, 5 pitch, round caps, colour `on_accent` on violet. Height `3 + (H - 3) x min(1, sqrt(3 x rms))`, with `H` 32 Compact, 28 Full, 40 in the app. The same formula as `Envelope.draw`.
- One new bar every 50 ms from a real level. Bars appear left to right after the first three, then scroll. Once scrolling, the oldest 48 pt fade out.
- Draw with one `Canvas` in a `TimelineView(.animation)` that is paused outside `opening` and `listening`.
- **Mark to waveform** is one `Shape` with `animatableData` `t`. Each shard has four points taken from `assets/icon.svg`: `(0,14)(8,4)(8,22)(0,14)`, `(12,10)(19,0)(19,22)(12,32)`, `(23,9)(31,12)(31,17)(23,27)`. At `t = 1` each collapses to a vertical line at x 1.5, 6.5, 11.5. A round-joined stroke grows from 0 to 3, which gives the round caps. The shape also moves from x 16 (14 in Full) to the waveform's left edge. `MarkShape` draws it.
- The slanted forms exist only in the mark and during this move. The live waveform always has round caps, as on Mac and Windows.

## 7. Notices

One layout: icon 22 in `secondaryLabel` at 15, title 15 semibold, line 13 `secondaryLabel`, button radius 20, 15 semibold, `accent` fill. One button at most.

| Kind | Cause | Title / line / button | Then |
|---|---|---|---|
| `needsFullAccess` | `hasFullAccess` false | Dictation needs Full Access / The keys work without it. / **Show How** | Shown when the keyboard opens, until the first key. After that the normal bar with a grey Dictate and `mic.slash`; tapping it brings the notice back. Never shown twice in one appearance unless asked |
| `fullAccessSteps` | Show How | Turn on Full Access / **Open Settings**. Steps: 1 Open Settings, then Apps, then Onset. 2 Tap Keyboards. 3 Turn on Allow Full Access | Steps are already on screen because iOS may refuse to open Settings from here |
| `micNotAsked` | Permission never asked | Onset needs the microphone / Allow it once in the app. / **Open Onset** | App opens on the microphone step |
| `micDenied` | Permission refused | Microphone is off / Turn it on for Onset in Settings. / **Open Settings** | |
| `cannotRecord` | In-place capture failed, no web view, Lockdown Mode or too little memory | The keyboard can’t record / Onset can listen instead. / **Open Onset** | Handoff, section 9.8. If the app has not opened after 1 s, the line becomes "Open the Onset app, then come back." |
| `micBusy` | Another app holds the microphone | Microphone is in use / Another app is using it. / **Dictate** | |
| `nothingHeard` | 8 s with no word, or all-zero samples | Nothing heard / Check the microphone, then try again. / **Dictate** | Microphone closed, nothing saved, field untouched |
| `languageMissing` | iOS has no speech files for the language yet | Your language isn’t ready / Get it once in the app. / **Open Onset** | The app shows the download |
| `wordsSafe` | Text around ours changed, or the field cannot be read back | Your words are safe / This text changed while you spoke. / **Insert** | Inserts the clean text at the cursor. Deletes nothing. Stays until used, a key, or 20 s. Also in History as "Not pasted" |

An interruption (call, Siri, alarm, route change) is not a notice: finish with the words so far, then show `inserted` with "Interrupted" and `phone.down` in place of "Text inserted". Without words, use `nothingHeard`.

Secure fields: iOS shows its own keyboard. Phone pads: iOS may do the same.

**Order when Dictate is touched:** live app session, then in-place capture, then `cannotRecord`. Load the capture page when the keyboard appears; open the microphone only on touch.

## 8. Live words in the field

1. At start keep `documentContextBeforeInput`, `documentContextAfterInput`, `selectedText`, `documentIdentifier`.
2. Go to `listening(inBar)` when text is selected, or the field is a one-time code, card number, or cannot be read. Insert once at the end. The same from the first word whose characters a backspace takes apart: Hindi, Thai, Tamil, Bengali and scripts like them. Never delete such a character.
3. Otherwise write partial words with `insertText`, changing only the tail that differs. Before each change check that the text before the cursor ends with exactly what we typed. Delete by grapheme.
4. On any mismatch stop writing, delete nothing, move the live words into the tall bar.
5. At the end save raw and clean text to History, check again, replace from the first difference in one turn of the run loop. If the check fails: `wordsSafe`. A field that shows only the end of our words is cleared from the end, one visible part after the other, and gets the text once the rest can be checked. If that stops half way, all the words count as not inserted. The text keeps a space from a word right behind it.
6. The field shows partial words in its own style. No underline, no animation.
7. Undo runs the same check with the clean text. If it fails, remove Undo instead of guessing.
8. Raw mode inserts the final words and skips "Rewriting…".

## 9. App

Ground `canvas`. Cards `panel`, radius 26, continuous corners, 16 from the screen edge, dividers `divider` 0.5 inset 16. No glass and no shadow on cards. Large titles 34 bold. Section labels 15 semibold `muted`.

**Navigation.** `TabView` with History, Notes, Modes, Vocabulary and Dictate as `Tab(role: .prominent)` (iOS 27), tinted `accent`, `mic.fill` 28, 62 round. On iOS 26 use the separate trailing slot of `Tab(role: .search)` with the microphone and intercept the selection. One bar at the bottom, never two: do not use `tabViewBottomAccessory`. `tabBarMinimizeBehavior(.onScrollDown)`. Lists scroll under the bar with a soft scroll edge effect, so no row is cut by it.

### 9.1 History (`07-history`)
Toolbar: search, settings, in one glass group. Sections Today, Yesterday, then dates.
The newest dictation is an open card: text 22 semibold on 28, then `9:41 · Clean · 0:08` 13 `muted`, then three plain buttons (36 high, 44 touch, radius 18, 15 medium, fill `card_button`): Copy, Original, Fix a word. "Original" swaps the text in place for the exact spoken words and becomes "Cleaned". Copy shows "Copied" with a check for 1.5 s.
Older rows: text 17 on 22, two lines, meta 13 `muted`, copy button 44 x 44. Tap opens the row as the newest card looks. Long press: Copy, Share, Original, Fix a word, Delete. Swipe left: Delete, with Undo in a bar for 8 s.
Undelivered: `tray.and.arrow.down` and **Not pasted** in 13 semibold `text` before the meta. Cancelled ones say "Cancelled". No red, no violet.
Do not show the name of the host app. iOS does not tell a keyboard which app it is in.
Search: "Search history", results replace the list, none: "No results for “kestrel”".
Empty: `clock` 44, "No dictations yet" 22 bold, "Your first dictation will appear here." 17 `muted`. History off: "History is off", "Onset won’t save new dictations.", button "Turn on History".

### 9.1b Notes
Dictate in the app makes a note, so Notes is where the talk screen's words live. There is no second button for it.
- **List.** Days as in History, newest first. A row is the first line, up to two lines, then the time and how the note goes on. Toolbar: search. Swipe left: Delete, with Undo. Long press: Copy, Share, Delete. Empty: `note.text`, "No notes yet", "Tap Dictate and talk. Your words stay here."
- **A note.** The system's text editor, the date as the title. Toolbar: Copy, Share, Delete. Dictate in the tab bar goes on at the end, on a new line. Dictate above the keyboard writes at the cursor. Both show 9.2, and Stop goes straight back into the note. A note left without a word is deleted.
- **Saved while talking.** The words as spoken are in the file four times a second, the clean text replaces them after Stop. Cancel takes them out, Restore puts them back.
- **One place.** A note is not in History too. The keyboard, the Action Button and "Try it" write to History, never to Notes.
- The screen after Stop (9.3) says **Open note** beside "Copied to clipboard". Adding to a note leaves the clipboard alone.
- The shortcut "New note" opens the app and listens.

### 9.2 Dictating (`08-dictating`)
The violet tab grows into the bar; the other tabs fade. Full screen on `canvas`.
Top left: mode button, glass, 44 high (native `Menu` with the five modes). Top right: time 17 medium `muted`, tabular digits.
Words: 32 semibold on 40, left aligned, 24 margins, growing upward from 120 above the bottom edge, fading out under the top buttons. Settled words `text`; words that may still change `muted`. Caret 3 x 34 `accent`.
Bar: 360 x 62, radius 31, 21 from the sides and bottom, violet: X 50, waveform 40 high, Stop 50. The mode is already at the top.
Silence, interruption and permission use the same words as section 7, shown in the bar.

### 9.3 After Stop (`08b-result`)
Clean text replaces the live words. It is already copied: check and "Copied to clipboard" 15 `muted` above the bar. Bottom: Original, Share (glass, 62 high), Dictate 62. Close at the top right. Dictate starts a new one. If writing to the clipboard fails, the line becomes a Copy button.

### 9.4 Modes (`09-modes`)
"You say", then the example sentence 24 semibold on 31 with the words this mode drops struck through in `muted`. "Onset writes", then a card with five rows: mode name 13 medium `muted`, result 17 medium from `mode_example`. Selected: `selection` fill and a check. Tap selects; the struck words update in 180 ms. Long press or the row's detail opens the mode: `mode_summary`, Try it, and Rewriting source for Professional and Prompt. Plus adds a custom mode: name and instructions, as on the Mac.

### 9.5 Vocabulary (`12-vocabulary`)
Toolbar: search, plus. Lead text 15 `muted`. Rows: word 17 medium, "Heard as …" 15 `muted`. Tap to edit in a sheet: Preferred spelling, Mishearing 1…, Add another mishearing, Delete word. Empty: `character.book.closed`, "Add your first word", "Add a name or phrase, then enter the ways Onset hears it. You can also fix a word in History.", button "Add word".

### 9.6 Settings (`13-settings`)
- **Keyboard** (On or Off): Turn on the keyboard (goes to setup), Size when it opens (Last used, Compact, Full), Auto-capitalization, Key clicks, Haptics, Swipe to type.
- **Microphone**: Stay ready after a dictation (Off, 5 minutes, 15 minutes, 1 hour; default 5 minutes). Help: "While it is ready, iOS shows the orange dot. Nothing is recorded until you tap Dictate." Another choice counts at once. The app listens through the iPhone's own microphone, also with a Bluetooth headset, so music keeps its quality.
- **Speech**: language, model state and size, "Rewrite with Apple Intelligence" where available, for Professional and Prompt.
- Smart formatting. Save history. Keep dictations for. Foot: "Your history is stored on this iPhone."
- **About Onset**: version, licences and model credits, privacy.
Labels and help come from `settings_schema.rs`; add an `Ios` platform and tag settings one by one. Hide the shortcut, paste, launch and update settings.

### 9.7 Setup
Five steps, progress as five 24 x 5 segments. Back is a glass circle. One violet button 354 x 52, 84 above the bottom, "Not now" below it.
1. **Welcome.** Mark, "Talk. Onset writes it.", "Your speech becomes text on this iPhone." Continue.
2. **Microphone.** "Onset needs to hear you". Allow Microphone, then the system question. Refused: "Microphone is off", Open Settings.
3. **Speech.** "Get the speech model", size from `size_label`. Download, progress with percent, Continue is available while it runs.
4. **Keyboard** (`10-setup`). Three rows drawn as in Settings, why Full Access is needed, what stays on the phone. Open Settings. The step completes itself when the keyboard first runs with Full Access and writes to the App Group. "Not now" ends setup: without the keyboard there is nothing to try.
5. **Try it.** A real text field with the Onset keyboard, "Tap Dictate and say something". After the first insert: "That’s it." Then practise hold, slide and Undo, each with a check. Done.

### 9.8 Handoff (`16-handoff`)
Opened by "Open Onset". Recording starts before the first frame finishes. "Listening." and "Swipe back to your app." 30 bold, "Keep talking. Your words will be there." 17 `muted`. Live words 28 semibold on 36. The bar 142 above the bottom. Below it a swipe cue on the bottom edge: a 40 thumb travels right over 1.2 s, rests 0.8 s, three times, then stays still at the right.
Back in the host app the keyboard opens in `listening(handsFree)` with the words so far. If iOS ends the session on the way, use `wordsSafe`.
Only the first keyboard that shows a handoff gets its words. Those of a dictation that a keyboard started, showed or stopped are never typed by another one, or into another field: they are in History. While the keyboard is behind the app the dictation goes on without it.

## 10. Beside Apple's keyboard (`11-island`, `11b-island-states`)

Start: Action Button, Control Center control or Shortcut, through one `AudioRecordingIntent` and `LiveActivityIntent`. If a cold start is refused, the app opens on section 9.2.
- **Collapsed:** mark 16 leading, timer trailing (`Text(timerInterval:)`, 15 semibold). About 30 and 44 pt beside the camera, so time and status icons stay clear. Minimal: the mark. Finishing: `ProgressView`. No waveform: updates are too slow to be true.
- **Expanded and Lock Screen:** mark, "Listening…", timer; last two lines of words 17 medium; Cancel 112 x 44, Stop 44 high in `accent` dark colours. Update the words once a second at most.
- Done: check, "Copied to clipboard", "Hold the text field, then tap Paste." for 4 s. If the background copy fails: "Tap to copy", which opens the result.

## 11. Glass

| Element | API |
|---|---|
| Keyboard bar | SwiftUI in one `UIHostingController`: `.glassEffect(.regular.interactive(), in: .capsule)`. `glassEffectID("bar", in: ns)` |
| Undo, Restore | Same glass, `glassEffectID("undo", in: ns)`, `glassEffectTransition(.matchedGeometry)` |
| Both | `GlassEffectContainer(spacing: 8)`. Do not pin the container's height; hide scroll edge effects |
| Violet fill | Not glass. A `Capsule().fill(accent)` under the content, clipped to the bar. Only its frame animates |
| Dictate, X, Stop, Keep as spoken | Plain fills, custom `ButtonStyle` with press scale |
| Keys, mode panel, steps | None. UIKit layers |
| Tab bar and Dictate tab | System `TabView`. `.tint(accent)` |
| In-app recording bar | `.glassEffect(.regular.tint(accent).interactive(), in: .capsule)`, `glassEffectID("talk")` |
| Toolbar buttons | System toolbar items, `ToolbarSpacer` between groups |
| Mode button while dictating; Original, Share | `.buttonStyle(.glass)` |
| Setup's main button | `.buttonStyle(.glassProminent)`, `.tint(accent)` |
| Live Activity | System material. Buttons plain |

Reduce Transparency or Increase Contrast: `inset` fill with a 1 pt `control_edge` border instead of glass (`st-solid`). If glass pushes the extension past 50 MB, use the same solid version for everyone in the keyboard.

## 12. Motion, touch, haptics

| Move | Spec |
|---|---|
| Dictate fills the bar | `.spring(duration: 0.38, bounce: 0.10)` on the fill's frame. Label fades in 130 ms, Stop fades in 130 ms, X scales from 0.6 |
| Mark to three bars | 300 ms, ease-out cubic, `t` 0 to 1. Then live bars take over |
| Stop | Fill drains to the right in 240 ms, curve 0.22 0.7 0.26 1, and fades in 180 ms. Bars fold into the mark in 280 ms. "Rewriting…" after 150 ms |
| Mark while rewriting | Shards take turns at 70% height, 900 ms per round, ease in-out |
| Undo splits off | `.spring(duration: 0.40, bounce: 0.14)`. Bar's left edge moves 106 (98 in Full). Message fades in after 90 ms |
| Size change | `.spring(duration: 0.42, bounce: 0.06)` on height. New rows rise 26 and fade in 150 ms. Lower rows crossfade in place. If the host does not follow in step, set the height at once and only fade the rows |
| Mode panel | Keys and panel crossfade in 150 ms |
| Tab to recording bar | 62 circle to 360 x 62, `.spring(duration: 0.42, bounce: 0.06)`. Words rise 24 and fade in |
| Clean text in the app | Crossfade 180 ms. No letter animation |
| Press | Scale 0.97, 120 ms, pointer curve. Keys: fill only, no scale |

Every move can be interrupted and continues from where it is. Recording never waits for an animation.

Haptics (need Full Access in the keyboard; none without it):

| Moment | Feedback |
|---|---|
| First real sound reaches us | impact medium, 0.8. Not on touch: the tap in the hand means "listening now" |
| Stop | impact light |
| Text inserted | notification success |
| Cancelled | impact soft, 0.5 |
| Slide reaches the cancel point | selection |
| Nothing heard, words not inserted | notification warning |
| Size change | impact soft, 0.4 |
| Keys | none by default. Clicks through `playInputClick()` and `UIInputViewAudioFeedback` |

**Keys.** One multi-touch surface with no gaps between areas. Popover on touch down, letter on lift, a second finger commits the first. Hold space 300 ms: cursor mode, letters fade, as on Apple's keyboard; space never starts a dictation. Hold delete: repeat after 400 ms, whole words after 2 s. Hold a letter: accents. Double space: full stop.

**Swipe typing** (`04b-swipe`). Starts when a finger moves over 12 pt from a letter key. Trail 7 wide, `accent`, fading to 15% at the tail and gone 180 ms after lift. The best three words show in the bar while swiping; the first is inserted on lift with a space. The other two stay to swap it; delete removes the whole word. A swipe that starts on a letter keeps the touch even over the bar. A touch that starts on the bar is never a swipe. Ship Full only with swipe typing working.

## 13. Accessibility

**VoiceOver order:** Undo or Restore, mode, suggestions, Dictate, then keys. While listening: Stop, mode, Cancel.

| Element | Label, value, hint |
|---|---|
| Mode | "Mode", value "Clean", hint "Opens the list of modes" |
| Dictate | "Dictate", hint "Starts listening. Double-tap and hold to talk while holding" |
| Dictate without Full Access | "Dictate, needs Full Access" |
| Stop | "Stop", value time spoken so far. Waveform is hidden |
| X | "Cancel", hint "Removes these words. You can restore them" |
| Keep as spoken | "Keep as spoken", hint "Skips rewriting" |
| Undo, Restore | "Undo cleanup", hint "Puts back your exact words"; "Restore words" |
| Compact key, ABC | "Compact keyboard"; "Letters, full keyboard" |
| Live words in the bar | "Live words", value read on focus only, never announced |
| Island Stop | "Stop and copy" |

- Two-finger double tap starts and stops.
- Say nothing aloud when the microphone opens: Onset would hear it. Use the haptic and, if on, the start sound before capture.
- After insertion announce "Text inserted", then the text. Notices are announced once and take focus. In the Undo state add custom actions Undo and Read text.
- Voice Control names equal the visible words. Switch Control: bar first, then rows.
- State is never colour alone: violet always comes with Stop and X.

**Dynamic Type.** App: every text style scales to AX5. Styles: 34 `largeTitle`, 32 and 30 `largeTitle`, 24 and 22 `title2`, 17 `body`, 15 `subheadline`, 13 `footnote`. At AX sizes card buttons stack full width, 56 high (`18-large-type`); meta wraps; two-line limits go. Live words stop growing at 53.
Keyboard: keys do not scale. Bar text follows up to `xxxLarge`: bar 60 high, keyboard 12 taller, Dictate 166 x 52 (`st-xl`). Above that it stays, and buttons show the large content viewer on a long press.

**Reduce Motion.** Every move is a 140 ms fade. The bar turns violet by fading. The waveform becomes 12 bars that change height in place ten times a second. The mark does not pulse; "Rewriting…" is enough. The swipe cue is still. Haptics stay.

**Bold Text, right to left.** Weights follow the system. The bar mirrors; the waveform, the mark and Stop do not.

## 14. Landscape and other sizes

Landscape (`17-landscape-*`): keys sit inside the safe area, 68 from each side on a 874 wide phone. Bar 36 high, 4 from the top, controls 30, text 15.
- **Full:** letters 27.3 high, row gap 8, column gap 6, text 20. Ours 181, about 209 in all.
- **Compact:** one row 32 high: ABC, 123, `. , ? ! ’`, space, delete, return. Ours 82, about 110 in all.
- Notices use one line: the title, then the button. The tall bar is 60 with two lines of 15.
- The app stays in portrait layout, with a 600 maximum text width.

Widths from 375 to 440: use the formula in section 3; the bar stretches, buttons do not. Below 390 the mode name in Full truncates at 64 while typing. iPad: the same extension, content centred, 620 wide at most. Not drawn.

## 15. Copy

In `copy.rs` already: Listening…, Rewriting…, Text inserted, Copied to clipboard, Not pasted, Cancelled, History is off, "Your first dictation will appear here.", No speech model, "Downloading speech model: 42%", mode names, `mode_summary`, `mode_example`.
Add to `copy.rs`, not to Swift: every other string in sections 4 to 10 and 13. Also "Starting…", "Interrupted", "Insert last", "Slide to cancel", "Keep as spoken", "Restore". Example names and messages on the board are invented and stay out of the product.
Change for iOS: strings that say "this Mac" or "this PC". `MIC_BUSY` and `MIC_NONE` stay for the app.
"Onset never sends what you type" is true only while no iOS mode uses an online provider. If one is added, change this line first.

SF Symbols: `mic.fill`, `mic.slash`, `xmark`, `checkmark`, `arrow.uturn.backward`, `chevron.up.chevron.down`, `chevron.left`, `delete.left`, `return`, `shift`, `shift.fill`, `capslock.fill`, `globe`, `rectangle.compress.vertical`, `clock`, `clock.fill`, `slider.horizontal.3`, `character.book.closed`, `doc.on.doc`, `arrow.left.arrow.right`, `pencil`, `magnifyingglass`, `gearshape`, `plus`, `square.and.arrow.up`, `tray.and.arrow.down`, `checkmark.shield`, `phone.down`, `waveform`, `keyboard`, `info.circle`. The mark is our own symbol. Icons on the board are stand-ins drawn by hand.

## 16. Settle on a device first

1. Does in-place capture work with the real speech model, inside the memory limit, on iOS 26 and 27? How long from touch to first sound? Over 300 ms, consider keeping the last start warm.
2. Glass in the extension: does it render, what does it cost, does the violet fill clip cleanly to the glass edge?
3. Key sizes, corner radius, backdrop and the 17 pt strip on iOS 27.
4. Height animation in Messages, Mail, Notes, Safari and WhatsApp. Use the instant change where it jumps.
5. Live words and replacement in the same five apps, with a long text.
6. Opening Settings and opening Onset from the keyboard, with and without Full Access, and App Review's view of both.
7. Action Button cold start, copying in the background, and the width iOS gives the collapsed Island.
8. The full violet bar in daily use. If it feels too loud at night, lower only its brightness; keep the full width.
9. `TabRole.prominent` on iOS 27 and the iOS 26 stand-in.
10. A headset that comes or goes while the app listens or stays ready: it goes on, and music in Bluetooth headphones keeps its quality.
