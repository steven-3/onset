# Onset for iPhone: build spec

`design/DESIGN.md` has the look and its rules, for all platforms. This file adds what only the iPhone needs: the geometry of the keyboard, the states of the bar, and facts about iOS. Where the two disagree, `design/DESIGN.md` is right.

- The drawings ("the board") were an HTML mock-up and are not in the repository. Nothing here has run on an iPhone, only in the simulator. Section 16 lists what a device must settle.
- All sizes are points at 402 x 874. "Ours" means the extension's view; iOS draws the backdrop, the globe and about 75 pt below it.
- The keys follow Apple’s keyboard. Their numbers were measured in the iOS 27.2 simulator on an iPhone 18 Pro.

## 1. Rules that hold everywhere

1. Dictate is the main button, in `action`, and the only one on a page with the tab bar. While the microphone is open the bar is the dark recording bar with the red dot. The dot goes with the microphone. Blue is for switches that are on, links and progress.
2. Bars move only while the microphone is open. Before and after they are still dots.
3. The mode name is visible at rest and while listening, in both sizes.
4. One word per action: **Dictate** starts, **Stop** ends, **Cancel** (X) discards. X never means anything else during a dictation.
5. Nothing the user said is lost. Save to History before touching a text field. Delete only text we can prove we typed.
6. Glass is for the resting bar, Undo, the tab bar and floating buttons. Keys, cards, rows, words, buttons inside a bar and the recording bar itself are plain fills. Never glass on glass.
7. Keys that work look like they work. They are not dimmed while listening.
8. The keyboard never opens the app without a tap on a button that says so.
9. No em dashes in copy. Use `…` as one character and curly quotes and apostrophes.

## 2. Tokens and shared parts

Values are in `design/tokens.toml`: the shared tables, and `[ios_colors]`, `[ios]` and `[ios_duration_ms]` for the iPhone alone. `make tokens` writes `Shared/Design/Tokens.generated.swift` and the app's accent colour, which is `accent`. A view names a role and never a value.

| Part | Where | For |
|---|---|---|
| `Palette` | `Shared/Design` | Colours by role |
| `Font.pageTitle`, `.liveWords`, `.words`, `.name`, `.button`, `.help` | `Shared/Design/TextRoles.swift` | Text roles, on the text styles of iOS. Labels in lists and navigation titles need none |
| `Moves`, `PressStyle` | `Shared/Design` | How things move, with Reduce Motion |
| `recordingBar()`, `RecordingWave`, `RecordingButtonLabel` | `Shared/Design` | The dark capsule, the dot with the waveform, X and Stop. Used by the keyboard, the app and the handoff |
| `CardList`, `CardTitle`, `Footnote`, `EmptyPage` | `App/Look` | The system's grouped list, section header, footer and `ContentUnavailableView`, in our colours |
| `TwoLines`, `ReadyLabel`, `SwipeDelete` | `App/Look/CardList.swift` | A name over a quiet line, a green check with words, Delete behind a swiped row |
| `.main`, `.mainInRow`, `.inRow`, `.quiet`, `.floating` | `App/Look/ButtonStyles.swift` | Button styles: the one main button of a page, a main and another button on a card or a bar, text only, a round one over the page |

What stands on the recording bar takes the dark colours, so `action` there is near-white in both appearances.

In the keyboard use system colours for text on keys and on the resting bar: `label`, `secondaryLabel`, `separator`. In the app use Onset's tokens.

Font: system font only, tracking left to the system. In the app every text has a text style. The bar of the keyboard has its own sizes, below.

## 3. Keyboard geometry

Root view: white at alpha 0.004, `UIInputView(inputViewStyle: .keyboard)`, `allowsSelfSizing = true`, one height constraint. iOS gives a keyboard no touch where all of it is fully clear, so with a clear root every tap between two keys is lost: a third of the letter area. Paint nothing anyone could see and do not round corners. Set `hasDictationKey = true` in `init`. Show our own globe (long-press list through `handleInputModeList(from:with:)`) only when `needsInputModeSwitchKey` is true at layout time; it then takes the place left of space.

The keys stand where Apple’s stand, to a third of a point, upright and lying down. `KeyRows` has the heights, `KeyLayout` the columns. For any width `W` the row is `W - 13 + 6` wide (upright: 6.5 at each side, gaps of 6). A letter has a tenth of it, shift and delete 13%, `123` and the emoji key 12.5% each, return 25%, space the rest, each less the gap. Edges snap to whole pixels. Sizes are never hard-coded to 402.

### Rows, measured from the bottom of our view

| | Compact (160) | Full (274) |
|---|---|---|
| Bar | 4 from the top, 389 x 48, radius 24 | 8 from the top, 389 x 42, radius 21 |
| Row 1 | none | key tops at 205: q to p |
| Row 2 | none | 151: a to l, inset half a key |
| Row 3 | 97: `123` `.` `,` `?` `!` `’` delete | 97: shift, z to m, delete |
| Row 4 | 43: `ABC` space return | 43: `123`, emoji, space, return |

