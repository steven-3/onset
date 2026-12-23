# Onset architecture

Onset is a local-first dictation core written in Rust. The Rust core owns the entire hot path from shortcut press to text insertion. Native shells such as the macOS SwiftUI menu bar app hold UI code only and call the core through UniFFI.

The core uses standard OS threads and channels with blocking HTTP on worker threads. It does not use an async runtime. When idle, the core performs zero timer wakeups.

Model inference runs outside the app. Two helper processes, `inflect-stt-worker` and `inflect-llm-worker`, hold the speech model and the local language model. The app process never links Metal or a model runtime, and both helpers exit when they have been idle. See [Helper processes](#helper-processes).

## Crate map

| Crate | Role | Dependencies |
| --- | --- | --- |
| `crates/inflect-core` | Domain types, port traits, `DataPaths`, and the pure session reducer | `serde`, `thiserror` |
| `crates/inflect-audio` | Microphone capture, 16 kHz mono resampling, lock-free ring buffer, leaving out silence (`SpeechGate`), level meter | `inflect-core` |
| `crates/inflect-stt` | Speech-to-text engines implementing `SttEngine` and `SttStream` | `inflect-core` |
| `crates/inflect-text` | Pure functions for vocabulary matching, filler removal, smart formatting, formatting, mode prompts, correction learning | `inflect-core` |
| `crates/inflect-llm` | Language-model clients implementing `LlmProvider` with hard request deadlines | `inflect-core` |
| `crates/inflect-models` | Model catalog, Hugging Face URL resolution, resumable SHA-256 downloads, local store | `inflect-core` |
| `crates/inflect-update` | Signed Stable/Nightly release manifest verification, URL/redirect allowlist, SHA-256 staged downloads, dev-only signing tool | `inflect-core` |
| `crates/inflect-platform` | OS services implementing hotkey capture, text insertion, permissions, front app lookup, secret storage | `inflect-core` |
| `crates/inflect-engine` | Orchestrator that runs reducer effects, wires adapters, and persists settings, history, and vocabulary | `inflect-core` and all six adapters |
| `crates/inflect-ffi` | UniFFI `staticlib` and `cdylib` bindings for Swift and Kotlin shells | `inflect-core`, `inflect-engine`, `inflect-update`, `uniffi` |
| `crates/inflect-mobile` | UniFFI `staticlib` for the iPhone app and its keyboard: text rules, modes, setting labels and shared words. No engine, file, thread or socket | `inflect-core`, `inflect-text`, `uniffi` |
| `crates/inflect-cli` | Headless `inflect` binary for transcription, model commands, and end-to-end benchmarks | `inflect-core`, `inflect-engine`, `clap` |

## Dependency rule

1. `inflect-core` has no internal workspace dependencies and depends only on `serde` and `thiserror`.
2. Each adapter crate (`inflect-audio`, `inflect-stt`, `inflect-text`, `inflect-llm`, `inflect-models`, `inflect-platform`) depends only on `inflect-core`. Adapter crates never depend on each other.
3. `inflect-engine` is the sole crate that composes all six adapters.
4. `inflect-ffi` and `inflect-cli` depend on `inflect-engine` and `inflect-core`, never on individual adapters directly.
5. `inflect-mobile` depends on `inflect-core` and `inflect-text` only. A keyboard extension gets little memory, and iOS does the work of the other adapters.

## Session state machine

The dictation lifecycle lives in `inflect_core::session::transition(&SessionState, SessionEvent) -> (SessionState, Effects)`. Every active state carries a monotonic `SessionId` so late callbacks from cancelled or finished sessions are ignored.

```text
                        HotkeyDown / HotkeyDoubleTap
            +--------------------------------------------------+
            |                                                  v
         [Idle] <------- Cancel / Failed / NoAudio ------- [Recording]
          ^  ^                                                 |
          |  |                                    HotkeyUp (Hold) or
          |  |                                    HotkeyDown (HandsFree)
          |  |                                    when first_sample_at_ms is Some
          |  |                                                 v
          |  +------- Cancel / Failed / Empty ---------- [Transcribing]
          |                                                    |
          |                                             TranscriptReady
          |                                                    v
          |  +------- Cancel / Failed / Empty ----------- [Polishing]
          |                                                    |
          |                                                Polished
          |                                                    v
          +-- Delivered / NotDelivered / Cancel / Failed -- [Delivering]
```

`NotDelivered` means the text was ready but did not reach the app: the target was a password field, or both the paste and the clipboard failed. It ends the session like `Failed` and also records the text in History. `Cancel { keep }` carries whether History is on. With `keep`, the cancel still ends the session at once, and the effect `KeepCancelled` hands the engine how far the dictation got (see Delivery and cancel). While recording, the capture is kept even before the first audio arrived, because what the microphone hands over when it stops can hold speech; the engine keeps the recording only if its speech check finds some.

UI readiness states (`NeedsPermission`, `NoModel`, `LoadingModel`, `Ready`) live in `EngineStatus`, separate from `SessionState`.

## Port traits

Everything with more than one implementation sits behind a trait in `inflect-core`. Pure logic stays in plain functions.

| Trait | Defined in | Implementations |
| --- | --- | --- |
| `AudioSource` | `inflect-core` | `MicAudioSource`, `WavAudioSource`, `PushedAudioSource` (`inflect-audio`) |
| `SttEngine`, `SttStream` | `inflect-core` | `TranscribeCppEngine` (`inflect-stt`), which is `ProxySttEngine` talking to the helper on desktop and `NativeSttEngine` inside the helper |
| `LlmProvider` | `inflect-core` | `OpenAiCompatibleProvider`, `AnthropicProvider`, `GeminiProvider`, `LocalLlamaProvider` (`inflect-llm`) |
| `HotkeyListener` | `inflect-core` | `PlatformHotkeyListener` (`inflect-platform`) |
| `TextInjector` | `inflect-core` | `PlatformTextInjector` (`inflect-platform`) |
| `Permissions` | `inflect-core` | `PlatformPermissions` (`inflect-platform`) |
| `FrontApp` | `inflect-core` | `PlatformFrontApp` (`inflect-platform`) |
| `SecretStore` | `inflect-core` | `PlatformSecretStore` (`inflect-platform`) |
| `EngineObserver` | `inflect-core` | Native UI callback bridged through `FfiEngineObserver` (`inflect-ffi`) |

Internal audio format is always 16 kHz mono `f32` (`inflect_core::SAMPLE_RATE = 16_000`). API keys never enter `Settings`. Providers reference keys by `SecretRef` stored in `SecretStore`.

## Data directory and model storage

`DataPaths::resolve()` checks `INFLECT_HOME` first. When `INFLECT_HOME` is set and non-empty, both `DataPaths::root` and `DataPaths::local_root` resolve to `INFLECT_HOME` on every OS, so tests and worktrees stay isolated. When `INFLECT_HOME` is unset or empty:

- On macOS, both roots default to `~/Library/Application Support/Onset`.
- On Linux, both roots default to `$XDG_CONFIG_HOME/Onset` or `~/.config/Onset`.
- On Windows, `DataPaths::root` defaults to `%APPDATA%\Onset` and holds `settings.json` and `vocab.json`. `DataPaths::local_root` defaults to `%LOCALAPPDATA%\Onset` and holds History (`history.jsonl`, its `history.lock`, and any `history.json` an older build left), `logs/inflect.log`, and the default `models` directory. Keeping models, logs, and dictated history in `%LOCALAPPDATA%` avoids copying gigabytes of weights and dictated text into roaming profiles on managed machines.

Callers may override the models directory independently via `INFLECT_MODELS_DIR`, `DataPaths::with_models_dir`, or the CLI `--models-dir` flag so multiple worktrees can share one model cache.

Settings (including modes and providers) and vocabulary live as pretty-printed JSON documents (`settings.json`, `vocab.json`) with a top-level `schema_version` field. Every write writes to a sibling temporary file, calls `sync_all`, and atomically renames into place. Readers ignore unknown fields and apply `serde(default)` for missing fields. Installed and imported models are tracked by `ModelStore`'s `manifest.json` inside `<models_dir>`.

History is `history.jsonl`: a header line `{"schema_version":2}`, then one `HistoryEntry` per line, oldest first. Every process that keeps History in the same folder shares it: the app's engine, the `inflect` CLI, a second launch. Every change holds an exclusive lock on `history.lock` beside the file and every read a shared one (the operating system's file lock, `flock` on macOS and `LockFileEx` on Windows, dropped when a process dies), so an entry whose save returned success stays on disk, a delete removes exactly its entry, and a reader never sees half a line. While neither `history.jsonl` nor an old `history.json` exists, a read, a tidy or a delete takes no lock and creates nothing, not even the folder, so commands that never save (`inflect doctor`, `inflect config`) leave the data folder as they found it; a save at the same moment is missed only as one made a moment later would be.

Saving a dictation appends one line and calls `sync_all`, so it costs the same at any size. A save that fails, as when the disk is full, cuts the file back to where it was, so the next save starts on a clean line. Reads scan from the end of the file in 64 KiB blocks, so the newest page costs the same at any size; a page asks for the entries older than the last one shown (`HistoryQuery::before`), so paging never reads again what is on screen. A search or a full list still reads every line, and parses each line it may show once. A search first looks for its words in the line's text and parses only the lines that hold them, unless the words hold a character JSON escapes (a quote, a backslash, a control character). On an M4 with 50,000 entries a save takes about 4 ms, the newest page 0.2 ms, the next page 0.3 ms, a full list 35 ms and a search 16 ms (`examples/history_bench.rs`). A line that does not parse is skipped.

