# Onset in Blood

All of Onset moves from Rust to [Blood](https://github.com/anomalyco/blood), decided on 2026-12-27, to make the app smaller and use less memory. The end state has no Rust in it. The Swift interface and the C++ model runtimes (transcribe.cpp, llama.cpp) stay.

## What has to get better

Measured on Nightly 0.1.0-nightly.20261226. A step that makes one of these worse says so in its commit.

| | Now | Where it comes from |
|---|---|---|
| Main program | 22.4 MB | at least 7.3 MB of code from Rust, of it about 2.2 MB network encryption (`rustls`, `aws-lc`, `ring`, `ureq`) that macOS has built in. 3 MB of symbol names that `strip -x` removes |
| Speech helper | 10.0 MB | mostly C++ and Metal programs |
| Language helper | 9.6 MB | the same `ggml` a second time |
| Download | 15.2 MB | |
| App, idle | 13.4 MB of memory | |
| Speech helper, at its peak | about 260 MB of memory | mostly the model. The language does not change that, how the runtime is used does |

The same small JSON program is 253 KB in Blood and 425 KB in Rust, with the same memory (1.2 MB).

## How a module moves

1. Port it to `blood/`, with the same input and output. Read `blood/AGENTS.md` first.
2. Compare it with the Rust source through `make blood`, on every text in the Rust tests and fixtures and on changed copies of them. No difference is allowed. A fault found in the Rust is fixed there first, in its own commit.
3. Measure it. Slower is fine where nobody waits for it, not between key release and text.
4. Nothing in Blood is linked into the app halfway. Whole programs change over, one at a time: the command line tool, the iPhone library, the two helpers, the Mac app, Windows. The Rust for a program goes in the same change.

## Order

| Step | What | Rust source lines | Proves or needs |
|---|---|---|---|
| 0 | A small Mac program: shortcut, microphone, reading the focused field, paste, Keychain, a helper over pipes, HTTPS through the system, called from Swift | | That Blood can do every risky part |
| 1 | `core` | 14,000 | The way of comparing |
| 2 | `text`, many agents side by side | 50,000 | step 1 |
| 3 | `mobile`: the iPhone library changes over | 500 | steps 1 and 2 |
| 4 | `audio`, `llm`, `models`, `update` | 17,000 | step 0 |
| 5 | The helpers change over, with one `ggml` for both | 6,000 | C calls to both runtimes |
| 6 | `platform` for the Mac, `engine`, `cli` | 34,000 with the Windows part | steps 1 to 4 |
| 7 | `ffi`: the Mac app changes over | 3,000 | everything above |
| 8 | The Windows app and its part of `platform` | 29,000 for the app | a Windows build of Blood that has run on a real PC |

## Limits of Blood 0.0.25

- It is pre-alpha, and any version may break the code. `blood/package.blood` pins the version.
- Its authors say the ownership checker still accepts some unsafe programs.
- Its TLS and cryptography are unaudited. Onset uses the system's for downloads, updates and services, which is also smaller.
- It builds for macOS 14.4 at the lowest, with `MACOSX_DEPLOYMENT_TARGET=14.4`; without that, for 15. Onset with the Rust engine runs on 14.0, so step 7 ends 14.0 to 14.3.
- Windows is experimental and has no static libraries. Windows releases stay on Rust until step 8.

## What the Mac proof showed

Step 0, measured on 2026-12-27 on an M4 with macOS 27.2. Nothing stops the port on the Mac. The code is in `blood/os`, `blood/audio`, `blood/net` and `blood/ffi`, and `blood/proof/run.sh rust` builds, runs and measures it beside the same programs from the Rust crates.

| | | |
|---|---|---|
| Swift calls Blood and is called back | works, with a detour | A package that names a framework cannot become a static library, so `onset` names none and the app links them |
| Engine thread with a deadline, quit that joins all | works | 0 turns of the engine and 1 wakeup of the process in 60 s, which is the measuring itself |
| Microphone | works with a generated tone | The real-time callback asks for no memory. **No real microphone was heard**: this Mac has none |
| Shortcut, focused field, paste | works as far as it could be tried | See "Not proven" |
| Keychain | works | |
| Helper over pipes | works | One that hangs is killed, one that dies is noticed, and one whose parent is killed ends, at its next read |
| HTTPS, streamed events, deadline, open connection | works, with a detour | URLSession wants an Objective-C object, so `http.blood` makes its class at run time |
| Ed25519 by the system | works, with a detour | Apple documents it for Swift only. The C functions take it by names that are in no header. If one goes, every signature is refused. The safe way is CryptoKit, called back in Swift |
| llama.cpp | works | A Blood helper linked the libraries that Cargo builds and listed the M4 as a device. The real helpers are in step 5 |

### Smaller, but not lighter

| | Blood | Rust |
|---|---|---|
| Swift app with all parts above, stripped | 0.74 MB, 0.54 with `--opt z` | 4.55 MB |
| Program that asks over HTTPS | 0.50 MB | 3.54 MB |
| That Swift app, idle | 1.7 MB of memory, 3 threads | 1.8 MB, 3 threads |
| Memory that one HTTPS request adds | 3.6 MB | 2.0 MB |
| Question from Swift and its answer, as JSON | 24 µs, 50 to 56 while other work ran | 22 µs, 42 to 69 |

- The Rust crates do more than the Blood parts so far, such as choosing a microphone by name and reading Chromium pages. The gap gets smaller, but most of it is network encryption, which Blood leaves to the system.
- **Idle memory does not come from the language.** URLSession takes more than `ureq` does. Network.framework took about 1 MB less in a small C program, but would need an HTTP reader of our own.
- The runtime costs 34 KB in a library that only computes. Threads, channels and JSON bring about 400 KB, most of it once. `--opt z` is the way to lower it. `--opt 3` changes nothing, and `--lto full` ignores `--rt-prefix` (`blood/compiler-bugs/`).
- The static library installs no signal handler in the app.
- `blood build <namespace>` exports only what that namespace exports. The iPhone library is therefore built from `onset.mobile`.

### How Swift and Blood talk

`blood/ffi/host.blood` has the Blood side and `blood/proof/swift/Core.swift` the Swift side. Numbers and texts cross as they are. Everything with fields crosses as JSON: `std.Json` writes it from the Blood type and `Codable` reads it, so an optional list of structs needs no code of its own. An answer goes to a function that Swift passes in, so nobody frees the other's memory. The ten callbacks become three: level, event, and ended. Blood has a generator for Swift, but it takes no callbacks and returns no lists.

A trap ends the call and not the app. The call returns 0 and Swift reads the reason, such as `bounds_check in onset.proof.engine.trap at proof/engine.blood:309: index 7 out of bounds for len 3`. What the call held is lost. A trap in the engine thread reaches the app through `ended`, and that engine does nothing any more. This holds only for functions marked `@export` or `@c_fn`: a trap in a plain function that C calls ends the app.

### Not proven

This Mac was locked, has no microphone, and gave the process no permission for keys or Accessibility.

- Sound from a real microphone, one that is unplugged, and Bluetooth.
- A live event tap, holding a key back from the app in front, and Cmd-V arriving there. The callback was tested with made-up events, see "Shortcut, paste and fields".
- Reading a text field. `app field` does it on its own window and needs an unlocked screen, but no permission. The time limit on an app that hangs needs the permission too.

### What Windows would need

On paper, from Blood's `windows-bootstrap.md` and our sources.

- No static library is needed: the Windows app is one program, and Blood builds programs there.
- A PC with Visual Studio Build Tools, the Windows SDK and Clang 16. Blood links for MSVC, and our releases are cross-built with MinGW, so llama.cpp and transcribe.cpp have to be built again. From the Mac, Blood compiled a small program for Windows and stopped only at the missing `lld-link`.
- `BLOOD_CPU=x86-64`, or PCs without AVX2 cannot start it.
- The interface is the large part. Its 37,000 lines with `platform` use Direct2D, DirectWrite, UI Automation and AccessKit through COM. Blood calls COM only through raw function addresses, or through C files as its own `pkg/ui` does, which our rule against C forbids. Either write COM bindings, or build on `pkg/ui`, which has windows that take no focus, text and accessibility on Windows but its own look.
- HTTPS through WinHTTP, and Ed25519 from somewhere. We know of no documented Windows function for it, and Blood's own is unaudited. Check this first.
- Blood calls Windows experimental, and its tests of windows and of C calls have not run since the compiler's store was rewritten. Run a small program with a tray icon, the keyboard hook and one Direct2D window on a real PC before step 8.

`blood/helper` is the first program for Onset that exists in Blood only. It follows T3 Code over HTTPS and is described in [HELPER.md](HELPER.md).

## Step 2, who ports what

`text` calls itself in circles, so what nearly everything calls was ported first, and every other call across a module border has its signature (see "Texts between functions" in `blood/AGENTS.md`). Four parts can go side by side now. Nobody writes in a file of another part. Lines are those of the Rust without its tests, less what is ported.

| Part | Files under `crates/inflect-text/src` | Lines | Order |
|---|---|---|---|
| A | `smart` | 9,200 | `numbers` with `counts`, `runs`, `halves` → `lists`, `commands`, `spelling` → `code` (`tables`, `signs`, `command`) → `names`, `sound_alikes` → `mod` |
| B | `fillers` | 12,500 | the tokens in `fillers.rs` → `like`, `restarts`, `commas` with `joins_with_a_comma`, the three `drops_…` → `marks`, `asides`, `repeats` → `second_try` → `taken_back` → `from_speech` |
| C | `accept`, `request` | 11,700 | `accept/prompt`, `own_words`, `mail` → `request/words`, `points`, `lines`, `layout`, `ask` → `accept/cuts`, `tidy`, `dictation`, `mod` → `request/check`, `mod` |
| D | `known_names`, `vocab_support`, `vocab`, `nearby`, the rest of `learn`, `false_starts`, `format`, `casual` | 8,900 | `known_names` → `false_starts` → `vocab_support`, `vocab` → `learn` → `nearby` → `format`, `casual` |

Who waits for whom:

- A waits for D only with `names`, `sound_alikes/software` and `repair`, which ask `known_names`. That is why both have it where it is in their order.
- B waits for nobody.
- C waits for B and D with `accept/cuts`, `tidy`, `dictation`, `mod` and a part of `prompt`: they call `remove_fillers`, `drops_…`, `joins_with_a_comma` and `without_what_was_taken_back`, and the two functions of `false_starts`.
- D waits for A with `learn/said_again`, which reads `spelled_words`.
- Join often: a part that is green goes to the shared branch when others wait for it, not at the end.

After them came what stands on all four, 3,700 lines: `letter`, `own_name`, `run_ons`, `said_words`, `prompts`, `pieces`, `meant`, `pipeline`. With that, step 2 is done: `blood/text` has everything that `crates/inflect-text` gives to others, and nothing in it is a placeholder. Only the list of false starts (`detect_false_start_candidates`) stays private, because nobody outside asks for it.

### A whole dictation

By the rules, on 10,807 texts from the tests and fixtures in each mode, without words of the user. The last two rows are made-up dictations.

| | Rust | Blood |
|---|---|---|
| Clean | 29.2 µs | 22.6 µs |
| Professional | 32.2 µs | 24.4 µs |
| Casual | 28.0 µs | 21.9 µs |
| Prompt | 83.8 µs | 32.4 µs |
| A mode of the user's | 25.0 µs | 18.5 µs |
| Raw | 0.10 µs | 0.07 µs |
| Any mode, with words of the user and of the window | 263 µs | 205 µs |
| The whole way through the engine: window, own name, letter, a model's answers | 435 µs | 237 µs |

A single module that is slower than the Rust does not make a dictation slower, so none was worked on. One slow spot was in both languages: `accept/cuts` looked for a start of any length that the speaker dropped, so 2,720 words that a service left out took 9 s. A start is now at most 30 words long.

## Step 3, the iPhone library

`blood/mobile` is in the iPhone app and its keyboard. `mobile.blood` is the port of `crates/inflect-mobile`, `exports.blood` hands it to Swift, and `apps/ios/OnsetText/Blood/OnsetText.swift` gives the app the same names and shapes as the bindings of UniFFI, so nothing else in the app changed. It has run in the simulator. **It has not run on an iPhone**, only been compiled for one.

**Back to Rust:** `ONSET_TEXT_ENGINE=rust make ios-core`, and build the app again. `make check-ios` and `scripts/ios-testflight.sh` read the same variable. `crates/inflect-mobile` goes when real iPhones have run the Blood one.

| | Rust | Blood |
|---|---|---|
| The library file for an iPhone | 40.5 MB | 5.2 MB |
| The app's program, stripped | 6.71 MB | 5.89 MB |
| The keyboard's program, stripped | 6.17 MB | 5.32 MB |
| The widgets' program, which has no text engine | 0.44 MB | 0.44 MB |
| Memory of the keyboard while the tap tests type, in the simulator: middle, highest | 47, 58 MB | 46, 56 MB |
| Memory of the app in the same run, highest | 46 MB | 45 MB |
| Memory for the first engine and text, on the Mac | 0.09 MB | 0.18 MB |
| Memory after 12,326 texts, on the Mac | 8.4 MB | 7.2 MB |
| From nothing to the first clean text, on the Mac | 0.24 ms | 0.8 ms |
| A dictation: middle, 99 of 100, slowest | 21, 458, 26,040 µs | 28, 517, 24,586 µs |
| An engine with 200 words of the user, built when they change | 0.17 ms | 1.04 ms |

The memory of the keyboard is that of a debug build and a simulator, sampled once a second. It says that the two are alike, not how close an iPhone comes to its limit: nearly all of it is the keyboard itself. The extra time at the start is JSON.

- The library is built with `--opt z`. The usual build is 640 KB larger and a third faster, which nobody notices at 0.03 ms.
- The build for the iPhone uses no instruction that an A12 lacks (the oldest iPads with iOS 26), looked up in the machine code.
- The Rust opened no file and held no lock, and neither does this. What the app and the keyboard share is written by Swift, as before.

### When a call traps

Rust ended the app or the keyboard when it panicked. A trap in Blood ends the call, and the Swift side answers for it:

| Call | Answer after a trap |
|---|---|
| `clean` | the text as it was heard, which is then inserted, copied and saved as ever |
| `rewriteRequest`, `acceptRewrite` | none, so the text by the rules stays |
| `learnCorrection`, `hints` | nothing |
| building a `TextEngine` | once more without the user's words, so that the rules still work. If that fails too, every text stays as heard |
| `words`, `modes`, `settingLabels` | empty. They take nothing in, so a fault there shows in every test |

- `BrokenEngineTests` in `apps/ios/Tests` and in `AppTests` let real calls trap, through the keyboard's bar and field and through the app's talk screen. A debug build of the Swift side does it for a text with a certain mark in it.
- The place of the trap goes to the system log. It names code and numbers, never a text.
- A trap inside an engine leaves the engine usable, but it is never freed: about 0.1 MB with 200 words of the user. 2,000 traps in one engine left 0.24 MB.
- A stack that runs over is a crash and not a trap. The deepest call took 14 KB of stack, of 1 MB, over 12,000 texts.

## Step 5, the two helpers

`blood/worker` is the speech helper and the language helper on the Mac, as one program. Called `inflect-stt-worker` it writes down speech, called `inflect-llm-worker` it answers with a language model. `blood/stt` and `blood/llm` have the rules and the app's side, `blood/workers` starts and ends a helper. The C++ stays in transcribe.cpp and llama.cpp.

`make helpers` builds them into `target/helpers`, with `cmake`, and checks them with broken input. From nothing that takes 41 s on an M4. The Mac app with the Blood engine has them (step 7); the one with the Rust engine takes them when `INFLECT_STT_WORKER` and `INFLECT_LLM_WORKER` name them.

### One ggml

Both runtimes run on one `ggml`, the 1.1.0 that transcribe.cpp 0.6.0 brings, and its Metal part has a change of ours (see "Metal, already compiled"). llama.cpp comes from the same crate as in the Rust helper and leaves its own `ggml` out when a project around it has one, so `blood/runtimes/CMakeLists.txt` is all it takes. `scripts/build-runtimes.sh` builds it.

- **An update of either runtime can break this.** llama.cpp is written for the `ggml` it brings. If it asks for something newer, the build fails or an operation changes. After an update run `check.py speech` and `check.py language` (below) with a model of each family.
- Speech uses the same `ggml` as before. For the language model it is another version, and its numbers differ in the last digits for Qwen3.5: by 0.011 at most, before a word is chosen. At the temperatures the app uses (0 and 0.2) all answers were the same. At 1.2, 2 of 12 were not.

### Against the Rust

Measured on an M4 with 16 GB, the same recordings and requests to both. Every text was the same.

| | Rust | Blood |
|---|---|---|
| Both helpers on disk | 19.7 MB (10.1 and 9.6) | 12.8 MB, one file with two names |
| Compressed for the download, both together | 5.8 MB | 4.2 MB |
| Speech, Cohere Nano Q4, memory idle and at its peak | 94 to 95, 198 to 203 MB | 94 to 95, 204 to 207 MB |
| Speech, Parakeet Q4, the same | 155 to 157, 184 to 191 MB | 152 to 153, 183 to 191 MB |
| Language, Qwen3 1.7B Q4, the same | 355 to 357, 383 to 386 MB | 359 to 363, 386 to 390 MB |
| Language, Qwen2.5 0.5B Q4, the same | 153, 175 MB | 161, 182 MB |
| Cohere: first word on screen, and a recording without a preview | 401 to 410, 71 to 81 ms | 400, 63 to 64 ms |
| Cohere: from release to the text, middle | 0.2 to 34 ms | 0.2 ms |
| Parakeet: the same three | 1,148, 93, 83 ms | 1,131 to 1,150, 70 to 78, 74 to 78 ms |
| Qwen3 1.7B: first word, whole answer | 73 to 77, 144 to 181 ms | 73 to 75, 146 to 158 ms |

A range is the middle of a run, in both orders, on a Mac that other work kept busy. Differences of a few milliseconds or megabytes say nothing. One run of the Rust with Parakeet right after it was first started is left out of the times.

The model decides nearly all of the memory and the time, so both languages are alike there. What gets smaller is the download. The numbers above are from before "Metal, already compiled", which takes about 35 MB off each helper in Blood.

### Metal, already compiled

ggml brings its Metal programs as text, 5.7 MB of it, and macOS compiled all 37 at the first start. `scripts/metal-pack.py` now compiles them when the runtimes are built, and `ggml-metal-device.m` loads the result (`GGML_METAL_PACKED`, in `vendor/transcribe-cpp-sys.patch`). The Rust helpers still carry the text.

| M4, Cohere Nano Q4, from the start of the helper to its first text | Text | Compiled |
|---|---|---|
| Metal programs this Mac has never seen | 5.1 and 5.3 s | 1.0, 1.2 and 1.8 s |
| Another helper at the same place, as after an update | 0.27 to 0.35 s | 0.20 to 0.43 s |
| A second start | 0.16 to 0.33 s | 0.15 to 0.48 s |
| Memory after a text, Cohere Nano Q4 | 122 to 128 MB | 85 to 89 MB |
| Memory after an answer, Qwen2.5 1.5B Q4 | 212 to 214 MB | 177 to 178 MB |

- **The 5 s did not come after every update.** macOS keeps what it compiled by its text, also when the program around it is another. But it lost it at times: 5 of about 30 starts of a known program at a new place compiled everything again, and we did not find out why. Now there is no text to compile. What is left of a first start is macOS turning the kernels that a model asks for into code for this chip.
- The memory was the 37 compiled libraries, which stayed in the process.
- **331 of 958 kernels are in the program.** Left out is what no file in the catalog has: a compressed attention cache, mixtures of experts, bf16 weights, quantizations below q4_K and rare ones, and heads of another size than 64, 128 or 256. All variants that ggml chooses for other chips stay. How we know: the tensor types were read from the files of all models in the catalog, and a trace of twelve models here (Cohere, Parakeet with the speaker model, Whisper, Qwen2.5, Qwen3, Qwen3.5, Granite and its hybrid) asked for 101 kernels, none of them missing.
- **Any other kernel still works.** The text of all kernels is in the program too, 97 KB compressed. When one is asked for that is not there, or the compiled library does not load, all are compiled as before: 5 s once, and 50 MB. Checked with a damaged library and with a kernel taken out, on the ordinary way and on that of an M5, which `GGML_METAL_TENSOR_ENABLE=1` turns on here: the same text each time.
- To see whether a model uses the text, look at `idle_mb` and `used_mb` of `blood/worker/check.py`: it takes 50 MB more.
- Building needs Apple's compiler for Metal: `xcodebuild -downloadComponent MetalToolchain`, 0.8 GB. With an SDK older than macOS 26 the kernels for an M5 are left out, and an M5 then compiles the text.

Every text was the same, and so was the time: with both helpers loaded and asked in turn, the new one took 0.99 to 1.04 times as long, and the old one against itself 1.01. The compiled library is for macOS 14.0 and Metal 3.1. **It has not run on macOS 14 or 15, nor on another chip than this M4.**

### Smaller helper

transcribe.cpp and llama.cpp are built with `-Os`, and ggml, which does the counting, with `-O3`. That takes the helper from 11.00 to 10.36 MB, and from 4.2 to 3.9 MB compressed. Asked in turn with the helper before it, it took 0.998 (Cohere), 1.004 (Parakeet) and 1.000 times (Qwen2.5 1.5B) as long, with the same texts.

Not done:

- The Blood part with `--opt z`: 0.26 MB less, 0.1 MB compressed. From release to text it was 3 and 4 % slower in two runs, which is close to noise, but it is the wrong place to save.
- Speech models that the catalog does not offer: transcribe.cpp knows 25 families, and people can add any of them from Hugging Face.
- `strip -x` finds nothing in the helper: Blood has already left the names out.

### Memory that is given back

After some long recordings, most of what the speech helper held was memory that it had freed: macOS keeps large pieces for the next use, about 100 MB of them (`Malloc Large (empty)` in `vmmap`), in Rust too. `malloc_zone_pressure_relief` does nothing about it on macOS 27, and only the variable `MallocLargeCache=0` does, which malloc reads when a program starts. `onset_worker.c.give_back_memory` sets it and has the helper start once more in its place, the same process with the same pipes, which takes 3 ms.

| M4, both changes together | Before | Now |
|---|---|---|
| Speech, Cohere Nano Q4, after 54 recordings, and the most | 285, 328 MB | 82, 158 MB |
| Language, Qwen2.5 1.5B Q4, after 16 answers | 214 MB | 161 MB |
| Time of a recording, of an answer, asked in turn | 1 | 1.009, 1.001 |
| Release to text with the speaker model | 1 | 0.997 |

The variable is in no documentation of Apple's, but malloc has had it for many versions. A macOS that drops it does as before.

With both helpers changed and the same engine in Blood, 288 recordings of people: every text the same, and the most that all three processes took went from 543 to 347 MB (app 64 and 63, speech 254 and 120, rewriting 225 and 164). 18 of them at speaking pace: 68 and 62 ms from release to text in the middle, 416 and 276 MB.

**What is left of the engine's own memory.** At rest it takes 1.7 to 1.8 MB, the Rust 0.8 to 0.9. The heap has nine pieces of 1 MB in it, one for each thread: Blood's runtime gives every thread a region of its own, of which a few pages are used. With the stacks of five more threads than in Rust that is the difference, and fewer threads would be another engine. After 80 dictations it was 8 to 9 MB against 5.5 to 6, and 5 against 4.3 with `MallocLargeCache=0`, with the same time to the paste. The app would get that from `LSEnvironment` in its `Info.plist`. It is not done, because nobody has tried it with the real app.

Texts compared: Cohere Nano, Parakeet and Whisper Turbo on the recordings in `fixtures`, whole and with a preview, and Cohere with the speaker model on two voices of the Mac. Qwen3 1.7B, Qwen3.5 0.8B, Qwen2.5 0.5B, Granite 4.0 350M and Granite 4.0 H 1B with 12 requests each.

### Rust and Blood together

The frames on the pipes are the same, so either side can be the other language.

| App | Helper | Checked with |
|---|---|---|
| Rust | Blood | `inflect transcribe` and `dictate`, the eight tests of `live_preview.rs` with a helper process, `the_helper_leaves_cleanly…` of `own_voice.rs`, the five tests of `worker_cancel.rs` |
| Blood | Rust | `check.py app`, speech and language |
| Blood | Blood | the same |

### When something goes wrong

| | |
|---|---|
| The helper dies, also from too little memory | The dictation gets an error, and the next one starts a new helper |
| The helper hangs | It is killed when its time is over |
| A frame that is too long, empty, cut off, unknown or no JSON | The helper says so and ends. The app takes it as a helper that died |
| The app is killed | Both helpers end |
| A stop while a model works | It stops at the next step, and the helper stays |

`blood/stt/proxy_tests.blood` and `blood/llm/local_tests.blood` show this with a made-up helper, `blood/workers/fake.py`, and `check.py` with the real one. Too little memory was not provoked: a helper that macOS kills looks to the app like any other that died.

### Different on purpose

- The Rust can also run a speech model inside the app, for its tests. Here there is only the helper.
- Threads get no layers with state, so what loads beside the recognizer finds it through a number (`onset.os.context`).
- A `std.sync.Channel` closes for good once its last `Sink` is gone, also between two sends. Whoever waits for later answers keeps one.
- A program that writes to a pipe calls `std.sys.Process.ignore_sigpipe()` first. Rust does that by itself, and without it a helper dies when the app stops reading.
- `ports.SttEngine.warm_up` has no default, as an operation cannot have one. Every layer says what it does.

### Checking it

```sh
make helpers                                                       # needs no model
python3 blood/worker/check.py speech MODEL OLD NEW fixtures/*.wav  # texts, speed, memory
python3 blood/worker/check.py language MODEL OLD NEW
python3 blood/worker/check.py app target/helpers/ask stt MODEL OLD NEW fixtures/*.wav
```

`OLD` and `NEW` are two helpers, such as `target/release/inflect-stt-worker` and `target/helpers/inflect-stt-worker`. A run loads a model on the graphics chip, so only one at a time.

Not checked: a real microphone, macOS 14, other Macs than this M4, a Mac that runs out of memory, and Windows, which waits for step 8.

## Step 6, the engine

`blood/engine/runtime` is the actor that runs a dictation from the key press to the paste. One thread decides, as in Rust, and the same threads beside it wait for the microphone, the models, the app in front and the disk, with the same time limits. `Engine.open` in `front.blood` starts it, and every call of the Rust engine has its counterpart there.

The command line tool runs on it (below), and the Mac app can, see step 7.

### A program around it

```blood
let shelf = onset.engine.runtime.lend(move onset.engine.runtime.Shelf.new(paths, endpoints)?)     // the first thread, it reads the environment
let engine = onset.engine.runtime.Engine.open(Caller { call, world, shelf }, paths, .File, language)?
```

- `call` is the address of a C function `(errand: u64, step: u32) -> i32`. It provides `onset.engine.runtime.Ports`, calls `run_errand(errand, step)` and returns 1. Every thread of the engine does its work through it, because Blood stops a trap only where C calls in. `world_of(errand)` gives back `world`, a number that means something to the program alone.
- `Writers.Real` and `Plan.Real` are the language models, the services and the ChatGPT plan. They find what they need through the number of the shelf, because a layer with something in it may not reach a thread (`compiler-bugs/thread-in-a-layer-with-a-parameter.md`). `ShelfAt.end` comes after the engine has ended.
- `blood/compare/engine/bridge.blood` is such a program, for the tests.

### What a trap costs

| It traps in | What happens |
|---|---|
| The recording | What was heard so far is transcribed and kept in History, and an error is shown |
| The recognizer or the language model | The same as when the helper dies: the recording is tried again and kept, or the text goes out by the built-in rules |
| The paste, a look at the field, what the app shows | An error, and the text is in History. A look that trapped counts as one that found a password field |
| Saving to History | The entry stays in memory and is saved again, at the latest at quit |
| The engine's own thread | A new one starts within milliseconds. The dictation under way goes to History, the shortcut works again, and an error is shown |

- The words are outside of the thread that works with them: the sound in `Live`, what is kept and saved in `Kept` and `Desk`, the dictation under way in `Rescue`. A thread that traps cannot take them along.
- After five traps of the engine's own thread without a good dictation in between, it stays off. The app then has to be started again.
- **When the engine's own thread traps before a word was said, that recording is over**, and the user sees the error at once. What they go on to say is not recorded.
- A trap leaves behind what the thread had in memory.
- What the user says to Onset (`talk.blood`) is kept nowhere, so a trap loses it.

### Checking it

`make blood` does all of this, and `make blood MODULE=engine.runtime` this alone, in about two minutes. The made-up microphones, models and apps are in Rust and the engine calls them through JSON.

| | |
|---|---|
| The tests of the Rust engine, unchanged | all pass: `engine_runtime`, `chatgpt`, `diagnostics_and_logging`, `hotkey_lifecycle`, `local_llm_cancel`, `model_selection`. `chatgpt` also with the sign-in and the requests of Blood, and the three about an answer that is shown while it is written also with its HTTP |
| Random events on both engines | Keys, sound, slow, wrong and dying models, words and questions for Onset itself, changed settings, apps, password fields, downloads, short memory, a full disk, a computer that slept, quitting. Every message, question to a model, paste, answer, line of the log, History and settings are compared. No difference in the last 427 sequences with 26,524 events |
| `traps.rs` | A trap in each of 13 places, and at quit. The words are in History, and the next dictation is pasted. After a trap while the user talks to Onset, nothing of it is kept |

```sh
target/blood/engine/debug/sequences --seconds 60 --from 5000     # other events
target/blood/engine/debug/sequences --seed 5004 --write FOLDER   # one of them, and what both engines did
target/blood/engine/release/measure rust|blood 100               # speed and memory, cargo build --release first
```

All three want `ONSET_BLOOD_LIB=target/blood/libcompare.dylib`. The events run in real time, so a sequence that differs is played once more, and only one that differs again counts. Three things are left out because a race decides them in the Rust too: whether a look at the field or a rewrite misses its common time limit first, which of two looks that end together is written down, and which of two threads gets a busy recognizer first.

### Against the Rust

Models that answer at once, 5 s of sound, release builds, on an M4 that other work kept busy.

| | Rust | Blood |
|---|---|---|
| From the key coming up to the paste, middle of 100, two runs | 64.5 and 64.0 ms | 64.3 and 63.4 ms |
| Memory of the engine at rest | 0.8 to 0.9 MB | 1.8 to 2.0 MB |
| After 100 dictations | 3.2 to 3.3 MB | 6.9 to 7.1 MB |
| After 400 dictations | 2.5 MB | 3.1 MB |

- 60 of the 64 ms are the wait for the last sound of the microphone, which both have. The rest is the same within what a run differs from the next, and the Blood engine spends part of it on the JSON to the made-up computer.
- Memory goes up and down with the sound of the last dictations, and does not grow from 100 to 400.

### Different on purpose

- A look-up on Hugging Face, a download and the size of the models are asked on the thread that calls, not on the engine's.
- The computer's language is given to `Engine.open`, so that the engine asks no system for it.
- `HotkeyListener.check_binding` is new: a shortcut has to be one that this system can take before the engine keeps it. Rust asks the same of its listener.
- A client of a service belongs to one thread at a time. Two requests at once use two, and both stay connected.

Not checked: real microphones and apps with the whole engine, `prompt_models.rs`, which needs a model, hours of use, and Windows.

### The command line tool

`blood/inflect` is `inflect` on the Blood engine, with the layers of the Mac, and `blood/cli` has the parts of it that can be compared. `make blood` builds `target/blood/inflect` and runs the 11 tests of the Rust tool on it (`INFLECT_TEST_BIN` names the program). **Releases still ship the Rust one.** Under the name `scoreboard` the same program is the example of `inflect-engine` that `scripts/scoreboard/score.py` drives:

```sh
make helpers stt-worker llm-worker && make blood
mkdir -p target/blood-bin/examples
cp target/helpers/inflect-*-worker target/blood-bin/ && cp target/blood/inflect target/blood-bin/examples/scoreboard
python3 scripts/scoreboard/score.py run --label blood --bin $PWD/target/blood-bin --every 8
```

- Reading the arguments follows clap, with its help, hints and exit codes: 202,427 command lines, no difference. Left out are hints that list every option in one group, such as after `--json=x`, and the colours on a terminal.
- 49 commands run by both programs: the same output, exit codes and files, but for the made-up part of new ids and the system's words behind a file that cannot be opened.
- State that several threads share is made once by the program and given to the layers of the Mac by its number, because a layer with something in it does not reach a thread.
- A file that is played as if somebody spoke has its first sound after 1 ms, and after 23 in the Rust, which looks a few microseconds too early and then waits a turn. With a microphone both wait for the device.

### Real models, whole engine

Both programs with their own helpers, Cohere Nano and Qwen2.5 1.5B, on an M4 with 16 GB. The first run of everything in Blood together.

| | Rust | Blood |
|---|---|---|
| 288 recordings of people: points, words wrong | 73.6, 7.6 % | 73.6, 7.6 %, every text the same |
| 108 others: points | 70.8 | 70.9, one text of 108 differs |
| 41 dictations with a known answer | | every text the same |
| 28 of them played at speaking pace: points, words wrong | 90.4, 3.5 % | 90.4, 3.5 %, every text the same |
| Speech model, 108 recordings, middle of each of three runs | 64 to 68 ms | 64 to 65 ms |
| nine of ten under | 134 to 141 ms | 133 to 141 ms |
| Release to text at speaking pace, middle of each of three runs | 82 to 103 ms | 88 to 92 ms |
| The same with both helpers started for each dictation and a rewrite, six times | 230 to 305 ms | 206 to 231 ms |
| Most memory at speaking pace: app | 9 to 10 MB | 11 to 12 MB |
| all three processes | 404 to 422 MB | 412 to 420 MB |
| Most memory in 288 recordings: app, all three | 59 to 60, 514 to 520 MB | 61 to 65, 534 to 538 MB |
| `inflect` on disk | 11.9 MB | 8.4 MB |

- **The one text that differs** says "on a spectrum" in Blood, as the speaker did, and "on spectrum" in Rust, in every run. It is the speech helper: `ln` and `exp` differ in the last bit when soft speech is raised, and the model was undecided. With the same `ln` and `exp` put into both for a test, all 108 texts were the same. So a text can differ now and then, in either direction.
- The rules wrote most of these texts. The language model was asked for a few of them.
- When comparing, give `bench` an app (`--app com.apple.mail --app-plain-field`). Otherwise the window in front chooses the style, and a password dialog somewhere on the screen turns the rewrite off.

Not checked: the microphone, a paste into a real app, questions for permissions, services, `inflect models pull` from the network, and `inflect` on Windows. A trap inside a lock that threads share, such as the one around the recognizer, leaves it locked.

## Step 7, the Mac app

```sh
apps/macos/build.sh --release                        # the app with the Blood engine
apps/macos/build-test-app.sh --install               # "Onset Blood", beside the Onset that is installed
apps/macos/Checks/core.sh                            # every function of both engines, compared
```

Blood is the engine of the Mac app since 2026-12-27. `ONSET_ENGINE=rust` takes the other one. The variable is read by `scripts/build-apple.sh`, and so by `apps/macos/build.sh`, every check in `apps/macos/Checks` that builds the app, and `scripts/release.sh`. The Swift of the app is the same but for one `#if ONSET_BLOOD`: the records of the Blood engine are `Codable`, those of UniFFI are not.

`blood/ffi/mac.blood` has the exports, and `apps/macos/InflectCore/Blood` the Swift side with the functions and records that UniFFI makes for Rust. A call crosses as its name and JSON (`calls.blood` for the engine, `words.blood` for what needs none, `desk.blood` for the helper's desk). The sound level crosses as numbers, because it comes many times a second.

### What changes for a user

- **macOS 14.4 at the lowest.** The version in the feed is the one of the app. No released Onset looks at it, so one that is installed on 14.0 to 14.3 would still take a Blood release and then not start. The updater now refuses such an update and says which macOS it needs. The first Blood Nightly came out without such a Rust release before it.
- Settings, History, words, models and sign-ins are read by both, so a user can go to the other engine and back. `core.sh` lets each engine write and the other read, and the settings file stays the same byte for byte. For the Keychain both were put into one process and read, changed and deleted each other's entries, under a service name made up for it.
- **macOS may ask once whether Onset may use its saved keys.** For a program signed by a certificate without an Apple team, macOS ties a Keychain entry to the exact build. That is so after every update today, also from Rust to Rust.
- The app asks the web through the system (`URLSession`), which obeys App Transport Security. This computer, addresses in numbers and names in `.local` work over plain `http://`. Any other name does not, and a model server of the user's own can have one, so `build.sh` sets `NSAllowsArbitraryLoads` for this engine. With `ureq` it was always allowed.
- Texts that the system writes into an error differ, such as "(os error 2)".

### When a call traps

The app goes on. A function that can fail throws `FfiError.Internal` with "Something went wrong inside Onset. Try again.", and one that cannot gives an empty or harmless value. The trap goes to the system log. One case ends the start: when the settings cannot be read at the start, because an app without them would save others over the user's. `core.sh traps` lets calls trap one by one.

### One helper with two names

`inflect-llm-worker` in `Contents/Helpers` is a link to `inflect-stt-worker`. An app signed with the hardened runtime passes `codesign --verify --deep --strict`, also after `ditto` packed and unpacked it the way `release.sh` and the updater do, and both names start and do their own work from there. macOS shows both as `inflect-stt-worker` in Activity Monitor. `unzip` leaves `._` files behind that break the signature, for both engines.

### Onset Blood

`build-test-app.sh` makes the app for trying the engine. It shares nothing with Onset:

| | Onset | Onset Blood |
|---|---|---|
| Id, which permissions, sign-ins, login item and app preferences go by | `app.onset.mac` | `app.onset.mac.blood` |
| Folder in `Library/Application Support` | `Onset` | `Onset Blood` |
| First shortcut | right Option | Control + left Option + Space |
| Updates | by itself | never, it is a development build |

- **The two do not know of each other.** Give both the same shortcut and both record. Talking to Onset is off in a new app; on in both, it needs two shortcuts as well.
- It downloads its own models: 335 MB for speech, and the language model for whoever wants one.
- `scripts/blood-source.sh` copies `blood/` to `target/blood-source` and writes the id, the names and the version of a release into the copy, so that no build changes a file in git.

### Against the Rust

Release builds of the same commit, M4 with 16 GB.

| | Rust | Blood |
|---|---|---|
| App on disk | 46.1 MB | 31.0 MB |
| of it the main program, both model helpers | 25.1, 19.6 MB | 16.9, 12.7 MB |
| Zip, as `release.sh` makes it | 16.7 MB | 12.3 MB |
| Engine alone, memory after opening | 4.9 MB | 5.0 MB |
| after 100 dictations | 6.6 MB | 7.3 MB |
| the most seen on the way, looked at every 25 | 7.7 MB | 13.8 MB |
| From release to the text, middle and 95 of 100 | 31, 46 ms | 26, 39 ms |
| Opening the engine and reading the settings, first time | 81 ms | 78 ms |
| App at rest: memory of the app, of its window process | 16.6, 14.9 MB | 16.0 to 16.2, 14.2 to 15.3 MB |
| App at rest: wake-ups in 20 s | 8 | 3 to 6 |
| App from start to ready | 505 ms | 284 and 459 ms |
| App after three dictations, model loaded | 22.7 MB | 24.4 and 28.6 MB |

- The engine alone is `core.sh`'s program with a recording for a microphone, Cohere Nano Q4 and the language model loaded, and both engines wrote the same text 100 times. The speech and language helpers are the ones of step 5.
- The rows about the app come from one run of the Rust and two of the Blood, on a Mac that other work kept busy. They say that the two are alike, not which is better.
- **Blood takes more memory for a while.** Between two looks it goes up to 13.8 MB and comes back. Nothing stays: many calls, saves and 56 engines opened and closed end within 0.4 MB of the Rust.
- The memory of the app is mostly that of AppKit, so the language does not change it. What gets smaller is the app.
- Opening waits for macOS, which answers about the permissions in 28 ms, and in 78 ms the first time.

Not checked: 100 dictations inside the app, hours of use, a real microphone, a paste into another app and a shortcut that is held down, the questions for permissions, real services and sign-ins, an update from one release to the next, and macOS 14.4 itself.

## Ported

| Module | Comparisons | Speed against Rust |
|---|---|---|
| `core/chars` (what Rust's `char` and `str` know about letters) | every character, no difference | up to 18 ns more a call |
| `core`: ids, error, secret_field, audio, transcript, vocab, provider, mode, model, paths, build_info, page, language, copy, history, diagnostics, failure, settings, settings_schema, pick, style, session, recording_sounds, ports, tokens | 1.3 million, no difference | mostly 1 to 5 times faster. Slower: finding the language model (0.2 µs more), `is_browser` and `is_terminal` (0.1 µs more) |
| `core/fix_word`, `core/spacing` | 95,000 and 888,000, no difference | as fast, and 30 ns more |
| `core/voice` | 704 sounds, a part of them from the voices of a Mac, no difference to the last bit | as fast to 20 % slower: about 1 ms for a whole recording |
| `core/own_voice` | 860 sounds. The same people are left out at the same places. The sound given to the speaker model is the same to one part in ten million, because `pow` and `exp` are other functions | looking 10 % slower. Cutting parts out takes two to four times as long, 10 to 30 µs for a recording |
| `core/strings` (what Rust's `str` does with a closure or a set of characters) | 72,000 texts, no difference | 5 to 80 ns more a call |
| `text`: common_words, sounds, phonetic, learn/sound, learn/ordinary, smart/words, smart/english, smart/cues | 9 million, no difference | Word lists 3 to 8 times faster. Reading a text as English 25 % faster, how a word sounds the same, splitting into words 20 to 40 % slower, distance 32 % slower |
| `text/accept/mail`, `own_words`, `prompt` and the checks in `accept` that they share | 1.1 million, no difference | Checks of an edit take half the time. Removing what a sentence only begins with 8 times faster, spoken fluff 7 times. Splitting into words 30 % slower. `list_marker_len` and `so_says_what_for` 10 to 20 ns more a call |
| `text/accept/tidy`, `text/accept/cuts` and `check_model_output` of `accept`, in every mode and formatting | 1 million, no difference. 60,000 are whole edits of a model | 1.3 to 4 times faster: a model's edit is checked in 7 instead of 15 µs, spoken fluff cut in 6 to 11 instead of 16 to 26 µs. `only_leads_in` as fast. In both languages a run of 135 words that are all gone takes 7 ms, and a longer one much more |
| `text/accept/dictation` | 173,000, no difference | 25 % faster: 5 instead of 6.5 µs for an edit |
| `text/request` with its words, points, lines, layout, ask and check | 1.4 million, no difference. 28,000 of them are dictations with what a model made of them | 5 to 7 times faster: a prompt by the rules takes 13 instead of 68 µs, one with a model's lines 49 instead of 326 µs. The instructions take 0.2 to 0.4 µs more once a request, `item_text`, `is_item` and `is_lettered` 10 to 30 ns more a call |
| `text/known_names` with its list and signs | 470,000, no difference. With a vocabulary: see `text/vocab` | 2 to 4 times faster: a dictation takes 2.2 instead of 4.3 µs, and nothing is built at the first one |
| `text/false_starts` | 257,000, no difference | looking for one 20 % faster, checking what a model cut 40 % faster |
| `text/fillers`: tokens, like, restarts, commas, marks, asides, repeats, second_try, taken_back (things, cues, doubt) and `from_speech` | 1.4 million, no difference. 60,000 of the 336,000 texts for `taken_back` hold something that is taken back | A whole dictation 40 % faster (3.9 µs where Rust takes 6.3), taking back 10 % faster. Slower: `drops_a_hesitation_word` 1.25 times (0.2 µs), `restarts.two_subjects` and `is_auxiliary` (4 and 2 ns) |
| `text/smart/spelling`, and `spelled_words` of `smart` | 188,000, no difference | 10 to 15 % slower and 20 % faster: 0.4 µs and 1 µs for a dictation |
| `text/smart/counts`, `text/smart/numbers` | 1.2 million, no difference | twice as fast, and 5 to 50 % faster |
| `text/smart/runs` | 184,000, no difference | 15 % faster |
| `text/smart/halves` | 214,000, no difference | 40 % faster |
| `text/smart/lists` | 571,000, no difference | 5 to 10 % slower: 2 µs for a dictation |
| `text/smart/commands` | 245,000, no difference | twice as fast |
| `text/smart/code` with `tables`, `signs`, `command` | 1.1 million, no difference | 10 to 20 % faster: 0.8 µs for a dictation. `is_code` 20 ns more a word |
| `text`: learn, learn/judge, learn/teach, learn/watch, learn/said_again | 0.48 million, no difference | A correction judged, looked for in a field and taught in 1.5 to 7 µs, 5 to 50 % faster than the Rust. Splitting a text into words 15 % slower (0.31 to 0.36 µs), looking for one corrected word 8 % slower |
| `text/smart/names` | 92,000, no difference | 20 % slower: 0.3 µs for a dictation |
| `text/smart/sound_alikes` with `network`, `software`, `swaps`, `words` | 76,000, no difference | 5 to 10 % slower: 1.5 µs for a dictation |
| `text/smart`, all its rules together | 456,000, no difference, `repair` also with words of the user | 10 to 30 % faster: `repair` 4.6 µs, `respell` 1.3, `shape` 1.4 |
| `text/vocab`, `text/vocab_support` | 255,000, no difference, with `known_names` beside words of the user and of a window | Finding words 10 % faster to 20 % slower. A text with 1,000 terms takes 0.46 ms, 10 % more, nearly all of it in `sounds.apart`. Building 1,000 terms takes 1.35 ms, a third more, and they hold 0.50 MB instead of 0.60 |
| `text`: nearby, nearby/pick, nearby/place, nearby/sound, nearby/go_on | 0.36 million, no difference | A window read and a dictation put right 15 to 50 % faster: 60 µs and 27 µs. How a word sounds 5 times faster. `go_on` 30 ns slower (0.12 to 0.16 µs) |
| `text/format`, `text/casual` | 0.67 million, no difference | 5 to 10 % slower: 0.8 µs for a Clean text, 1.1 µs for Professional, 4.0 µs for Casual, which writes "wtf" and "omg" as the Rust does since. Looking for a question 35 % faster |
| `text`: letter, own_name, run_ons, said_words | 0.57 million, no difference | A letter 10 % slower (6.4 µs), and looking for its signed name or its sign-off 0.5 and 0.7 µs more. The user's name put right as fast, run-on sentences 30 % faster, said words 8 % slower |
| `text`: prompts, pieces, meant with its cues | 0.32 million, no difference | What a model says was meant is checked in 8 instead of 13 µs. The request for a piece 5 times faster, the others within 10 %. Cutting into pieces 20 % slower: 0.05 µs |
| `text/pipeline` | 0.35 million, no difference: every fixture and every text of the Rust tests in every mode, and dictations with a vocabulary, a window and a model's answers | see "A whole dictation" |
| `mobile` | 52,000, no difference: every string of its Rust source and of the fixtures and changed copies, with words of the user, eight modes and nine languages, cleaned, asked of a model and its answer judged | see "Step 3" |
| `update`: address, manifest, check, download | 0.7 million, no difference but for the stricter cases below. 30,000 are feeds: good, damaged, cut short, signed again by another key, of another channel, older, from a later schema | reading an address as fast to 6 times faster, a whole check (signature, manifest, policy) in 25 instead of 101 µs. Staged files read and cleaned 0.15 ms slower. A download of 150 MB from this Mac takes 0.13 instead of 0.11 s, see "Updates" |
| `audio`: ring, meter, resample, vad, wav | 43,000 sounds and files, no difference to the last bit | resampling as fast, mixing channels 40 % faster, leaving silence out 10 % slower (2.1 instead of 1.9 ms for a recording). A level takes 0.2 µs more, reading a WAVE file twice as long (0.18 ms) |
| `audio/mic` | 6,000 made-up courses of dictations with devices that go, change, refuse and deliver odd sound, no difference after any step | as fast |
| `models`: catalog, huggingface, gguf, download, store | 68,000, no difference. 20,000 are GGUF files: good, damaged, cut short, with false counts and lengths. 1,000 are downloads with breaks, resuming, wrong sizes and sums, 700 are stores after any step | Reading a list of Hugging Face, an address or a GGUF file 2 to 5 times faster, reading the catalog 13 instead of 10 µs. A question to a service takes 1.3 to 2.3 ms more, see "Models and services". Memory is in "Updates" |
| `llm`: http, line_reader, openai, anthropic, gemini, factory, worker_protocol | 106,000, no difference. 3,000 are requests to a server on this Mac: good, slow, cut off, malformed, refused | reading addresses, statuses and what the helper says 2 to 5 times faster. A whole answer takes 8.0 instead of 5.7 ms with the pauses of the server, building a service 89 instead of 25 µs |
| `llm/chatgpt`: account, callback, failure, id_token, oauth, provider, record | 58,000, no difference. 3,000 are ID tokens, signed by keys made for the test and changed, 700 whole trips to a sign-in, 1,200 accounts in use | the parts 20 % to 3 times faster, an ID token checked in 15 instead of 10 µs. A trip takes 2 ms more in 33 |
| `platform/hotkey`: state, tap_select | 300,000 made-up courses of keys, half of them with a shortcut to talk to Onset, with reconciling and changed shortcuts, no difference in any step | nearly twice as fast: a course takes 1.1 instead of 2.0 µs |
| `platform/macos`: browser, clock, keycodes, screen_text, secure_input | 0.5 million, no difference. 200,000 are made-up Macs with password fields, floating panels, a lock screen, an app that answers late | as fast to several times faster, except whether a browser window is private: 0.2 instead of 0.13 µs |
| `os/mac`: hotkey, ax, page, pasted_field, screen_text, secure_input, front_app, layout, account, permissions, memory | 12,000 courses of keys through the callback of the tap, and 1,300 looks at the same window by both sides, no difference | A look at a window 0.42 ms, a field 0.15 ms, the character before the cursor 3 µs: the same. A key that is no shortcut 84 instead of 42 ns, and it asks for no memory. 3,000 looks keep no memory on either side |
| `stt`: vad, loudness, language, stream, own_voice, protocol, framing | 24,000 pipes full of requests and answers, good and damaged, and the rules of the preview, of loudness and of speakers with a made-up recognizer. No difference, but the edges of speech are the same to one part in a million, because `ln` and `exp` are other functions | Frames 3 times faster. A previewed dictation 5 % and a cut-up one 10 % slower, without the model. Choosing what to keep of a preview takes 32 instead of 8 µs, leaving other speakers out 0.9 instead of 0.55 ms |
| `llm/local` and the writing in its helper | 1,500 made-up sessions, no difference, down to the size of every pass over the model | 0.5 ms more a session of several answers, without the model |
| `engine`: storage, settings_store, vocab_store, history_store | 44,000 files and courses of changes, no difference: damaged, half written, older and newer files, a file others may read, a full disk, and both sides changing one History at the same time | The newest 50 of 20,000 entries as fast (75 µs), a search in them 35 % faster (10 ms). Reading the settings 35 % slower: 1.8 instead of 1.3 ms, with writing the test file. Reading the others and every change as fast: nearly all of it is the disk, and it differs by 25 % from run to run |
| `engine/log` | 61,500 lines and files, no difference | a line takes 0.25 µs on the thread that says it |
| `engine/helper`, `engine/helper/agenda` | 79,000, no difference. 15,000 are made-up courses of frames in pieces, clicks, switches, clocks and time zones, 3,000 of them over whole days | a course takes less than half the time, a flight or a meeting looked for in an event 10 % less |
| `engine/runtime` | the tests of the Rust and random events, see "Step 6" | see "Step 6" |
| `cli`: config, metrics | 51,000, no difference | listing the settings twice as fast, changing one 3 times. All of them as JSON 2.5 instead of 1.8 µs |
| `cli`: args, bench, doctor, words, and the program `blood/inflect` | 263,000, no difference | arguments 15 times faster (1.4 µs), the report of `bench` as fast |

Found in the Rust on the way and fixed there: closing the idle microphone (`disarm`) while a recording ran ended the recording and lost its sound. The engine calls it only between dictations. Also: a failure reason with a no-break space right before a path with a query crashed. A prompt that moves a thing with lone marks in it ("the - - button ... No, put it in the menu.") stopped the app. An edit for a text without a sentence did too in `edit_from_dictation_model`, which the app never asks for. A download took all that a server sent, also far more than the model holds. A service's answer that ended without the word that it is whole was used. A sign-in with an endless `expires_in` renewed its token at every request. A count of alerts from outside that was too large to add to stopped a build with checks, and started again from zero in a release. A paste whose words could not be written lost what was on the clipboard. A reminder asked for in more hours than a number holds came at once instead of far away.

### Updates

- **The signature check is the system's**, not Blood's own, which is unaudited. Apple documents Ed25519 for Swift only (CryptoKit). `onset.os.mac.signature` calls the same code in Security.framework through names that are in no public header. If a later macOS drops one, every signature is refused, and then no update installs until somebody downloads one by hand. So the Mac app gives the policy another layer of `Proof`, which asks CryptoKit through a function in Swift. Only programs without Swift still use those names. SHA-256 is CommonCrypto's, which is documented.
- Blood refuses a little more than the Rust: a channel written as `{"nightly":null}`, and half a character (`\ud800`) also in fields nobody reads. `std.json` takes the second as U+FFFD, so `manifest` looks for it itself (`blood/compiler-bugs/`).
- The Rust can also take a manifest with a test key when it is built for tests. Blood has only the key of the app; tests give another one to the policy.
- URLSession replaces `ureq`. It holds the start of an answer back until 512 bytes came when a server names no type, and it obeys App Transport Security, see step 7.
- **A download takes 5.6 MB at its peak** at 75 and at 125 MB a second, where the Rust takes 2.2 (300 MB from this Mac, whole small programs). At full speed from this Mac itself, over 1 GB a second, it takes 18 to 28 MB. It was 25 MB and up to 210. URLSession hands its data over by calling back, and reads ahead only while that call returns. So the call now waits until the reader took the last pieces: eight of 64 KB at most. About 4 MB of what is left is URLSession itself. A download task that writes to a file was measured too and is no better (4.5 MB, 10 at full speed). It would make the SHA-256 a second pass over gigabytes, so it was not taken.
- After a `HEAD`, which opens the connection for a question to Onset, URLSession now and then closes the connection instead of keeping it: 1 in 80 times when the question follows at once, and once in about 1,600 with the pause of real speech. The question then opens another, and only the time saved is lost. After a `POST` it never happened in 2,000.
- An answer that nobody reads holds up the other requests of its client. Whoever leaves one waiting has a client of its own.
- Making keys and signing releases (`onset-release-sign`) stays in Rust. It is a tool of ours that ships in no app, and has to move before the crate goes.

### Models and services

- `onset.models` and `onset.llm` have the modules and names of the crates. The model on this Mac (`local`, its helper) came with step 5: `onset.llm.local.LocalLlama` is the service that it provides.
- **What a cut-off answer looks like.** URLSession tells that a connection broke only for an answer with a length and a good status. For another status `onset.os.mac.http` compares the lengths itself. An answer in chunks over HTTP/1.1 that breaks off comes as if it were whole, so the services look for the word that ends their answer (`[DONE]`, a finish reason, `message_stop`, `response.completed`). The Rust now does so too, because a proxy can end an answer cleanly. When a connection breaks, URLSession may also drop the last piece that came right before. Then the reason is a broken connection where the Rust names what the service said in that piece. Both are errors. A usage limit of a plan that was named there is noticed only at the next request.
- The reasons in some errors are other words, where they come from a library: a connection that failed, JSON or an address that cannot be read. `onset.core.failure` knows the same kinds in them. The comparison lists them in `compare/wire.blood`.
- Blood encodes a Gemini model name with a space or an accent in the address and gets the answer of the service. The Rust refuses to send it. A form of the sign-in encodes `( ) ~ ! '`, which the Rust leaves. Both mean the same.
- **Threads get no layers with state** in Blood, only what is passed to them. So the account of a ChatGPT plan holds what its threads share, the Keychain has to be a layer without state, and the news that the plan may be used goes into a queue that the caller gives, instead of a function.
- The connection for a plan, and how much thinking the model takes, are in `ChatGpt` and not in the account. `warm` takes the place of `ChatGptAccount::prepare`. It waits for the network, so the engine has to call it from another thread than the one that hears the shortcut.
- `ChatGpt.complete` also takes `is_cancelled`, because a plan can be told to stop before it said anything. The other services end when `on_token` says so, as in Rust.
- `onset.os.mac.rsa` checks the signature of an ID token with Security.framework. The names of its constants are written out as what they stand for, because reading a constant needs `std.Unsafe`, which no other thread may have. A system that no longer knows them refuses the sign-in.
- `end` of an account waits for a renewal under way, 20 seconds at most for each request. Stopped half way it would lose the only refresh token that works.
- A request over an open connection takes about 0.8 ms from start to end where the Rust takes 0.1 to 0.2, measured 500 times against this Mac itself. Nearly all of it is URLSession. The program that asks takes 4.9 MB at its peak and the Rust one 2.7.
- Not checked, because no real service was asked and no real key read: HTTPS and HTTP/2 with the real addresses, the page of OpenAI in a real browser, and the Keychain behind a sign-in.

### Sound

- `onset.audio.mic` is the microphone as the engine sees it, and knows no system. `onset.os.mac.mic` opens the devices of a Mac through CoreAudio, without the AudioUnit that `cpal` puts in between. `onset.audio.pretend` is a microphone for tests.
- The ids of microphones are the same as those of `cpal`, so saved choices stay. Only the first stream of a device is heard, as before.
- When the system refuses for a reason we have no words for, the text after "Could not open the microphone." is another one.
- When a recording starts, sound that comes in the few microseconds of the change can be lost in the Rust, at most 6 ms. Blood empties the queue before the change instead of after it, so it cannot.
- Not checked, because this Mac has no microphone: sound from a real one, one that is unplugged or changes its rate while it records, Bluetooth, the question for permission, and a device with whole numbers instead of fractions. The callbacks were tried with made-up sound, one of them on the real-time thread of the speakers, where it asks for no memory.

### Shortcut, paste and fields

- `onset.platform` decides and asks no system, so all of it is compared. `onset.os.mac` asks the Mac. Its layers are named after the service: `HotkeyListener.Mac`, `TextInjector.Mac`, `FrontApp.Mac`, `Permissions.Mac`, `ComputerMemory.Mac`, `SecretStore.Keychain`.
- **What a key can never wait for.** The callback of the tap runs for every key the user types.
  - It takes no lock that it could wait for. A changed shortcut is read with `try_with`, and when another thread writes it right then, the next key takes it.
  - A letter asks for no memory, measured over 200,000. A press of the shortcut puts one piece of news into a queue without a limit, which does ask for some now and then.
  - Everything else runs later in the same loop, woken by a source: news about the tap, and asking the keyboard what is still held.
  - A trap ends only the inner of two calls. The outer one then lets the key go on to the app. The state machine is out of its slot while a key is worked on, so the next key starts with a new one, and a recording that ran gets its `Up`.
- Blood puts the clipboard back in one case where the Rust does not: when a copy goes to another board while a paste is pending. When the text of a paste cannot be written, both put the old content back at once. When a plain copy cannot be written, such as one from History, both lose what was there.
- Stopping the shortcut holds on to the run loop of its thread until it has woken it. Without that the thread could be gone first, which crashed one in five runs of the comparison.
- When no thread can be started, the paste waits on the spot until the clipboard is back. In the Rust it then stays as it is.
- Text that the system cuts in the middle of an emoji comes with U+FFFD for the half, as in Rust. The Blood code of step 0 gave no text at all.
- The comparison reads a window of its own, off the screen and behind all others. While the display sleeps macOS shows no window, and then `platform.macos.window` says SKIPPED. `caffeinate -u -t 60` wakes it.
- Not checked, because this Mac is used while locked and no permission question may be answered: a live tap and keys held back from a real app, Cmd-V arriving in one, sleep and wake, the questions for permissions, real Chromium and Electron fields, and the panel of 1Password.

### Stores, log and helper rules

- `onset.engine.storage` has what the stores share: the lock between processes, the file rights, and writing beside a file before taking its place. The lock files and their names are those of the Rust, so both may run on one folder.
- **A History line with a broken byte in its words stays**, and shows U+FFFD there, as in Rust. When its id or the name of a field is broken, both leave it out.
- **The log is formatted by the thread that says something**, and only the finished line goes to the thread that writes. The Rust hands the parts over and formats there. A full queue drops lines and the next one says how many, as before.
- `log.finish` waits for the disk no longer than it is told, and then leaves its thread behind. A disk that hangs cannot hold up quitting. A test does that with a pipe nobody reads.
- `onset.engine.adapters` has a layer without state for the services and one for the models, so every thread of the engine may ask them. A search on Hugging Face opens its own connection each time, where the Rust keeps one.
- `onset.os.homes` finds the folders that no reason of a failure may name. Whoever makes such a reason passes them to `onset.core.failure`.
- Blood counts how often a word of the vocabulary came up to 4,294,967,295 and stays there. The Rust starts again from zero in a release.
- Not compared: a path with `..` in it, and an entry of History written as a list instead of an object, which `serde` reads and nothing ever wrote.
- Not checked: a real second Mac user reading the files, a network drive, and Hugging Face itself.

Waits for step 8, the Windows app:

- In `audio`: WASAPI and what it says when Windows denies the microphone (`(os error 5)`, `0x80070005`), and PipeWire and ALSA on Linux. Both say nothing about how a microphone is connected.
- In `update`: replacing the staged file with a second try while another program holds it, feeds in a folder with a drive letter, and an Ed25519 check for Windows.

- In `models`: the free space and the lock file of Windows. In `llm`: an RSA check for Windows.
- In `platform`: all of `windows/` (account, browsers, clipboard, clipboard_logic, cursor, cursor_logic, front_app, front_app_logic, hotkey, hotkey_logic, inject, input_logic, keycodes, permissions, permissions_logic, secrets, secrets_logic), `linux.rs`, and the Windows and Linux branches of `account`, `front_app`, `hotkey/mod`, `inject`, `language`, `permissions` and `secrets`. With them `active_layout_has_altgr`, and the shortcut that pastes the last dictation on Windows.
- In `cli/metrics`: the figures of a process, the version, the processor and the graphics cards of Windows, with their tests.
- `windows_helper.rs`, and starting and ending a process on Windows (`end_process.rs`).
- In `stt` and `llm/local`: helpers for Windows, with Vulkan, and how they are kept in the job of the app.
- In `paths`: the folders of Windows, and of Linux. In `failure`: home folders in other letter case, with `\\?\` and with both kinds of slash.
- The shortcut on Windows is the right Control key, and the words say "this PC".

Waits for the step that needs it:

- Leaving a process at once (`end_process.rs`) and replacing files with a second try (`fs_ops.rs`) go to `onset.os`.
- A release build has to write `blood/core/build_values.blood` as it sets `ONSET_VERSION`, `ONSET_BUILD` and `ONSET_CHANNEL` for Rust.

## When words are missing

After each dictation the log has a line `dictation.heard`, in numbers alone. `recorded_ms` beside the time between `dictation.started` and `dictation.released` says whether the microphone sent everything. `unheard_end_ms` is what came after the last sound that was taken for a voice, and `end_db` how loud that was: near `voice_db` it was most likely words, near `quiet_db` silence, and -120 is a microphone that sent nothing. `own_voice` is the setting Write only my voice. When little of the end is unheard and there are far fewer characters than about 12 for each second of `audio_ms`, the words were lost after that: by this setting or by the recognizer.