- Rows are 43 high, 11 apart. iOS ends our view 4 above the bottom of Apple’s last row, so upright every row stands 4 higher than Apple’s and the last one is whole. Lying down they stand where Apple’s do.
- **Below our view iOS gives us no touch**, while Apple’s space bar still types 13 points under its lower edge. Thumbs land low, so spaces get lost: one in fourteen for a hasty hand. Two things answer that: the 4 points above, and `PhraseReader`, which puts a space back that never arrived (`lostSpace`).
- A row listens from 4.5 above its keys to 6.5 below them (2 and 6 lying down), where Apple’s lines are when no letter is likelier. The first row listens up to the bar, so a thumb that misses q to p by a lot still types. The last one listens to the end of the view. `tapPoint` reads a tap by these areas.
- **Which key a tap is for** (`KeyAim`): the line between two keys moves towards the less likely one, as far as Apple’s do (measured in the iOS 27.2 simulator) and no further: 6.5 points between letters side by side, 10.5 between rows, 9 at space and return, 7.5 at shift and delete. The chances come from all words the taps so far could begin, and space counts as the end of the word. The middle of a key is always that key.
- **How the thumbs miss** (`ThumbMiss`): on an upright iPhone the keyboard learns how far from the keys the thumbs land, once a word is finished. It keeps 24 numbers for eight areas in its own store, no letter and no text, and takes at most 7 points across and 11 down off a tap.
- The bar’s sides line up with the outer keys. In Full it stands 19 above the first row, because the popover of that row has to fit into our view: 65.67 and the 3 below it.
- `ABC` in Compact is as wide as return. The five punctuation keys share the place of z to m.
- **Letters:** SF Compact, as on Apple’s keyboard. Lower case 25, between light and regular, capitals and digits 23 regular, on a baseline 28 below the top of the key. Lying down 22 and 20. A few marks have a size and a place of their own (`KeyFace`). iOS has no public name for the font: `KeyFont` is the one place that asks for it, and draws SF Pro when iOS has none.
- **Symbols:** 19 regular, 18 lying down. Delete is filled while it is held. The space bar is blank. The laughing face of the emoji key is a drawing of ours (`KeyFace`), an outline in light and filled in dark, because SF Symbols has none like Apple’s. Keys do not scale with Dynamic Type.
- **Fills:** `key`, radius 8, no shadow. A held key gets darker in light and brighter in dark (`key_pressed`), a letter below its popover pale (`letter_pressed`).
- **Popover:** a rounded rectangle that floats free, 3 above the key, 24 wider than it and 65.67 high (lying down 64.33), radius 13.5, `key_popover`, a wide soft shadow. The letter is 38 (37), and stays on the key too. It is there at once and stays 50 ms after the finger. At the edges it moves inwards. Lying down the first row has 48 above it, so its popovers are 45 high and their letters smaller.
- **Held letter:** the accents in Apple’s order, with the key’s own letter where it stands there. Cells as wide as a key and 4 more, 47.67 high, 10 around them, radius 20. The chosen cell is `accent_chosen`, radius 10. “a” has two rows: the finger goes up for the second. They move closer where our view ends.
- Mostly iOS adds 17 pt above our view, and sometimes not, even for the same field. We cannot detect it, and iOS cuts off what is drawn into it. So our own gap above the bar is small and the one below it is large.
- An iPad keeps the keys it had: 620 wide at most, centred, gaps of 6.7, all rows 43 high with 4 below, 265 and 164 high. No popovers there.

### Changing size

| Trigger | Result |
|---|---|
| `ABC` in Compact | Full, letters |
| `123` in Compact | Full height, numbers layer. Its third row is Compact's punctuation row in the same place |
| The Compact button in the bar (`rectangle.compress.vertical`, label "Compact keyboard"), see section 4 | Compact |
| Hold the emoji key 500 ms | The system's list of keyboards. No change of size |
| Drag the bar up or down, not starting on Dictate | Follows the finger, settles after 40 pt or a flick over 300 pt/s. A suggestion or the mode under that finger is not tapped |

Remember the last size in the extension's own `UserDefaults`; it works without Full Access. First launch opens Compact.

Letters layer is standard QWERTY. Numbers: `1`-`0`; `- / : ; ( ) $ & @ ”`; `#+=` `. , ? ! ’` delete; `ABC`, emoji, space, return. Symbols: as on Apple's keyboard. In a field for an email address `@` and `.` stand between a shorter space and return, in one for a web address `.` `/` `.com` take the place of space, and in one for both addresses and searches a `.` stands before a narrower return, at Apple's widths. Return shows a symbol: `magnifyingglass`, `arrow.up`, `arrow.right` and `checkmark` for search, send, go and done, white on `return_main` and a plain key under a finger, a chevron for next and the arrow for everything else. While a field that wants text first is empty the key is grey (`return_off`), its symbol faint, and it types nothing.

### Emoji

The emoji key swaps the keys for a panel of the same height; the bar stays. Groups scroll sideways, filled from the top down, 46 from one to the next: Frequently Used, then Apple's eight. Emoji are 32, the title of each group is 13 semibold in `tertiaryLabel` above its first column. The row at the bottom has `ABC`, a symbol for each group (on a disc of 29 for the one in sight) and delete, which repeats like the key.
- **Skin tones.** Hold a hand or a person: yellow and five tones in a row above it, the finger slides to one. That emoji keeps its tone from then on.
- **Search.** The bar has "Search Emoji" in the place of the mode, and Dictate as a microphone. Tapped, the letters come back and write into it; what they find stands beside it, one row that scrolls. Return or X goes back to the panel. English words only.
- **Used last.** 40 at most, newest first, in the keyboard's own settings. None from a private field. The order changes when the panel opens next, not under the finger.
- The list is `emoji.txt`, from Unicode's files (`scripts/ios-words/emoji.py`). Versions this iOS cannot draw are left out. Only cells in sight exist, and the panel goes when the letters come back. `EmojiPainter` draws them with a font it opens anew after every hundred: with labels iOS kept every picture, 114 MB after all groups.

## 4. The bar at rest

Left to right, inside one glass capsule:

- **Mode button.** 4 from the left, height 40 (34 in Full). Mode name 17 medium, 16 from the left (16 in Full), chevrons 12 in `secondaryLabel`. Opens the mode panel.
- **Empty space.** Tapping it starts a hands-free dictation.
- **Dictate.** 4 from the right. 124 x 40, radius 20, fill `action`, `on_action` content: `mic.fill` 19 at 16 from its left, "Dictate" 17 medium at 43. In Full 112 x 34, 16 pt.

