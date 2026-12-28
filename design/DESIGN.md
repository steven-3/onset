# Onset design system

One look for Mac, Windows and iPhone. Values live in `design/tokens.toml`. This file says how to use them. `design/pictures/` shows the approved look: History in dark and light, Settings, the recording bar.

The look is calm, sleek and native. The words people said are the content, and everything else steps back.

The Mac app has one theme, blood, and only the parts under "Mac window" carry it. Everywhere else:

**Not allowed** are themes or metaphors, textures, gradients, glows, slanted or sharp shapes, the logo's shape anywhere but in the logo, purple, more than one main button in a view, decorative icons and animated decoration. The Mac uses the shared blood dither in the places described below. Blood Buddy uses the motion described under Recording bar.

## Colour

| Token | Use |
|---|---|
| `rail`, `canvas`, `panel`, `inset` | Sidebar, page, card, control. From back to front. That order is the only depth, plus `edge` around cards and controls |
| `text`, `secondary`, `muted` | Words and titles. Group names and quiet buttons. Times, apps, help lines |
| `action`, `on_action` | The one main button of a view: near-white in dark, near-black in light. In the Mac window and menu it is blood red (`mac_glass.action`) |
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
- **Machine row** (Mac). For a connected T3 Code: its name, and under it in `muted` how it stands, with the triangle in `warning` before a line that asks for something. Disconnect is a quiet button at the end, with Sign in again before it when that is what helps. The switches for its alerts come after the machines, and only once there is one. Connecting is a sheet that goes from the MCP URL, with a button that opens T3 Code, to the browser, with one that opens it again, to the name.
- **Calendar and reminders** (Mac). A connection row for each. Connect asks for access. When permission is missing, show why, and give one action that opens the relevant pane in System Settings. Once connected, the checkmarked button opens the Disconnect menu. Keep the individual alert switches below the connections.
- **Empty page.** One symbol, one line that says what will be here, one line that says how, at most one button.
- **Notice.** A row at the top of the page in a card: symbol, one sentence, one button, and a cross when it can wait. In the popover the button of a failed update stands under its sentence.
- **Sheet.** `canvas`, 480 wide with 24 around: a title of 20 semibold, the content 16 apart, then the buttons at the right with the main one last.
- **Update pop-up** (Mac). The system's own alert with the app icon, for Check for Updates… in the Onset menu. A first line, one sentence under it, the system's progress bar while something runs, and at most two buttons. It waits for nothing: the window, the recording bar and a dictation go on beside it.

## Mac window

The glass is near-black, or warm white in light mode, and is frosted: the desktop shows as soft colour without shapes, 5% on the page and 20% in the sidebar. Never use clear glass. The sidebar floats 9 pt inside the window, with a 17 pt corner. The status and shortcut sit at its foot. Keep the system window buttons. Use regular Liquid Glass for the sidebar, search, sheets and menu on macOS 26 and later, over the blurred material of the window. The app icon is layered (`apps/macos/Artwork/Onset.icon`), and the system cuts its shape. Older systems use behind-window material. Reduce Transparency gives each part a solid fill. Increase Contrast strengthens the outlines.

On Mac, blood red says what is chosen and what to press: the main button, switches, progress and the selected sidebar row. At most one red button shows in a view. Links and focus rings use its higher contrast shade. Put a symbol beside destructive actions. A dithered moon rises at the foot of the sidebar under the status, 152 pt with its glow. Dots fall from the top right corner of a page and of the menu, and from the right edge of the selected sidebar row. An empty page has a whole moon of 88 pt with its symbol in white on it. The first step of Setup and About show the logo in white on a moon, as on the app icon: 124 pt in Setup, smaller in About. Progress fills carry dots too. Dots are 2 pt squares in two reds, still, and clear of running text. Hide them with Increase Contrast.

