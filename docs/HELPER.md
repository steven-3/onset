# The helper

`onset-helper` tells Onset when a T3 Code thread waits for the user, has finished or has failed. It is a program of its own without a screen, written in Blood, in `blood/helper`. The Mac app starts it, sends it commands and shows what it says. Windows does not use it yet.

By itself it only reads, and no language model is involved. It writes to a thread in one case: the user has let Onset answer threads, saw the text and the thread on a card, and pressed Send. It has a sign-in of its own for that. It never approves a command or a permission.

```sh
cd blood && blood build onset_helper.main --release -o ../target/onset-helper
python3 blood/helper/check.py target/onset-helper   # `--desk` adds the half of the app. Against a made-up server; part of `make blood`
```

## Frames

Commands go to its stdin and events come from its stdout. Each is a frame: a length in four bytes, little end first, then that many bytes of JSON. `server` is always the address without a path, such as `https://mini.example.ts.net`.

| Command | What it does |
|---|---|
| `{"do":"connect","server":"<address>"}` | Signs in. The answer is `sign_in`, then `connected` or `refused`. The `/mcp` that T3 Code shows at the end of the address may stay. For a server that is signed in already, it replaces the sign-in |
| `{"do":"disconnect","server":"<address>"}` | Deletes the sign-in from this Mac at once and revokes it at the server |
| `{"do":"state"}` | Answers with `state` |
| `{"do":"retry"}` | Connects anew now. Send it when the Mac wakes up or changes its network |
| `{"do":"threads","id":7}` | Lists the threads of all servers. The answer is `threads` |
| `{"do":"read","id":7,"threads":[{"server","thread"}],"since":<ms>}` | Reads the last messages of these threads. The answer is `read` |
| `{"do":"asks","id":7,"server","thread"}` | What the thread waits for. The answer is `asks` |
| `{"do":"allow","server"}` | Signs in a second time, to write. The answer is `allow_page`, then `allowed` or `not_allowed` |
| `{"do":"forbid","server"}` | Deletes that sign-in at once and revokes it. The answer is `forbidden` |
| `{"do":"send","id":7,"server","thread","text"}` | Writes to the thread. The answer is `sent` or `not_sent` |
| `{"do":"answer","id":7,"server","answer":{"thread","request","question","value","many"}}` | Answers a question. `request`, `question` and `value` are those of `asks`, and `many` says that the question takes several values. The answer is `sent` or `not_sent` |

The `id` of a command is any number and comes back with the answer. There is always exactly one answer.

| Event | Fields | When |
|---|---|---|
| `state` | `servers`: `server`, `name`, `state`, `writes`; `waiting`: items | After the command. A server is `connecting`, `signing_in`, `connected`, `sign_in_needed`, `unreachable` or `too_old` |
| `sign_in` | `server`, `url` | The app opens `url` in the browser |
| `connected` | `server`, `name` | The first time, and after the app was told something else |
| `refused` | `server`, empty when it is about none, and `why` | `bad_address`, `not_found`, `denied`, `timed_out`, `no_token`, `too_many_servers`, `keychain`, `bad_command` |
| `sign_in_needed` | `server` | The 30 days are over, or somebody revoked it. Send `connect` again |
| `unreachable` | `server` | After a minute without a connection. It keeps trying |
| `too_old` | `server` | That T3 Code has no events. It looks again every hour |
| `disconnected` | `server`, `revoked` | After the command. `revoked` is false when the server could not be asked |
| `waiting`, `finished`, `failed` | `item` | One piece of news |
| `summary` | `items`, `more` | Several within two seconds, from all servers, the newest first. `more` were left out |
| `no_longer_waiting` | `ids` | Somebody answered, or the turn ended. Take these off the screen |
| `threads` | `id`, `threads`, `silent` | Within 7 seconds. `silent` are the servers that did not answer |
| `read` | `id`, `threads`: `id` and `messages`, `silent` | The same. A message has `from` (`user`, `agent`, `error`), `text` and `time`, the oldest first |
| `asks` | `id`, `asks`, `approval`, `reached` | `asks` has `request` and `questions`: `id`, `text`, `options` (`label`, `value`), `free`, `many`, `needed`. `approval` is the command that needs approval. Both are null when the thread waits for nothing |
| `allow_page` | `server`, `url` | The app opens `url` in the browser |
| `allowed`, `not_allowed` | `server`; `why` as in `refused`, and `read_only` when the user chose to give nothing more than reading | |
| `forbidden` | `server`, `revoked` | |
| `sent` | `id`, `how` | `started`, `steered` (the turn that runs reads it), `queued` (after that turn) or `answered` |
| `not_sent` | `id`, `why` | `not_allowed`, `sign_in_needed`, `too_little` (the thread may do more than this sign-in), `gone`, `answered_already`, `refused`, or `unsure` when no answer came and it may have arrived |