Full while there is text to suggest from (`04-full-rest`):

- Mode name and chevrons stay, then a 1 x 20 `separator`.
- Three suggestions share the middle, 17 regular in `suggestion`, centred, separators between them. The word that space will put in is in `label` on a capsule, `suggestion_next`. The typed word in quotes comes first when autocorrect would change it. If a suggestion would get less than 68 pt (long mode names), show two.
- Dictate narrows to 56 x 34 with only the microphone.
- Suggestions go when the field is empty or after 5 s without a key; the full Dictate button returns.

**Compact button.** In Full, left of Dictate: `rectangle.compress.vertical` in `secondaryLabel`, 44 wide, no fill. It is there whenever the keyboard opens, and goes while suggestions or Undo need its room; dragging the bar down works then too. It stands here because the last row is Apple's, key for key. Holding a key would hide it, and the mode panel has nothing to do with sizes.

Touch areas (never drawn): the bar owns the whole strip from the top of our view to where the first row begins to listen: 55 high in Compact, 61 in Full. X and Stop get 56 wide in Compact and 52 in Full. Dictate reaches the screen edge. Nothing overlaps the top letter row, so O and P keep their full area.

### Mode panel (`st-modes-compact`, `st-modes-full`)

Replaces the keys, same keyboard height. Grid of 3 x 2, 8 between the bar and the cells, across and down, each cell 124 wide, 42 high in Compact and 99 in Full. Not in a scroll view: iOS blurs its top edge under the bar. Order: Clean, Casual, Professional, Prompt, Raw, Insert last. The tiles are `tile`. The chosen mode has `tile_chosen` fill and a check, at the right end in Full. Names are 16 medium. Full adds `mode_example` in 13, `secondary` (`text` in the chosen one), four lines at most.
Pick a mode, tap the mode button again, or start dictating to close. Choosing a mode while listening is allowed and applies to the whole dictation when it ends.
**Insert last** inserts the newest History text at the cursor. With History off, words that are in no field yet: those this keyboard still has, or for a minute those of a keyboard that iOS ended. Hidden when there are none, or without Full Access.

## 5. State machine of the bar

One enum, one owner (`BarModel`), one `transition(event)`. The microphone, the text writer and the view only report events. Every state below lists all that is on screen; keys are visible unless noted.

| State | On screen, left to right | Leaves when |
|---|---|---|
| `rest` | Mode, (suggestions), Dictate | Touch down on Dictate, or tap on empty bar: `opening`. Mode: `choosingMode` |
| `opening` | Recording bar. X, still dots, mode name, Stop. No red dot yet | First real audio buffer: `listening`. After 500 ms "Starting…" in place of the dots. After 3 s or an error: `notice(cannotRecord)` or the matching notice |
| `listening(handsFree)` | Recording bar. X 40, red dot, waveform, time, mode name 15 medium, Stop 40 | Stop or tap on the waveform: `finishing`. X: `cancelled`. Any typing key: words kept, `rest`, then the key types. No word for 8 s: `notice(nothingHeard)`. 30 s of silence after words, or 5 minutes in all: `finishing`. Interruption: `finishing(interrupted)` |
| `listening(holding)` | Recording bar. "Slide to cancel" with chevron, red dot, waveform, time, light circle with microphone under the finger | Lift: `finishing`. Finger 80 pt left: `cancelled`. From 20 pt the label follows at 0.6 of the finger's distance |
| `listening(inBar)` | Recording bar 76 high. X, red dot and a 7-bar meter with time and mode name, two lines of live words, Stop | As `handsFree` |
| `finishing` | Recording bar. The bars settle to dots. After 150 ms also "Cleaning up" and **Keep as spoken** | Clean text ready: `inserted`. Keep as spoken: words stay, `rest`. Field changed: `notice(wordsSafe)`. Rewriter over 2 s or failing: use the rules-only text |
| `inserted` | **Undo** piece, 8 gap, recording bar with check in `bar_success`, "Text inserted", Dictate | After 0.9 s: `undoable`. Touch on Dictate: `opening` |
| `undoable` | **Undo** piece, 8 gap, bar with mode and Dictate | Undo: exact spoken words return, `rest`. Any key, cursor move, field change or 8 s: `rest`. With VoiceOver 20 s |
| `cancelled` | **Restore** piece, recording bar with X, "Cancelled", Dictate; after 0.9 s mode replaces the message | Restore: spoken words return, `rest`. Any key or 8 s: `rest` |
| `choosingMode` | Bar as before, mode panel in place of the keys | Choice, second tap on mode, or start of a dictation |
| `notice(kind)` | Recording bar: icon, title, one line, one button (section 7) | Its button, its cause ending, or the first typing key |
| `fullAccessSteps` | Recording bar: X, "Turn on Full Access", **Open Settings**; three steps in place of the keys | X, or Full Access found on when the keyboard next appears |

Rules:

- **Tap and hold are one gesture.** Capture opens at touch down. Lift before 250 ms: hands-free. Later: lifting finishes.
- Starting from `inserted` or `undoable` closes the earlier Undo. Only the newest dictation can be undone.
- Shift, `123`, `ABC`, the emoji key, the Compact button and the mode button are not typing keys. They never end a dictation. The size can change while listening.
- A key pressed during a dictation inserts at once. The words stay as spoken. The cleaned text goes to History.
- If the host field is emptied while our words are in it, treat it as sent: stop, save, insert nothing. If words come after that, Insert last has the whole text, also with History off.
- The keyboard being hidden or the app switching ends the recording, saves to History, and removes nothing. If the same document returns, show `notice(wordsSafe)`. In any other field the words are under Insert last, also with History off. Words that come after Insert was tapped go into the same field, and under Insert last once a key was pressed.
- iOS may end the keyboard at any moment. The words are saved while the user talks, two seconds behind at most: in History, or with History off in a file (`Drafts`) that goes when they are in the field, or after a minute.
- If the page or process stops answering for 1 s, close the microphone, finish with the words we have.
- The text is rewritten once, by whoever listened. The keyboard inserts what the app wrote, and rewrites the words itself only when the mode was changed meanwhile or the app ended before it wrote.