Deleting a dictation overwrites its line with spaces in place, so its words leave the file. The retention window and the entry cap hide entries at once, and History's thread blanks their lines too: at start, after every save while a cap is set, when the oldest entry kept passes the window, and when the policy changes. Every save, a retried one included, sets when its entry leaves the window, so even the first entry in an empty History leaves the disk on time. A tidy that fails while an expiry is due is tried again 10 s later. A line that cannot be read, such as the tail of an append a crash cut short, goes the same way. Loosening the policy brings nothing back. Once blank lines are at least 64 KiB and outweigh the rest, the file is written again without them, through a private temporary file renamed into place. History's files are created private (0600 on Unix), and a file found readable by others is made private on the next save. Clear truncates the file to its header and removes any leftover old file, set-aside file and temporary file.

On the first change after an upgrade, a `history.json` written by an older build is merged into `history.jsonl` by id, in date order, then removed. A move cut short leaves the old file, and the next change finishes it without doubling an entry. An old file that cannot be parsed is renamed `history.json.unreadable-<ms>` for the user and saving goes on. An entry without a `status` reads as delivered. Each rename and remove in the store goes through one small function (`replace_file`, `remove_file`), which calls `inflect_core::fs_ops::rename_replacing` or `remove_file_retrying`. On Windows those retry for up to about half a second while a virus scanner or another reader holds the file. History waits on its own thread, so no dictation waits with it.

By default History keeps every dictation (`max_entries: None`). Settings schema 3 made that the default: a `max_entries` of exactly 1,000 saved before schema 3 is the old default, which no screen offered, so it is cleared to no limit on load. A cap of 1,000 set after schema 3, with the CLI, stays. Schema 1 files still get their pre-roll reset to 0 (schema 2). Schema 4 put Casual in Raw's place at the top of the mode list: a list saved before it loads with Casual first and without Raw, and Raw selected moves to Casual. Custom modes and every other setting stay. Raw chosen after schema 4, with the CLI, stays.

Model files live under `<models_dir>` (default `<local_root>/models`) and are immutable once written so multiple processes can share them safely. The store tolerates files it did not create and never deletes unknown files.

## Engine thread model

1. One `inflect-engine` thread owns all mutable engine and session state and executes `transition` plus effect dispatch from a single channel.
2. When idle with no pending deadline, `inflect-engine` blocks indefinitely in `Receiver::recv`; when a speech model is loaded with an idle unload timeout or an LLM polish deadline is active, it blocks in a single `Receiver::recv_timeout` until that exact deadline.
3. One `inflect-observer` thread receives observer notifications over a channel and invokes `EngineObserver` callbacks with no locks held, so observers may safely call back into `Engine` without deadlocking.
4. A short-lived `inflect-audio-pump` thread exists only while recording; it drains audio, leaves out the silence before the first word and the rest of long pauses (see What the recognizer hears), feeds the live `SttStream` of every model that opens one, and sends throttled audio levels and each new live text (`SttStream::live`). What it feeds does not depend on how capture happened to be chunked.
5. Blocking work (model load, stream finish/transcribe, LLM polish/test, text delivery, model downloads, and `transcribe_file`) runs on bounded task threads and returns results tagged by `SessionId` so stale results are dropped.
6. One `inflect-history` thread owns the History store. The engine thread hands it saves, reads, deletes and policy changes over a channel and never touches the file, so a slow disk or a long search never sits between a key press and the microphone or between release and paste. A save reports back with `HistorySaved`. A save that fails is reported to the app and kept in memory to be tried again: before the next save, once 10 s later, and when History stops at quit, oldest first. At most 32 wait; a 33rd failure gives up the oldest, whose failure was already reported. Quit waits up to 2 s for History to finish.
7. One `inflect-kept` thread turns cancelled and failed dictations into History entries (see Delivery and cancel).

## Helper processes

| Helper | Holds | Started | Stops |
| --- | --- | --- | --- |
| `inflect-stt-worker` | The speech model, on Metal | At key down, or earlier when the model is kept warm | After `warm.unload_after_idle_secs` without a dictation (300 s by default), on unload, on shutdown |
| `inflect-llm-worker` | The local language model | At key down in a mode that uses the local provider, and in Clean when a language model is installed | With the speech model |

Each helper is found beside the running executable or in the app's `Contents/Helpers`, and can be overridden with `INFLECT_STT_WORKER` and `INFLECT_LLM_WORKER`. Both talk over their own standard input and output. The language model helper exchanges JSON lines. The speech helper exchanges length-prefixed frames, JSON for control and raw `f32` samples for audio. It answers each request with one frame, and also pushes a `StreamLive` frame unasked whenever the open stream's live text changes. The proxy's reader thread keeps the newest one, so reading live text never waits for the helper. The engine kills a helper that fails or misses its deadline. Both helpers are built with `make build`. `make check` does not compile their inference code. `make check-helpers` lints and tests it.

The speech helper reads its input on a thread of its own, so one frame is handled beside the request in progress: `Interrupt` (0x0D), which is never answered. It cancels the pass of the transcription begun last, which then answers with an `Interrupted` error and keeps the helper and its model. Cohere and Parakeet check for it between decoding steps. Whisper checks between steps too, but not during its encoder pass. The engine-side proxy exposes this as an `SttInterrupt`: a pass runs in a turn, and a key press ends the turn. The proxy writes `Interrupt` only while a pass that can be interrupted is in flight, so a stream never receives one, and a pass whose turn ended before it asked for its transcript does not ask. A pass that can be interrupted and finds a dictation's stream already open answers as interrupted: a key press can open its stream in the moment between the pass taking its turn and reaching the helper. `stop()` closes the helper's input and ends the process, for quit.

Live text and `Interrupt` share the helper's pipes. The helper pushes `StreamLive` only for the open stream, and `Interrupt` cancels only a pass, never a stream's decode. The proxy keeps live text with the id of the stream it belongs to, and a stream reads only its own, so live text the helper pushes during a pass, or after the dictation before ended, never shows in the next dictation's bar (`proxy_failures.rs`: `live_text_pushed_during_a_pass_never_reaches_the_next_dictation`, `an_interrupted_pass_leaves_no_live_text_for_the_next_dictation`). A key that ends a dictation early, Escape or Cancel, drops its stream, which cancels a preview in flight through the same check between decoding steps: on 1.2 s of speech a preview gave the recognizer back in about 3 ms at the median, an interrupted pass in about 1 (`live_preview.rs`: `a_preview_gives_way_to_a_key_press_as_fast_as_an_interrupted_pass`).

### Recognition ahead of release

The recognizer makes one pass over the whole utterance, and that pass takes about 15 ms per second of speech on an M4. Waiting for the key to come up before starting it would put the whole pass after release.

Capture starts first. Opening the recognizer stream is a round trip to the helper, and finding the local language model reads the models folder, so the engine queues both behind capture start and the recording status. The audio pump holds the audio until the stream arrives. The pump then sends audio to the helper while the key is held. The helper watches for the end of speech (`VoiceTracker`). When the speaker has been quiet for 60 ms it decodes everything it holds. If speech resumes, it cancels that decode. If the key comes up and no speech followed, the finished decode is the answer, and a decode still running only has its remainder left to wait for.

The recognizer's punctuation depends on how much silence follows the last word and settles at about 300 ms. A decode made 60 ms after the last word and one made at release would hear different tails and could punctuate differently. So every decode that can reach the transcript hears the same thing: the recording up to 60 ms past the last speech, then digital silence up to 300 ms. Previews, which are only shown, hear less (see below). The two numbers are `QUIET_BEFORE_DECODE_MS` and `TAIL_SILENCE_MS` in `inflect-stt/src/native/stream.rs`.

Not every model takes this path.

- Whisper declines the stream (`LoadedInfo::streams_while_recording`), and its whole recording is decoded at release. Its encoder works on a fixed 30 s window that cannot be interrupted, so nothing can be decoded ahead. Streamed, it also lost its punctuation on long dictations. The engine-side proxy declines before the helper is asked, because a refusal from the helper restarts it.
- Parakeet uses its own streaming decoder while the vocabulary is empty. That decoder finishes about 100 ms after release whatever the pause or the length. It ignores vocabulary hints, so with vocabulary Parakeet takes the path above.

Long dictations commit finished sentences early. Once the audio not yet committed passes 11.5 s, a decode ahead also asks for word timings. If the recognizer ended a sentence there, and at least four more words and 1.5 s of speech follow it in the same pass, the text up to that sentence end is kept and the audio before a quiet point between the two words is dropped. Later decodes cover only what is left, so the work at release is the last sentence instead of the whole dictation. Past 13.5 s such a decode runs to its end even if speech resumes. The thresholds are `SentenceCommitConfig` in `inflect-stt/src/vad.rs` and `UNINTERRUPTIBLE_COMMIT_MS` in `native/stream.rs`. The boundary test reads a full stop followed by a capital, so text without them never commits and keeps the single pass. A committed dictation can punctuate differently from a single pass. On eight held-out passages of 22 to 47 s, four came out the same and four differed in commas, hyphens, one sentence break, one quote mark and one misspelt word that was misspelt both ways. `INFLECT_STT_NO_PAUSE_CHUNKING=1` turns the commits off.