An item has `id`, `source` (`t3_code`), `server`, `state` (`waiting`, `finished`, `failed`), `place` (the project), `title`, `line`, `time` in milliseconds since 1970, and `link` or null.

A thread in `threads` has `id` (that of its item while it waits), `source`, `server`, `thread` (its name at the source), `place`, `title`, `state` (`working`, `waiting`, `finished`, `failed`, `stopped`, `idle`), `waits_for` (`nothing`, `answer`, `approval`), `since` (the start of its turn, when it asked, or when it ended), `settled` and `link`. Another source of threads gets a case in `Source` (`item.blood`) and adds its threads to the same answer.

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
| Reminders for today without a time | Once from 5:00 to 12:00, when the Mac is used | `helper.today` |

- All-day events, declined and cancelled ones and birthdays never interrupt. The same title at the same time in two calendars is one event, and none when it was declined in one of them.
- An event is told until 5 minutes after its start, and a reminder until 15 minutes after its time. What passed while the Mac slept or was locked is not told. A reminder that came while the user worked and the screen was shared is told for up to 3 hours.
- Flights, early starts and the reminders for today wait until somebody uses the Mac, and are five a day at most. A card that comes while nobody touched the Mac for 2 minutes stays until somebody does. For that Onset waits for the next move of the mouse, and asks nothing in between.
- Later brings an event back 10 and then 2 minutes before it starts, a reminder after 15 minutes, a flight and the reminders for today after an hour, and an early start after half an hour. Where that would be too late there is no Later.
- "Don’t tell me this kind" turns off the setting in the table. The menu goes on listing everything.
- What was told is kept for three days in `helper.told` of the settings, as numbers without titles, so that a new start does not repeat it.
- Join opens only links of the services in `helper/agenda/meeting.rs`. A title counts as a flight only when it is written like one (`helper/agenda/flight.rs`).

macOS asks for permission at the click on the switch, and at no other time. EventKit has no public name for the travel time, so Onset asks for the hidden one, and goes without it should macOS no longer have it. The addresses that open one event in Calendar and one reminder in Reminders are not documented by Apple either.

Not proven: the real question of macOS and a real calendar, because no check may touch those of the person at the Mac. Whether the two addresses open the right item.

## The list of connections

`blood/engine/helper/connections.blood` makes one row for each thing Onset is or can be connected to. The Buddy page draws its rows from `HelperState.connections`, and has no words or rules of its own for them.

| Field | What |
|---|---|
| `id` | `t3_code`, `claude_code`, `codex`, `grok`, `grok_bot`, `calendar`, `reminders`, in this order |
| `name` | For the user |
| `state` | `NotInstalled`, `Off`, `Connecting`, `On`, `NeedsYou` |
| `line` | How it stands, or what it is for while it is off |
| `action` | At most one: a `step` and the `label` of its button. Without one there is no button |

`Store.act(on:)` in `apps/macos/Inflect/Connections.swift` does what the button says, and answers with the sheet that the page has to open, if there is one. Only the Blood engine makes these rows. The Rust one, which the Mac app no longer ships, gives an empty list.

## Talking to Blood Buddy

The third part answers. With **Settings > Helper > Talk to Blood Buddy** on, the user holds a second shortcut and speaks to Blood Buddy. It uses the microphone, the speech model and the panel of a dictation. Its resting menu icon sleeps between occasional glances.

- `crates/inflect-engine/src/runtime/talk.rs` records it. The words go to the app and nowhere else: no paste, no rewrite, no History, no log, also after a cancel or a failure. The field and the window in front are not read.
- `crates/inflect-engine/src/helper/ask/` understands it, by rules and in English: `wish.rs` what is wanted, `when.rs` the time, `question.rs` what a service gets. `HelperDesk::talked` answers with an order for the app, and `talk_done` hears how it went. `talk_part` gets an answer while it comes. The Blood engine has the same in `blood/engine/runtime/talk.blood` and `blood/engine/helper/ask`.
- `HelperAgent.swift` carries it out. `Screenshot.swift` starts the `screencapture` of macOS, and `Agenda.swift` writes the reminder.