### Sizes in the recording bar

X and Stop: 40 circles, 4 from the ends (34 in Full). X fill `bar_control`, glyph 15. Stop fill `bar_text`, glyph a 14 square, radius 4, in `bar_surface`. Red dot 8, 12 after X, waveform from 12 after the dot to 12 before the time, 15 medium in `bar_text` with tabular digits, and 12 later the mode name. It is 16 before Stop, `bar_muted`, 15 medium.

Tall bar: keyboard grows by 28 in Compact and 34 in Full. Bar 76 high, radius 26. X and Stop 40, 8 from the ends, centred. Text column from 60 to 60. Dot, meter 13 high and mode name 13 medium on top; live words 17 medium on 21, two lines, newest at the bottom.

Undo piece: 98 x 48 (90 x 42 in Full), Restore 112 (102). `arrow.uturn.backward` 17, 6 gap, 17 medium.

If "Text inserted" does not fit (narrow phones, long translations), show the check alone (`ViewThatFits`). No `ForEach` inside a `ViewThatFits`: SwiftUI may fill it on another thread while something moves, and iOS then ends the keyboard.

## 6. Waveform

- `RecordingWave` draws it everywhere: bars 3 wide, 6 from one to the next, round ends, 4 to 30 high (28 in Full, 22 in landscape, 44 in the app), in `bar_text`, centred on one line.
- The bars stay where they are, 4 high dots in silence. The voice lifts the middle first and spreads to both ends within 0.17 s, the further the louder it is. It is no recording that runs past. Each bar moves a little on its own, so no two neighbours are equally high.
- The scale follows the voice (`LoudnessMeter`): the loudest syllables of the last seconds reach the top, quiet ones stay low, and the room alone draws dots. On a fixed scale a normal voice moved the bars by a third of their height at most, because a phone in the hand hears it quietly.
- Drawn with one `Canvas` in a `TimelineView(.animation)` that is paused unless the microphone is open. The `Canvas` gets values only and its closure is `@Sendable`: SwiftUI may draw on another thread, and Swift ends the process when that closure belongs to the main actor.
- When the microphone closes, the same row settles to dots in `bar_muted` within 180 ms. Beside "Cleaning up" it is 105 wide.
- The logo's shape is only in the Island and on the Lock Screen, where it says whose activity it is.

## 7. Notices

One layout: icon in `bar_warning` (`bar_muted` for `wordsSafe`), title 15 medium in `bar_text`, line 13 `bar_muted`, button a capsule, 15 medium, `action` fill. One button at most.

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

Secure fields: iOS shows its own keyboard. Not for a password that is shown, a one-time code or a card number. What is said there is not saved, not offered in another field, and heard by the keyboard itself. When it cannot listen, its button opens Onset with the mark `private`: the app keeps the words for the keyboard alone, a minute at most, says so under "Your words are ready.", and hides them when it leaves the screen. Phone pads: iOS may do the same.

**Order when Dictate is touched:** live app session, then in-place capture, then `cannotRecord`. Load the capture page when the keyboard appears; open the microphone only on touch.

**The start is instant.** The user waits for the microphone alone, so nothing else may stand before it:
- The page is there before the tap. It outlives its keyboard by up to five minutes, because some apps open and close the keyboard with every comment (`KeptMicrophone`). When iOS ends its process, a new one is loaded at once (one that keeps ending waits longer each time, and after four for the next tap), and when that happens while the microphone opens, the new page is asked without a second tap.
- A memory warning takes the emoji and the swipe model (2 MB, read again at the next swipe), and never the page on screen: it lives in WebKit's process, and letting go of it gave the keyboard under 1 MB back on a Mac.
- The microphone and the recognizer start together. The recognizer keeps the sound that comes before it is ready. The language model for rewriting loads after the first sound.
- From the second dictation on the page asks for the iPhone's own microphone, unless a wired headset is in. WebKit would take the one of a Bluetooth headset, and changing a headset to its call profile takes a second or more. A page may not ask for a certain microphone before it has had one.
- How each start went is in Settings, About Onset, Dictation starts (`StartNote`): the last 20, with the seconds after the tap for each step.

**The sound goes back at the end.** iOS turns other apps' sound off while the keyboard records, and WebKit gives it back when the page closes its audio context. So every end closes the microphone and then the context, also when the keyboard leaves the screen or iOS is still opening the microphone. A page is loaded anew only when it does not answer. WebKit does not tell the other app that it may play again: each app notices by itself.

## 8. Live words in the field

1. At start keep `documentContextBeforeInput`, `documentContextAfterInput`, `selectedText`, `documentIdentifier`.
2. Go to `listening(inBar)` when text is selected, or the field is a one-time code, card number, or cannot be read. Insert once at the end. The same from the first word whose characters a backspace takes apart: Hindi, Thai, Tamil, Bengali and scripts like them. Never delete such a character.
3. Otherwise write partial words with `insertText`, changing only the tail that differs. Before each change check that the text before the cursor ends with exactly what we typed. Delete by grapheme.
4. On any mismatch stop writing, delete nothing, move the live words into the tall bar.
5. At the end save raw and clean text to History, check again, replace from the first difference in one turn of the run loop. If the check fails: `wordsSafe`. A field that shows only the end of our words is cleared from the end, one visible part after the other, and gets the text once the rest can be checked. If that stops half way, all the words count as not inserted. The text keeps a space from a word right behind it.
6. The field shows partial words in its own style. No underline, no animation.
7. Undo runs the same check with the clean text. If it fails, remove Undo instead of guessing.
8. Raw mode inserts the final words and skips "Cleaning up".

