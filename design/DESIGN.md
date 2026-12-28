# Onset design system

One look for Mac, Windows and iPhone. Values live in `design/tokens.toml`. This file says how to use them. `design/pictures/` shows the approved look: History in dark and light, Settings, the recording bar.

The look is calm, sleek and native. The words people said are the content, and everything else steps back.

**Not allowed:** metaphors, decorative textures, gradients, glows, slanted or sharp shapes, the logo's shape anywhere but in the logo, purple, more than one main button in a view, decorative icons, animated decoration.

## Colour

| Token | Use |
|---|---|
| `rail`, `canvas`, `panel`, `inset` | Sidebar, page, card, control. From back to front. That order is the only depth, plus `edge` around cards and controls |
| `text`, `secondary`, `muted` | Words and titles. Group names and quiet buttons. Times, apps, help lines |
| `action`, `on_action` | The one main button of a view: near-white in dark, near-black in light |
| `accent` | A switch that is on, and progress. Nothing else |
| `link`, `focus` | Text that goes somewhere, and the focus ring |
| `recording`, `bar_recording` | The dot while the microphone is open. Nothing else is this red |
| `success`, `warning`, `danger` | Ready and done, needs attention, delete and failed. Always with a word or a symbol, never colour alone |

A shell never writes a hex value. The test in `crates/inflect-core/src/tokens.rs` keeps text readable (4.5:1) on every surface.

## Type

The system font of each platform: SF Pro on Mac and iPhone, Segoe UI Variable (then Segoe UI) on Windows. No monospaced font in the interface. Numbers that change use tabular figures.

| Role | Mac and Windows | iPhone text style |
|---|---|---|
| Page title | 26/32 semibold, tracking -1.5% | `largeTitle`, bold, from the navigation bar |
| Words the user said | 15/22 regular | `body` |
| Row label, navigation | 14/20 regular, the chosen one medium | `body` |
| Group name, button, value | 13/18 medium | `subheadline`, or the system's section header |
| Help, time, app and mode | 13/18 regular, `muted` | `footnote` |

iPhone text follows Dynamic Type. No text below 13, except key labels that iOS sizes itself and captions in a widget.

## Space and shape

- Steps: 4, 8, 12, 16, 24, 36. Inside a card 16 at the sides and 14 above and below. Between a group name and its card 10. Between groups 24. Page margin 36 on desktop, the system margin on iPhone.
- Corners: 8 controls and navigation rows, 12 cards, menus and popovers, the system's own radius for a window. The recording bar is a capsule.
- Shadow only on what floats over other apps: the recording bar and the menu popover.

## Parts

- **Card.** `panel` with a 1 pt `edge`, radius 12. Holds rows of one kind, with a `divider` between them. A group name stands above it, with one line in `muted` under it when the group needs explaining. Never a card in a card.
- **Setting row.** Label left, one control right. A help line only when the label alone is not enough. 50 high, 62 with help.
- **Buttons.** 30 high, radius 8, 13 medium. Main: `action`. Other: `inset` with `edge`. Quiet: text only, `secondary`, `hover` behind it on hover. Pressed scales to 0.97. Disabled fades to 46%, fields too. A link gets a line under it on hover. At the right end of a row the symbol of a button ends where the text does.
- **Switch.** 38 x 22, `accent` when on, `toggle_off` when off, white thumb of 18.
- **Segmented control.** `track` with `edge`, the chosen part `segment`. The others turn from `secondary` to `text` on hover. For two to four short choices. More than that is a menu button.
- **Menu button.** An other button with the chosen value and a small up and down chevron.
- **Field.** 34 high, `inset` with `edge`, the focus ring replaces the edge.
- **Sidebar.** 212 wide: logo and name, then History, Modes, Vocabulary, Models, Buddy (Mac), Settings, 34 high each. At the bottom the state (a dot and a word) and the shortcut. Providers is a part of Models, not a page. On Mac it shrinks to symbols, 96 wide, in a window narrower than 1040 and with View > Hide Sidebar.
- **Machine row** (Mac). For a connected T3 Code: its name, and under it in `muted` how it stands, with the triangle in `warning` before a line that asks for something. Disconnect is a quiet button at the end, with Sign in again before it when that is what helps. The switches for its alerts come after the machines, and only once there is one. Connecting is a sheet that goes from the address to the browser to the name.
- **Calendar and reminders** (Mac). A connection row for each. Connect asks for access. When permission is missing, show why, and give one action that opens the relevant pane in System Settings. Once connected, the checkmarked button opens the Disconnect menu. Keep the individual alert switches below the connections.
- **Empty page.** One symbol, one line that says what will be here, one line that says how, at most one button.
- **Notice.** A row at the top of the page in a card: symbol, one sentence, one button, and a cross when it can wait. In the popover the button of a failed update stands under its sentence.
- **Sheet.** `canvas`, 480 wide with 24 around: a title of 20 semibold, the content 16 apart, then the buttons at the right with the main one last.
- **Update pop-up** (Mac). The system's own alert with the app icon, for Check for Updates… in the Onset menu. A first line, one sentence under it, the system's progress bar while something runs, and at most two buttons. It waits for nothing: the window, the recording bar and a dictation go on beside it.