The shortcut is Right Command at first. It is beside Right Option, every Mac keyboard has it, and macOS does nothing when it is held alone. Right Control is missing on a MacBook. A modifier alone has to be down for 0.2 seconds before the microphone opens, and another key ends it, so Right Command and C still copies. Keys of hold to talk or of Paste last dictation are refused.

| What | For example | What happens |
|---|---|---|
| Screenshot | "Screenshot this", "a part of the screen", "the whole screen", "to the clipboard" | The picture goes where the screenshots of macOS go. The card has Show |
| Reminder | "Remind me at 5 to call the bank", "in 20 minutes", "tomorrow morning" | A new reminder in Reminders, with Undo. Without a time it is for today, and the card says so |
| Thread | "Open the thread that waits" | It opens |
| Threads | "What are my agents doing", "did the login thread finish", "what did it do", "tell it to also run the tests" | See Threads by voice |
| Lists | "What's next", "what's still open", "did I forget something", "what's on tomorrow" | At most five rows from the calendar, the reminders and the threads |
| End | "Never mind", Escape | Nothing |

- A command has to be the whole sentence, but for polite and filler words. One word too many makes it a question. `ask/wordings.txt` has more than 400 sentences with what each has to mean.
- "At 5" is the next 5 o'clock at which people are awake. "9 in the morning", "17:00", noon and midnight are what they say. A time that has passed today, said with "today", makes a reminder without a time.
- Onset never deletes or buys anything, and sends nothing by itself. The only thing it takes out is the reminder it has just added. A message to a thread goes out when the user presses Send.
- While the user talks and a service may answer, Onset opens the connection to it (`LlmProvider::warm`), so a question does not wait for one. That request has no key, no model and no words. Only a ChatGPT plan is asked with its sign-in, as at the start of a dictation that uses it. Without a question nothing follows.
- The card shows an answer while it is written, at most 20 changes a second. Copy comes with the last word, and only then does the time to read it begin. An answer that breaks off becomes a failure, and not half an answer. In a test with a made-up service that needs 300 ms for the first word and 30 ms for each of the seven pieces after it, the first words are on the card 308 ms after the key goes up, instead of 566 when the card waited for the last word. Onset's own part of that is about 2 ms without the recognizer, which is made up there too (`from_the_key_to_the_words_on_the_card` in `engine_runtime.rs`).
- The answer goes before all alerts, which wait as they do for a dictation, and comes also while the screen is shared, because the user asked. It stays for 6 seconds and 0.28 for each word, and under the pointer.

**Follow up.** A completed answer has a text field. Click it to type. Return and Send pass the words through the same `HelperDesk::talked` path as speech. Each question stands alone. Buddy sends no earlier exchange. A pin holds an answer or list open. An alert never takes keyboard focus on its own.

**Questions.** Without `helper.answers` nothing goes out, and the card says how to turn it on. With it, the service gets the words, the date and the time. When the question has a word about the day in it, today's events and reminders and the waiting threads go along as JSON, each with its title, cut to 80 characters, and its time. The service receives these as data and has no tools. The card shows “Thinking…” beside Buddy, then the answer with Copy. After 8 seconds the card says “Buddy took too long”. Only Settings names the service.

Not proven: a real screenshot and the question of macOS before it, a real reminder, a real service, and whether Right Command gets in anybody's way. No check may touch the screen, the reminders or the accounts of the person at the Mac.

## Threads by voice

`blood/engine/helper/threads.blood` answers what the user asks about their threads. Only the engine in Blood has it. The one in Rust has the settings, the words and the records of the Swift side, and shows nothing.

| What | For example | What happens |
|---|---|---|
| Status | "What are my agents doing", "what's running", "anything waiting for me", "did anything fail" | At most five rows with state, time, title and project, from a list that is asked for at that moment. No service |
| One thread | "Did the login thread finish", "is it done yet" | One sentence, with Open |
| What it did | "What did the login thread do", "why did it fail", "what happened today in T3 Code" | A summary by the connected service, or the last words of the thread |
| Write | "Tell the login thread to also run the tests", "answer blue" | A draft with Send and Cancel |