## 9. App

Lists are the system's inset groups: `canvas` behind, `panel` for rows, `divider` between them. Corners, margins and row heights are the system's. A card outside a list has radius 26 like those. No glass and no shadow on cards. Titles come from the navigation bar and never stand under an empty row: a tab has its large title level with its toolbar button (`tabTitle`), a page of Settings has a small one beside Back.

**Navigation.** `TabView` with History, Notes, Modes, Vocabulary and Dictate as `Tab(role: .prominent)` (iOS 27), tinted `action`. On iOS 26 use the separate trailing slot of `Tab(role: .search)` with `mic.circle.fill`, which fills the round button in `action`, and intercept the selection. One bar at the bottom, never two: do not use `tabViewBottomAccessory`. `tabBarMinimizeBehavior(.onScrollDown)`. Lists scroll under the bar with a soft scroll edge effect, so no row is cut by it.

### 9.1 History
Toolbar: settings. The search field is always under the title. One card for each day: Today, Yesterday, then dates.
A row: text in `words`, two lines, the time at its right and the mode under it, both in `help`, `muted`. A dictation made in the app says "Onset · Clean".
The newest dictation is open, and a tap opens another: the whole text and three buttons, Copy, Fix a word, What you said. All three are plain, because Dictate in the tab bar is the main button of the page. "What you said" swaps the text in place for the exact spoken words, gets a check, and adds how long they took to the quiet line. Copy says "Copied" for 0.9 s. The buttons have no symbols, so all three fit on one line.
Swipe right: Copy. Swipe left: Delete, with Undo in a bar for 8 s. Long press: Copy, Share, Fix a word, What you said, Delete.
Undelivered: **Not pasted** in `warning` in place of the mode.
No app name and no app symbol for what the keyboard wrote: iOS does not tell a keyboard which app it is in.
Search: "Search history", results replace the list, none: the system's own page for a search without results.
Empty: `clock`, "No dictations yet", "Your first dictation will appear here." History off: "History is off", "Onset won’t save new dictations.", button "Turn on History".

### 9.1b Notes
Dictate in the app makes a note, so Notes is where the talk screen's words live. Stop opens it: nobody has to leave a result and look for the note.
- **List.** Days as in History, newest first. A row is the first line in `words`, up to two lines, how the note goes on in `help`, `muted`, and the time at the right. Search is always there. Swipe left: Delete, with Undo. Swipe right: Copy. Long press: Copy, Share, Delete. Toolbar: New note, `square.and.pencil`, an empty note with the keyboard up. Empty: `note.text`, "No notes yet", "Tap Dictate and talk, or type one yourself.", New note.
- **A note.** The system's text editor, the date as the title. Toolbar: Copy, Share, Delete. Dictate in the tab bar goes on at the end, on a new line. Dictate above the keyboard writes at the cursor. Both show 9.2, and Stop goes straight back into the note, with the new words in sight. A note left without a word is deleted.
- **Saved while talking.** The words as spoken are in the file four times a second, the clean text replaces them after Stop. Cancel takes them out, Restore puts them back.
- **One place.** A note is not in History too. The keyboard, the Action Button and "Try it" write to History, never to Notes.
- **A new note after Stop.** Open, with a line at the bottom like the one for Undo: "Copied to clipboard", and What you said when cleaning changed the words. That puts the words as spoken into the note and on the clipboard, and offers Undo. The line leaves when the user types. Adding to a note leaves the clipboard alone.
- The shortcut "New note" opens the app and listens.

### 9.2 Dictating (`08-dictating`)
The Dictate tab grows into the recording bar; the other tabs fade. Full screen on `canvas`.
Top left: mode button, glass, 44 high (native `Menu` with the modes).
Words: `liveWords`, left aligned, 24 margins, growing upward from 24 above the bar, fading out over 24 before they reach the top buttons. Settled words `text`; words that may still change `muted`. Caret 3 wide in `text`.
Bar: 360 x 62, radius 31, 21 from the sides and bottom: X 50, red dot, waveform, time, Stop 50. The mode is already at the top.
Silence, interruption and permission use the same words as section 7, shown in the bar.

### 9.3 After Stop (`08b-result`)
For what is no note: a mode that was tried out, the Action Button with this screen open, and words whose note could not be saved.
Clean text replaces the live words. It is already copied: a check in `success` and "Copied to clipboard" in `button`, `muted`, above the bar. Bottom: What you said, Share (glass, 62 high), Dictate 62. Close at the top right. Dictate starts a new one. If writing to the clipboard fails, the line becomes a Copy button.

### 9.4 Modes
One card of modes: the name, `mode_summary` under it, a check on the chosen one. Tap selects, long press offers Try it.
A second card, "Example": under "You say" a sentence with the words the chosen mode drops struck through in `muted`, under "Onset writes" its `mode_example`, then Try it. It follows the choice in 180 ms. For Professional and Prompt the switch for Apple Intelligence follows, where the iPhone has it. No modes of one's own yet.

### 9.5 Vocabulary (`12-vocabulary`)
Toolbar: plus. The search field is always under the title. Rows: the word, "Heard as …" in `help`, `muted`. Swipe left: Delete, with Undo. Long press: Edit, Delete. Tap to edit in a sheet: Preferred spelling, Mishearing 1…, Add another mishearing, Delete word. Empty: `character.book.closed`, "Add your first word", "Add a name or phrase, then enter the ways Onset hears it. You can also fix a word in History.", button "Add a word".