## Mac window

The desktop shows through one system material. Keep the page nearly opaque. The sidebar floats 9 pt inside the window, with a 17 pt corner and more desktop colour. The status and shortcut sit at its foot. Keep the system window buttons. Use Liquid Glass for the sidebar, search, sheets and menu on macOS 26 and later. Older systems use behind-window material. Reduce Transparency gives each part a solid fill. Increase Contrast strengthens the outlines.

On Mac, use the blood accent on switches, progress and the selected sidebar symbol. Links and focus rings use its higher contrast shade. Put a symbol beside destructive actions. Red dots fade out at the foot of the sidebar, above Setup and empty states, and inside progress fills. Keep dots still and clear of words. Hide them with Increase Contrast.

The page title is 28 pt bold. Use 16 pt corners on translucent cards and inset hairlines that start under the words. Buttons, search and segmented choices are capsules. A dark window has a white main button, a light window a black one. Keep system alerts and confirmation dialogs native.

## Pages

- **History.** Days as groups. A row is the icon of the app the words went to (32), the words, then `App · Mode` in `muted`, and the time at the right. The open row shows Copy (main), Fix a word, What you said. With a pointer, a closed row shows a copy symbol in place of the time. A dictation that did not reach its app says so in `warning` in place of the mode line.
- **Notes** (iPhone). Days as in History. A row is the first line, how the note goes on in `muted`, and the time at the right. An open note is the system's text editor on `canvas`. Dictate is the main button: it makes a note, or goes on with the open one.
- **Modes.** One card of modes: name, one line on what it does, a check on the chosen one. A click chooses. Try and edit show on hover. On the Mac Auto is the first row, and a second group shows what Auto picks: a row for each kind of app, All other apps, Add an app. While another mode is chosen that group is folded away, with a line that says it is not in use and a button that shows it, its names in `secondary`. The editor is a sheet.
- **Vocabulary.** One card of words: the word, what it is heard as, edit and delete on hover. Add a word is the main button.
- **Models.** Show Speech, Connected services, then Rewriting on this device. Each group describes its job. Show the speech model in use first, with Change to reveal the other choices. Until one is in use, show all choices. Keep all rewriting options visible. Mark the recommended one and show the time for one sentence on an M4, the download size and which modes each serves. A model row has one action. Keep downloads and their progress visible. A license that restricts redistribution opens a sheet with Read the license, Cancel and Download. Manage storage lists everything on disk, including the size, languages and license. Every model on the disk has a trash symbol at the end of its row, except the speech model in use, because Onset cannot dictate without it. It asks first. A label beside the name says when to pick a model, such as Most accurate or Fastest (`model_best_for`). Each says something no other row says, and a model that is best at nothing has none.
- **Connected services.** ChatGPT comes first. Show what each connected service does for dictations and which modes use it. The ChatGPT sheet shows an example before sign-in and the next step while it waits for the browser or needs attention. After sign-in, show the connection and **Fix my slips** in the same sheet. The switch says Off, On or Paused. Say that only a possible correction sends the text of that dictation to the service for this feature. Show the extra time and plan limits beside the switch. Show the spoken correction and the typed result in two aligned lines. Switching takes effect immediately. Connection settings holds account actions, model, test and disconnect. A service that needs a key asks for it first and uses the same switch after it connects. Only show Save for an edit.
- **Settings.** General, Privacy, About as a segmented control beside the title. Groups as in the picture.
- **Buddy** (Mac). Blood Buddy has its own page. Show each connection as its app icon, name, a status line and one action. Show the relevant alerts under the list once connected. Keep the shortcut and service controls together. The speaker chooses whether a service can answer.
- **Setup.** One step at a time in the middle of a page: a title, one sentence, one control, Continue as the main button. Until a step is done, the main button does what it needs, such as Allow microphone. Back and the step number stand quietly at the bottom. Move on when macOS grants access. Start with one recommended model and a Change menu. After a trial in an editable field, offer to set up Buddy or finish.