- `threads/wish.blood` understands the sentence, by rules and in English. It goes before the rules of `ask/`, and what it does not know goes on to them. Without a connected T3 Code a sentence that is clearly about threads gets a card that says so.
- `threads/names.blood` finds the thread. "Log in page" is "Login page", "flakey check out test" is "Flaky checkout tests", and "round 5" is not "Round 3". A name that fits several threads shows them to choose from, and one that fits none shows the last five. "It" is the thread of the card before, else the one that failed last ("why did it fail") or the one that waits ("tell it…").
- The desk has no clock and no process. `Desk.outgoing` gives the frames for the helper, and the shell takes them after every `view`. An answer that does not come in 9 seconds, or 14 for a message, becomes a card that says so.
- `Desk.threads_view` has what the shell shows beside the alert: the rows, the draft, the button that allows writing, and a question for the service. The alert says the same in short, for a shell that knows no more.

**Summaries.** `helper.read_threads` is off at first. While it is off, no text of a thread goes to a service, and the card shows the last words of the thread itself. With it, and with `helper.answers`, the service gets the question, and for at most five threads the title, the project, the state and the last ten messages, each cut to 1,500 characters. They are JSON in a message of their own, and the instructions say that they are data. The service has no tools, and Onset does nothing with its answer but show it.

**Writing.** `helper.write_threads` is off at first. Turned on, it asks each connected T3 Code for a sign-in of its own, in the browser. Turned off, that sign-in ends at the server and leaves the Keychain.

- `HelperThreads.swift` hands the clicks on, and `ThreadCard.swift` lays out the card. An alert about a thread that waits has Answer beside Open, which starts an empty draft.
- The card shows the exact text, the thread and its project. The user can change the text there. `Desk.send_draft` is the only way out: it takes the number of the draft that is on the screen, and the shell calls it for a click on Send. "Yes" and "send it" do nothing.
- A thread that asks a question gets an answer: one of its options, whose words are matched and whose value is sent, or other words when T3 Code takes them. Several questions at once are for T3 Code.
- A command or a permission that waits for approval is shown, with Open. Onset never approves.
- The page in the browser can stay open for ten minutes. A thread of the helper waits for it alone, so news and status go on, and another click on Allow opens a new page.
- When no answer comes to a message, the card says that it may have arrived. The helper sends it again under the same `clientRequestId`, so T3 Code takes it once.

Not proven: a hand on the cards of a real screen, a real recognizer with real titles, a real service, and T3 Code of somebody else than this repository's tests.

## When it speaks

All times and sizes are in `blood/helper/limits.blood`. By default:

- A turn is news when it took at least 8 seconds and nothing followed it for 8 seconds. A question is news when it is still open after 6.
- A turn is no news while subagents, or commands it waits for, still run: T3 Code goes on by itself after them. Neither is one that the user stopped, or whose thread is settled, snoozed or archived.
- Threads that agents started as subagents, threads of workflows and threads from linked machines never count.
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
- **The user decides on T3 Code's page what a sign-in may do**, not the client: Read only, which is picked first, or one of four levels from Supervised to Full access. The scope that a client asks for is not looked at. What the user gave is in `scope` of the token.
- A message goes to a thread only when the sign-in may do as much as the thread. One with less than Full access is refused for a thread that runs with full access, which is what T3 Code starts threads with. `t3_thread_send` tells the agent that the message came through T3 Code's tools and was not typed there. The same `clientRequestId` twice is one message.
- `t3_pending_request` answers a question by the `id` of the question and the `value` of an option. It also takes a value that is not among the options, so Onset checks that itself. It does not show approvals and cannot give one.

## Another Mac

T3 Code gives a token only over `https://` or to `localhost`, and the helper refuses anything else. The machine with T3 Code needs one of these:

- **Tailscale HTTPS**: T3 Code, **Settings → Sharing & access → Tailscale HTTPS**. Both Macs are in the same tailnet, with MagicDNS and HTTPS certificates on.
- **T3 Connect**, in the same place. The address then goes through T3's servers.

**Settings → Sharing & access → MCP URL** shows the address to connect to. The page in the browser asks for approval, or for a one-time code from the same settings.

Neither was tried between two Macs. See the open points below.

## Not proven

- Anything over `https`: Tailscale, T3 Connect, and whether the three streams share one connection there, as HTTP/2 allows. On one Mac they are three connections.
- Whether T3 Connect cuts a stream that is silent for 90 seconds. If it does, the helper connects again and loses nothing. A shorter `heartbeat_ms` would avoid it.
- Real sleep and a real change of network. The tests cut connections and let them go silent.
- A Keychain with a signed app around the helper. An update signed by somebody else makes macOS ask.
- A thread at work that belongs to a workflow counts as the user's own after a start or a gap, because the list of threads does not say it.