### 9.6 Settings
Opened from History, as the app has no place for a fifth tab. No symbols in front of the rows. A switch has its help line under its label, in the same row.
- **Dictation**
  - **Keyboard** (On or Off): Onset keyboard (goes to setup), Size when it opens (Last used, Compact, Full). Then Words appear while you talk, Auto-capitalization, Key clicks, Haptics, Swipe to type.
  - **Microphone**: Stay ready after a dictation (Off, 5 minutes, 15 minutes, 1 hour; default 5 minutes). Help: "While it is ready, iOS shows the orange dot. Nothing is recorded until you tap Dictate." Another choice counts at once. The app listens through the iPhone's own microphone, also with a Bluetooth headset, so music keeps its quality.
  - **Speech**: language, its download, "Rewrite with Apple Intelligence" where available, for Professional and Prompt.
  - Smart formatting.
- **History**: Save history. Keep dictations for. Foot: "Your history is stored on this iPhone."
- **About Onset**: version, privacy, the page that compares the keyboard with Apple's (12), Dictation starts (how fast the last 20 in the keyboard began, with Copy), credits, and the licenses, read from `LICENSE` and `THIRD_PARTY.md`: a card for each heading, a row for each line of a table.

Labels and help come from `settings_schema.rs`; add an `Ios` platform and tag settings one by one. Hide the shortcut, paste, launch and update settings.

### 9.7 Setup
Five steps, progress as five 24 x 4 segments. Back is a glass circle. The title, one sentence and one control stand in the middle of the page. One main button at the bottom, "Not now" as a quiet one below it. With accessibility text sizes the buttons end the page instead.
1. **Welcome.** App icon, "Talk. Onset writes it.", "Your speech becomes text on this iPhone." Continue.
2. **Microphone.** "Onset needs to hear you". Allow Microphone, then the system question. Refused: "Microphone is off", Open Settings.
3. **Speech.** "Get the speech model", size from `size_label`. Download, progress with percent, Continue is available while it runs.
4. **Keyboard** (`10-setup`). Three rows drawn as in Settings, and under them, in `help`, why Full Access is needed and what stays on the phone. Open Settings. The step completes itself when the keyboard first runs with Full Access and writes to the App Group. Then only "The keyboard is on" and one sentence are left. "Not now" ends setup: without the keyboard there is nothing to try.
5. **Try it.** A real text field with the Onset keyboard, "Tap Dictate and say something". After the first insert: "That’s it." Then practise hold, slide and Undo, each with a check. Done.

### 9.8 Handoff (`16-handoff`)
Opened by "Open Onset". Recording starts before the first frame finishes. "Listening." and "Swipe back to your app." in `pageTitle`, "Keep talking. Your words will be there." in `muted`. Live words in `liveWords`, the bar as in 9.2, and under it "Swipe right along the bottom edge." in `help`, `muted`. Ready: Copy as the main button in place of the bar.
Back in the host app the keyboard opens in `listening(handsFree)` with the words so far. If iOS ends the session on the way, use `wordsSafe`.
Only the first keyboard that shows a handoff gets its words. Those of a dictation that a keyboard started, showed or stopped are never typed by another one, or into another field: they are in History, and with History off under Insert last for a minute. While the keyboard is behind the app the dictation goes on without it.

## 10. Beside Apple's keyboard (`11-island`, `11b-island-states`)

Start: Action Button, Control Center control or Shortcut, through one `AudioRecordingIntent` and `LiveActivityIntent`. If a cold start is refused, the app opens on section 9.2.
- **Collapsed:** logo 16 leading, timer trailing (`Text(timerInterval:)`, `button`, tabular digits). About 30 and 44 pt beside the camera, so time and status icons stay clear. Minimal: the logo. Finishing: `ProgressView`. No waveform: updates are too slow to be true.
- **Expanded and Lock Screen:** `bar_surface` on the Lock Screen, the colours of the recording bar on both. Logo, "Listening…", red dot, timer; last two lines of words 17 medium; Cancel 112 x 44, Stop 44 high in `bar_text`. iOS cuts the open Island at 160 high, so while it runs the title stays beside the camera. Update the words once a second at most.
- Done: check in `bar_success`, "Copied to clipboard", "Hold the text field, then tap Paste." for 4 s. If the background copy fails: "Tap to copy", which opens the result.
- iOS ended the app while the user talked: "Onset stopped", "Tap to see your words in Onset." The words are in History. With History off the app opens on them, under "Onset stopped", with Copy and Done. Nothing is copied by itself. Copy or Done forgets them. Words that waited for the keyboard when the next dictation began are there too, with History off.

## 11. Glass

| Element | API |
|---|---|
| Keyboard bar at rest | SwiftUI in one `UIHostingController`: `.glassEffect(.regular)` on a clear view behind what the bar shows, not around it: glass keeps its content as it was while that fades, and draws a light rim over it |
| Undo, Restore | Same glass beside it, `glassEffectTransition(.matchedGeometry)` |
| Both | `GlassEffectContainer(spacing: 8)`. Cut along the two pieces: the shadow of glass would end in a line where iOS ends our view |
| Recording bar | Not glass. `recordingBar()`: `bar_surface` with a 1 pt `bar_edge`, over the glass in the keyboard |
| Dictate, X, Stop, Keep as spoken | Plain fills, custom `ButtonStyle` with press scale |
| Keys, mode panel, steps | None. UIKit layers |
| Tab bar and Dictate tab | System `TabView`. `.tint(action)` |
| Toolbar buttons | System toolbar items, `ToolbarSpacer` between groups |
| Mode button while dictating; What you said, Share | `.glassEffect(.regular.interactive(), in: .capsule)` |
| Main button of a page | `.buttonStyle(.main)`, which is `.glassProminent` tinted `action` |
| Live Activity | System material. Buttons plain |

