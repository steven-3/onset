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
- It needs macOS 15. Onset runs on macOS 14 today, so step 7 ends that.
- Windows is experimental and has no static libraries. Windows releases stay on Rust until step 8.

## Ported

| Module | Comparisons | Speed against Rust |
|---|---|---|
| `core/chars` (what Rust's `char` and `str` know about letters) | every character, no difference | up to 18 ns more a call |
| `core`: ids, error, secret_field, audio, transcript, vocab, provider, mode, model, paths, build_info, page, language, copy, history, diagnostics, failure, settings, settings_schema, pick, style, session, recording_sounds, ports, tokens | 1.3 million, no difference | mostly 1 to 5 times faster. Slower: finding the language model (0.2 µs more), `is_browser` and `is_terminal` (0.1 µs more) |
| `core/fix_word`, `core/spacing` | 95,000 and 888,000, no difference | as fast, and 30 ns more |
| `core/voice` | 704 sounds, a part of them from the voices of a Mac, no difference to the last bit | as fast to 20 % slower: about 1 ms for a whole recording |
| `core/own_voice` | 860 sounds. The same people are left out at the same places. The sound given to the speaker model is the same to one part in ten million, because `pow` and `exp` are other functions | looking 10 % slower. Cutting parts out takes two to four times as long, 10 to 30 µs for a recording |
| `text/phonetic` | 5.7 million, no difference | code 12 % slower, distance 32 % slower |

Found in the Rust on the way and fixed there: a failure reason with a no-break space right before a path with a query crashed.

Waits for step 8, the Windows app:

- `windows_helper.rs`, and starting and ending a process on Windows (`end_process.rs`).
- In `paths`: the folders of Windows, and of Linux. In `failure`: home folders in other letter case, with `\\?\` and with both kinds of slash.
- The shortcut on Windows is the right Control key, and the words say "this PC".

Waits for the step that needs it:

- Leaving a process at once (`end_process.rs`) and replacing files with a second try (`fs_ops.rs`) go to `onset.os`.
- A release build has to write `blood/core/build_values.blood` as it sets `ONSET_VERSION`, `ONSET_BUILD` and `ONSET_CHANNEL` for Rust.