The page title is 28 pt bold. Use 16 pt corners on translucent cards and inset hairlines that start under the words. Buttons, search and segmented choices are capsules. The main button is red with white words. Keep system alerts and confirmation dialogs native.

## Pages

- **History.** Days as groups. A row is the icon of the app the words went to (32), the words, then `App · Mode` in `muted`, and the time at the right. The open row shows Copy (main), Fix a word, What you said. With a pointer, a closed row shows a copy symbol in place of the time. A dictation that did not reach its app says so in `warning` in place of the mode line.
- **Notes** (iPhone). Days as in History. A row is the first line, how the note goes on in `muted`, and the time at the right. An open note is the system's text editor on `canvas`. Dictate is the main button: it makes a note, or goes on with the open one.
- **Modes.** One card of modes: name, one line on what it does, a check on the chosen one. A click chooses. Try and edit show on hover. On the Mac Auto is the first row, and a second group shows what Auto picks: a row for each kind of app, All other apps, Add an app. While another mode is chosen that group is folded away, with a line that says it is not in use and a button that shows it, its names in `secondary`. The editor is a sheet.
- **Vocabulary.** One card of words: the word, what it is heard as, edit and delete on hover. Add a word is the main button.
- **Models.** Show Speech, Connected services, then Rewriting on this device. Each group describes its job. Show the speech model in use first, with Change to reveal the other choices. Until one is in use, show all choices. Keep all rewriting options visible. Mark the recommended one and show the time for one sentence on an M4, the download size and which modes each serves. A model row has one action. Keep downloads and their progress visible. A license that restricts redistribution opens a sheet with Read the license, Cancel and Download. Manage storage lists everything on disk, including the size, languages and license. Every model on the disk has a trash symbol at the end of its row, except the speech model in use, because Onset cannot dictate without it. It asks first. A label beside the name says when to pick a model, such as Most accurate or Fastest (`model_best_for`). Each says something no other row says, and a model that is best at nothing has none.
- **Connected services.** ChatGPT comes first. Show what each connected service does for dictations and which modes use it. The ChatGPT sheet shows an example before sign-in and the next step while it waits for the browser or needs attention. After sign-in, show the connection and **Fix my slips** in the same sheet. The switch says Off, On or Paused. Say that only a possible correction sends the text of that dictation to the service for this feature. Show the extra time and plan limits beside the switch. Show the spoken correction and the typed result in two aligned lines. Switching takes effect immediately. Connection settings holds account actions, model, test and disconnect. A service that needs a key asks for it first and uses the same switch after it connects. Only show Save for an edit.
- **Settings.** General, Privacy, About as a segmented control beside the title. Groups as in the picture.
- **Buddy** (Mac). Show Buddy at rest beside the title and use the same silhouette in the sidebar. The line under its name says what is missing next, and then how to ask. While Buddy is off, Turn on Buddy stands at the right as the main button. The talk controls come first. Until a service answers questions, their row has the main button: Connect ChatGPT, or Use and the name of a service that is connected already, with what it gets in the help line and all others in a menu beside it. The sheet of a service opens on this page. Calendar and Reminders are the first connections, then the programs. One line under the list names those that are not on this Mac, so they take no row. Give each connection its app icon, name, status line and at most one action. Manage opens a sheet of machines for T3 Code. Web search stands among the services. Its sheet has one sentence on what is sent, the key, a link to get one, and once connected a test and Disconnect. A key that is not taken shows on the row with the warning sign. Show three sample questions in a line of text below the talk controls. Show the relevant alerts under the list once connected. Keep the shortcut and service controls together. The speaker chooses whether a service can answer.
- **Setup.** One step at a time in the middle of a page: a title, one sentence, one control, Continue as the main button. Until a step is done, the main button does what it needs, such as Allow microphone. Back and the step number stand quietly at the bottom. Move on when macOS grants access, also while System Settings is in front, and when the model is there. Offer to only copy the words where Accessibility is asked for. Start with one recommended model and a Change menu. After a trial in an editable field, offer to set up Buddy or finish.