Reduce Transparency and Increase Contrast: the system changes its glass and its buttons by itself. If glass pushes the extension past 50 MB, use a solid `inset` bar with a 1 pt `control_edge` in the keyboard.

## 12. Motion, touch, haptics

| Move | Spec |
|---|---|
| Dictate becomes the recording bar | The dark capsule grows out of Dictate to the width of the bar and fades in, Dictate shrinks to Stop where it is, the contents fade. 180 ms. Back the same way |
| Stop | The bars settle to dots in 180 ms. "Cleaning up" after 150 ms |
| Undo splits off | 300 ms. The bar's left edge moves 106 (98 in Full) |
| Size change | 300 ms on height. If the host does not follow in step, set the height at once and only fade the rows |
| Mode panel | Keys and panel crossfade in 180 ms |
| Tab to recording bar | 62 circle to 360 x 62 in 300 ms. Words rise 24 and fade in |
| Clean text in the app | Crossfade 180 ms. No letter animation |
| Press | Scale 0.97, 120 ms, pointer curve. Keys: fill only, at once, no scale |

All with the shared curve, without a bounce. Every move can be interrupted and continues from where it is. Recording never waits for an animation.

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
| Keys | with the finger, see below |

**Keys.** One multi-touch surface with no gaps between areas. Popover on touch down, gone 50 ms after the lift, letter on lift, a second finger commits the first. Space never starts a dictation.

The times are Apple's, measured in the iOS 27.2 simulator (`KeyTiming`):

| Hold or double tap | What happens |
|---|---|
| Delete | again after 500 ms, then every 100 ms. After 2.5 s two words every 350 ms, no faster later |
| Space, 340 ms | the letters fade and the finger moves the cursor. Lifted within half a second without having moved it, it was a slow tap and types a space (`KeyTiming.slowSpace`). The cursor goes 5 pt a character, 16 pt a line up or down. iOS does not tell where a line wraps, so in a long paragraph a line is 40 characters (`CursorPath`) |
| Letter, 370 ms | its accents |
| Shift twice within 300 ms, nothing typed between | caps lock |
| Space twice within 1.22 s | a full stop |

Space, return and an apostrophe after a mark or a digit go back to the letters. `--` becomes a dash and `...` an ellipsis where the field has smart dashes on. The typed word always stands first among the suggestions, in quotes.

**Feel.** Every key gives a haptic when the finger lands: letters, space, return, delete and each of its repeats, shift, `123`, emoji. So do the row of accents when it opens and at each choice, and space when it begins to move the cursor. The switch is "Haptics", on by default. Every key is the same soft tap, and space the same tap, weaker. All numbers are in `KeyFeel`:

| | Strength | Sharpness | Apple's file |
|---|---|---|---|
| Every key but space | 0.51 | 0.31 | letter 0.51 and 0.31, delete 0.45 and 0.313, held delete 0.35 to 0.4 and 0.313, the rest 0.49 and 0.229 |
| Space, and the cursor on it | 0.43 | 0.31 | 0.43 and 0.64. That sharp a tap felt hard on an iPhone |

Apple's keyboard plays one Core Haptics tap a key, varied by 5 percent, from files in `/Library/Audio/Tunings/Generic/Haptics/Patterns` of an iPhone. Its numbers were read there and published by the projects iikb (iOS 27.0 and 27.2.1) and hackios-redmi-k90-annibale (iOS 26.6.2, letters only). Facts, no file and no code of either is in here. Ours are made with Core Haptics too (`KeyTaps`), without its sound, so the microphone is left alone. The first haptic wakes the Taptic Engine ahead of the next, and 2 s after the last key it rests.

Not known without an iPhone: Apple's taps play in a range (`FullGamut`) that apps do not get, and on one iPhone 17 it is 3 dB stronger. If so, ours are too weak, and feel B on the page below makes up for it.

**Clicks.** Apple's three: 1104 for letters, 1155 for delete, 1156 for space, return, shift and the rest. All are played the same way, as system sounds (`KeyClicks`): silent when the phone is, as loud as its ringer allows, never through the audio of a dictation. They follow the iPhone's switch for keyboard sounds, which the keyboard reads the way `playInputClick()` does. That call is 1104 as a plain system sound and no louder. Apple's keyboard, with its haptics on, plays the same three files through Core Haptics at a volume of its own: 0.18 with the ringer at its lowest and 0.45 at its highest, times 0.73 to 1 with the pace of typing. iOS gives a system sound no volume and a keyboard no ringer volume, so ours play a copy that is 4 dB louder, made on the iPhone from the file iOS has there. 4 dB is a guess until it is measured. Without Full Access all keys have the plain click.

**Compare with Apple's keyboard** (Settings > About Onset). For testing, and says so. It reads Apple's numbers from the iPhone's own files, lets the user try feel A (the one above) and B (3 dB stronger) until the page is left, and measures both keyboards on a table with the microphone and the motion sensor: loudness of the click, strength and length of the tap, strength of the shake. All of it are numbers to copy. Nothing is stored or sent. While somebody dictates it does not measure.

**Correction.** Space and marks that end a word settle it. A word in our list changes only when the touches nearly hit another one, a word nobody knows when another is likelier than a name or a foreign word would be (`LetterModel`). A thumb that hit a letter for space, or space for a letter, or landed below the space bar, is undone too, and the word before may change once the next one is known (`PhraseReader`). The bar shows what space will do, except to the word before: half a word would keep changing it. Delete brings back what was typed, and it stays. Words of the vocabulary and names are never taken apart, joined or changed.