The helper can still commit a clause at each long pause for a model that accepts a context prompt. No catalog model reaches that code now. On Cohere and on Whisper it put a full stop where the speaker only breathed. `INFLECT_STT_NO_DECODE_AHEAD=1` turns decoding ahead off for comparison runs.

### What the recognizer hears

Everything somebody says, however softly. `inflect_core::voice` decides what is speech, and every place that leaves sound out asks it: the pump's `SpeechGate`, the trim before a decode, and the end of speech that decode ahead waits for. A frame of 10 ms is speech when it stands 4 dB over the quietest 60 ms of the last 3 s, without the rumble under 150 Hz. When a pause shows how quiet the room is, the second before it is judged again. In doubt sound counts as speech.

Until 2026-12 a frame had to reach a fixed 0.008 RMS (-42 dBFS). Cohere and Parakeet read speech 30 dB softer than an ordinary voice without losing a word, but such speech never reached them: a sentence whose last words dropped by 20 dB lost those words, and a dictation 20 dB softer than an ordinary voice came out empty.

The pump leaves out what lies more than 800 ms after speech and more than 400 ms before the next.

People let go while the last word is still in their mouth. A release 150 ms before the end of a sentence cost no word, one 300 ms before it the last word in half of the recordings. So when somebody is still talking at the release (a clear voice within the last 100 ms, see below), the pump goes on until they have been quiet for 100 ms, at most 300 ms (`MAX_RELEASE_TAIL`), and then closes the microphone. 300 ms saves a word that ends up to about 450 ms after the release. Whoever had stopped talking for 100 ms waits for nothing, and a cancel closes the microphone at once. The engine thread waits for the pump meanwhile, as at every release, so the status changes to Transcribing when the microphone closes.

A breath and the echo of the last word stand out from the room too. They stay in the recording, since they could be words, but nobody should wait for them. So two decisions ask for a clear voice instead: whether to keep the microphone open after the release (`VoiceTracker::since_talk`), and where the words end for a decode ahead of the release (`VoiceTracker::words_end`). A clear voice is within 30 dB of the loudest moment of the last second, or has vocal cords in it. A decode takes up to 50 ms of doubtful sound after it for words, and all of it once it has gone on for 400 ms, because then it can be whispered words. In 107 releases 100 to 500 ms after the last word of people reading aloud, the microphone would have stayed open 69 times without this rule and does so 10 times with it.

The level sent to the bar is raised towards an ordinary voice while somebody talks (`AudioLevel::shown_while_talking`), so a soft voice that is heard does not look like silence. Quiet between words and the room are shown as loud as they are.

Before a decode the helper raises a recording under -40 dBFS to an ordinary loudness (`inflect-stt/src/loudness.rs`), voice and room together. Down to there a gain changes nothing. Under -60 dBFS the models begin to lose words without it. Soft stretches beside loud ones are raised too. Whisper drops the end of a sentence that falls by 20 dB, and Cohere a single short word 20 to 30 dB under the words before it: 70 of 216 such words are missing, and 125 were when they were not raised. Parakeet's own streaming decoder gets the sound as it is.

Cohere and Parakeet write nothing for a noise. Whisper writes "Thank you." for nearly every one, so for Whisper alone the helper first looks for a voice in the recording (`voice::holds_voice`): sound that repeats itself as often as vocal cords open, or that is loud and stands out from the room.

### Words on screen while speaking

The recording bar shows the speaker their words while they talk. A stream's live text (`LiveText`) has two parts. `shown` is the newest transcript of everything heard, for the bar. `settled` is the decode made at a pause, the text a release would deliver now, and the only text the speculative rewrite starts from. Neither is ever delivered.

A stream decodes previews, display-only decodes while speech continues, only when asked (`SttOptions::live_preview`). Previews make a release in the middle of speech wait a little longer (below), so they are the user's choice: `Settings::live_words`, off by default, the "Show words as you talk" switch in Settings > General and `inflect config set live_words true`. The engine asks for previews when that setting is on and its observer shows live words (`EngineObserver::shows_live_text`). The Mac app's bridge and `inflect listen` show them. The Windows app, whose bar ignores the words, and the CLI bench do not, and their streams decode only at pauses and at release whatever the setting. With the setting off the bar gets its words from the decodes at pauses, as before previews existed, and the helper does exactly what it did without them. Previews never reach the transcript or the rewrite, and the decodes at a pause and at release hear what they heard before.

A release waits for the part of a preview in flight that cannot be cancelled. Metal cannot interrupt an encoder, and the recognizer checks for a cancel only between decoder steps. On an M4 that part takes about 10 ms for up to 1.25 s of audio and jumps to 18 to 20 ms from 1.35 s to 2 s, measured by cancelling passes 6 ms in. So a preview decodes a window of at most 1.25 s, at the end of the speech unless it fell behind, at most every 400 ms:

- The window starts after the words that two previews of it agreed on and that ended at least 300 ms before where the speaker is. Those words stay on screen as shown. Once a window holds more than 0.8 s of speech it moves past the words it heard without waiting for agreement.
- The window starts on the last of those words, at the quietest 20 ms near its start. The recognizer hears the new words as the rest of a sentence and does not capitalise the first of them, and it hears each word whole. That word is left out of what the window shows. Windows that started after the word cut into the next one: "the pull request" showed as "the request" and "before merging" as "before emerging". The prompt is the committed text and the words on screen.
- A preview hears 50 ms of silence after the speech instead of 300 ms. Its last word and its full stop are never shown, and every millisecond of audio adds to the wait at a release. A full stop that a lower-case word follows is left out of what the bar shows.
- A decode at a pause hears all the pending audio and replaces the words on screen. The next window starts after the pause.
- When speech outgrows the window, as when a busy GPU slows previews down, a preview decodes the oldest 1.25 s of it. It moves past every word it heard but the last, and past the last one too when it heard 120 ms of quiet after it, and the bar shows them once they reach past what it shows. The bar falls behind for a moment instead of stopping. A window that heard only quiet after the last kept word, or one word that it ends inside, starts the next one at that word. Two earlier rules stopped the bar until the next pause decode, which a busy GPU cuts short: the 300 ms margin held back every word on most passes (up to 5.4 s on a 30 s dictation), and never taking the last word held back the one word between the overlap and a pause (5.9 s). `previews_keep_up_across_short_pauses_on_a_busy_gpu` in `crates/inflect-stt/tests/live_preview.rs` feeds speech at three times its pace to make previews fall behind. Only a window without word timings still waits for the next pause.
- A preview ends where the speaker is, usually inside a word the recognizer can only guess. Its last word is shown only once a later preview ends with the same word. The full stop the recognizer puts before the silence is left out.
- A preview that shows nothing new is tried again after 150 ms rather than 400 ms. The newest word was usually unfinished.
- A preview gives the recognizer up once the speaker has been quiet for 60 ms, when the pause decode wants it, and when the key comes up. No preview starts after that.

`crates/inflect-stt/examples/release_wait.rs` measured releases in the middle of continuous speech against main, alternating two warm helpers, in two blocks of 24 releases a side per row (Cohere Nano Q8, M4, load 1 to 3 with spikes to 7). Burst sends the speech before the release at once and releases 5 to 8 ms later, so every release lands right after a preview started. Paced feeds the speech at speaking pace, stops for 1 s, then sends the last 300 ms at once, so the GPU has clocked down when the preview starts.

| Release, extra wait against main | median | slowest tenth | slowest |
|---|---|---|---|
| Burst, 9 s of speech | +12 ms | +21 ms | +26 ms |
| Burst, 27 s of speech | +8 ms | +36 ms | +173 ms |
| Paced, 9 s of speech | +16 ms | +40 ms | +123 ms |
| Paced, 27 s of speech | +6 ms | +46 ms | +388 ms |

Previews that decoded all the pending speech made the same burst releases wait 46 and 142 ms more. The slowest releases on 27 s include passes where both helpers were slow together, so another GPU user was likely busy. The extra median is about the part of a pass that cannot be cancelled. The slowest tenth misses the 20 ms the review asked for: by 1 ms on burst releases of 9 s, by 16 to 26 ms on the others.

With live words off nothing waits: against main 22d131d, after its History and app styles were merged in, the same four rows took a median +0.8, +0.3, −0.5 and +0.1 ms more and +3.1, +2.1, +9.2 and +7.8 ms in the slowest tenth, within the noise of two helpers taking turns. With live words on, after the same merge and on a quieter machine (load 1 to 3), they took +9.3, +7.9, +13.2 and +14.2 ms more at the median and +15.2, +11.9, +20.0 and +22.4 ms in the slowest tenth.

The constants are `PREVIEW_INTERVAL`, `PREVIEW_RETRY`, `PREVIEW_YIELD_QUIET_MS`, `PREVIEW_MAX_AUDIO_MS`, `PREVIEW_KEEP_MS`, `PREVIEW_PATIENCE_MS`, `PREVIEW_TAIL_MS` and `PREVIEW_SNAP_MS` in `inflect-stt/src/native/stream.rs`. `INFLECT_STT_NO_LIVE_PREVIEW=1` turns previews off in a helper whatever its streams ask.

Previews cost helper CPU while the key is held, and nothing otherwise. Measured after main's History and app styles were merged in, 3 rounds a clip:

- With live words on, a 10 s dictation costs the helper 0.57 to 0.64 s of CPU and a 30 s one 1.96 to 2.10 s. With them off, a 30 s one costs 0.56 to 0.62 s, as on main (0.62 to 0.66 s), and the helper's peak was 231 to 262 MB against main's 259 to 263 MB.
- Previews add nothing to the helper's peak footprint, because a window is shorter than the speech a pause decode hears. It was 242 to 244 MB on a 30 s dictation, and 259 MB on 5 minutes of speech fed at pace, the same as without previews (`release_wait long`). Previews of all the pending speech took it to 329 MB on the 5 minutes.
- The engine process spends less CPU than before, because it no longer asks the helper for text.

When previews decoded all the pending speech, at one preview a second the longest wait for new words during speech was about 1 s, and at 600 ms about 630 ms. Four a second did not shorten it on 30 s dictations and doubled the CPU.

A preview on a second instance of the model would not have to wait for a pause decode. It was measured and rejected. Every pass on the GPU slowed the others down, so a release pass with a cancelled preview beside it took a median 137 ms and at most 187 ms, against 123 ms alone. The second instance also cost 48 MB.

Only Cohere previews.

- Parakeet with vocabulary takes the pause path, but each of its passes costs about ten times the CPU of a Cohere pass. Previews raised its helper CPU for a 30 s dictation from 3.9 s to 23.9 s, ran slower than speech on long stretches, and made the release wait. It shows what it decodes at pauses.
- Parakeet without vocabulary keeps its streaming decoder. That decoder emits text every 560 ms chunk after 560 ms of lookahead, which puts the words on screen about 1 s after they are spoken. A smaller chunk would change its final text.
- Whisper has no stream and shows nothing until release.

### Local language model

The helper keeps the state of the last prompt it read and reuses the part a new prompt shares with it. Every request for a mode opens with the same instructions, so only the transcript and the answer are new work. At key down the engine calls `LlmProvider::prime` with the instructions and an empty transcript, which makes the helper read them while the user is still speaking. The local provider skips the call when its helper already holds those instructions. Providers that keep nothing between requests ignore `prime`.

The helper drafts from the transcript. A cleanup keeps most of the spoken words, so the helper feeds the transcript's own tokens as a draft, checks up to 64 of them in one forward pass, keeps the run the model agrees with and rolls back at the first disagreement. The model still picks every token, so the output is what it would have written one token at a time. A model often writes punctuation and the transcript's next token as one token, ".\n" where the transcript has a line break after a list item. When its token ends with the transcript's token, the draft goes on after that token instead of searching the transcript for the punctuation. Recurrent and hybrid models cannot roll back their state and generate token by token.

The built-in model edits a dictation in pieces (`inflect-engine/src/runtime/rewrite.rs`). The rules write the text, `pieces` in `inflect-text` splits it at sentence ends into pieces of about 15 to 40 words, and the model edits each piece by itself: a small model does well on a few sentences and copies back or squeezes a long text. Pieces start while the key is held. When a decode ahead has settled, the audio pump hands its text to the engine (`LiveText::settled`), and the engine asks about the pieces it has not seen, one at a time. Where a piece ends depends only on the text up to it, so the first pieces stay the same while the user talks, and after release only the last one or two remain. An answer is kept under the exact text it was given for: a piece the recognizer heard anew is asked about again, and a request about words that are gone is cancelled (the request owner writes `Cancel { id }` to the helper's stdin, and the helper stops at the next token). Speech that goes on cancels nothing.

The time limit (`llm_timeout_ms`) runs from release, for the whole text. When it ends, the pieces that are done go out and the rules' text stands for the rest, which History shows as partly rewritten. Casual asks no model, and a mode the user wrote is sent whole, because its instructions may need all of the text. A remote provider gets one request with the whole text, after release. `polish_text`, which Settings' preview and the command line use, runs the same pieces and checks one after another. `examples/release_wait.rs` times a dictation from release with the text arriving as it is spoken.

The engine owns idle shutdown for both helpers (`warm.unload_after_idle_secs`, 300 s by default). A helper that timed its own idle would exit while the user is still speaking. Each helper also exits when its parent goes away.

The acceptance check in `inflect-text/src/accept/mod.rs` decides whether a model's edit replaces the rules text. It rejects an edit that answers the transcript, changes a number, a negation, a quoted or code-like token, drops a name, adds a word with meaning that the speaker never said, or leaves fewer line breaks or numbered lines than the text it was given (`LostLayout`). With smart formatting on it also rejects a list whose items were reordered, dropped or merged, or an item that lost a word of meaning or gained one (`ChangedListItem`). In every mode but one the user wrote it rejects quote marks the speaker did not have, because a model closes them in the wrong place. In Professional it also rejects an edit that lost a question, a word such as "only", or a whole sentence. A small local model still gets past it by moving a clause with small words only, so Professional with a 1.5B model can change who did what.

An edit that is rejected can still say which words are clutter. `accept/cuts.rs` lines the edit up with the rules text and takes the words it leaves out one at a time. A word goes only when it is filler where it stands ("like", "you know", "basically"), or when it belongs to a start the speaker dropped and made again right after, with every word that says something coming back. An "if", "or", "but" or "only", a helper verb ("should", "do") and a "not" must come back as they were, and a cut that would leave two words side by side that both wait for something else ("it seems to, like, with the lid") is not made. The word rules, Prompt's own cuts and these all ask one function how to join what is left (`joins_with_a_comma` in `fillers/commas.rs`): the pause of the cut word goes with it, one comma stays where a new clause follows or where the two sides would not read on ("it's, is that wrong?"), and with no pause there the filler stays. For Clean and Prompt this is all the engine takes from the built-in model (`cuts_from_model`): it was asked only to leave words out, so an edit that also moves or joins words is never used whole. Every other word of the rules text stays, in its place, whatever the model wrote there. So one wrong word costs only itself. Edits that chat or add markup are not looked at, and neither are edits for a mode the user wrote.

Clean uses the built-in model for such cuts alone, when it is installed. The model loads while the key is held. Clean asks only about pieces where `is_messy` finds a filler or a repeat the rules left, takes nothing from the answer but cuts, and waits at most 400 ms after release. It does not wait for a model that is still loading or busy, never uses a remote provider, and with no model installed it is the rules alone. History mentions the model only when it changed the text.

## Text pipeline

`inflect-text` turns a transcript into the text to deliver with rules alone. Raw delivers the transcript as it is. The mode list no longer shows Raw, but History entries and the CLI still name it, and `Settings::find_mode` finds it with the other built-in modes the list does not show. Every other mode first puts right what the recognizer wrote in pieces (`smart/names.rs`, `join_units`) or for a word that sounds the same (below), then runs these steps in order:

1. Spelled words and spoken years. A word followed by its spelling becomes the spelled word ("comma, C O M A" becomes "coma"), and "twenty twenty four" after a cue such as "in" becomes "2024". Both run before filler removal, which takes the doubled letters of "S E E K" and the doubled "twenty twenty" for a stutter. A list marker's pause survives the filler after it here too ("One, um, book the room").
2. Filler, stutter and false-start removal.
3. Vocabulary. A word the speaker spelled out in step 1 is never replaced by a vocabulary term.
4. Spoken breaks and quotation marks, then numbers (dates, times, amounts, percents, and counts of ten or more), then lists written as numbered lines.
5. The mode's spacing, capitals and end punctuation.

Steps 1 and 4 are smart formatting, in `inflect-text/src/smart/`, one file for each kind. The words a rule reads are ordinary English far more often than they are instructions, so a rule changes the text only on positive evidence that the speaker gave an instruction or a structure, and it never drops a word it did not turn into something. The evidence each rule needs:

- Spelling (`spelling.rs`). Two or more single letters (or "C-O-M-A", or at least two spoken letter names) right after a word of two letters or more, or after "spelled" or "that's". The letters spell that word exactly, or they spell something close to it and the spelling is set off by a pause, a cue or hyphens and ends at a pause. A spelling that sounds like the word needs only to end at a pause. Letters written as initials ("J. O. N. to") end no sentence unless one starts after them. Acronyms ("the A P I docs") fail every test and stay.
- Breaks (`commands.rs`). "New line" or "new paragraph" with a pause before it and a pause or the end of the dictation after it, and no "and" or "or" after it.
- Quotation marks (`commands.rs`). An opening word at the start, after a pause or after a verb that introduces words ("said", "wrote", "is", "call it"), and a closing word ("unquote", "end quote"). "In quotes" right after such a verb may close at a comma within four words. Parentheses need a pause before "open paren" and a closing "close paren". A command must be written as speech: no capitals beyond the start of a sentence.
- Numbers (`numbers.rs`). A unit, a currency, a percent, "AM" or "PM", a month name read as a date, or a year after a year cue ("in", "since", "by"). Without one, only counts of ten and more become digits. Number words beside another number stay ("three thirty", "two or three hundred"), and so do idioms ("one of us", "a hundred times").
- Lists (`lists.rs`). Two or more markers that count 1, 2, 3 in one family ("one", "first", "number one", with "finally" or "lastly" for the last). Each marker either has a pause on both sides, or follows no word that takes a number and comes before a subject or an instruction. Then either every marker has its pauses, or the words just before the list announce it ("three things", "here are the steps", "the plan is"), a count they give matches the items, and every item has at least two words.
- Language (`english.rs`). The rules run only on a dictation with at least one common English word and no fewer of them than other words. Names, single letters and words in another script are not counted, so one name in another script leaves the rest formatted. The engine also skips the rules when the recognizer names another language.

`cues.rs` scans the words once and runs only the rules whose cue words appear, and each rule makes one pass over the words, so the cost grows with the length of a dictation and no faster (about 0.5 µs a word on an M4 for a dictation full of cues). `Settings::smart_formatting` turns the rules on. It is off by default, and a settings file without it loads with it off: an independent set of ordinary dictations aimed at the rules' cues still came out changed (28 of 210). With it off every mode delivers the text it delivered before smart formatting existed.

**Words that sound the same** (`smart/sound_alikes.rs`). A recognizer sometimes writes "cell" for "sell". `swaps.rs` lists what recognizers were seen to write for what was meant. For a word on that list a small network (`network.rs`, 1.7 MB, one hidden layer) reads six words on each side by their place and ten more as a heap, and scores each word of the group. The word changes only when another one is far likelier, so most wrong words stay and right ones are safe. It stays in any case when it is a name, quoted, beside "dot" or "slash", spelled out, set against the other word ("cell or sell"), in one sentence with it, in a sentence about words, or in the user's vocabulary. A text with none of the listed words costs one lookup a word; a listed word costs about 0.02 ms on an M4. Raw and other languages are left alone, and a language model gets the corrected text. `scripts/sound-alikes` makes the network: `prepare.py` reads open text, `train.py` trains and writes `network.bin` and `words.rs`.

Measured on 1,388 invented sentences with such words, read out by eight voices of macOS to Cohere Transcribe, Parakeet and Apple's recognizer: of 637 wrong words 119 were put right, and of 31,434 right ones 1 was changed. In text that people wrote or said (mail, film dialogue, questions and answers, 7.9 million words the swaps were not chosen on), 85 of about 465,000 such words were changed, about half of them wrongly, or 1 right word in 10,000. The 1.5B model, asked which of two sentences is likelier, put 132 of 170 right and changed 1 of 1,889. The app does not ask it: that takes a request of its own to the helper after release, about 57 ms at the median, and helps only where the model is installed.

A language-model mode rewrites the output of `prepare_for_model`: the transcript after steps 1, 3 and 4, so the model starts from the layout instead of finding it again. A Professional rewrite gets each list item ended with a full stop. It ends every item so, and given them ended the 1.5B model copies the list in one pass (76 ms on a three-item list, against 205 ms with the stops left to it). A Clean rewrite gets the items as the rules wrote them, because given ended items the same model dropped the numbers and wrote one paragraph. With the setting on, the prompt adds one sentence telling the model to keep the numbered lines, line breaks, digits and quotation marks, and the acceptance check rejects an edit that drops a line break or a numbered line. The prompt depends on the setting alone, so the instructions primed at key down are the ones the request after release sends. The judgment cases the rules leave alone, such as a spelling the recognizer merged into one word or a time spoken without AM or PM, stay as spoken; the short prompt does not ask the 1.5B local model to fix them, because asking made it change the wording of ordinary dictations.

The live preview shows the recognizer's words. Formatting applies only to the delivered text, and history keeps the transcript as `raw_text` and the delivered text as `final_text`.

`scripts/formatting/measure.sh` scores the rules four ways and prints one `SCORE` line each: the spoken cases in `fixtures/formatting/cases.tsv` and `probes.tsv`, a reviewer's 113 everyday dictations in `fixtures/formatting/everyday.tsv`, and a corpus of about 84,000 sentences mined from local man pages and READMEs by `scripts/formatting/mine_corpus.py`, written as text and as a recognizer would write it. On the corpus every change is a suspect: the scorer writes each one, and the rule that made it, to `corpus-changes.tsv`. `scripts/formatting/recognizer_check.sh` speaks the cases with `say`, transcribes them with the default speech model and scores the rules on what the recognizer wrote. `crates/inflect-engine/examples/score_rewrite.rs` scores Professional mode through the real engine and local model. `crates/inflect-text/examples/bench_smart.rs` times the rules at 100, 800 and 1,600 words.

## App styles

Onset uses Professional for mail, Casual for messages and team chat, and Prompt for terminals, code editors and AI assistants. `Settings::app_styles.enabled` defaults to true when the file omits the switch. A saved false stays false. With the switch off, the engine checks only for a password field at key down. It sends no style event and records no style in History.

You can also select Prompt in the mode bar. Settings schema 5 appends Prompt to older mode lists unless a Prompt mode already exists. A custom mode with the id `prompt` keeps its id and selection. In that case the built-in gets the first free id starting with `prompt-2`.

A Prompt rewrite with the 1.5B local model takes longer after release than a selected Professional rewrite. Over 60 dictations per mode (`scripts/styles/speed.sh`), the median was 145 ms against 95 ms on requests with fluff to cut, and 108 ms against 95 ms on the review's plainer requests. The Mail rule's Professional costs what a selected Professional costs (95 ms), and Casual 1 to 2 ms. A Prompt edit departs from the transcript at about five places where a Professional edit departs at two, and each departure costs the helper a forward pass; drafting from a better guess saved about 5% and was not kept.

The rules are data, one table for both apps (`BUILT_IN_RULES` in `inflect-core/src/style.rs`). A rule names apps by Mac bundle id, Windows AppUserModelID or lowercased exe name, compared whole: a trailing `*` stands for the rest of an id past a dot or an underscore (`Microsoft.WindowsTerminal_*`), so `com.t3tools.t3codefake` is not T3 Code. Pages are named by host (`hosts`: `*.slack.com`, `mail.*` for every host whose first part is "mail") and by the name a site puts in its own page title (`sites`). "Pages", below, says how a page is read. A title counts only when no address was told, and is read with the browser's own name (only where it ends the title), an "and N more pages" count, an unread count and zero-width characters cut away. The site must be the whole title or its last part, the part before a profile in Edge on Windows, the part before the browser's own name and a profile elsewhere, or for Discord, which names itself first, the part before the first " | ". A site named anywhere else is part of another page's title: "Notes - me@x.org - Gmail - Google Docs" is a document. The settings file keeps only what the user changed (`changed`: a built-in rule's style or switch, by id) and the rules the user added (`added`), so a later version can grow the table. Rules are tried in order: in a browser a page rule before an app rule, then added rules before built-in ones, and a rule that is switched off is skipped. A style never adds a remote call: `Style::mode()` is always the built-in mode, rules for Casual and the local model for Professional and Prompt, and a style a rule chose is rewritten only by a provider of the built-in local kind, whatever its id (`writer` in `runtime/rewrite.rs`); a provider of another kind under the id `local` leaves it to rules.