## Menu bar popover (Mac)

A glass panel 376 wide, 16 around, 14 between its parts. From the top: the state with its dot and the shortcut, Pause and a small menu at the right. Under it, only while there is an update, one card: "Update ready", the version in `muted`, and Update as the main button of the popover. The mode as a segmented control that starts with Auto, with all modes in a menu at its end. It has five parts here, because they fit and one click is worth it. Under it one line in `muted` says what a dictation started now becomes: "Prompt in Terminal" on Auto, "Casual in every app" with a mode chosen. The three newest dictations in a card, 40 a row: a small app icon (24), one line of words, the time. A click copies, and the copy symbol takes the place of the time under the pointer. Microphone and speech model in a card. Then Open Onset (main), Settings, and Quit at the right. When dictation cannot start, one card says why with the button that fixes it, which is then the main one.

While threads of T3 Code wait, a card stands above the mode under "Waiting for you": at most three, 48 a row, the newest first, the title with the question in `muted` under it and the time at the right. A click opens the thread. "and 2 more" stands beside the group name. When Talk to Onset is on, the menu bar shows the helper at rest, with one eye raised while a thread waits. Otherwise the logo gets a dot of 5 at its top right, in the colour of the logo, unless another state has its mark there.

"Coming up" is a card under it, only while the calendar or the reminders are on and there is something today or tomorrow: at most three rows of 40 with a symbol, the title and the time at the right ("10:30", "Tomorrow 7:10", "Today"). A click opens it in Calendar or Reminders. For the last ten minutes before a call it joins the call, and the symbol under the pointer is a camera. While threads wait too, each of the two cards has at most two rows.

## Recording bar

A dark capsule, 48 high, the same in light and dark, wherever it shows.

- **Listening (Mac):** a round badge, 48 by 48, with five bars of the waveform and nothing else. It is there at its full size from the first frame. No red dot, no time, no mode name: the tooltip and VoiceOver say the mode, and the one Auto picked for the app as soon as it is known.
- **Listening (Windows, iPhone):** red dot, waveform, time, mode name in `bar_muted`.
- **The waveform** is plain upright bars with round ends, 3 wide, 6 from one to the next, 4 to 30 high, in `bar_text`, centred on one line, moving with the voice. In silence the bars are 4 high.
- **Rewriting:** the bars settle to 4 high in `bar_muted`, with "Cleaning up".
- **Done:** a check in `bar_success` and "Added to Notes". It leaves after 0.9 s.
- **Learned (Mac):** a check in `bar_success`, "Learned Kaitlyn", and Undo as the button. It comes after "Added to Notes" has gone, never while a dictation runs, and leaves after 4 s.
- **Trouble:** a symbol, one sentence, and one button when there is something to do. It stays until it is dealt with or 4 s have passed.
- **Not pasted:** a lock for a field that must stay private, a tray otherwise, one line that says why and where the words are ("1Password is blocking typing. Your words are in History."), and Copy as the button. It stays for 8 s, and "Copied to clipboard" takes its place after a click. The Windows bar shows it only for words that are not in History, with the sign for trouble.
- **Hands-free:** Cancel at the left end and Stop at the right end, round and 32 wide. Stop is the white one. On the Mac the five bars stand between them. While the shortcut is held, Cancel shows when the pointer comes to the right end.
- **Live words (Mac):** the badge grows into a bar as the first words come, and its five bars glide to the right end. The words are 14/20 regular. One line in a bar of 352, then up to two lines in one of 544, 64 high. When the microphone closes the words turn `bar_muted` and the bars lie still.

### Talking to Onset (Mac)