**Swipe typing.** As on Apple's keyboard. A finger that stays within 0.9 of a key (35 pt) of where it landed tapped, and so did one within 1.9 less than a second after another tapped letter. As long as it is a tap its letter stays up; from there on the popover goes and the line and the guesses come. The line is 20 wide at the finger, in `swipe_trail` over the letters, narrower the longer ago the finger was there, and gone after 360 ms, so it also runs out while the finger rests. After the lift the rest takes 600 ms. While swiping, the best three words show in the bar, the likeliest in the middle on the capsule; it is inserted on lift. Three others stay to swap it; delete removes the whole word. The space after it comes with what follows: a word, a digit, an opening bracket. Marks, a hyphen and return stand right at it. A name that is in the text already can be swiped. A swipe that starts on a letter keeps the touch even over the bar. A touch that starts on the bar is never a swipe. Ship Full only with swipe typing working.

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
| Compact button, ABC in Compact, emoji | "Compact keyboard"; "Letters, full keyboard"; "Emoji" |
| Live words in the bar | "Live words", value read on focus only, never announced |
| Island Stop | "Stop and copy" |

- Two-finger double tap starts and stops.
- Say nothing aloud when the microphone opens: Onset would hear it. Use the haptic and, if on, the start sound before capture.
- After insertion announce "Text inserted", then the text. Notices are announced once and take focus. In the Undo state add custom actions Undo and Read text.
- Voice Control names equal the visible words. Switch Control: bar first, then rows.
- State is never colour alone: the red dot always comes with Stop and X.

**Dynamic Type.** App: every text style scales to AX5. At AX sizes the buttons of a card stack full width (`18-large-type`); meta wraps; two-line limits go. Live words stop growing at 53.
Keyboard: keys do not scale. Bar text follows up to `xxxLarge`: bar 60 high, keyboard 12 taller, Dictate 166 x 52 (`st-xl`). Above that it stays, and buttons show the large content viewer on a long press.

**Reduce Motion.** Every move is a 140 ms fade. The waveform becomes 12 bars that change height in place ten times a second. Haptics stay.

**Bold Text, right to left.** Weights follow the system. The bar mirrors; the waveform and Stop do not.

## 14. Landscape and other sizes

Landscape (`17-landscape-*`): the mode tiles have names in 15, all in one row in Compact, two lines of the example in Full. The keys have Apple’s places: 4 inside the safe area that iOS gives a keyboard, which is 79 from each side on a 874 wide phone, and no limit to their width. The bar is as wide as they are. Bar 36 high, 4 from the top, controls 30, text 15.
- **Full:** rows 32 high, 8 apart, column gap 6, 2 below the last one. `123` and the emoji key are as wide as a letter, return as two. Ours 202, about 222 in all.
- **Compact:** one row 32 high: ABC, 123, `. , ? ! ’`, space, delete, return. Ours 80, about 100 in all.
- Notices use one line: the title, then the button. The tall bar is 60 with two lines of 15.
- The app stays in portrait layout, with a 600 maximum text width.

Widths from 375 to 440: use the formula in section 3; the bar stretches, buttons do not. Below 390 the mode name in Full truncates at 64 while typing. iPad: the same extension, content centred, 620 wide at most. Not drawn.

## 15. Copy

In `copy.rs` already: Listening…, Cleaning up, Text inserted, Copied to clipboard, Not pasted, Cancelled, History is off, "Your first dictation will appear here.", No speech model, "Downloading speech model: 42%", mode names, `mode_summary`, `mode_example`.
Add to `copy.rs`, not to Swift: every other string in sections 4 to 10 and 13. Also "Starting…", "Interrupted", "Insert last", "Slide to cancel", "Keep as spoken", "Restore". Example names and messages on the board are invented and stay out of the product.
Change for iOS: strings that say "this Mac" or "this PC". `MIC_BUSY` and `MIC_NONE` stay for the app.
"Onset never sends what you type" is true only while no iOS mode uses an online provider. If one is added, change this line first.

SF Symbols: `mic.fill`, `mic.slash`, `xmark`, `checkmark`, `arrow.uturn.backward`, `chevron.up.chevron.down`, `chevron.left`, `delete.left`, `delete.left.fill`, `return`, `arrow.right`, `arrow.up`, `chevron.right`, `shift`, `shift.fill`, `capslock.fill`, `globe`, `rectangle.compress.vertical`, `clock`, `clock.fill`, `slider.horizontal.3`, `character.book.closed`, `doc.on.doc`, `text.alignleft`, `trash`, `checkmark.shield`, `pencil`, `magnifyingglass`, `gearshape`, `plus`, `square.and.arrow.up`, `phone.down`, `waveform`. Icons on the board are stand-ins drawn by hand.

## 16. Settle on a device first

1. Does in-place capture work with the real speech model, inside the memory limit, on iOS 26 and 27? How long from touch to first sound, also beside an app that plays a video, and with a Bluetooth headset? Dictation starts in About Onset has the answer. Does the page live through a minute in which the keyboard is hidden?
2. Glass in the extension: does it render, what does it cost, does the dark capsule cover the glass to its edge?
3. The keys beside Apple’s on the phone itself: rows, letters, popover, and taps between two keys. The 17 pt strip. The numbers of "Compare with Apple's keyboard", and whether the clicks stop with keyboard sounds off in Settings.
4. Height animation in Messages, Mail, Notes, Safari and WhatsApp. Use the instant change where it jumps.
5. Live words and replacement in the same five apps, with a long text.
6. Opening Settings and opening Onset from the keyboard, with and without Full Access, and App Review's view of both.
7. Action Button cold start, copying in the background, and the width iOS gives the collapsed Island.
8. The dark recording bar above a dark keyboard: is its edge enough?
9. `TabRole.prominent` on iOS 27: does it fill with `action`, and does the microphone read on it in the dark? The iOS 26 stand-in does both in the simulator.
10. A headset that comes or goes while the app listens or stays ready: it goes on, and music in Bluetooth headphones keeps its quality.