### Pages

`AppContext::page` (`inflect-core/src/page.rs`) says which web page has the cursor: whether the app is a browser, and the hosts of the page and of the frames in it that hold the cursor, innermost first. A chat frame inside Gmail is therefore a chat, and a frame no rule knows counts as the page around it. An app is a browser when `BROWSERS` lists it, when its id is that of a web app a Chromium browser or Safari made from a page, or when the system lists it for opening https links. On the Mac that is `NSWorkspace` (`inflect-platform/src/macos/page.rs`), asked at launch and once for every app that is new in front: about 0.1 s for the first answer in a process, under 1 ms after it. On Windows it is the registry's `Clients\StartMenuInternet`. T3 Code is on the Mac's list too, so an app a built-in rule names is never taken for a browser that way. In an app that is no browser and that no rule names, a field inside a web area counts as a page.

On the Mac the address comes from the window (`AXDocument`) and from the web areas around the cursor (`AXURL`). By its source, Chromium gives the first from its own window, without the accessibility tree of its pages; that has not been tried on a running browser. Onset sets no attribute on a browser, so it never turns that tree on for good. All of it has 30 ms in one look. A browser that has told no address by then is asked three times more in the next half second, on the thread of the look at key down: a rule that the title or the app already fits settles the style at once, a page told later settles it while the key is held, and at release what is known by then decides. No dictation waits. A window with the same title and app at the paste, whose address is not told in time, is still the page the style was chosen for.

An address that is told decides alone, whatever the title says: "Seven tricks for Gmail - Gmail" on a blog is no mail. Only icloud.com, which serves Mail and Notes from one host, leaves it to the title. Google Docs, Notion, Linear and GitHub have no rule, because one page there may hold a letter, a spec or a prompt, and the host does not tell which. LinkedIn is with mail: its messages and posts go to people from work. Instagram, X and Facebook are with messages as whole sites, because the host does not tell a message from a post.

The host of an address is all that is kept, in memory and for one dictation. `WebPage` prints no host, no log line names one, and History saves neither the page nor the window title.

Raw wins: with Raw selected, which only the CLI can do now, no rule applies, because Raw promises every word. A rule wins over any other selected mode, a custom one included. With no rule for the app the selected mode applies.

When the switch is on, the look at key down (`runtime/field.rs`) reads the whole `AppContext` instead of only the secret-field bit, on its own thread started after capture is running, so key down waits for nothing new. Its answer (`EngineMsg::AppLooked`) settles the style once (`runtime/style.rs`): the session's mode becomes the style's, the log gets `dictation.style` (style, rule id, mode and bundle id, never words), and the observer gets `on_style_chosen` with the app's name. Until then the session is `StyleState::Looking`: text decoded ahead of release is kept, and the local model is neither warmed nor primed. Once the style is known the engine warms and primes the model for that mode and rewrites the kept text, so the rewrite ahead of release works for a rule's style as for a selected Professional. If the rewrite after release starts before the look answers, the selected mode applies and a later answer is ignored.

