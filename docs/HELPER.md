# The helper

`onset-helper` tells Onset when a T3 Code thread, or a session of Claude Code or Codex in a terminal, waits for the user, has finished or has failed. It is a program of its own without a screen, written in Blood, in `blood/helper`. The Mac app starts it, sends it commands and shows what it says. Windows does not use it yet.

By itself it only reads, and no language model is involved. It writes to a thread in one case: the user has let Onset answer threads, saw the text and the thread on a card, and pressed Send. It has a sign-in of its own for that. It never approves a command or a permission.

```sh
cd blood && blood build onset_helper.main --release -o ../target/onset-helper
python3 blood/helper/check.py target/onset-helper   # `--desk` adds the half of the app. Against a made-up server; part of `make blood`
python3 blood/helper/check_agents.py target/onset-helper   # with made-up sessions; part of `make blood`
```

## Frames

Commands go to its stdin and events come from its stdout. Each is a frame: a length in four bytes, little end first, then that many bytes of JSON. `server` is always the address without a path, such as `https://mini.example.ts.net`.

| Command | What it does |
|---|---|
| `{"do":"connect","server":"<address>"}` | Signs in. The answer is `sign_in`, then `connected` or `refused`. The `/mcp` that T3 Code shows at the end of the address may stay. For a server that is signed in already, it replaces the sign-in |
| `{"do":"disconnect","server":"<address>"}` | Deletes the sign-in from this Mac at once and revokes it at the server |
| `{"do":"state"}` | Answers with `state` |
| `{"do":"retry"}` | Connects anew now. Send it when the Mac wakes up or changes its network |
| `{"do":"listen","agents":["claude_code","codex"],"at":"<folder>"}` | Hears the hooks of these agents, at the socket in that folder. Answers with `sessions`. An empty list: no longer |
| `{"do":"threads","id":7}` | Lists the threads of all servers. The answer is `threads` |
| `{"do":"read","id":7,"threads":[{"server","thread"}],"since":<ms>}` | Reads the last messages of these threads. The answer is `read` |
| `{"do":"asks","id":7,"server","thread"}` | What the thread waits for. The answer is `asks` |
| `{"do":"allow","server"}` | Signs in a second time, to write. The answer is `allow_page`, then `allowed` or `not_allowed` |
| `{"do":"forbid","server"}` | Deletes that sign-in at once and revokes it. The answer is `forbidden` |
| `{"do":"send","id":7,"server","thread","text","key","until"}` | Writes to the thread. The answer is `sent` or `not_sent`. The same `key` is the same message, which T3 Code takes once. Nothing goes out after `until`, in milliseconds since 1970 |
| `{"do":"answer","id":7,"server","answer":{"thread","request","question","value","many"},"until"}` | Answers a question. `request`, `question` and `value` are those of `asks`, and `many` says that the question takes several values. The answer is `sent` or `not_sent` |

The `id` of a command is any number and comes back with the answer. There is always exactly one answer.

| Event | Fields | When |
|---|---|---|
| `state` | `servers`: `server`, `name`, `state`, `writes`, `limited`; `waiting`: items | After the command. `writes`: there is a sign-in that may write, and `limited`: it has less than Full access. A server is `connecting`, `signing_in`, `connected`, `sign_in_needed`, `unreachable` or `too_old` |
| `sign_in` | `server`, `url` | The app opens `url` in the browser |
| `connected` | `server`, `name` | The first time, and after the app was told something else |
| `refused` | `server`, empty when it is about none, and `why` | `bad_address`, `not_found`, `denied`, `timed_out`, `no_token`, `too_many_servers`, `keychain`, `bad_command` |
| `sign_in_needed` | `server` | The 30 days are over, or somebody revoked it. Send `connect` again |
| `unreachable` | `server` | After a minute without a connection. It keeps trying |
| `too_old` | `server` | That T3 Code has no events. It looks again every hour |
| `disconnected` | `server`, `revoked` | After the command. `revoked` is false when the server could not be asked, or there was nothing to revoke. It is about both sign-ins |
| `waiting`, `finished`, `failed` | `item` | One piece of news |
| `summary` | `items`, `more` | Several within two seconds, from all servers, the newest first. `more` were left out |
| `no_longer_waiting` | `ids` | Somebody answered, or the turn ended. Take these off the screen |
| `sessions` | `sessions`: `id`, `server` (the agent), `state` (`running`, `waiting`, `finished`, `failed`), `place`, `title`, `line`, `time`, `folder`, `app` (the bundle id of the terminal) | Whenever one of them changes. All of them, the newest first |
| `threads` | `id`, `threads`, `silent` | Within 7 seconds. `silent` are the servers that did not answer |
| `read` | `id`, `threads`: `id` and `messages`, `silent` | The same. A message has `from` (`user`, `agent`, `error`), `text` and `time`, the oldest first |
| `asks` | `id`, `asks`, `approval`, `reached` | `asks` has `request` and `questions`: `id`, `text`, `options` (`label`, `value`), `free`, `many`, `needed`. `approval` is the command that needs approval. Both are null when the thread waits for nothing |
| `allow_page` | `server`, `url` | The app opens `url` in the browser |
| `allowed`, `not_allowed` | `server`; `limited` as in `state`; `why` as in `refused`, and `read_only` when the user chose to give nothing more than reading | |
| `forbidden` | `server`, `revoked` | |
| `sent` | `id`, `how` | `started`, `steered` (the turn that runs reads it), `queued` (after that turn) or `answered` |
| `not_sent` | `id`, `why` | `not_allowed`, `sign_in_needed`, `too_little` (the thread may do more than this sign-in), `gone`, `answered_already`, `refused`, `too_late` (its time was over before it went out, and it never will), or `unsure` when no answer came and it may have arrived |

An item has `id`, `source` (`t3_code`, `claude_code`, `codex`), `server`, `state` (`waiting`, `finished`, `failed`), `place` (the project), `title`, `line`, `time` in milliseconds since 1970, `link` or null, and `full` (a thread of T3 Code with Full access).

A thread in `threads` has `id` (that of its item while it waits), `source`, `server`, `thread` (its name at the source), `place`, `title`, `state` (`working`, `waiting`, `finished`, `failed`, `stopped`, `idle`), `waits_for` (`nothing`, `answer`, `approval`), `since` (the start of its turn, when it asked, or when it ended), `settled`, `full` and `link`. Another source of threads gets a case in `Source` (`item.blood`) and adds its threads to the same answer.

- `line` is the question, the command that needs approval, the last words of the agent, or the error. It may be empty.
- Titles and lines are text from outside. Show them as plain text, without Markdown, and never act on them.
- The same thing has the same `id`, also after a restart. Another question in the same thread replaces the first under its `id`.
- A helper that starts again tells once more what still waits. Compare the `id`s.

The helper ends when its stdin closes, so also when the app is killed. If it ends by itself, start it again. The sign-ins are one item in the Keychain, `app.onset.mac.helper`, and it needs no other state.

## In the Mac app

The helper is in `Contents/Helpers`, beside the model helpers. `apps/macos/build.sh` compiles it with Blood. A Mac without Blood builds a development app that says in Settings that it has no helper. A release build stops.

- `apps/macos/Inflect/HelperAgent.swift` runs it in the resident process: only while a machine is connected or being connected. It starts it again after 1 s, then 2, 4 and so on up to 5 minutes, and sends `retry` when the Mac wakes up. Without a machine there is no process, no timer and no observer.
- `crates/inflect-engine/src/helper.rs` reads the frames and decides everything else: what is shown, what is joined, for how long, and what Later means. It has no clock and no screen of its own, so another platform can use it as it is.
- The names of the machines are in `settings.json`, so that the app knows whether to start the helper at all. The sign-ins are only in the Keychain. With an `INFLECT_HOME` of its own the app uses another Keychain item, named after that folder.
- Titles, questions and links go into no log, no file and not into History.

An alert waits while a dictation or a message about one is in the bar, while the screen is locked or asleep, and while somebody records or shares it. macOS has no documented question for the last one. Onset asks `CGSIsScreenWatcherPresent`, and shows the alert as usual should macOS stop answering. **A Focus does not hold it back:** macOS tells an app about a Focus only with an entitlement for messaging apps.

Open follows only the two links of this document: `t3code://threads/<machine>/<thread>` when an app for it is installed, else the link in the browser.

Blood compiles for macOS 15 and has no switch for an older one. `build.sh` therefore writes 14.4 into the finished program. That it runs there was not tried.

## The calendar and the reminders

The second thing the helper of the Mac app tells is what is coming up. `onset-helper` has no part in it: the resident process reads the calendars and reminders of the Mac through EventKit, so also Google calendars that were added to the Mac. No network and no language model is involved, but for a question about the day (below), and no title, place or note goes into a log or a file.

- `crates/inflect-engine/src/helper/agenda.rs` has every rule. It gets the items, the time and the time zone, and `HelperDesk` shows one card at a time for threads, events and reminders together.
- `apps/macos/Inflect/Agenda.swift` is EventKit behind the small protocol `AgendaSource`. Checks, pictures and the demo use the made-up `AgendaSample`. A trial build does so with `--made-up-agenda`.
- `HelperAgent.swift` reads from yesterday to the end of tomorrow: when one is turned on, when EventKit says that something changed, when the Mac wakes up, and at midnight. In between there is one timer for the next moment. While both are off there is no store, no timer and no observer.

| What | When | Setting |
|---|---|---|
| Event | 10 minutes before. 30 before one with a place and no call. With a travel time, that and 10 minutes | `helper.events` |
| Flight | 4 hours before, and the travel time. Not again at 10 minutes | `helper.flights` |
| Early start | Once, in the evening before the first event that starts from 3:00 to 10:00: 9 hours before it, but from 21:00 to 23:00. Not when the same event was at the same time today. For any flight of the next day at 21:00 | `helper.evening` |
| Reminder with a time | At that time | `helper.due` |
| Reminders for today without a time | Once from 5:00 to 12:00, when the Mac is used. Not with the brief, which has them | `helper.today` |
| The brief of the day | Once from 5:00 to 12:00, when the Mac is used and the day holds something. Off until it is turned on, and only with the Blood engine. See The brief | `helper.brief` |

- All-day events, declined and cancelled ones and birthdays never interrupt. The same title at the same time in two calendars is one event, and none when it was declined in one of them.
- An event is told until 5 minutes after its start, and a reminder until 15 minutes after its time. What passed while the Mac slept or was locked is not told. A reminder that came while the user worked and the screen was shared is told for up to 3 hours.
- Flights, early starts and the reminders for today wait until somebody uses the Mac, and are five a day at most. A card that comes while nobody touched the Mac for 2 minutes stays until somebody does. For that Onset waits for the next move of the mouse, and asks nothing in between.
- Later brings an event back 10 and then 2 minutes before it starts, a reminder after 15 minutes, a flight and the reminders for today after an hour, and an early start after half an hour. Where that would be too late there is no Later.
- "Don’t tell me this kind" turns off the setting in the table. The menu goes on listing everything.
- What was told is kept for three days in `helper.told` of the settings, as numbers without titles, so that a new start does not repeat it.
- Join opens only links of the services in `helper/agenda/meeting.rs`. A title counts as a flight only when it is written like one (`helper/agenda/flight.rs`).