## Menu bar popover (Mac)

A glass panel 376 wide, 16 around, 14 between its parts. From the top: the state with its dot and the shortcut, and under it that of Buddy while Buddy is on, Pause and a small menu at the right. Under it, only while there is an update, one card: "Update ready", the version in `muted`, and Update as the main button of the popover. The mode as a segmented control that starts with Auto, with all modes in a menu at its end. It has five parts here, because they fit and one click is worth it. Under it one line in `muted` says what a dictation started now becomes: "Prompt in Terminal" on Auto, "Casual in every app" with a mode chosen. The three newest dictations in a card, 40 a row: a small app icon (24), one line of words, the time. A click copies, and the copy symbol takes the place of the time under the pointer. Microphone and speech model in a card. Then Open Onset (main), Settings, and Quit at the right. When dictation cannot start, one card says why with the button that fixes it, which is then the main one.

While threads of T3 Code or sessions of Claude Code or Codex wait, a card stands above the mode under "Waiting for you": at most three, 48 a row, the newest first, the 18 pt logo of the source, the title with the question in `muted` under it and the time at the right. A click opens the thread. "and 2 more" stands beside the group name. When Talk to Blood Buddy is on, the menu bar shows the helper at rest, with one eye raised while a thread waits. Otherwise the logo gets a dot of 5 at its top right, in the colour of the logo, unless another state has its mark there.

"Coming up" is a card under it, only while the calendar or the reminders are on and there is something today or tomorrow: at most three rows of 40 with a symbol, the title and the time at the right ("10:30", "Tomorrow 7:10", "Today"). A click opens it in Calendar or Reminders. For the last ten minutes before a call it joins the call, and the symbol under the pointer is a camera. While threads wait too, each of the two cards has at most two rows.

## Recording bar

A dark capsule, 48 high, the same in light and dark, wherever it shows. On the Mac it is near-black with a thin dark red edge (`mac_glass.bar`), and blood rises behind the waveform with the voice: red dots from the bottom, or from the left side around the notch. They follow the last 12 levels, so the pool moves slower than the bars. In silence a thin layer stays. It runs dry when the microphone closes. Words, messages and results have no dots.

- **Listening (Mac):** a round badge, 48 by 48, with five bars of the waveform and nothing else. It is there at its full size from the first frame. No red dot, no time, no mode name: the tooltip and VoiceOver say the mode, and the one Auto picked for the app as soon as it is known.
- **Listening (Windows, iPhone):** red dot, waveform, time, mode name in `bar_muted`.
- **The waveform** is plain upright bars with round ends, 3 wide, 6 from one to the next, 4 to 30 high, in `bar_text`, centred on one line, moving with the voice. In silence the bars are 4 high.
- **Rewriting:** the bars settle to 4 high in `bar_muted`, with "Cleaning up".
- **Done:** a check in `bar_success` and "Added to Notes". It leaves after 0.9 s.
- **Learned (Mac):** a check in `bar_success`, "Learned Kaitlyn", and Undo as the button. It comes after "Added to Notes" has gone, never while a dictation runs, and leaves after 4 s.
- **Trouble:** a symbol, one sentence, and one button when there is something to do. It stays until it is dealt with or 4 s have passed.
- **Not pasted:** a lock for a field that must stay private, a tray otherwise, one line that says why and where the words are ("1Password is blocking typing. Your words are in History."), and Copy as the button. It stays for 8 s, and "Copied to clipboard" takes its place after a click. The Windows bar shows it only for words that are not in History, with the sign for trouble.
- **Hands-free:** Cancel at the left end and Stop at the right end, round and 32 wide. Stop is the white one, on the Mac red with a white square. On the Mac the five bars stand between them. While the shortcut is held, Cancel shows when the pointer comes to the right end.
- **Live words (Mac):** the badge grows into a bar as the first words come, and its five bars glide to the right end. The words are 14/20 regular. One line in a bar of 352, then up to two lines in one of 544, 64 high. When the microphone closes the words turn `bar_muted` and the bars lie still.

