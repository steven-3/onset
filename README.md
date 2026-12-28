<img src="assets/icon-blood.svg" width="64" height="64" alt="">

# Onset

Onset is a free, open-source dictation app for the Mac menu bar. Hold a shortcut, speak, release, and the text is pasted where the cursor was. Speech recognition and cleanup run on your Mac.

The core of the Mac app is written in [Blood](https://github.com/anomalyco/blood), the one of the Windows app in Rust. The Mac app is a thin SwiftUI and AppKit shell over it. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the design and [apps/macos/SHELL.md](apps/macos/SHELL.md) for the app.

## What works

- Hold-to-talk and hands-free dictation with a recording strip. Esc cancels. Text is pasted at the cursor or copied to the clipboard.
- Local speech models downloaded from Hugging Face and checked against a SHA-256. Cohere Transcribe 2 Nano is the default. Parakeet and Whisper are in the catalog.
- Four built-in modes and custom ones. Casual writes the way people text: fillers out, no full stops or commas between words, and lower case at the start of a sentence. Clean removes fillers, stutters and false starts with rules, and catches more of them when a local language model is installed. Professional corrects grammar and punctuation. Prompt turns a spoken request into what you would have typed to an AI assistant: paragraphs, and a list where you name several things. Rules lay it out at once. Under **Modes** you can let a model on your computer word it, which takes a second longer and is not better on the whole.
- **Auto** is the mode you start with: it picks one for the app you write in. Mail uses Professional, messages and team chat use Casual, and terminals, code editors and AI assistants like T3 Code use Prompt. Personal assistants such as Grok Bot, Gemini and Perplexity get the mode of all other apps, which is Clean at first. Change what it picks, also for all other apps, in **Modes**. Pick any other mode in the menu bar and it counts in every app until you pick Auto again. On Windows this is the switch **Write for the app**.
- Smart formatting, on unless you turn it off in Settings. It works in every mode. A list you speak becomes a numbered list ("one, book the room, two, order lunch", "step one", "bullet"), spoken numbers, dates and times become digits where people type digits, "quote … unquote" or "in quotes" puts quotation marks around the words, and a word followed by its spelling ("Kaitlyn, K A I T L Y N") is written as spelled. File names, web and mail addresses said out loud are written as such ("config dot py"), and in editors, coding assistants and terminals so are paths, options and whole commands ("git checkout dash b feature slash login"). Speech that only talks about these things is left alone. It applies to English.
- A personal vocabulary that fixes names the recognizer mishears. Correct the spelling of a name right after Onset types it, and Onset spells it your way from then on. It says "Learned Kaitlyn", with Undo. "Fix a word" in History does the same for an older dictation.
- History with timings for each dictation.
- An optional language model on your computer for modes you write yourself, or a remote provider you configure. The built-in modes work without one.
- A headless CLI, `inflect`, for transcription, model management and benchmarks.

## Build and run

You need an Apple silicon Mac, macOS 14.4 or newer, [Blood](https://github.com/anomalyco/blood#get-started), the Rust toolchain pinned in `rust-toolchain.toml`, Xcode, XcodeGen, CMake and Python 3.

```sh
make check                       # format, lint, tests
make build                       # CLI and both model helpers, release
apps/macos/build.sh --release    # the app
open apps/macos/.build/Build/Products/Release/Onset.app
```

The app opens setup on first run. It asks for Microphone and Accessibility permission and offers a speech model to download. Without the app:

```sh
target/release/inflect doctor            # checks paths, permissions, mics, models, stores, and latest app log lines
target/release/inflect doctor --json     # diagnostics snapshot as JSON
target/release/inflect models pull cohere-transcribe-2.0-nano
target/release/inflect dictate --wav recording.wav --no-paste
```

### iPhone (in development)

`apps/ios` is a native iPhone app with a keyboard of its own: tap Dictate, talk, and the words appear in the text field you are in. It is not finished, it has never run on an iPhone, and it is not in the App Store. [docs/PARITY.md](docs/PARITY.md) says how far each part is.

You need a Mac with Xcode 27 or newer, XcodeGen and [Blood](https://github.com/anomalyco/blood#get-started):

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
make check-ios                                  # tests on the Mac, then compiles the app unsigned
make ios-core                                   # only the text engine, after changing it
(cd apps/ios && xcodegen generate) && open apps/ios/Onset.xcodeproj
```

[apps/ios/README.md](apps/ios/README.md) says how to put it on your own iPhone, how the keyboard records, and why it asks for Full Access.

## Where your data lives

Everything is under `~/Library/Application Support/Onset`: `settings.json`, `vocab.json`, `history.jsonl`, the `models` folder, and `logs/inflect.log`. The resident menu bar app writes `logs/inflect.log` (mode `0600` in a `0700` folder) and rotates it; the CLI never opens it for writing and reads it read-only in `inflect doctor`. Set `INFLECT_HOME` to use another folder and `INFLECT_MODELS_DIR` to share models between folders. API keys for remote providers are stored in the macOS Keychain, never in these files.

When you test or benchmark with clipboard-only delivery (`--no-paste`), set `INFLECT_PASTEBOARD` to any name and the text goes to a private pasteboard of that name instead of your clipboard. The test suite and the benchmark harness already do this.

History holds the text of your dictations until you delete it or the retention setting removes it.

## What Onset reads in other apps

The name of the app in front, the title of its window and in a browser the site of the page, to choose a style for it, the names of the other apps that run, to spell them, and text:

- While you dictate, the character or two before the cursor, to know whether a space is needed, and whether the field is a password field. While macOS keeps typing private, Onset also asks macOS which app has the keyboard, and if it gets no answer, whether a password window of macOS is open.
- When you hold the key, what is visible in the window you dictate into, and up to 600 characters before the cursor and 200 after it. Names, files and versions in it are then spelled as they are there, and your words go on from the text that is there. That text is gone when the dictation is over. **Use names from your screen** in **Settings > General** turns it off.
- For up to three minutes after it types your words, those words and up to about 100 characters on either side, to see whether you correct the spelling of a name. It looks again when you come back to the app in that time, and it does the same for your last three dictations before that one.

[PRIVACY.md](PRIVACY.md) says it all in one place, with the windows that are never read.

What it reads stays in memory. It is never written to a file, to History or to the log, and never sent anywhere. All that is kept is the pair it learned, such as "Katelyn" and "Kaitlyn", in `vocab.json`, as a word in your Vocabulary. After Undo that pair stays in the same file, so that Onset does not learn it over and over.

A password field is never read. After a dictation Onset does not look at the field at all when **Learn from your corrections** is off in **Settings > General**, or when dictations are not saved (**Settings > Privacy**).

## What leaves your Mac

Audio is never written to disk and never sent anywhere.

The network is used in six cases:

- Searching for or downloading a model talks to Hugging Face when you ask.
- A mode that you point at a remote language-model provider sends the transcript text of each dictation in that mode to that provider, with spellings from your Vocabulary, learned ones included.
- **Settings > General > Fix slips with a service**, off until you pick one, sends the text of a dictation in which you seem to take something back to that service after you let go of the key, also where an app picked the style. The service applies what you corrected out loud ("no wait, I meant Wednesday"). Password fields, the mode Raw and languages other than English send nothing.
- **Settings > Helper > Answer questions** (Mac), off until you pick a service, sends a question you ask with **Talk to Onset** to that service, with the time. Only when the question is about your day, the titles and times of your events and reminders for the next two weeks and the titles of waiting threads go along. With **See the window in front** on (off until you allow it), a question about your screen also sends the text of that window. ChatGPT, OpenAI, Claude, Grok and OpenRouter may search the web for the answer, with your account there. With your own key for Parallel under **Buddy > Web search**, any service can: Parallel then gets a few search words. Questions about your day are never searched for. A tool you connect under **Buddy > Tools**, by the address of an MCP server or a command, gets the words that your service writes for it, and its answer goes to that service.
- Asked for the weather, **Blood Buddy** (Mac) gets it from [Open-Meteo](https://open-meteo.com/) ([CC BY 4.0](https://open-meteo.com/en/licence)), which receives the name of the place and nothing else. Onset does not use Location Services. Asked for a picture, he gets it from Wikipedia, which receives the subject and nothing else. Asked for places, he gets them from the maps of Apple, which receive what you look for and where. Asked what you dictated before, he looks in History on your Mac, and nothing of it is sent. He also tells the battery and the free storage, changes the volume, and plays, pauses and skips in Music and Spotify, for which macOS asks you once.
- **Settings > Helper > T3 Code** (Mac), off until you connect one, keeps a connection to the address you entered and reads which of your threads wait, finished or failed. It sends nothing you say, and your browser signs you in ([docs/HELPER.md](docs/HELPER.md)).
- Release builds check GitHub Releases for updates when **Check automatically** is on (see [Updates](#updates)). Development builds never check automatically.

The network has no other part in **Settings > Helper > Calendar and reminders** (Mac), off until you turn it on. Onset then reads the calendars and reminders of this Mac to tell you shortly before something starts ([docs/HELPER.md](docs/HELPER.md#the-calendar-and-the-reminders)).

## Updates

Onset ships on two channels: **Stable** (tested releases) and **Nightly** (frequent builds with new features first, which may contain bugs). Choose your channel or trigger a manual check in **Settings > General > Updates**.

When **Check automatically** is on, a release build checks once shortly after launch and then every 30 minutes on Nightly and once a day on Stable by making a plain HTTPS GET request to GitHub Releases for the channel's signed manifest (`onset-stable.json` or `onset-nightly.json`) and detached Ed25519 signature (`.sig`), sending only `User-Agent: Onset/<version>` and no identifying machine or user data. Checks never run during a dictation. When a newer verified build is downloaded, Onset shows **Update ready** at the top of the popover with an **Update** button, and in Settings with **Restart to update**. It never restarts by itself. A click during a dictation waits for its end. Each step, and the reason when one fails, is shown in both places and written to `logs/inflect.log`. A copy that another identity signed than the new version cannot update itself. Onset says so and opens the Releases page, where you download the new version once by hand.

To turn automatic update checks off, switch off **Check automatically** in **Settings > General > Updates** or run `inflect config set updates.auto_check false`. See [docs/RELEASING.md](docs/RELEASING.md) for how releases are built, signed, and verified.

## Speed

Measured on an Apple M4 Mac mini with the default speech model, from recorded speech played at speaking pace. The number is the time from key release to text ready to paste, median and 95th percentile. It leaves out the paste itself, which takes 1 to 5 ms.

| Dictation | Release 0.3 s after the last word | Release as the last word ends |
| --- | --- | --- |
| 10 s, Clean | 2 ms, 2 ms | 150 ms, 167 ms |
| 27 to 46 s, Clean | 1 ms, 2 ms | 143 ms, 165 ms |
| 1 to 23 s, Professional with the local model | 2 ms, 88 ms, slowest 353 ms | 257 ms median on 10 s sentences |

The left column is from 10, 5 and 24 dictations. The right column is from 10, 5 and 5. Before the performance work the left column read 156 ms, 464 ms and 456 ms.

The speech helper starts recognizing as soon as you go quiet, and with a local model the rewrite starts then too. A release that follows a short pause finds the text ready. A release with no pause waits for one recognition pass over the last sentence, and in Professional mode for the rewrite after it. A long dictation keeps its finished sentences as you speak, so its commas and hyphens can differ slightly from a single pass over the whole recording.

The other catalog models were not made faster. Parakeet takes about 0.1 s after release whatever the pause or length. Whisper large v3 turbo takes about 1.2 s for anything up to 30 seconds and about 2.4 s up to 46 seconds.

`scripts/hillclimb/harness.py` reproduces these numbers from recorded speech.

## Not verified

The machine these numbers come from has no microphone, and its build shell has no Accessibility or Input Monitoring permission. A live microphone, the global shortcut and paste into another app were exercised only through recorded audio files and the clipboard. Only macOS on Apple silicon is built and tested.

## License

MIT. See [LICENSE](LICENSE).

The models are not part of Onset. Each one is a separate download from its makers' page on Hugging Face, with a license of its own that `crates/inflect-models/data/catalog.json` names:

| Model | License |
| --- | --- |
| Cohere Transcribe 2 and 2 Nano, Qwen2.5 1.5B, Qwen3.5 4B | Apache 2.0 |
| Parakeet Unified English | NVIDIA Open Model License |
| Whisper large-v3-turbo | MIT |
| Nemotron 3 Diarization, for "Write only my voice" | OpenMDW 1.1 |
| OpenWhispr Text Edit 0.8B | AGPL-3.0 |

Onset shows the AGPL-3.0 before it downloads that last one. None of OpenWhispr's code is in this repository, only the format of a request that its model page describes.

The text and swipes that Onset's word lists and small networks were made from are credited in [THIRD_PARTY.md](apps/ios/THIRD_PARTY.md), for all platforms.
