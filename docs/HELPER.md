# The helper

`onset-helper` tells Onset when a T3 Code thread waits for the user, has finished or has failed. It is a program of its own without a screen, written in Blood, in `blood/helper`. The Mac app starts it, sends it commands and shows what it says. Windows does not use it yet.

It only reads. It never starts, answers or changes a thread, and no language model is involved.

```sh
cd blood && blood build onset_helper.main --release -o ../target/onset-helper
python3 blood/helper/check.py target/onset-helper   # against a made-up server; part of `make blood`
```

## Frames

Commands go to its stdin and events come from its stdout. Each is a frame: a length in four bytes, little end first, then that many bytes of JSON. `server` is always the address without a path, such as `https://mini.example.ts.net`.

| Command | What it does |
|---|---|
| `{"do":"connect","server":"<address>"}` | Signs in. The answer is `sign_in`, then `connected` or `refused`. The `/mcp` that T3 Code shows at the end of the address may stay. For a server that is signed in already, it replaces the sign-in |
| `{"do":"disconnect","server":"<address>"}` | Deletes the sign-in from this Mac at once and revokes it at the server |
| `{"do":"state"}` | Answers with `state` |
| `{"do":"retry"}` | Connects anew now. Send it when the Mac wakes up or changes its network |

| Event | Fields | When |
|---|---|---|
| `state` | `servers`: `server`, `name`, `state`; `waiting`: items | After the command. A server is `connecting`, `signing_in`, `connected`, `sign_in_needed`, `unreachable` or `too_old` |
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

An item has `id`, `source` (`t3_code`), `server`, `state` (`waiting`, `finished`, `failed`), `place` (the project), `title`, `line`, `time` in milliseconds since 1970, and `link` or null.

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