- **The helper.** One rounded head with a cutout visor. It is 20 wide as a menu bar template, 32 on the card. The eyes and earpieces rise with the voice. The eyes look up while thinking, turn toward the answer as it arrives, curve up when done and slope down on failure. One raised eye means something needs you. Each pose has words alongside it on the card. Nothing moves at rest.
- **Topic symbols.** Set one 14 pt symbol in a 20 pt cutout at the lower right of the visor. Calendar, plane, moon and bell identify automatic alerts. A question bubble, check and cross distinguish waiting, finished and failed threads. A camera means a screenshot, a checklist a new reminder, a calendar with a clock a schedule. A text bubble marks an answer, a bulb a hint and a triangle a problem. Only the symbol and schedule times take their topic colour.
- **The card.** Keep the same top edge and width of 420 throughout. Without a notch use `bar_surface`, corners of 18, the helper on the left and 12 before the words. The first line stays beside the face. Cancel and Copy share the top right corner. The band above and below the words is 14.
- **Speech.** Listening has the red microphone dot. Show the last two lines of the question in `bar_muted`, 14/20, above Listening. Replace Listening with Thinking, then the answer in `bar_text`, 15/22. Grow down as each new line arrives. Keep the previous words opaque. Only Settings names the service. Escape closes the card. An answer stays for 6 s plus 0.28 s per word and while the pointer is over it.
- **Lists and actions.** Up to five rows of 13. Show each time in `buddy_schedule`, then 12 before its title in `bar_text`. Align the titles. A new reminder has Undo, a saved screenshot Show.
- **Waiting thread.** The title and “waits for you” on one line, the question on up to two lines of 13 in `bar_muted`, then Open and Later at the left, 28 high. Open is the white one. Cut a long title before “waits for you”. It stays for 12 s and while the pointer is on it. Several at once share a card with their number, their names and Show, which opens the menu. A finished or failed thread has Open for 5 s.
- **Event, flight or reminder.** The white button is Join, Open or Done, then Later while there is still time. A round button of 28 at the right opens a menu with “Don’t tell me this kind”. The card then says for 5 s how to get the kind back, with Undo. Three or more at once share a card.
- These cards never cover a dictation or a message about one. They wait until the bar is free, one after the other, and they never take the focus.
- On a Mac without a notch it hangs 8 below the menu bar.

### Around the notch (Mac)

On a screen with a notch the bar is the notch, made wider and longer. It is `bar_notch`, as black as the notch, with no edge and no shadow, and round where it meets the edge of the screen. A dictation covers 58 of the menu bar on each side while it shows.

- **Listening:** the five bars at the left of the notch, up to 20 high, and Stop at the right, 22 wide, held or hands-free. Escape cancels, so there is no Cancel.
- **Words:** it opens downward and gets no wider: 34 for one line, 56 for two. The newest two lines stay. When the microphone closes the words turn `bar_muted`, the bars lie still and Stop goes.
- **Messages:** the symbol at the left of the notch, the words below it on one line or two, with the button beside them. Only a message that does not fit makes it wider.
- **Talking and alerts.** The helper sits left of the notch and the words below it. Stop and Copy share the right side.
- **Coming and going:** it grows out of the notch and goes back into it. The black stays, what stands on it fades.
- While the menu bar popover is open where it would be, the bar or card sits beside the popover.

## Motion

180 ms with the shared curve for changes, 120 ms for hover and press, nothing longer than 300 ms. Move opacity, position and size only. Nothing moves by itself but the waveform and progress. With Reduce Motion on, changes fade and the helper holds each pose still.

## Each platform stays itself

- **Mac:** a normal window with the standard title bar buttons and menus. Real app icons from the system.
- **Windows:** the window has Windows' own caption buttons, scroll bars and focus behaviour, Segoe UI, and follows the light or dark setting and the text size of the system.
- **iPhone:** native SwiftUI and UIKit only. System tab bar, navigation bar, lists, sheets, menus, switches and Liquid Glass do their own thing. The tokens colour them: `canvas` behind grouped lists, `panel` for rows, `accent` for switches, `action` for the main button. Where a rule here and the system disagree on size or spacing, the system wins. Keyboard keys follow iOS. Dictate in the tab bar is the main button of History, Modes and Vocabulary, so the buttons in those pages, Copy too, are not.