### Talking to Blood Buddy (Mac)

- **Character.** A red blood drop whose tip curls to the right, with two round white eyes low in its belly, lit from the upper left in the shared ordered dither. From 30 pt on it smiles with two small fangs. Never a plain ball and never slanted bars for eyes: that is the mark of Grok. The 18 pt menu template cuts them out. Pause closes the eyes. The menu icon sleeps for a random one to two minutes between short seven-frame glances. Skip them during display sleep, screen lock, two minutes of inactivity, Low Power Mode or Reduce Motion.
- **Motion.** Open the shoulders first, then pull the drop down from the edge. Reveal the text and field in place once each fits. Let its sides stretch into voice bars. While thinking, divide it into three small drops, then gather them around the eyes to answer. Raised eyes ask for attention, an upright tip signals a reminder, upward arcs mean done, downward strokes mean trouble. Interrupt a turn wherever it is. With Reduce Motion, fade between still poses.
- **Life.** On the card and on the pages Buddy breathes, blinks and looks at a moving pointer. He acts out what happened: two hops and flying drops for finished, a lean to the words for waiting, a shiver and one drop running down for failed, the swing of a bell for a reminder, a moving mouth while he answers. He repeats it every 6 seconds, and after 12 seconds only that moves. A click squashes him, a pull stretches him, and three quick clicks turn him over. None of that does anything else. The code is in `BuddyLife.swift`.
- **Card.** A black shape meets the top edge of every display with concave shoulders and large lower corners. Keep the centre and width fixed throughout a conversation. Reserve the middle of the header for the camera. Place the state at left and the level, divider and close button at right. The drop is 18 pt in the compact header. When the card opens it comes down beside the words and grows to 56 pt. A low bank of red dots rises while Buddy works. Use no other decoration behind the words.
- **Answers.** Keep the last two lines of the question above the answer. Leave existing words in place and open the bottom edge as lines arrive. Use 15/22 text and bold key figures. Only Settings names the service. Show Done, Copy, a pin and the Follow up field with a completed answer. An answer from the web has its pages in one line between the text and the field: at most three chips, 22 high, in the glass of the Done chip, with the host in `bar_muted` and nothing else. The host turns `bar_text` under the pointer, and a long one loses its start. While the service searches, the header says “Looking it up…” and the question stays. Only a click in the field takes keyboard focus. Return or Send asks another question. Escape closes the card. Answers stay for 6 seconds plus 0.28 seconds per word, and while pinned, being edited, with words in the field or under the pointer. A pinned one, or one with words in its field, comes back after a dictation elsewhere. A question that was typed and got no answer stands in the same field at the bottom of the card that says why.
- **Dictating into a field of the card.** The card and its field stay. Buddy listens in the header, with the level bars and the white Stop at the right in place of the round buttons, and then with the dots and the stage, such as “Inserting”. Send and the other buttons are dim until the words are in the field.
- **Live chat.** The same card, open for as long as the microphone is on. Its header says “Listening” with the level bars all the time, also while Buddy thinks and beside an answer. No source, symbol, Done or pin there. Buddy listens on the first card and beside a complete answer, and acts out the rest as always. “Thinking…” stands in `bar_muted` where the answer will be, and the red dots stay away: they would come and go with every sentence. The field is on every card. What Buddy hears stands in it in `bar_text` like a placeholder, its end when it is long, and gives way to typed words. Copy shows a check mark and leaves the card.
- **Alerts.** For thread alerts, put the source name and its 18 pt app icon in the header. Buddy stands beside the title, never a large symbol. What happened, such as “has finished”, has the color of its meaning. Without a source, an 18 pt symbol in the header identifies the topic. Use the calendar, plane, moon and bell for events, travel, early starts and reminders. Threads need no symbol: the words and Buddy say what happened. Use a camera for a screenshot, checklist for a new reminder, a calendar with a plus for a new event, a clock face with a hand for a timer in the yellow of a due reminder, and calendar with clock for up to five aligned rows. An app or a page that opens needs no card. An arrow marks a ready update. Keep the Blood Buddy header until it is installed. Open shows the update in the menu. A triangle and words explain an error.
- **Threads** (T3 Code, and Claude Code and Codex in a terminal). One kind of row for all: the 14 pt logo of the source, the state as a word with its time, and the title with its project or folder. The word has a color by what it means: `buddy_waiting_word` for what waits or needs approval, `bar_success` for finished, `buddy_failure_word` for failed, `bar_muted` for what runs. The time is in `bar_muted`. The header names the source while the whole card is of one, else Blood Buddy. A row lights up under the pointer and opens its thread, or picks it under “Which one?”. A message waits as a draft: the thread in the title, its question or project in `muted`, the answers to pick from as buttons, the exact text in a field that grows to eight lines, then Send as the white button and Cancel. A picked answer is red. Send stays dim until the text can go out. Return in the field sends, Shift and Return starts a line. The card stays for five minutes, through a dictation, and while it is edited. With changed words it stays until the user decides, and comes back after any other card. The close button of such a card, or of a message that did not go out, leads to a card with Copy.
- **Actions.** Use small round buttons with a translucent face for Close, Copy, Pin and More. Join, Open or Done and optional Later stay together by the title. Keep the menu for turning off a kind of alert. Cut a long thread title before the status. A new reminder, a new event and a new timer offer Undo, a saved screenshot offers Show. A timer that is over offers Done, says “time is up” in place of a state, and stays until it is closed. Never interrupt a dictation or take focus for an alert.