A password field seen for a dictation switches rules off, and the selected mode runs as it would with styles off, whether the words go into the field or to the clipboard. One the look at key down sees means no rule is chosen. One found later sets the rule's style aside: at release before anything is written, when a rewrite stops for it, or at the paste. A secret field still makes the dictation sensitive as before, so its words reach no model.

The paste asks the rules again (`RuleAtPaste` in `runtime/style.rs`). The delivery thread reads the app in front, as it always did, and when the rule that chose the style no longer chooses it there (focus moved from Terminal to Messages, or a tab from Gmail to a document), or a password field was seen, the selected mode's text goes out instead. That text is made by rules beside a rule's style at release, so the check costs nothing. `SessionEvent::Restyled` makes it the text History keeps and the observer reports.

Casual is the first mode in the list as well as a style, and runs only rules (`inflect-text/src/casual.rs`): Clean's, then the text written the way people text. The full stops, commas, semicolons and colons that end words go, so sentences run on with one space between them. Question marks, exclamation marks, apostrophes, ellipses, abbreviations with dots ("p.m.", "e.g.", "etc.") and punctuation inside a word (3.5, 7:30, $12.50, a URL, an email address, a file name) stay, and so does a numbered list's "1." at the start of a line. Each sentence starts in lower case unless its first word is "I" in any form, has a capital inside (an acronym, "McDonald's"), is a title ("Dr."), is a word of a vocabulary term, or is capitalised inside a sentence elsewhere in the same text, so "Sarah said hi. Tell Sarah" keeps both capitals while "Sarah said hi." alone becomes "sarah said hi". Capitals inside a sentence stay as the recognizer wrote them. Text that shows another language (`looks_foreign` in `smart/english.rs`: not English by the smart formatting count, and holding another language's function word or a letter outside ASCII) comes out as Clean writes it, and so does any text the rules would empty or change in more than punctuation and case. Its words are Clean's: `crates/inflect-text/tests/casual_tests.rs` holds the rules as a table and checks that Casual keeps every letter and digit of the Clean text on the fixture sets.

Prompt rewrites at temperature 0. The built-in model is asked, as in Clean, for a copy without filler, repeats and dropped starts (`build_piece_prompt`), and the rules and the check take the openers away. A remote provider is asked for a copy with only greetings, filler, hedges and openers ("can you", "I need you to") deleted, and separate asks as a "- " list. The acceptance check is `inflect-text/src/accept/prompt.rs`: the transcript without the phrases it may cut is the request, and the edit must be the speaker's own words in the speaker's order (`accept/own_words.rs`). A short list says which words may go ("and", "so", "the", "just"); any other word goes only when it is said again there. So no preposition is traded, no "if" or "that" is lost, and no word moves. Two sentences do not become one, and a sentence is not split after a word that holds for the rest of it ("make sure", "if", "only"). Names, numbers, negations, and quoted or code-like tokens have checks of their own. A question becomes an instruction only when it is finished and plainly asks for a task: "can you" with a verb people give as an order and a thing in sight ("can you fix the gate?"), or "please". "Could you manage a bigger garden?" asks whether that is possible and stays a question, and so does every other one. An adverb that opens a sentence with no subject stays ("honestly, bring another chair"), because without it the rest is an order. A hedge ("I think", "maybe") may go only while the sentence that holds the claim keeps some doubt or asks. No person's pronouns may grow ("you're in there" does not become "I'm in there"). A dictation that corrects itself ("90, no wait, 19", "I mean", "actually" opening a clause) is not rewritten at all: it goes out as Clean. An edit that passes then loses the openers the model left at a sentence's start ("Can you check X?" becomes "Check X."), and the tidied edit is checked again. An edit that fails still gives the cuts that are safe (`accept/cuts.rs`), and the log says why (`dictation.rewrite_fell_back`, mode and reason only).

History keeps the applied style and the rule that chose it (`HistoryEntry::style`); `mode` is then the style's mode. A style set aside because the words went to another app is kept with `app_changed`, beside the selected mode and the app the words went to; one set aside for a password field is not kept, as with styles off.

History also keeps how each rewrite went (`HistoryEntry::rewrite`, set in `rewrite_ended`): the model's text went out whole or in part, no language model was installed, it was turned down (with the reason the log gives), it was too slow, or the model failed; and whether a connected service was asked. It holds none of the words. A mode that rules alone write leaves it out, and so does a dictation cancelled before its rewrite ended. Whenever the rules' text goes out instead, the log gets `dictation.rewrite_fell_back`: `no_model`, `too_slow`, `model_error`, `password_field`, or why the acceptance check said no. An outcome a later version writes loads as absent, so the entry still shows.

`scripts/styles/score.sh` scores a style through the real engine and local model on the frozen sets in `fixtures/styles` (`prompt.tsv`, `casual.tsv`, `professional.tsv`, and the independent review's cases in `review/`): lost terms, changed asks (a question, hedge, person or self-correction the output changed), fluff cut, invented words, fallbacks, and how many outputs the model restructured; `scripts/styles/score_all.sh` scores every set. `fixtures/styles/routing.tsv`, `fixtures/styles/review/routing.tsv` and `fixtures/styles/pages.tsv` (pages, by address and by title, in every family of browser) hold the app contexts the table is tested against (`style.rs` tests), and `inflect-platform/tests/windows_app_styles.rs` drives the table with contexts built the way the Windows app builds them. `inflect --app <bundle id> bench --session` measures a rule's style with the real look (`--app-title` and `--app-address` for a page, `--app-plain-field` while a system password dialog keeps secure input on); `scripts/styles/speed.sh` runs sides in turn against main and records the modes History saw.

## Delivery and cancel

Delivery runs on its own thread. A cancel and the paste claim one atomic flag (`PasteClaim`). If the cancel claims first, nothing is pasted and the session ends as cancelled. If the paste claims first, the cancel is refused and the session ends as delivered with a history entry, because the text is already in the target app. Vocabulary hit counts are written after the text has been handed to delivery.

Words meant for a password field stay in History only. Delivery refuses a field that takes secret text before it claims the paste. The macOS injector checks again at the paste itself (macOS secure input on, or a secure focused element) and answers `DeliveryOutcome::RefusedSecureInput`, which never falls back to the clipboard. Each dictation carries a check of its field (`runtime/field.rs`). The field is looked at when the key goes down, at release beside the transcription, and at a cancel, each time on a thread of its own so nothing waits; a rewrite while the key is held looks first too. The rewrite after release waits for the looks within its own deadline. Once any look, or the check at the paste, found a secret field, the dictation is sensitive for good: the rewrite is skipped and the rules' text is used, and its History entry is marked `sensitive` even when focus moved and the words were pasted into an ordinary field. A cancelled dictation waits up to half a second for its looks before it is saved; a look that has not ended counts as one that found a secret field. With paste at the cursor off, the words go to the clipboard and never into the field, so the field is not looked at: they are copied and rewritten as usual. No log line carries dictated words, and the app's menu shows a sensitive entry only as kept, until its History row is opened.

Every dictation that produced words is saved to History, with a `status`: `delivered`, `not_pasted` (`secure_field` or `delivery_failed`), or `cancelled`. Text that was not pasted is saved right after the error is reported. The observer gets `on_dictation_saved` for these entries instead of `on_dictation_finished`.

A cancel stays instant: the session ends, the bar goes away, and a new dictation can start at once. With History on, the engine hands what the dictation produced to the `inflect-kept` thread (`runtime/kept.rs`):

- Cancelled while recording: the captured audio. The open recognizer stream is aborted on the engine thread at once, as with History off, because the helper serves one stream at a time and the next dictation needs it.
- Cancelled while transcribing: a pass on the whole recording (Whisper's, or a model whose stream had not arrived yet) is interrupted, and its audio comes back unheard. A stream already finishing runs to its end and its transcript is kept; the engine holds the recognizer meanwhile, so a key press opens its stream on a helper thread instead of waiting on the engine thread.
- Cancelled while rewriting: the transcript is kept with the rules clean-up only. The model rewrite is cancelled as before, and no new one starts.
- Cancelled while delivering: the text that would have been pasted is kept.

Audio waits for the recognizer. A pass on it starts only while no dictation runs and a speech model is loaded, in a turn of the recognizer's interrupter. A key press ends the turn, so the pass gives the recognizer back within one decoding step (measured with the real helper on an M4 after a cancelled 30 s recording: Cohere within about 100 ms of the key press and usually within a few, Parakeet within about 200 ms, Whisper up to about 0.95 s because its encoder pass cannot be interrupted; Whisper needs the recognizer only at release, so only a dictation released sooner than that waits, for the difference), and its audio goes back to the front of the queue for when the engine is idle again. At most 8 recordings or 5 minutes of audio wait; past either, the oldest is dropped and the log says so (`history.kept_audio_dropped`, with its length and reason, never its words). The entry names the model that transcribed it. While audio waits, the model is not unloaded for idleness. If no model is loaded the engine loads one once idle. If that load fails, the engine starts one more, and then the audio keeps waiting, within the same bounds, for the next load that succeeds, which a dictation or a model pick starts; the engine does not load a broken model again and again. If no installed model can be found, the audio is dropped and logged (`model_unavailable`). Switching the model while idle interrupts a pass on the audio and loads the newly picked model for it. Unloading or deleting the model (only the CLI and tests unload on request) makes the audio wait for the next load. A pass that fails is tried once more, then its audio is dropped and logged (`transcription_failed`). A helper that has not ended an interrupted pass after 10 s hangs: it is ended, and the dictation that waits for the recognizer gets a new one. Turning History off or clearing it drops everything waiting and interrupts a pass in flight, and nothing it produces is kept. Quit from idle first gives what waits up to 2 s to finish and be saved; meanwhile the engine handles only those messages and starts no model load, and it moves on as soon as nothing is left. Then it drops the rest (`quit`), interrupts a pass, and stops the helper if the pass does not end within 1 s. Cancelled dictations hold up quit for at most 3 s, or 4 s when the helper has to be stopped. A quit during a dictation ends it like a cancel, so its words go to History and are not pasted, but keeps the recognizer's work: a recording ends as on release and its stream is finished, and a transcription under way runs on. It gets up to 10 s (3 s on Windows, which ends the app 5 s after it was asked to quit), and quit moves on as soon as the words are saved. A paste that has begun is waited for and recorded.

A dictation that fails before its words are known goes the same way (`runtime/failure.rs`): the helper times out or dies while it transcribes, the model does not load, or the microphone goes away in the middle of a sentence. Its recording goes to the `inflect-kept` thread, its entry says "Not pasted", and it is never pasted later. The user reads plain words from `copy.rs`; the reason goes to the log. A helper that dies while the key is held does not end the recording: the helper is started again, and the whole recording is transcribed at release.

A cancelled dictation is never pasted and never touches the clipboard. One without words is not saved. With History off nothing is kept and nothing is transcribed.

## Learning from corrections

When a dictation was pasted and the user then corrects a name in it, Onset takes over the spelling (`Settings::learn_from_edits`, on by default). Four parts do it, and only the first knows a platform:

| Part | Where | What it does |
|---|---|---|
| Read the field | `FrontApp::pasted_field` and `PastedField` in `inflect-core/src/ports.rs`; on the Mac `inflect-platform/src/macos/pasted_field.rs` | Reads a range of the field, waits for news from it, and says when the user has left it |
| Follow the insertion | `inflect-text/src/learn/watch.rs` | Finds the pasted words again by themselves and the words around them, and says which change is finished |
| Judge the change | `learn/judge.rs`, `sound.rs`, `ordinary.rs` | Says whether it is another spelling of one name or term |
| Teach | `learn/teach.rs` and `inflect-engine/src/runtime/learning.rs` | Puts the pair into the vocabulary, tells the observer (`on_word_learned`), and takes it out again (`Engine::undo_learned`) |

**When it looks.** `DeliverDone` starts a thread (`inflect-learn`) for the field that has just taken the paste. On the Mac the thread asks the app to tell about changes (`AXObserver`: text, cursor, focus, the app leaving the front) and sleeps until it does. An app that does not tell is looked at once a second, and one that has told before every three seconds in case it misses one. After 60 seconds, or once the user leaves the app, it is over. An app that tells of every move of the cursor is looked at again no sooner than 30 ms after the last look.

**The dictation path waits for none of it.** The next key press sets one atomic value. The thread sees it within 250 ms, looks one last time, and ends. Each read has 150 ms in total, so an app that hangs holds up that thread and nothing else. A correction that comes in while the next dictation runs changes the matcher in memory at once, so that dictation already has the name; the file is written and the user told when the engine is idle again.

**When a change is finished.** The cursor has left the word, or the word stayed the same for 3 seconds, or the field is lost after the word was seen whole. Each change is judged by itself. When more than half of the insertion changed, or its words cannot be found again, nothing is learned.

**What counts.** The rules say no unless the change can only be a spelling. Never: another number, a function word, a calendar word, a short form ("don't"), a plural or another ending, capitals or punctuation alone on an ordinary word, a rewritten sentence, a German text (every noun has a capital there). A name replaces a name only when the two sound alike: the same consonants, the same first and last vowel, the same length of the vowel ("Jake" is not "Jack", "Dennis" is not "Denise"), and not one of the pairs that are two people ("Daniel" and "Danielle", "Kristen" and "Kirsten"). The word lists are English, so in another language only a name with a capital inside a sentence counts: "ses" to "ces" or "esta" to "está" would otherwise change every later one. Two people whose names sound alike cannot be told from two spellings of one; Undo is for that. `teach` then applies the changed vocabulary to the very sentence, and learns nothing unless Onset would now write it as the user did.

**Ordinary words.** "Mark" corrected to "Marc" must not turn "mark the date" into "Marc the date". There were three ways: do not learn it, ask, or replace the word only where the text shows a name. Onset does the last. `VocabEntry::in_names` lists what an entry holds that is an ordinary word too (`data/ordinary_words.txt`), and the matcher replaces it only after "ask", "tell", "met" or a greeting, with a capital in the middle of a sentence, or at its start before what a person does ("Mark said", "Mark is coming", "Mark, can you"). When the corrected sentence itself shows none of that, nothing is learned. Asking was the other candidate. It would put a question on the screen for every such name, and an answer of yes would still need these rules. A language model that is asked for the whole text is told of such an entry only when the text already holds the name. A mistake of the rules leaves the name as the recognizer wrote it, which is what the user had before. Function words ("will", "may") are never learned for a name. A word the user types into Vocabulary by hand is replaced everywhere, as before. `Engine::update_vocab` keeps `in_names`, which the apps do not show.

**Undo.** It takes out what was added and nothing else: the entry when it was new and nobody added to it since, otherwise the one spelling. `vocab.json` keeps how often a pair was undone (`undone`). The same correction made again is learned once more, and after a second Undo never.

**Privacy.** The field is not asked for at all when the setting is off, History saves nothing, the words went to the clipboard, or a password field was part of the dictation. Text that was read is only in the thread's memory. `FieldText` prints its length and never its text, the log has no line about it, and the thread hands over only the pair and the dictated text it stands in. The Mac never reads a field after its app has left the front.

`inflect-text/tests/noticed_corrections.rs` and its table `tests/data/edits.txt` hold the invented edits. `inflect-platform/tests/macos_pasted_field.rs` reads real AppKit fields.

Read by hand in an Electron of our own (Chromium): a textarea, an input, and contenteditable fields with one paragraph, several, and the insertion between others. Chromium leaves the breaks between paragraphs out of the text of a range, and counts them in the length of the field. So the insertion can stand right against the paragraphs around it (`Edges` in `watch.rs`), and the end of the field comes from the text markers. A dictation with line breaks in it, such as a list, is not found again in such a field and teaches nothing there. Safari and other apps on WebKit, and Chrome and Slack themselves, are not measured: reading another process needs the Accessibility permission.

## Apple Swift package

`scripts/build-apple.sh` builds `libinflect_ffi.a` for `aarch64-apple-darwin`, runs UniFFI's Swift bindgen (`uniffi-bindgen-swift`) to emit `InflectCore.swift`, headers, and `module.modulemap`, and packages `InflectCoreFFI.xcframework` into the local Swift package at `apps/macos/InflectCore/`. Generated binaries and bindings stay gitignored.

## Shared settings schema and the Windows window

`crates/inflect-core/src/settings_schema.rs` is the single catalog of user-facing settings (`setting_descriptors()`), their groups, labels, help lines, kinds, defaults, and target platforms, together with typed by-id accessors (`get_setting`, `set_setting`). A unit test serializes `Settings::default()` and fails whenever any leaf field is neither described nor listed in `NON_USER_FACING_SETTINGS` with an explicit reason. `inflect-ffi` exports the catalog and accessors to Swift, `inflect config list/get/set` routes described keys through the same accessors, and `apps/macos/Checks/Behavior.swift` verifies that every macOS-applicable descriptor has a control in the Mac UI.

The window of the Windows app (`apps/windows/src/ui`) runs on a thread of its own. `Model::update` turns what the person does into effects, `view` turns the model into a tree of the parts in `kit.rs`, `node.rs` lays it out and `paint.rs` draws it on a `Canvas`: Direct2D on Windows, a picture on other systems. A page or a sheet is a file: `history.rs`, `modes.rs`, `vocabulary.rs`, `models.rs`, `services.rs` and `settings.rs`.

A change has one of two ways out of the window. What the thread of the tray keeps, which is one setting and the downloads, goes there as a `WindowCommand`, and the new state comes back. Everything else a person writes is an `Edit` (`ui/edit.rs`): a mode, an app style, a word, a service, a model to delete. A worker thread applies it to the engine, and an error comes back to the sheet, which stays open. A key goes to the engine, which puts it in Windows Credential Manager. It is never part of the settings or of a log line. An edit is refused during a dictation.

The Settings page is drawn from the catalog (`settings_menu.rs`), so a setting added there shows up with no Windows code. It lists the descriptors whose `platforms` name Windows, in their `SettingGroup`s, with their help lines, reads each value with `get_setting`, and makes a choice with `set_setting` and `Engine::update_settings`. A setting that would do nothing in the Windows app does not name Windows (today `live_words`: the bar shows no words). `mode` and `speech_model` are not on it: a row of Modes and a row of Models choose them. The controls are disabled during a dictation and keep what they show. The tray menu has no settings but the mode.

- **`SettingKind::Switch`**: a switch.
- **`SettingKind::Choice`**: a segmented control for two short choices, a menu button for more.
- **`SettingKind::PlatformList`**: a menu button with the live list (microphones, installed speech models), under "Default" when `nullable`. What is set stays listed and marked when the list no longer has it. The worker thread of the window reads the lists (`menu_lists.rs`) when the window opens or gets the focus, not the engine, whose thread takes the key press.
- **`SettingKind::Number`**: a menu button with steps chosen by the `unit` (1, 7, 30 and 90 days; 1, 5, 10 and 30 minutes for seconds), the value set now, and `none_label` when `nullable`.
- **`SettingKind::Shortcut`**: a menu button with a few keys. Windows has no way to record one yet.
- **`launch_at_login`**: the switch shows and changes the `HKCU\...\Run` value, which setup writes too, and reads Windows' own switch for it (`sign_in.rs`). `Settings::launch_at_login` is not used on Windows.

### Updates in the Windows app

`apps/windows/src/updater.rs` runs one thread that checks, downloads and starts setup. The window thread reads its state as the menu opens and leaves requests; it never waits for the thread, and neither does quitting. `update_model.rs` decides when a check may start and what the menu says, `update_work.rs` has the network, the files and Win32.

"Restart to update" goes in this order, and any failure leaves Onset running and says why in the menu:

1. Open the downloaded setup program so that nobody can write, replace or delete it, then `verify_staged`.
2. `Engine::stop_if_nothing_waits`: with no dictation in progress, transcribed in the background or unsaved, the shortcut goes off, so none can start.
3. Start setup with `/S` and let go of the file. Setup unpacks, asks Onset to quit, replaces it and starts the new one. An upgrade keeps the sign-in choice.
4. When setup ends and Onset still runs, turn the shortcut back on.

`examples/update-check.rs` is the whole app with a throwaway key and a feed in a folder. Only the `test-updates` feature builds it, and nothing that ships enables that feature.

## iPhone app

In development. Nothing here has run on an iPhone. `docs/PARITY.md` says how far each part is, `apps/ios/DESIGN.md` is the spec and `apps/ios/README.md` says how to build it.

The iPhone app is a second composition of the same rules, not a shell over `inflect-engine`. iOS owns the microphone, speech recognition, text fields and process lifetime, so that part is Swift. What Onset writes, and what it calls things, is the shared Rust.

| Part | Where | What it does |
| --- | --- | --- |
| App `Onset` | `apps/ios/App` | Notes, History, Modes, Vocabulary, Settings, setup, and dictating in the app |
| Keyboard `OnsetKeyboard` | `apps/ios/Keyboard` | The keys and the talk bar, in a process of its own that iOS starts and ends |
| Widgets `OnsetWidgets` | `apps/ios/Widgets` | The Live Activity and the control that starts a dictation |
| Shared Swift | `apps/ios/Shared` | Compiled into all three, and into a Mac test package (`apps/ios/Package.swift`) |
| Text engine | `crates/inflect-mobile` | `TextEngine`, `modes`, `learn_correction`, `setting_labels`, `words` |

**Text engine.** `scripts/build-ios-core.sh` (`make ios-core`) builds `libinflect_mobile.a` for the iPhone, the simulator and the Mac, generates `OnsetText.swift` and packs both into the local Swift package `apps/ios/OnsetText`. The output is ignored by git, so run it again after a change to `inflect-core`, `inflect-text` or `inflect-mobile`.

**A dictation.** `DictationSession` opens an `AudioSource`, feeds a `Recognizer` and ends with the clean text. After the first word nothing that goes wrong drops words: a recognizer or a microphone that fails or hangs ends the dictation with the words heard so far. The recognizer is Apple's on-device one, whose language files iOS downloads and keeps. Onset has no speech model on the iPhone.

**Quiet speech.** Apple's recognizer hears a dictation that is quiet all along, but drops a part that is about 25 dB quieter than the part before it, such as the end of a sentence. So `Leveler` lifts quiet speech to the loudness of the rest before the recognizer gets it. It lifts at most 20 dB over the loudest speech so far, changes nothing while nobody talks, and leaves a room without a voice as it is. The waveform shows the loudness as it was. The price is that a voice in the background which was too quiet before may now be written.

**Stop in the middle of a word.** Of a word that is cut 200 ms short the recognizer often makes nothing. So `DictationSession` keeps the microphone open after Stop while the user is still talking, until a tenth of a second without a voice, and for 300 ms at most (`Parts.tail`). Whoever has stopped talking waits for nothing. In the app the sound that is on its way at Stop comes on top (`Listener.Limits.tail`), as before.

**Where the sound comes from.** iOS refuses a keyboard's own audio input. The keyboard records through a hidden web view, with the Onset app as the fallback: it listens in the background and the keyboard shows its words. The risks are in `apps/ios/README.md`.

**Words in the field.** `LiveField` writes the words while the user talks and swaps them for the clean text at the end. It deletes a character only when the character is visible before the cursor and this dictation wrote it. Otherwise it stops and deletes nothing.

**Shared files.** The app and the keyboard share the App Group folder and its `UserDefaults`. They are two processes that iOS may suspend while they hold a lock, so there is none: History is one file per dictation, written complete or not at all, and only the app writes the vocabulary. This is not the desktop's `history.jsonl`. Without Full Access the keyboard can read the folder and cannot write to it.

**Notes.** Dictate in the app writes a note: `NotePiece` puts the words into it and `Notes` saves it, one versioned JSON file per note in the app's own container, several times a second while the user talks. It uses the same `Listener` as every other dictation, with the purpose `note`, which copies nothing and keeps nothing in History. A dictation is kept in one place: in Notes when Dictate in the app started it, in History when the keyboard, the Action Button or "Try it" did.

**Settings.** The descriptors in `settings_schema.rs` that name `Ios` are the desktop settings that do something on an iPhone. `SettingDescriptor::help_on` gives the line that says "this iPhone" where the desktop's says "this Mac". `IOS_SETTINGS` has the words of the settings only the iPhone has. Their values are not fields of `Settings`, which is the desktop's settings file, so `inflect config` and the desktop apps do not show them. `setting_labels` gives Swift both lists. `scripts/parity.py` fails when one of them is missing from `docs/parity.toml`.

**Checks.** `make check-ios` checks the design tokens, runs the shared Swift tests on the Mac, compiles the app, the keyboard and the widgets for a device and for the simulator without signing, and compares each privacy manifest with the APIs its program links (`scripts/check-ios-privacy.py`). It launches nothing.

## Latency and resource budget

| Metric | Target | Measured | Conditions |
| --- | --- | --- | --- |
| Release to text ready to paste (p50, p95) | At most 250 ms | 1 ms, 2 ms | 10 s utterance, Clean mode, release 0.3 s after the last word |
| Same, release as speech ends | At most 250 ms | 149 ms, 162 ms | One full recognizer pass |
| Same, Professional with the local model | | 2 ms, 88 ms | 24 different utterances of 1 to 23 s, release 0.3 s after the last word. 257 ms median as speech ends, on five 10 s utterances |
| Same, 27 to 46 s dictations | | 1 ms, 2 ms | Five passages, release 0.3 s after the last word. 143 ms, 165 ms as speech ends |
| Same, Parakeet | | 103 ms, 105 ms | 10 s utterances. 98 ms, 144 ms as speech ends. About the same at 46 s |
| Same, Whisper large v3 turbo | | 1.18 s, 1.20 s | 10 s utterances, either release. 2.34 s, 2.38 s for 27 to 46 s |
| Words on screen while speaking, live words on: longest wait, median lag | | 417 to 703 ms, 216 to 391 ms | Cohere, 3 to 4 s of fast speech without a pause, median of 3 rounds. Before previews: 2.3 to 2.9 s, 1.3 to 1.7 s |
| Same, 10 s and 30 s dictations | | 565 and 743 ms, 345 and 344 ms | Before previews: 6.4 and 18 s, 2.3 and 4.9 s. Live words off: 7.2 s and 2.4 s on the 30 s one, against main's 19.4 s and 5.7 s (pause words are kept on screen until the next decode instead of polled) |
| Key down to capture started | | 0.20 ms in every mode | Engine only. Microphone start-up is not included |
| Idle footprint of the app process | At most 60 MB | 13.4 MB | Helpers exited |
| Idle CPU usage | About 0% | 0.0010 s of CPU in 30 s | No active recording, zero polling timers |

Measured on an Apple M4 Mac mini with the default speech model, Cohere Transcribe 2 Nano. `scripts/hillclimb/harness.py` plays recorded speech through the engine at real-time pace and reproduces the first three rows. `--model` runs a suite on another installed model. It reports the time from release to text ready, which is `release_to_insert_ms` minus `deliver_ms`. The wait a person sees depends on the gap between their last word and the release. With a gap of 0.2 s or more the text is ready within 2 ms. With no gap one recognizer pass remains, about 150 ms for 10 s of speech. A longer dictation of several sentences leaves only its last sentence, about 145 ms. A long stretch with no sentence end in it still costs a pass over all of it.

Every completed dictation records `Timings` (`key_down_to_first_sample_ms`, `stt_ms`, `polish_ms`, `deliver_ms`, `release_to_insert_ms`) in `HistoryEntry`. Run `make bench` to produce JSON and Markdown reports under `target/e2e-report/`.