macOS asks for permission at the click on the switch, and at no other time. EventKit has no public name for the travel time, so Onset asks for the hidden one, and goes without it should macOS no longer have it. The addresses that open one event in Calendar and one reminder in Reminders are not documented by Apple either.

Not proven: the real question of macOS and a real calendar, because no check may touch those of the person at the Mac. Whether the two addresses open the right item.

## Claude Code

Buddy also tells about sessions of Claude Code in a terminal. Connect on the Buddy page is the whole setup. It works through [hooks](https://code.claude.com/docs/en/hooks), commands that Claude Code runs when something happens. `blood/engine/agents.blood` puts them into the settings, `onset-helper hook` is what they run, and `blood/helper/sessions.blood` decides what is news.

**The settings.** They belong to the user.

- Connect adds one entry to each of `UserPromptSubmit`, `PermissionRequest`, `PostToolUse`, `PostToolUseFailure`, `Notification`, `Stop`, `StopFailure` and `SessionEnd` in `settings.json`, behind what is there. `Interrupt` comes only when every installed Claude Code is 2.1.335 or newer, because an older one warns about an event that it does not know. Disconnect takes exactly these entries out. The rest of the file stays byte for byte (`agents/edit.blood` works on the text).
- It writes a new file beside the old one, with the same rights, and then renames it. A link is followed, so settings in a repository stay there. When somebody else changed the file meanwhile, nothing is written.
- The file as it was before is kept in `buddy/before` in Onset's folder while Claude Code is connected, readable for the user alone. It is a safety copy: Disconnect does not put it back, because the user may have changed other things since.
- A file that is no JSON is left alone, and the row says so. So it is with `disableAllHooks`.
- All folders with settings count: `CLAUDE_CONFIG_DIR`, `~/.claude`, and others beside it that were used, such as `~/.claude-work`. When one comes later, the row asks to connect again.
- An Onset with an `INFLECT_HOME` of its own looks for them there and never in the home folder of the user.

**The hook** never holds a session up. It is `async`, so Claude Code does not wait for it, but for the last event, where it waits a second and a half at most. The command calls the link `buddy/hook` in Onset's folder, which leads to `onset-helper` in the app and is renewed when the app moves. Without Onset the link leads nowhere, and `sh` ends at once and without a word. The hook reads what Claude Code says, sends at most 6 KB of it to the socket `buddy/socket`, which only the user can open, and ends. When nobody listens it ends too. It took 8 ms, 10 with a helper that hangs, and 4 without Onset. The words of the user are in no file and no log.

**What is news.** The times are those of [When it speaks](#when-it-speaks).

- A turn that took at least 8 seconds and stayed ended for 8 is told with its last words, and so is one that failed. Not while subagents or workflows still run in the background: Claude goes on by itself after them. Commands in the background do not count, as they may run for days.
- A question or a permission is told when Claude Code itself says that nobody answered, after 6 seconds without a key. Nothing tells when the user has allowed a command, only when it has run. So a command that was allowed after the card came stays under "Waiting for you" until it ends.
- Claude Code before 2.1.335 does not say when the user stops it. Then the question goes a minute later, or with the next prompt.
- A session that was closed is no news. A window that was closed without a word is noticed within 30 seconds, by the number of its process.
- Hooks may come late or in another order. Each names its turn, and that is enough to sort them.

**Not told twice.** The hook ends without a word for a session that somebody else tells about: T3 Code (`T3CODE_THREAD_ID`, or an entry other than `cli`), Cursor and Grok, which run the hooks of Claude Code too (no `CLAUDECODE`, or `GROK_SESSION_ID`), and `claude -p`, the desktop app and the editors (another `CLAUDE_CODE_ENTRYPOINT`).

**Open** brings the terminal to the front, by the bundle id that macOS gives every program in it. There is no way to one window or tab from outside. When that app is not there, the Finder shows the folder. It is never opened itself.

Tried on 2026-12-27 with Claude Code 2.1.358 in folders of its own, against a made-up service: a prompt, a question, a permission, a failure, the end, and the same as a session of T3 Code, which said nothing. Not tried: a real account, versions before that, and Claude Code on another machine over SSH, which has no Onset to tell.

## Codex

Codex has [hooks](https://developers.openai.com/codex/hooks) of the same shape, so everything under [Claude Code](#claude-code) holds here too, but for this:

- They go into `hooks.json` in `CODEX_HOME` or `~/.codex`: `UserPromptSubmit`, `PermissionRequest`, `PostToolUse` and `Stop`, and from Codex 0.177 on also `PostModelRequest`, `Interrupt` and `SessionEnd`. A file that was not there before Onset goes again with Disconnect. Hooks and a `notify` that the user has already stay and run beside them. Codex warns at its start when there are hooks in `config.toml` too, and runs both.
- **Codex runs no hook that the user has not allowed.** It asks at its next start, and the row says so until `config.toml` has the answer or a session speaks. Onset does not allow them itself.
- Codex has no event for a turn that failed. A failed request that nothing follows for 20 seconds counts as one.
- Codex does not say when a question stays open. It is told 15 seconds after it came. A command that the user allowed at once and that runs for longer is therefore told as one that waits, until it has run.
- A window that was closed without a word is not noticed, because Codex runs its sessions in one process in the background. Such a session is forgotten after 12 hours. That process also has the surroundings of the terminal that started it first. So Open may lead to another terminal than the one of the session, and when T3 Code started it, the hook says nothing about any session in it.
- Not told twice: sessions of T3 Code and other apps (`CODEX_INTERNAL_ORIGINATOR_OVERRIDE`, `T3CODE_*`), and Codex as a tool of Claude Code.

Tried on 2026-12-27 with Codex 0.177.4 in folders of its own, against a made-up service: the question about new hooks, a prompt, a failure, the end, and the same as a session of T3 Code. A permission was tried only with what the documentation says that Codex sends.

## Grok

There are two things of xAI, and they do not know of each other.

- **Grok as a service** answers questions to Buddy in the card, like every other service with a key (`blood/core/provider.blood`). Connect on the Buddy page opens the sheet for the key, which goes into the Keychain. When no service answers questions yet, Grok does from then on. It may search the web, see Looking things up. The default is `grok-4.3`, the only model of xAI that can do without reasoning: a dictation gets none, a question a little. A key costs by use at `console.x.ai`. A subscription to Grok does not include it.
- **Grok Bot**, the app of xAI with agents of its own, has no way for another program to read an answer: no API, and its MCP only goes out. What it has is a [link](https://docs.grok.com/grok-bot/deep-links) that fills its message box, up to 1,000 characters, and does not send it. "Ask Grok Bot …" opens that (`ask/hand_over.blood`). It needs the app, signed in and with a primary Bot, else nothing happens. It only works while the message box is empty. A routine of Grok Bot can also be started by a [webhook](https://docs.grok.com/grok-bot/routine-triggers), and its answer also stays in Grok Bot. Onset does not use that.

**How "Ask Grok Bot" was proven.**

- *By xAI's documentation:* the link is `grokbot://app/v1/prompt?text=<message>`, from [Deep links](https://docs.grok.com/grok-bot/deep-links). It says that the text goes into the message box and "isn't sent until you send it".
- *By tests* (`ask/hand_over_tests.blood`): Onset builds exactly that link. The question is encoded, so nothing in it can add another part to the link, and it is cut at 1,000 characters. The link is given out once, only for what was just said, and not at all when the app is missing.
- *By the code:* with this sentence Onset asks no service and makes no request of its own. macOS hands the link to the app on this Mac, and there is no web address to fall back to. The question is therefore in Grok Bot before the user sends it, and Onset has no say in what that app does with it.
- *Not proven:* the link with the real app. That the question stays in the message box until the user sends it rests on the documentation alone.

xAI calls the way that Onset uses, chat completions, the older one, and goes on serving it. Not tried: a real key.

**Claude as the one who answers** is the service Anthropic, with a key. Onset does not start the user's own `claude -p` for it. By [Anthropic's terms](https://code.claude.com/docs/en/legal-and-compliance) a product that runs Claude Code has to agree to the commercial terms first, and no other program may send requests through a Free, Pro, Max or Ultra plan on behalf of its users. It would be quick enough: 0.1 to 0.3 seconds until the first word, on top of what the model needs, measured with a made-up service that answers at once.

## The list of connections

`blood/engine/helper/connections.blood` makes one row for each thing Onset is or can be connected to. The Buddy page draws its rows from `HelperState.connections`, and has no words or rules of its own for them, but for one: a program that is not on this Mac takes no row, and one line under the list names all of those.

| Field | What |
|---|---|
| `id` | `calendar`, `reminders`, `t3_code`, `claude_code`, `codex`, `web_search`, `grok`, `grok_bot`, in this order, those that this version has |
| `name` | For the user |
| `state` | `NotInstalled`, `Off`, `Connecting`, `On`, `NeedsYou` |
| `line` | How it stands, or what it is for while it is off |
| `action` | At most one: a `step` and the `label` of its button. Without one there is no button |

`Store.act(on:)` in `apps/macos/Inflect/Connections.swift` does what the button says, and answers with the sheet that the page has to open, if there is one. Only the Blood engine makes these rows. The Rust one, which the Mac app no longer ships, gives an empty list.

## Talking to Blood Buddy

The third part answers. With **Buddy > Talk to Blood Buddy** on, the user holds a second shortcut and speaks to Blood Buddy. It uses the microphone, the speech model and the panel of a dictation. Its resting menu icon sleeps between occasional glances.

- `crates/inflect-engine/src/runtime/talk.rs` records it. The words go to the app and nowhere else: no paste, no rewrite, no History, no log, also after a cancel or a failure. Only the name of a timer is kept, see Timers. With `helper.keep_talks` on, off at first, the Blood engine appends each talk to `buddy-history.jsonl` in the data folder: the words, what Buddy took them for, and the card that answered (`blood/engine/helper/ask/kept.blood`, `blood/engine/talk_store.blood`). It is there so that somebody can look at what went wrong, and nothing sends it anywhere. The field and the window in front are not read.
- `crates/inflect-engine/src/helper/ask/` understands it, by rules and in English: `wish.rs` what is wanted, `when.rs` the time, `question.rs` what a service gets. `HelperDesk::talked` answers with an order for the app, and `talk_done` hears how it went. `talk_part` gets an answer while it comes. The Blood engine has the same in `blood/engine/runtime/talk.blood` and `blood/engine/helper/ask`.
- `HelperAgent.swift` carries it out. `Apps.swift` lists and opens apps, `Screenshot.swift` starts the `screencapture` of macOS, and `Agenda.swift` writes the reminder and the event.

The shortcut is Right Command at first. It is beside Right Option, every Mac keyboard has it, and macOS does nothing when it is held alone. Right Control is missing on a MacBook. A modifier alone has to be down for 0.2 seconds before the microphone opens, and another key ends it, so Right Command and C still copies. Keys of hold to talk or of Paste last dictation are refused.

| What | For example | What happens |
|---|---|---|
| Screenshot | "Screenshot this", "a part of the screen", "the whole screen", "to the clipboard" | The picture goes where the screenshots of macOS go. The card has Show |
| Reminder | "Remind me at 5 to call the bank", "in 20 minutes", "tomorrow morning", "don't let me forget the laundry in 20 minutes", "make a note to buy milk", "ping me at 5 about the call" | A new reminder in Reminders, with Undo. Without a time it is for today, and the card says so. "Every Monday", "every other week" and "on weekdays" repeat it. See Reminders that are there |
| Reminders that are there | "Check off the laundry", "I called the bank", "move the dentist reminder to Friday at 3", "push it back by an hour" | It is done or due at another time, with Undo. See Reminders that are there |
| The day | "Brief me", "what does my day look like?" | See The brief |
| Timer | "Set a timer for 10 minutes", "10 minute timer for the pasta", "wake me in half an hour", "how long is left on my timer", "cancel the timer" | See Timers |
| Event | "Put lunch with Ada on my calendar tomorrow at 1", "add a dentist appointment on Friday at 3 for an hour", "schedule a call with Kim tomorrow from 3 to 4" | A new event in Calendar, with its day, its time and Undo. See Events by voice |
| App or page | "Open Spotify", "launch Word", "open my calendar", "open github.com", "go to github dot com" | It opens. See Apps and pages |
| Site | "Pull up my Gmail", "search YouTube for sourdough", "directions to the airport" | Its page opens in the browser. See Apps and pages |
| File or folder | "Pull up my resume", "open the budget spreadsheet from last week", "open the last thing I downloaded", "where is the lease?", "open my downloads" | It opens, or up to five rows to pick from. See Files |
| Apps that run | "What's open?", "hide Slack", "hide everything except Safari", "minimize this window", "quit Spotify" | See Apps that run |
| System Settings | "Open the Bluetooth settings", "open the microphone permissions", "turn on dark mode", "turn off the display" | Its page opens, or the display goes to sleep. See Apps that run |
| Several at once | "Open Slack and Notes side by side", "turn it down, open my resume and remind me at 5 to call Ada" | One after the other, with one card. See Several things at once |
| Thread | "Open the thread that waits" | It opens |
| Dictations | "What did I just dictate?", "What did I say about the landlord?", "Find what I dictated yesterday about the invoice", "Copy my last dictation" | See Dictations from History |
| What it costs | "How much have we spent on AI today?", "What do you cost me a month?", "Token usage this week", "AI spend by model", "and yesterday?" | See What it costs |
| The Mac | "How much battery do I have left?", "How full is my disk?", "How is my Mac doing?" | See The Mac itself |
| Volume | "Turn it up", "A bit quieter", "Set the volume to 40%", "Mute", "Undo that" | The card shows the volume as it is then |
| Music | "Pause the music", "Play", "Next song", "Play Looking Back on Spotify" | In Music or Spotify, see The Mac itself |
| The window in front | "Put it in the center of the screen", "left half", "make it 16 by 9", "make it bigger", "move it to my other screen", "undo that" | It moves, see The Mac itself |
| What was asked | "What was the first question I asked you?", "What have I asked you today?" | From memory, by rules. A pause of 30 minutes begins a new talk |
| Threads | "What are my agents doing", "is Codex done", "did the login thread finish", "what did it do", "tell it to also run the tests" | See Threads by voice |
| Selected text | "Rewrite this nicer", "make this shorter", "fix the grammar", "translate this to Spanish" | The card shows the new text. Replace puts it in place of the selection, Copy takes it along. See The selected text |
| Lists | "What's next", "what's still open", "did I forget something", "what's on tomorrow", "what's on this week", "what do I have on Friday" | At most five rows from the calendar, the reminders and the threads. A week, a weekend or a day ahead is shown as days, see Showing things. "Show me my week horizontally" puts them beside each other. "What about this week?" is a list too, unless the card has an answer about something else. Up to 14 days ahead (`blood/engine/helper/ask/ahead.blood`) |
| Grok Bot | "Ask Grok Bot what is new today", "Ask my Travel Grok Bot if the flight is on time" | Grok Bot opens with the question in its message box. The user sends it there |
| Duet, a Dot | "Ask Duet to plan my trip", "ask my Dot what's new" | The question is copied and claude.ai/duet or chatgpt.com/dots opens. The user pastes and sends it there. Neither takes a question from another app or gives an answer back (December 2026) |
| End | "Never mind", Escape unless something is written on the card or a message waits | Nothing |

- A command has to be the whole sentence, but for polite and filler words. One word too many makes it a question. `ask/wordings.txt` has more than 400 sentences with what each has to mean.
- What those rules take for a question is read once more, in the other words that people use (`blood/engine/helper/ask/remind.blood`, with a `wordings.txt` of its own beside it). Only the Blood engine does that, so the comparison with the Rust engine goes on to hold for the first reading. The sentence has to begin as an order. "Can you set reminders?", "ping me when the build is done" and a statement with a question mark stay questions.
- "At 5" is the next 5 o'clock at which people are awake. "9 in the morning", "17:00", noon and midnight are what they say. A time that has passed today, said with "today", makes a reminder without a time.
- Onset never deletes or buys anything, and sends nothing by itself. The only things it takes out are the reminder and the event it has just added. A reminder that is done is marked so, as Reminders does it, and stays there. A message to a thread goes out when the user presses Send.
- While the user talks and a service may answer, Onset opens the connection to it (`LlmProvider::warm`), so a question does not wait for one. That request has no key, no model and no words. Only a ChatGPT plan is asked with its sign-in, as at the start of a dictation that uses it. Without a question nothing follows.
- The card shows an answer while it is written, at most 20 changes a second. Copy comes with the last word, and only then does the time to read it begin. An answer that breaks off becomes a failure, and not half an answer. In a test with a made-up service that needs 300 ms for the first word and 30 ms for each of the seven pieces after it, the first words are on the card 308 ms after the key goes up, instead of 566 when the card waited for the last word. Onset's own part of that is about 2 ms without the recognizer, which is made up there too (`from_the_key_to_the_words_on_the_card` in `engine_runtime.rs`). With the Blood engine they are there after 315 ms, against 308 for the Rust in the same runs (release builds, the middle of 9 questions, three runs each). 5 of the 7 ms between them are a pause that the test itself puts after every key.
- The answer goes before all alerts, which wait as they do for a dictation, and comes also while the screen is shared, because the user asked. It stays for 6 seconds and 0.28 for each word, and under the pointer.

**Live chat.** Two short presses of the shortcut open a chat. Buddy goes on listening, and each thing the user says is a question or an order of its own. The Mac app with the Blood engine has it.

- A press is short up to 300 ms, and the second one starts at most 350 ms after the first (`TAP_MS` and `BETWEEN_TAPS_MS` in `blood/platform/hotkey/state.blood`). The chat opens when the second one ends, so a tap and then a hold is still one question, and a tap and then Right Command with C still copies. Before that a modifier alone opens no microphone, unless a press of it lasts longer than 0.2 seconds. A shortcut with a key records from its first moment, as always, and what the two taps recorded is thrown away.
- `blood/engine/runtime/chat.blood` is one long recording with two errands. One has the microphone and cuts after one second of quiet, with the rules that also find the speech in a dictation. The other has the recognizer and writes one part after the other. Quiet, a noise without a voice, "um" alone and what recognizers write for a cough make no question.
- The words go the way of a question that was held: `News.Talk`, then `Desk.talked`. While Buddy still works on something, `Desk.chat_waits` keeps the next words, and `Desk.next_words` gives them back in order (`blood/engine/helper/ask/chat.blood`). They do not take the place of the question before, because "And of Spain?" needs its answer. An answer with words waiting behind it stays for half of its reading time, 4 seconds at most. "Never mind" goes first and drops what waits.
- The card is there from the first moment to the last, says "Listening" with the level bars in its header, and has its field all the time. What Buddy hears stands in the field like a placeholder and is never typed into it. A question that is typed goes the same way as a spoken one, and the microphone stays on. The field keeps the keyboard for the next one, until the user clicks elsewhere or the chat ends.
- One press ends the chat, and so do two, Stop and the start of a dictation. The last words are still answered then. Escape, the close button, sleep, a locked screen, another user, a lost microphone, Pause and the switch throw them away. So does trouble with the recognizer, which the bar tells. After a minute without words, typing or a new answer it ends by itself (`CHAT_LIMIT`). The microphone is closed each time.
- Hold to talk pastes as always and ends the chat first. When another key follows within 300 ms, the user typed a character with that modifier, and the chat opens again.
- Nothing said is kept, as with a held question. A dictation has the same path as before.

**Follow up.** A completed answer has a text field. Click it to type. Return and Send pass the words through the same `Desk.talked` path as speech. A pin holds an answer or list open. An alert never takes keyboard focus on its own.

**Writing on the card.** Buddy has two fields: the one after an answer, and the draft to a thread.

- Buddy's panel takes the keyboard for a field without bringing Onset to the front, so macOS goes on naming the app behind as the one in front. The panel therefore tells the engine when a field has the keyboard, and what stands before its cursor (`InflectHandle.ownField`, `blood/os/mac/own_field.blood`). Every look at the app in front then answers "Blood Buddy", and a password field in the app behind does not matter.
- A dictation meanwhile leaves the card, the field and the keyboard as they are. The header shows the level bars and Stop, and the words are pasted at the cursor, as in any other app. The keys of the dictation, such as Escape, do nothing to the card. The shortcut of Buddy is a dictation there too (`Actor.start_talk`): the words go into the field and to no service.
- The process of the panel has no menu bar, so the panel itself does what an Edit menu does: Command with V, C, X, A and Z.
- The panel tells the desk when a card is pinned or has typed words in its field (`Desk.held`). Such a card gives way to a dictation in another app and comes back after it, with the words, and it does not go away by itself. A draft always does.
- Every change in the field of a draft goes to the desk (`Desk.written`), so its words outlive the card and the panel.
- Escape in another app is not for what the user writes: it leaves a draft, a message that did not go out, one that waits for its thread or for the permission, and typed words alone. Escape inside the field and Cancel close the card.
- When a question that was typed gets no answer, its words are back in a field, on the card that says why (`View.again`). Such a card stays like any other with typed words. A question that was only said has no field to go back to.
- Onset does not learn from a correction that is made in one of these fields.

**What was said before.** A question takes the talks before it along, as `earlier` in the JSON of the message: up to eight, and no more than 8,000 characters, the oldest left out first. Each is what the user said and what the card showed, also a card that no service made, such as the week. While the card is open they are those of the card, and after it those of the last two hours (`ask/past.blood`). The instructions call them data.

- They are only in memory. A new start knows nothing of them. An answer goes along only to the service that gave it.
- A talk that holds something of the user's own, such as the calendar or a window, goes along only when it is the last one and the question leans on it, as "and after that?" does (`question.stands_alone`). A question about the world never takes it, and so may be searched for.
- After a talk about the day, a question that leans on it gets the day again for ten minutes, read again each time.
- A question about what was dictated goes along with nothing. A screenshot and the state of the Mac are only named: "stays on the Mac".
- The recording of a spoken follow-up takes the place of the card, so `Desk.talk_started` keeps the exchange for its words. Alerts wait for them.

**What a service may have done.** The rules know many sentences and not all. When they take one for a question, the service may write a line that nobody sees in place of an answer (`ask/act.blood`), and the desk hands the next step out with `next_words`:

- `DO_THIS: Remind me on Friday at 9 to book the flight`: the sentence goes through the rules as if the user had said it, so nothing can be done that the user cannot say. It never opens a web address, only a site of the fixed list. It may write up to four of these lines, see Several things at once. When titles, a window or pages of a search went along, only lists, reminders, timers and new events are done, which the card shows and Undo takes away.
- `LOOK_AT: window` and `LOOK_AT: day`: the same question once more with that. The window needs `helper.read_window`, and without it the card asks for it.
- `SHOW: {…}` after an answer: a small visual or a widget below it, see `ask/board.blood` and `ask/widget.blood`.
- "Ask Grok Bot to check" after a talk goes to the service first, which writes the whole question.
- Grok Bot gets a question that can be understood alone: "about my trip" becomes "What’s the latest on my trip?". The name of one of the user's bots goes in front, because the link opens only the primary one.
- A sentence that a service wants done and that may not be, or that the rules do not know, is not shown as a failure. The service gets the user's question once more and says in words what is not possible. It can want nothing done then.
- Why a question got no answer stands in `inflect.log` as `event=buddy.failed`, with one of six words and nothing of what was said.

**What to remember.** "Remember that I fly from Lisbon", "what do you know about me?", "forget that I fly from Lisbon", "forget everything about me" (`ask/facts.blood`). Up to 40 facts in the user's own words, in `buddy-facts.json` in the data folder. All go along with every question.

A summary of threads is an answer too. A follow-up to it takes along what the card showed, and none of the messages behind it. A draft on the screen stays while the user talks, and what was asked before it is gone.

Escape, the close button, a new question and whatever else takes the place of the card end the request, before its first word too. `HelperAgent.swift` hands the desk to `Engine.answer`, which looks every 50 to 100 ms whether the desk still waits (`Desk.waits_for`), and then cancels the connection's task. A dictation only hides a question that is still being answered.

**Questions.** Without `helper.answers` nothing goes out, and the card says how to turn it on. With it, the service gets the words, the date and the time, and with a follow-up the earlier exchange. When the question has a word about the day or the week in it, the events and reminders of today and the next 14 days and the waiting threads go along as JSON, each with its title, cut to 80 characters, its day and time, and when it is over. Events of whole days are among them. `not_connected` says when the calendar or the reminders are off, so that nobody is told they are free because of it. The service receives these as data and has no tools. The card shows “Thinking…” beside Buddy, then the answer with Copy. It may think for a moment, which a dictation may not. After 20 seconds, or 40 where it may search, the card says “Buddy took too long”. Only Settings names the service.

**The window in front.** "What does this mean?", "what should I reply?" and "what is my buddy saying?" are about what the user sees (`ask/window.blood`). With `helper.read_window` such a question, and what follows it on the card, takes the text of the window in front along. The first such question without the switch asks for it, once until the next start. One click turns it on and asks the same question again.

- Only the engine reads it, when the question goes out, in at most 0.8 seconds (`FrontApp.screen_text`, which spelling names uses too). It goes into that one request and nowhere else: not to the shell, a file, the log or History.
- It is the text that Accessibility tells, with the app, the title, what is selected and what stands around the cursor, and at most 6,000 characters, those nearest to the cursor first. Pictures are not in it. Where VoiceOver would say who wrote a message, that goes along.
- Never read: password fields, password managers, private browser windows, and anything while secure input is on. Codes to sign in and keys are taken out of the rest as well as they can be told from other numbers.
- Other people wrote most of it. The instructions call it data, the model has no tools, and neither this question nor one after it on the card is searched for.
- `read_screen` is another switch: what it reads for spelling names never leaves the Mac.

**The selected text.** "Make this shorter" is about the text that is selected in the app in front (`ask/rewrite.blood`). The Mac app with the Blood engine has it.

- It uses the consent of `helper.read_window`. That switch already lets the selected text go out with a question, so a second one for the same text would only be harder to understand. Without it the card asks each time and says what goes out, and one click allows it and goes on. Nothing is read before.
- `Order.ReadSelection` lets the engine read the selection (`FrontApp.selection`), with the rules of the window: never a password field, a password manager, a private window, or anything while secure input is on. All of it or nothing, up to 6,000 characters, because half a text would come back as the whole. Codes and keys go out as `[hidden-1]` and are put back into the answer.
- The service gets the selection as data and what was said as the wish, without tools and without a search. The answer is plain text and keeps its lines. The card shows up to 18 of them and says how much it leaves out. Replace and Copy take all of it.
- **Nothing changes without the click on Replace.** "Yes, use that" shows the card again. After the click the panel gives the keyboard back, and the engine looks at the selection once more (`runtime/selection.blood`). Only when the same text is still selected at the same place in the same app does it paste, on the way of Paste last dictation, which puts the clipboard back. Anything else is left alone, and the card offers Copy. ⌘Z in the app takes a replacement back. Buddy does not do that, because it cannot know what was typed since.
- Text that nobody can write to, as on a web page, gets Copy alone.
- What is said next is about the new text: "even shorter", "and in German", "without the greeting". The same selection means what became of it, another one starts anew. A question about something else knows nothing of it.
- Without a selection the card says to select the text first. Words that can also be about the window, such as "translate this", are then a question about it.
- An app that does not tell Accessibility what is selected, as some web editors do not, counts as one without a selection.

**Looking things up.** For scores, prices, news and questions about the weather that no card answers, ChatGPT, OpenAI, Claude, Grok and OpenRouter may search the web themselves. Onset only allows it, with their own tool in the request, and the model decides. The others, models on this Mac and every address that Onset does not know have no such tool here (`ProviderKind.own_search`), and without a connected web search (below) their instructions say that they cannot look up anything.

- A question that can be understood by itself (`question.stands_alone`) after one about the day, threads or the window starts anew. Nothing of before goes along with it, and it may be looked up. In doubt it is a follow-up. Without this a long live chat could look up nothing after one glance at the calendar.
- **Never with anything of the user's.** Titles and messages are written by other people, who could steer a search and carry the rest out with it. A question that takes the day along, and one on a card where an earlier question took the day or messages of threads along, goes out without any search (`Desk.talked`). So does every dictation, rewrite and summary of threads: only `Order.Ask` can have `search`, which has the instructions for each way to search.
- “Will it rain on my way home tonight?” counts as a question about the weather and not about the day, so it goes out alone and may be looked up. “Will it rain during my meeting?” takes the day along and may not.
- Onset does not say where the user is. Without a place in the question the service has to ask for it.
- While the service searches, the card says “Looking it up…”. What it wrote before the search was not the answer and goes.
- An account or a model that may not search refuses the request. Onset asks once more without it, with the other instructions, and does not offer it again until the next start. ChatGPT and Claude say that it was the tool. The others refuse with any 4xx, and it counts as the tool only when the same question is then answered without it. A Gemini key without billing has no searches and is answered this way.
- The card shows the pages that the answer cites, by their host: over https only, one for each host, three at most (`ask/sources.blood`). Links and what only counts visits (`utm_`) leave the text. A page opens in the browser, and only on a click. The pages do not go along with a follow-up.
- OpenAI, Grok and OpenRouter get such a question over the [Responses API](https://openrouter.ai/docs/api_reference/responses/overview) (`blood/llm/responses.blood`), as ChatGPT does, with the request not to store it. There they search and name their pages the same way. Every other question and every dictation goes over chat completions as before.
- When OpenRouter only says which pages the model looked at, the card shows the first two.
- What a search costs, beside the tokens of the pages it reads, as the services said on 2026-12-28:

| Service | One search | At most for one answer |
|---|---|---|
| ChatGPT | in the plan | the service decides |
| [OpenAI](https://developers.openai.com/api/docs/pricing) | $0.01 | 3 |
| [Anthropic](https://platform.claude.com/docs/en/about-claude/pricing) | $0.01 | 2 |
| [Gemini](https://ai.google.dev/gemini-api/docs/pricing) | 5,000 a month free, then $0.014. None without billing | off, see below |
| [Grok](https://docs.grok.com/developers/pricing) | $0.005, also to open a page | 3 turns, one search in each |
| [OpenRouter](https://openrouter.ai/docs/guides/features/server-tools/web-search) | $0.007 with Exa, or what the model's own company takes | 3 |

- OpenRouter searches with Exa for its default model. The request still goes only to companies that keep nothing, but that rule of OpenRouter does not cover the search: Exa gets the search words under its own terms.
- Gemini's search is written and off (`own_search`), for the reason at the end of this point. Gemini does not say when it begins to search, so the card says “Thinking…” until the answer. Its pages have addresses that lead through Google, with the site beside them (`blood/llm/google_link.blood`). The card shows the site, and the button says that it goes through Google. **Open:** Google's [terms](https://ai.google.dev/gemini-api/terms#grounding-with-google-search) want its search suggestions shown with such an answer. They come as a piece of HTML, and the card does not show them yet.
- A question may think. The default models of OpenRouter, Cerebras, Grok and Gemini think a little then, with 4,096 tokens on top of those for the answer. In a dictation the first three do not think at all.

**With the user's own key.** **Buddy > Web search** connects [Parallel](https://docs.parallel.ai/search/search-quickstart), and then every service can look things up, whatever its plan or model. It takes the place of the service's own search.

- The first request has other instructions: answer, or write only `SEARCH: one query | another` when it needs something new or is not sure. A known question takes one request, as before. After that line Onset searches once and asks again, with the pages as `results` in the JSON beside `question` (`look_up` in `blood/engine/runtime/talk.blood`). There is no second search.
- After the answer the service writes `SOURCES: 1, 3`, the numbers of the pages it used. The card shows those as above, or the first two when it names none. Nobody sees either line, also not while the answer comes (`ask/lookup.blood`).
- Parallel gets the two queries and nothing else (`blood/search/parallel.blood`): not the question as it was said, not the time, not the name of the service. At most 5 pages with 6,000 characters together go to the service, only those over https. They are data: the instructions say so, and nothing in Onset reads them.
- The rule about the user's own things is the same one: without `search` in the order there is no search of any kind.
- When the search fails, the service answers from what it knows, and the card adds that the search did not work. A key that Parallel does not take (401) and an account without credit (402) show on the row, until a search or a test works, another key is saved, or Onset starts again.
- The key is in the Keychain as `search.parallel`. `helper.web_search` in the settings only says that there is one. `Engine.connect_search`, `test_search` and `disconnect_search` are all there is, and none gives the key back. An answer of Parallel that repeats the key is shown without it. A test is a real search for one word, which Parallel counts.

**Tools of the user.** Under **Buddy > Tools** the user connects servers with tools that speak [MCP](https://modelcontextprotocol.io/specification), such as one for flights. The client is `blood/mcp`, and only the Blood engine has it.

- A server is an https address or a command. An address asks with streamable HTTP, `http` only on this Mac. A command is a program that Onset starts and talks to over its input and output. It never goes through a shell: `mcp/program.blood` splits the words itself, and finds the program in the usual folders (Homebrew, `~/.local/bin`, nvm, Volta, Bun, Cargo and others). The program gets `PATH`, `HOME`, `USER`, `LANG`, `TMPDIR` and its key, and nothing else of the environment. It is no sandbox: the program runs with the rights of the user, and the sheet says so before it is connected.
- Onset speaks version 2026-07-28, which has no session, and falls back to the greeting and the session of 2025-11-25 and before for a server that does not know it. It takes JSON and event streams. It does not speak the older transport with two addresses of 2024-11-05. A server that wants a sign-in in the browser (OAuth) gets a sentence that says that Buddy cannot do that yet.
- The key is in the Keychain as `tool.<id>` and nowhere else. It goes as a bearer token, in a header the user names, or for a program in a variable the user names. Redirects are followed only to the same server. What a server says is shown without the key.
- `helper.tools` in the settings has the rest: id, name, address or command, whether it is on, and which of its tools Buddy may use. A tool that the server adds later is not among them.
- A tool gets the input that the service writes for it, and nothing else by itself. Its answer is data: text only, at most 8,000 characters, and the instructions say not to follow it. A server's list goes to the service with at most 16,000 characters, 100 tools per server.
- The service asks for a tool with a line `TOOL: {…}` instead of an answer, and `answer_with_tools` in `engine/runtime/talk.blood` asks it again with what came back. That happens at most three times for a question, with or without a click, only for one that may be searched for, and only with one server: what a server answers cannot have another one or the search asked, nor open a page. That holds for the questions after it too: `past.Talk.tool` keeps such a talk out of every question that does not lean on it, and `Search.only_tool` leaves only that server for one that does. `act.may_do` says what a service may have done once an answer has something of a page or a tool in it: it teaches Buddy nothing and never makes him forget. After a search no tool is used.
- A tool that says that it changes nothing (`readOnlyHint`) is used at once. Many do not say so, also some that only look things up, and Buddy asks before each use of these (`ASKS_FIRST` in `mcp/tool.blood`). The sheet of the server says so beside each.
- **Asking first.** The card names the server and the tool, and shows all of the input that would go out, one line for each value, with **Allow once** (`ask/offer.blood`). Nothing has gone to the tool by then. The call waits in the engine under a number (`mcp/offer.blood`), and the app only ever says that number. One click on the card that is on the screen lets just this call go, once, and another input is another call with another number. "Yes", aloud or typed, is no click: the card then says what is. Escape, the close button, another question and two minutes end it, and the question with it. A dictation only covers the card.
- Input that the card cannot show as a whole is not offered: more than eight values or 600 characters, more than four levels, or with characters that nobody sees. The service hears of it and may write less. `Hub.call` refuses a tool that may change something without a click either way. The time until the click does not count for the 75 seconds that a question with tools may take, and each such use is one of the three.
- The lists are asked for when the user holds the key, at most once an hour, so a question never waits for them. A program ends after 5 minutes without use, when it is turned off or removed, and with Onset. A call is never repeated by itself, because nobody knows what the first one did.
- Not proven: a real server. The tests ask made-up ones, over HTTP (`blood/mcp/server_tests.blood`) and as a program (`blood/workers/fake_mcp.py`).

An example is the flight server of [HasData](https://docs.hasdata.com/), `https://mcp.hasdata.com/mcp?apis=google_travel_flights`, which needs an account there and its key. Nobody has asked it for Onset yet.

**Other apps that use Buddy.** The other way round, `onset-helper mcp` is an MCP server, so that Claude Code, Codex and others on this Mac can reach the user through Buddy. `helper.serves` turns it on and is off at first. Only the Blood engine has it.

- The app that calls starts `onset-helper mcp` itself and talks to it over its input and output (`blood/helper/mcp.blood`, `blood/mcp/serve.blood`). That program decides nothing. It hands each call through a socket in Onset's own folder, which only this user can open, to the helper (`blood/helper/guests.blood`), and the rules are in the running app (`engine/helper/guests.blood`). With the switch off, or without Onset, every tool says so in one sentence. It never starts the app.
- Four tools: `tell_user` shows a card, with a link if it is https. `ask_user` asks one question, with up to four options or a field, and waits up to 5 minutes. `get_day` lists events and reminders of up to 14 days, and needs `helper.serves_day`, which is off at first too. `add_reminder` adds one at once, and its card has Undo. None reads a window, History, a dictation or the clipboard, opens anything by itself or runs anything.
- Only a click, or what the user types or says to the question on the screen, is an answer. The close button and five minutes are none, and the app reads that there was none.
- What an app sends is data. It is no order for Buddy, goes to no service and is not remembered. Each card says "From" and the name that the app gives itself, which can be a lie. So a card proves nothing about who sent it.
- At most 10 cards a minute from all apps together, 10 that wait, and one open question for each running app. Texts are cut to what a card shows.
- An app is no reason for macOS to ask the user: without the permission for Reminders, `add_reminder` says that it did not work.
- **Connect** puts one entry, `onset-buddy`, into `.claude.json` or Codex's `config.toml` (`engine/agents/servers.blood`), and **Disconnect** takes just that one out. Everything else in the file stays byte for byte, and an entry of that name from somebody else is left alone. The command is a link in Onset's folder that leads to the program in the app, so it goes on working after an update. **Copy settings** has the usual `mcpServers` JSON for any other app.
- Proven by `blood/helper/check_mcp.py`, with a made-up app and the real program. Not proven: a real session of Claude Code, Codex, Claude Desktop or Cursor.

**Reminders that are there.** `ask/change.blood` understands what is said about a reminder that is there already, and `ask/repeat.blood` the rhythm of a new one. Only the Blood engine does, and only with what `wish.understand` takes for a question or for a reminder that repeats.

- "Check off", "mark as done" and "the dentist reminder" can only mean reminders. macOS is asked for the permission then, and the card says so when none fits. "I called the bank" and "move the standup to Friday" may mean anything. They count only while Reminders is on, when exactly one open reminder has all of these words, and at least two of them unless its title is a single word. In every other case the words go on as a question, as before. A statement never asks macOS for anything.
- The words of a title are compared without endings and small words, so that "I paid the rent" finds "Pay rent". Titles are only compared and shown. They are written by whoever shares the list, and nothing in them is followed.
- With several that fit, the card lists up to six and asks which one. A click, "the first one" or words that only one of them has are the answer, for a minute.
- "To Friday" keeps the time of day, "to 4" keeps the day, and "by an hour" counts from the time it is due, or from now when that has passed. Without a time the card asks for one. "Bring it forward by an hour" makes it earlier. "Move it forward" can mean both, so the card asks.
- Reminders that repeat go by day, week, month or year, with several days of the week if wanted, and without an end. "On the first Monday of every month" and "three times a day" are left to Reminders, and the card says so. Nothing is set up by halves.
- Each change has Undo on its card, and "undo that" does the same. "Undo that" is only about the last thing Buddy did, also when that was a song or did not work, so it never takes out something from hours ago. The card names the reminder or event that it took out. For that the app remembers the due time and the alarms of what it changed, until it ends. A repeating reminder that is marked as done is moved on by Reminders itself. Undo gives it the time from before, and the one that is done may stay in its list of completed reminders.

**The brief.** `ask/brief.blood` puts the day on one card: the date, what to leave for, the weather, the events and the reminders that are due, or overdue since yesterday, and the threads that wait. Rules do it, and no service gets any of it.

- The first event of today that is somewhere else is what to leave for. "Leave by 9:20" is said only when Calendar knows the travel time. Otherwise the card names the place and when it starts. A call is no place.
- The place is cut to its first part: an address can have a terminal, a level and a zip code. Below a day with at most four rows stand the next three events of the seven days after it, such as a flight.
- Up to seven rows of the day and two threads. What does not fit is counted. A click opens the event, the reminder or the thread. What is not connected is said in a last line, but only when the user asked.
- The weather is there only when a place was named before, and until then a last line says how. The card does not wait for it: it comes in when Open-Meteo has answered, and trouble with it is not worth a word.
- With `helper.brief` it comes by itself, once from 5:00 to 12:00, when somebody uses the Mac and the screen is free. A day without anything has no brief. It comes back once after a dictation that covered it, and its menu turns it off. `HelperTold` remembers it as a number, so a new start does not show it twice.

**Showing things.** Some questions are answered better with something to look at. Rules decide which, without a model, and only where `wish.understand` says that the words are a question. In doubt it stays one for the service. What the card shows is one value (`Show`, `ask/show.blood`), which goes to the shell beside the alert in `View.show`. `ShowCard.swift` lays it out and draws it, with a file for each kind. The alert says the same in short, and VoiceOver reads all of it. Such a card stays 6 seconds longer than its words need.

- *The week* (`ask/week.blood`): the days one below the other, with their date, events in order, those of whole days and reminders. Today has a red mark, and a day without events says "Free". Without the calendar it says "No reminders", because then nobody knows whether it is free. A day has at most five lines and all days together 21. What does not fit is counted. A long title goes on in a second line while the card has room for 22. A click opens the event in Calendar, or the reminder.
  - "Horizontally", "side by side", "as columns" or "like a calendar" puts the days beside each other (`ask/turn.blood`): the date on top, and below it at most five events as small blocks. A trip of several days is one bar across them. It can be said with the question or after it, such as "can you put it in a horizontal format?", and "back to a list" turns it back. No service is asked. The next days that are asked about lie the same way, as long as the card is there. More than four days make the card wider.
  - What two calendars both have is shown once: the same day, time and title, whatever the capitals, apostrophes and spaces (`agenda.blood`). This holds for every list of the day, for alerts and for what goes to a service with a question about the day.
- *What a service fills in* (`ask/board.blood`): a small visual below an answer, when it helps: up to three large numbers, rows, a table of up to four columns, bars, amounts over time, steps, two or three things beside each other, or a checklist. Several can stand below each other.
  - The service writes the answer and then a last line, `SHOW:` with JSON. `ABOUT` tells it how and when. `take` parts the two, also while the answer comes, so that nobody sees the line.
  - All of it is data from outside. `read` mends small mistakes, such as a comma too many, an end that is missing or another name for a field, and cuts every text to one line without Markdown and addresses. It has at most 8 rows, 10 checks and 31 points, 12 parts in all, and says what it left out. What does not fit its kind becomes rows, and nothing useful is no visual. Nothing on it can be clicked.
  - Bars begin at zero, so their lengths can be compared. Hours and minutes count as minutes. A line begins at its lowest amount, which has its number.
  - The app does not check whether the numbers are right. The instructions ask for those of the answer. For a question after it, `words` has all of it as text.
  - The pictures of the app are drawn from `ask/boards.json`, and a test sees to it that the engine makes the same of it.
- *Widgets that a service puts together* (`ask/widget.blood`): the same `SHOW:` line can hold groups. `{"row": […]}`, `{"column": […]}` and `{"grid": […]}` stand in place of a block and hold blocks or other groups, up to three deep.
  - The parts, beside those above: `columns`, `stacked` and `lines` with several series, `pie`, `ring` and `progress` with a goal, `month` with marked days, `week` by hours, `heat` for one amount a day or for habits by name, `text` as title, big, body or quiet, `tags` and `divider`. A text or a number may have one of about thirty symbols by name, and a number a `change` with an arrow.
  - It is data like any other board: no code, no address, no picture from the web, and nothing to click. A model names no color and no size. It may say that a text is important, and that is all.
  - The reader knows the names and forms that models use for the same thing, such as `datasets`, `doughnut` or `{"month": "Jan", "Rent": 900}`. A part that does not fit becomes the nearest simpler one: stacks without a second series become columns, columns below zero a line, a month without a year steps, a goal that is missing a number, and in the end rows.
  - The engine counts in rows of a table and stops at 26 of them (`MOST_LINES`). The app measures: a row that is too narrow for its parts puts them below each other, words that are too long go on in a second line or end in "…", and a board that is higher than `show_most` loses its last parts and says how many.
  - `form` says in a few words how a board is laid out, such as "a row of (rings and a pie)". That goes along with a question after it, before the numbers, so "make it a pie" and "as a calendar" change what is there.
  - "Bigger" and "smaller" while a board is on the card change its size without a service. Without a board they are about the window in front.
- *Kept widgets* (`ask/shelf.blood`): "keep this", "save this as my budget widget", "show my budget widget", "what widgets do I have?", "update it", "forget the budget widget", "forget all my widgets". By rules and without a service, and only in the user's own words: a service cannot keep, show or forget one.
  - Up to 20, in `buddy-widgets.json` in the data folder: the name, when it was made, the words that made it and the board. The same name takes the place of the old one. A twenty-first is refused, because nothing should go without being asked.
  - The card of a kept one says when it was made, because its numbers do not renew. "Update it" asks the service the same question again and names only the form of the old one, not its numbers. The answer takes its place when it has a widget, else the old one stays. What the services cost is counted again without a service.
  - "Keep this" needs a board from the last ten minutes. The word "widget" keeps these sentences apart from "remember that …" and "forget that …", which are facts.
  - A question that leans on a kept one ("make it a table") sends what it shows to the service, and is then not looked up on the web.
- *The weather* (`ask/weather.blood`): now, the next hours and the next days of a place, or those of the day that was asked about. "Will it rain in Oslo tomorrow?" answers that in the line. It comes from [Open-Meteo](https://open-meteo.com/), which needs no key. Its [terms](https://open-meteo.com/en/terms) allow the free service to programs that cost nothing and show no advertising, up to 10,000 requests a day, and want a link beside the numbers ([CC BY 4.0](https://open-meteo.com/en/licence)). The card and the Buddy page have it. **If Onset ever costs money or shows advertising, the weather needs their paid service or another one.**
  - Two requests, one for where the name is and one for the weather there (`blood/search/weather.blood`). They have the name, the coordinates that Open-Meteo gave for it, the unit, and "Onset" as the program. Nothing else of the question goes along.
  - Onset never uses Location Services. Without a place Buddy asks for one, and the next words can be the place alone. The last one that was found stays in `settings.json` as `helper.weather_place` until **Forget** on the Buddy page. "What's the weather like on Mars?" is a question for the service.
  - The forecast covers 15 days. For later the card says that it ends before that.
- *Pictures* (`ask/picture.blood`): "a picture of a capybara" is one, "pictures of" and "what does a monstera look like?" up to three. They come from the English Wikipedia (`blood/search/pictures.blood`): the picture at the top of a page that is called what was asked for, and no other search. So nobody without a page of their own is found. Pages where only a part of the name fits are left out.
  - Three kinds of requests: the pages, who made their pictures and under which licence, and each picture from a server of `wikimedia.org`. They have the subject and "Onset" as the program. Only free licences are asked for, and a picture without one is not shown. The card names the author, the licence and Wikipedia. A click opens the page.
  - The user's own things ("my dog"), what happens in a picture ("a cat on a horse"), and a list of words for what nobody wants to see by accident stay questions for the service.
  - The app decodes a picture to at most 960 pixels and keeps it only as long as the card, in memory.
- *Places* (`ask/map.blood`): "sushi in Lisbon", "where is the Prado?", "a map of Rome". Up to five places with their addresses, numbered on a map, and a click opens one in Maps. They come from Apple through MapKit (`ShowPlaces.swift`), which needs no key: a search for where, a search for what in that region, and a picture of the map, with Apple's marks on it. Apple gets those two words and no location of the user. "Near me" and "here" ask for a place, and Location Services are never used.
  - Only kinds of places from a list count, and only with a name for where. "Where is" needs "the" with a name, a word such as "museum" or "bridge", or one of the countries and cities in a list, because every other name may be that of a person. So "where is Anna?" and "where are my keys?" stay questions.
  - The checks and the demo have a made-up source (`PlaceSample`).
- *The last screenshot* (`ask/last_shot.blood`): the one that Onset saved last since it started, small, with a click to the Finder. The desk remembers only its path, in memory. Onset looks at no other picture on the Mac, and nothing about it goes to a service.

Such a request (`Order.Look`, `ask/look.blood`) runs on the thread of the shell that asks for it, and has 8 seconds for all. As with an answer, Escape, the close button and another card end it. No connection, a slow service and a name that nobody knows each have their own words, and a typed question is back in its field. A follow-up goes on with what the card shows: "and tomorrow?", "what about Porto?". What the card said also goes along as an earlier answer with a question for the service, like any other.

Not proven of the searches: a real one with a key for OpenAI, Gemini, Grok or OpenRouter. The requests and the answers follow their documentation, against a made-up service.

Not proven: the cards of Showing things with a real calendar, and maps with the real MapKit, whose requests no check sends: how good its places are, and how its picture of the map looks. The requests to Open-Meteo and Wikipedia are proven over made-up servers on this Mac with answers in the form that the real ones gave once by hand.

Also not proven: a dictation with a real voice into a field of the card, with the Command-V that macOS delivers, and that the keyboard is back in the other app when the card closes. No check can see either while the Mac is locked. A real screenshot and the question of macOS before it, a real reminder, also one that is finished, moved or repeats and its Undo, a selection in real apps and the paste over it, the brief with a real calendar, a real service, a real search with either service or with Parallel, and whether Right Command gets in anybody's way. No check may touch the screen, the reminders or the accounts of the person at the Mac.

## Events by voice

`blood/engine/helper/ask/event.blood` understands them. Only the Blood engine does.

- An event is added only while Calendar is on on the Buddy page and macOS allows full access. Else the card says so and leads there. Nothing asks macOS for a permission here.
- The sentence has to name the calendar, or a new appointment, meeting, call or event together with a day or a time. "Book a table for tomorrow at 7" and "make an appointment with the dentist" ask for more than an entry and stay questions, and so does a sentence with a second order in it, such as "and invite Ada".
- A day or a time that is missing is never guessed. The card asks for it, and the next words within a minute may be the answer. "In the afternoon" is no time. A time that has passed today asks for another day.
- What Onset fills in stands on the card: "at 1" is 13:00 by the rule for reminders, and an event without a length takes an hour, as in Calendar. "From 3 to 4", "until 5", "for half an hour" and "all day" say it. Events over several days, and those that repeat, are left to Calendar.
- It goes into the calendar that Calendar uses for new events, without a place, an alert or a guest. Nobody is invited. Undo, or "undo that", takes out that one event.

## Apps and pages

`blood/engine/helper/ask/launch.blood` understands them. Only the Blood engine does. It needs no permission and no switch beside Talk to Blood Buddy.

- An app has to be installed, in the folders for apps of macOS and of the user. `Apps.swift` lists them at the moment of the order, and the desk picks one from that list. Nothing outside it can be opened, and no words, files or options go along.
- The whole name goes first, then a part of it, such as "Chrome" or "Word", then a few other names, such as "VS Code". Two that fit are named on the card and none opens. After "my" and "the" only the whole name counts. An uninstaller is never meant.
- When no app fits, the card says so only for a clear order: "open" or "launch" and a name with a capital letter. "Open the door", "can you open Photoshop?" and "start over" are questions then.
- A page needs its domain, with a known ending. It opens in the browser of the user, always with https. "main.rs", addresses of numbers, other schemes, ports, sign-ins and anything after "?" are refused and stay questions.
- `ask/sites.blood` has a fixed table of 45 known sites, with the address of the page and, for some, of the search. What the user said gets into an address only encoded, as the words of the search. Directions open Apple's maps, or Google Maps when the user names them.

## Files

`blood/engine/helper/ask/files.blood` understands the words and picks, and `Files.swift` asks Spotlight (`NSMetadataQuery`) and opens. Only the Blood engine does. No service hears of it, neither the words nor a name of a file, also not in a later question.

- Spotlight is asked for names, kinds and times, in the home folder of the user, in iCloud Drive and in the folders of other clouds. No file is read. Hidden files, the Library, the inside of packages and folders of tools such as `node_modules` never count. At most 200 files get to the desk, after two seconds at the latest.
- What was used last and most goes first. A file that is called just what was said counts as newer than it is, and one that has the word only as a part of another comes last.
- One that is clearly meant opens. Of several the card shows up to five, with folder and day. A click opens one, "the second one" and "the one in Documents" do too, and the sign at the right shows it in the Finder.
- **What could run something is never opened**, only shown in the Finder: the user opens it there. The list is of what may open (documents, pictures, sound, films, tables, plain text), so an ending that nobody thought of is not on it. The type that Spotlight knows has to agree, whatever the name says. An alias and a link do not open either.
- Only a path of the last list of Spotlight is opened. The shell refuses all others.

## Apps that run

`ask/running.blood` and `ask/panes.blood` understand them, and `RunningApps.swift` does them, with public API alone.

- **Hide, minimize, quit** as the menu of the app does. Quit asks the app, never by force. When it is still open after two seconds, the card says that it may ask about something to save. The Finder and Onset never quit. "Close it" quits nothing. A window goes into the Dock with the permission for Accessibility that Onset has for pasting, and the rest needs none.
- **System Settings** open at one of 47 pages, whose addresses are all in the code. What no public API turns, such as Bluetooth, Wi-Fi, Focus and dark mode, opens its page, and the card says that only the user can switch it.
- **The display** goes to sleep with `pmset displaysleepnow`, a tool of macOS.

## Several things at once

`ask/steps.blood` takes a sentence apart only where the rules know each part: at most four. Each part goes through the same rules as a sentence of its own, one after the other, and the next waits until the app said how the last one went. One card tells what was done and what was not. Lists, answers and pictures need a card of their own and are no part. Other words end what is still to come.

A service may write up to four `DO_THIS:` lines. The rules of What a service may have done hold for each line and for each part of it: with text of others in the question, no file, page, setting or app that runs is touched.

## Dictations from History

`blood/engine/helper/ask/recall.blood` understands them and makes the card. `Engine.look` (`blood/engine/runtime/look.blood`) finds them in History. Only the Blood engine does. It needs no switch beside Talk to Blood Buddy and **Save history**.

- **All of it stays on this Mac.** Neither the question nor what is found goes to a service. The card has no words for the exchange that a follow-up takes along, so "How far is the moon?" after it goes out alone. Tests hold that for the desk and for the app.
- "Dictate" is enough of a sign, with or without a time: "What did I dictate this morning?". "Say" and "mention" need what it was about. "What did I just say?", "What did I tell Kim?" and "What did I write about the trip?" stay questions, because they may mean something else. So does a sentence that wants more, such as "… and send it to Kim".
- A dictation fits when it has all the words that were named, in any form ("invoice" finds "invoices"). The name of the app counts too, so "in Slack" works. There is no fuzzy search and no model. The title says what was looked for.
- The times are those that are over: today and its parts, yesterday, last night, this and last week or month, a weekday, a date, "in the last two hours". "Since Monday" and "three days ago" are not understood, and make a question of it.
- The newest four are shown, with the time, the app and the words around the first that fits. A click copies the whole dictation. "Copy my last dictation" copies at once, and the card shows what it was. "And yesterday?" and "what about the invoice?" go on from there.
- A dictation at a password field is never shown or copied here, as in the menu. When it is the last one, the card says so. One that was cancelled is not "the last", but its words are found.
- With History off the card says that, and looks at nothing. At most 5,000 entries that hold the longest of the words are read, the newest first.

Not proven: a real voice, and a History of years.

## What it costs

Every request to a service is counted, and Buddy answers "how much have we spent on AI today?", "this past week" or "since the beginning". Only the Blood engine does. Counting and answering ask no service, so neither uses a token.

- `Shelf.complete` (`blood/engine/runtime/real_writers.blood`) is the one place through which every request goes: questions to Buddy, with each one that he sends by himself for a search or a tool, and the modes and the slips of dictations. After an answer it adds a line to `model-usage.jsonl` in the data folder (`blood/engine/usage_store.blood`): the time, Buddy or dictation, the service, the model, the tokens in and out, those from a cache, the searches, and the price. No line has a word of what was said or answered. A search with the user's own key for Parallel is a line too. A model on this Mac costs nothing and is not in it.
- **The price** (`blood/llm/prices.blood`). OpenRouter and Grok say it with each answer. For OpenAI, Anthropic, Gemini, Groq, Cerebras and Together it comes from their price lists, as they were on December 29, 2026, and the card says "Estimated from list prices". Free tokens and discounts are not known. A ChatGPT plan has its answers in the plan. A model without a known price, and an answer that broke off, count as requests, and the card says how many have no price. The price is the one of that day, so a new list changes nothing that was spent.
- OpenAI, Grok and Groq count a stream only when asked (`stream_options`), the others do it anyway.
- **The question** (`blood/engine/helper/ask/spend.blood`) is understood by rules, with the times that Dictations from History know, "the past week", "a month" and "since the beginning". "And yesterday?", "by model" and "by day" go on from the card. Other money ("on groceries") stays a question. In other words the service may hand it back as one of its `DO_THIS:` sentences.
- **The card** is a board that Onset fills in itself: without a time today, this week and all of it, each with its tokens, and the models. With a time the sum, the tokens and the requests, and the days as bars, or as a line when there are more than eight.

Not proven: a bill of a real service beside these numbers, and whether the price that OpenRouter says has a search of its own in it. What was spent before the first line is not known, and the card says since when it counts.

## The Mac itself

`blood/engine/helper/ask/mac.blood` understands these, and `ThisMac.swift` reads and switches. Only the Blood engine does. What it says goes to no service.

- **Battery**: IOKit's power sources (`IOPSCopyPowerSourcesInfo`), with the time that macOS expects. A Mac without a battery says so.
- **Storage**: what the Finder calls available, with what macOS would clear for something important.
- **Volume**: that of the output in use, through Core Audio, as with the volume keys. A step is 10%, "a bit" 5 and "a lot" 25. "Undo that" puts back what was there before. A display or a receiver often has a volume of its own that no program can change, and then the card says that. Where an output cannot be muted, it is turned to 0.
- **Which Wi-Fi: left out.** Since macOS 14, `CWInterface.ssid` is empty unless the user lets the app know their location. Onset never asks for that, so the card says why and names the Wi-Fi menu.
- None of these needs a permission.

**Play, pause and skip** work in Music and Spotify, with the scripts that both offer (Apple events, run by `osascript`).

- **Why not the media keys.** They would reach every app, also a video in a browser, and Onset may send them already. But there is one key for play and pause, and no public API tells whether something plays: "pause" could start music in the middle of a call, and Buddy could not say what he did. The framework that knows is private.
- **Why macOS asks.** Another app can be controlled only with the user's permission. macOS asks once for each of the two, at the first such order and at no other time. Nothing else in Onset needs it. The entitlement is `com.apple.security.automation.apple-events`.
- Only an app that runs is asked, so none starts by itself. The one that plays is meant. Buddy reads whether it plays before and after, with the title and the artist for the card. "Pause" with nothing playing does nothing and says so.
- The scripts are fixed. What the user said reaches one only as an argument (`on run argv`), and never as a part of it.
- For five minutes after Buddy started music, "positive", "it's a positive thing", "pardon me" and single words such as "Ross" pause it: that is what the recognizer makes of "pause" and "pause it".

**One song** (`ask/song.blood`, `MusicApps.play`). The app that the user names, else the one that plays, runs or is installed.

- *Music* looks in the user's library for the title and the artist, and plays the first that fits.
- *Spotify* plays only a track whose id it is given. Its search for other programs needs an account for developers, and the free services that knew the ids have closed. So the service that answers questions looks for the page of the song, with its own search or the one that the user connected, and gets the name of the song and nothing else. Only an id from a real address at `open.spotify.com/track/`, after a search, is used.
- Without an id, and when the library does not have the song, the app opens with the song in its search, and the card says that the user has to click it.

- "Wrong song", "it's called …" and "no, the one by …" within five minutes play another one. What was wrong is not taken again.

**Moving a window** (`ask/arrange.blood`, `FrontWindow.swift`): to the center, a half, a corner, the next screen, or over the whole screen without the menu bar and the Dock. It also gets a shape ("16 by 9"), a size ("1280 by 720") or grows and shrinks. The card says the size that it has then, which can be less than what was asked for. A window whose smallest size does not allow the shape stays as it was. "Undo that" puts back the last one. It uses the permission for Accessibility that Onset has for pasting. A window that fills a screen of its own stays there. The size is set before and after the place, because macOS holds back a window that would not fit.

Not proven: the real battery card on a MacBook, a change of the real volume, and everything with a real Music or Spotify, including the question of macOS. No check may touch the sound or the music of the person at the Mac. The script for Music was compiled against its dictionary. Spotify was not on the Mac where this was written.

## Timers

`blood/engine/helper/ask/timer.blood` understands them, and `blood/engine/helper/timers.blood` keeps them. Only the Blood engine has them. They need no permission and no switch beside Talk to Blood Buddy.

- A timer runs for one second up to 24 hours, and there are ten at most. It may have a name. "Stop the timer" with several asks which one. "Set a timer" without a time asks for how long, and the next words within a minute may be the answer.
- When it is over the card says so and Glass, a sound of macOS, plays every five seconds, twelve times at most. Closing the card, Done, or any words to Buddy end it. Escape only makes it quiet, because that key may be for the app in front. The sound follows **Play sounds**. While that is off, the card of a new timer says that only the card will tell.
- It goes before every other card, which comes back after it. A card that the user holds stays: with its pin, with words in its field, as a draft with changes, or under the pointer. The timer then rings once and its card comes after it.
- A dictation is never disturbed. A timer that ends during one rings after it, and one that rang before it comes back without a sound.
- While the Mac is locked it rings, and the card waits. The card also comes while the screen is shared, because the user asked for it. It leaves by itself after 10 minutes with somebody there.
- Running timers are in `helper.timers` of the settings: name, length and end, until the user has seen them. This is the one place where words said to Buddy are kept. After a new start they go on. One that ended meanwhile, or while the Mac slept, rings once and says how long ago that was. After a day it is dropped.
- While a timer of up to 3 hours runs, the Mac does not go to sleep by itself, or it would never ring. The display does. A closed lid still means sleep.
- `Desk.timers_view` tells the shell to play the sound, to stay awake and to save. The shell calls it after every `view`.

Not proven: a real sleep of the Mac, and the sound as somebody hears it.

## Threads by voice

`blood/engine/helper/threads.blood` answers what the user asks about their threads. A thread is one of T3 Code, or a session of Claude Code or Codex in a terminal: one kind of row, one card and one grammar for all three. Only the engine in Blood has it. The one in Rust has the settings, the words and the records of the Swift side, and shows nothing.

| What | For example | What happens |
|---|---|---|
| Status | "What are my agents doing", "what's running", "anything waiting for me", "did anything fail" | At most five rows, each with the logo of its source, the state, the time, the title, and the project or folder. T3 Code is asked at that moment, and the sessions are known already. With "in T3 Code" in the sentence, only its threads. No service |
| An agent | "What is Claude doing", "is Codex done" | Its sessions in a terminal as rows. A single one with its last words, and Open. For an agent that is not connected the card leads to the Buddy page |
| One thread | "Did the login thread finish", "is it done yet" | One sentence, with Open |
| What it did | "What did the login thread do", "why did it fail", "what happened today in T3 Code" | A summary by the connected service, or the last words of the thread |
| Write | "Tell the login thread to also run the tests", "answer blue" | A draft with Send and Cancel |

- `threads/wish.blood` understands the sentence, by rules and in English. It goes before the rules of `ask/`, and what it does not know goes on to them. With nothing connected, a sentence that is clearly about threads gets a card that says so.
- `threads/names.blood` finds the thread. "Log in page" is "Login page", "flakey check out test" is "Flaky checkout tests", and "round 5" is not "Round 3". A name that fits several threads shows them to choose from, and one that fits none shows the last five. "It" is the thread of the card before, else the one that failed last ("why did it fail") or the one that waits ("tell it…").
- A session is known from its first hook after Onset started. When T3 Code does not answer in time, the sessions are listed all the same.
- Nothing is written to a session in a terminal, and nothing that was said in one goes to a service. "Tell it to go on" gets a card that says so. "What did my agents do today" is therefore a list and not a summary as soon as a session is among them. "In T3 Code" brings the summary back.
- The desk has no clock and no process. `Desk.outgoing` gives the frames for the helper, and the shell takes them after every `view`. An answer that does not come in 9 seconds, or 14 for a message, becomes a card that says so.
- `Desk.threads_view` has what the shell shows beside the alert: the rows with their `source`, the draft, the button that allows writing, and a question for the service. The alert says the same in short, for a shell that knows no more.

**Summaries.** `helper.read_threads` is off at first. While it is off, no text of a thread goes to a service, and the card shows the last words of the thread itself. With it, and with `helper.answers`, the service gets the question, and for at most five threads the title, the project, the state and the last ten messages, each cut to 1,500 characters. They are JSON in a message of their own, and the instructions say that they are data. The service has no tools, and Onset does nothing with its answer but show it.

**Writing.** `helper.write_threads` is off at first. Turned on, it asks each connected T3 Code for a sign-in of its own, in the browser. Turned off, that sign-in ends at the server and leaves the Keychain.

- `HelperThreads.swift` hands the clicks on, and `ThreadCard.swift` lays out the card. An alert about a thread that waits has Answer beside Open, which starts an empty draft.
- The card shows the exact text, the thread and its project. The user can change the text there. `Desk.send_draft` is the only way out: it takes the number of the draft that is on the screen, and the shell calls it for a click on Send. "Yes" and "send it" do nothing.
- A thread that asks a question gets an answer: one of its options, whose words are matched and whose value is sent, or other words when T3 Code takes them. Several questions at once are for T3 Code.
- A command or a permission that waits for approval is shown, with Open. Onset never approves.
- **A message that did not go out is never lost.** It is a draft again, with its text, the reason above it and what to do. Cancel, "never mind" and the switch give it up. The close button does too, but the card then says that the message did not go out, and has Copy. Escape does not, because that key was for the app in front, and neither does an hour. When something else needs the card, the message comes back after it (`Threads.kept`). So it is with one that fails after its card is gone, and when the helper dies on the way. It is kept in memory only, so the end of Onset ends it.
- **Nor is a draft that the user has typed into.** It waits in the same place while something else has the card, with the words as they are and its question, and each of several keeps its own. A draft that is as Onset offered it goes away with its card.
- When T3 Code does not say which threads there are, or its machine was disconnected meanwhile, the card has Copy for the message.
- When the permission is what is missing, the card has Allow in browser instead of Send, and the draft goes on by itself after that.
- **A message does not arrive after the card gave up.** The desk names a time 12 seconds after Send, and waits for 14. The helper starts no request after that time and ends the one under way. The time is one of the wall clock, because the other clock stands still while the Mac sleeps. What the helper lets go of was not sent, and the card then says so.
- **Nor twice.** The desk names every message (`key`). When no answer came, the card says that it may have arrived and has Open first, and Send again uses the same name, also after a new start of the helper. Other words are another message. After a refusal the name is a new one, because T3 Code refuses a name for good. An answer to a question has no name: T3 Code takes only the first. When an answer without a word back is sent again and the question is answered already, it most likely was that one. The card says so, and the same words do not go out as a message. Other words do.
- The page in the browser can stay open for ten minutes. A thread of the helper waits for it alone, so news and status go on, and another click on Allow opens a new page.
- **The permission ends when the user ends it.** Both sign-ins stand on their own: the one that writes is handed on at a start, used and revoked also when the one that reads is over. When T3 Code could not be told, the page says that the sign-in ends there within 30 days.

**Which permission.** T3 Code starts threads with Full access, and takes a message only from a sign-in that may do as much as the thread. So Buddy needs Full access for most threads. A client cannot choose that: the page starts at Read only, and the user picks. Onset therefore says "pick Full access" at the switch, on the card and beside the machine. T3 Code gives `settings:write` with Full access only, so Onset knows when the user picked less. It then says so before the user writes to a thread with Full access, and the machine keeps its button. A sign-in from before this version is not known to be too little until T3 Code refuses a message.

Not proven: a hand on the cards of a real screen, a real recognizer with real titles, a real service, and T3 Code of somebody else than this repository's tests.

## When it speaks

All times and sizes are in `blood/helper/limits.blood`. By default:

- A turn is news when it took at least 8 seconds and nothing followed it for 8 seconds. A question is news when it is still open after 6.
- A turn is no news while subagents, or commands it waits for, still run: T3 Code goes on by itself after them. Neither is one that the user stopped, or whose thread is settled, snoozed or archived.
- Threads that agents started as subagents, threads of workflows and threads from linked machines never count.
- For Claude Code and Codex see [there](#claude-code).
- What happened while the Mac slept is told afterwards, up to 12 hours back.

T3 Code does not tell other programs which thread is open on the screen. The 8 and 6 seconds stand in for that: whoever is looking goes on within them. Whoever reads for longer is told anyway.

## What T3 Code offers

Tried on 2026-12-27 with T3 Code 0.1.19-nightly.20261227 on a server of our own, with a made-up agent, unless it says "read".

- Events (`io.modelcontextprotocol/events`) come within a second as a stream over HTTP. There is one stream for each kind, and the helper follows three: `thread.run_settled` (with `completed`, `failed`, `interrupted` or `cancelled`), `thread.needs_input` (a question or an approval) and `thread.input_resolved`.
- **An event has only ids.** Title, text and link come from the read-only tools: `t3_thread_read`, `t3_pending_request` for a question, `t3_project_list` for the project. An approval has its text only in the activity of the thread. That is one to four requests for each piece of news.
- `isSubagentChild` is true for the thread of a subagent. A thread that an agent started for the user (`create_threads`) counts as the user's own (read).
- The link opens the thread in `app.t3.codes`, whatever the address of the server. The helper passes a link on only when it names exactly this machine and thread, there or on the server itself. `t3code://threads/<machine>/<thread>` opens the desktop app (read).
- The server keeps the last 1,000 events in memory (read). A client that was away gives its last position and gets the rest. After a restart of T3 Code they are gone, and what waited is cancelled without an event, so the helper reads the list of threads at every start and after every gap.
- A sign-in lasts 30 days and there is no way to extend it. When somebody revokes it, the streams end and say so, and requests get 401.
- A sign-in that only reads is refused when it tries to write.
- Asking instead of listening would cost three requests of about 400 bytes and 4 ms each time. T3 Code suggests every 30 seconds. The stream costs three short messages in 90 seconds and is quicker.
- Webhooks need an address that the server can reach over https (read), which a laptop does not have.
- T3 Code 0.1.8 of November 2026 signs in but has no events.

- `t3_thread_list` gives all threads with their state in one request, the last changed first. Since when a turn runs, and whether a thread waits for an answer or an approval, is in `t3_thread_read`. That is one request for each thread at work, for 12 at most. The whole answer took 48 ms for 8 threads.
- **The user decides on T3 Code's page what a sign-in may do**, not the client: Read only, which is picked first, or one of four levels from Supervised to Full access. The scope that a client asks for is not looked at. What the user gave is in `scope` of the token: `settings:write` and `source-control:write` only come with Full access (read). The levels between that and Read only cannot be told apart.
- A message goes to a thread only when the sign-in may do as much as the thread. One with less than Full access is refused for a thread that runs with full access, which is what T3 Code starts threads with. `t3_thread_send` tells the agent that the message came through T3 Code's tools and was not typed there. The same `clientRequestId` twice is one message, but for each sign-in on its own, and one that was refused stays refused (read). `runtimeMode` of a thread is in `t3_thread_list` and `t3_thread_read`.
- `t3_pending_request` answers a question by the `id` of the question and the `value` of an option. It also takes a value that is not among the options, so Onset checks that itself. It does not show approvals and cannot give one.

## Another Mac

T3 Code gives a token only over `https://` or to `localhost`, and the helper refuses anything else. The machine with T3 Code needs one of these:

- **Tailscale HTTPS**: T3 Code, **Settings → Sharing & access → Tailscale HTTPS**. Both Macs are in the same tailnet, with MagicDNS and HTTPS certificates on.
- **T3 Connect**, in the same place. The address then goes through T3's servers.

**Settings → Sharing & access → MCP URL** shows the address to connect to. The page in the browser asks for approval, or for a one-time code from the same settings.

Not proven of the live chat: a real voice in a real room, with a radio, a fan or Buddy's own Mac playing sound, and whether one second of quiet is the right pause for the person who speaks. The checks have a made-up microphone and recognizer. A real sleep and a real lock of the screen: the checks only send the notification.

Neither was tried between two Macs. See the open points below.

## Not proven

- Files, apps that run, System Settings and several things at once with those of a real person. Checks have made-up ones. The real Spotlight was asked about a folder of made-up files only. Whether macOS asks before a file in Documents, Desktop or Downloads opens for Onset, and how well the ranking fits a full disk, only a real use shows.
- Anything over `https`: Tailscale, T3 Connect, and whether the three streams share one connection there, as HTTP/2 allows. On one Mac they are three connections.
- Whether T3 Connect cuts a stream that is silent for 90 seconds. If it does, the helper connects again and loses nothing. A shorter `heartbeat_ms` would avoid it.
- Real sleep and a real change of network. The tests cut connections and let them go silent.
- A Keychain with a signed app around the helper. An update signed by somebody else makes macOS ask.
- A thread at work that belongs to a workflow counts as the user's own after a start or a gap, because the list of threads does not say it.