### Around the notch (Mac)

On a screen with a notch the bar is the notch, made wider and longer. It is `bar_notch`, as black as the notch, with no edge and no shadow, and round where it meets the edge of the screen. A dictation covers 58 of the menu bar on each side while it shows.

- **Listening:** the five bars at the left of the notch, up to 20 high, and Stop at the right, 22 wide, held or hands-free. Escape cancels, so there is no Cancel.
- **Words:** it opens downward and gets no wider: 34 for one line, 56 for two. The newest two lines stay. When the microphone closes the words turn `bar_muted`, the bars lie still and Stop goes.
- **Messages:** the symbol at the left of the notch, the words below it on one line or two, with the button beside them. Only a message that does not fit makes it wider.
- **Talking and alerts.** Keep Blood Buddy and the status left of the camera and the round controls right of it. Longer text starts below the camera.
- **Coming and going:** it grows out of the notch and goes back into it. The black stays, what stands on it fades.
- While the menu bar popover is open where it would be, the bar or card sits beside the popover.

## Motion

180 ms with the shared curve for changes, 120 ms for hover and press, nothing longer than 300 ms. Move opacity, position and size only. Only the waveform, progress and Blood Buddy move on their own. With Reduce Motion on, changes fade and the helper holds each pose still.

## Each platform stays itself

- **Mac:** a normal window with the standard title bar buttons and menus. Real app icons from the system.
- **Windows:** the window has Windows' own caption buttons, scroll bars and focus behaviour, Segoe UI, and follows the light or dark setting and the text size of the system.
- **iPhone:** native SwiftUI and UIKit only. System tab bar, navigation bar, lists, sheets, menus, switches and Liquid Glass do their own thing. The tokens colour them: `canvas` behind grouped lists, `panel` for rows, `accent` for switches, `action` for the main button. Where a rule here and the system disagree on size or spacing, the system wins. Keyboard keys follow iOS. Dictate in the tab bar is the main button of History, Modes and Vocabulary, so the buttons in those pages, Copy too, are not.
