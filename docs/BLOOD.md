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
- Windows is experimental and has no static libraries. Windows releases stay on Rust until step 6.

## Ported

| Module | Comparisons | Speed against Rust |
|---|---|---|
| `text/phonetic` | 5.7 million, no difference | code 12 % slower, distance 32 % slower |
