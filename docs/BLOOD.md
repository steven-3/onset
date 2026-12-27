# Onset in Blood

Onset is being ported from Rust to [Blood](https://github.com/anomalyco/blood). The app is still built from Rust alone. `make blood` checks what is ported.

## How a module moves

1. Port it to `blood/`, with the same input and output.
2. Compare it with the Rust source in `blood/compare`, on real and made-up input. No difference is allowed.
3. Measure it. Slower is fine where nobody waits for it, not between key release and text.
4. When a whole crate is ported, the app links the Blood library in its place, the full gate runs, and the Rust crate goes.

The app works after every step, and each step can be undone by itself.

## Order

| Step | Crates | Lines of source | Needs first |
|---|---|---|---|
| 1 | `core`, `text`, `mobile` | 65,000 | |
| 2 | `audio`, `engine` | 16,000 | step 1 |
| 3 | `stt`, `llm` helpers | 12,000 | C calls to transcribe.cpp and llama.cpp |
| 4 | `platform` for the Mac, `ffi`, `cli` | 23,000 with the Windows part | an interface to Swift in place of UniFFI |
| 5 | `models`, `update` | 8,000 | the system's TLS and signature check |
| 6 | the Windows app and its part of `platform` | 29,000 for the app | a Windows link of Blood that has run on a real PC |

## Limits of Blood 0.0.25

- It is pre-alpha, and any version may break the code. `blood/package.blood` pins the version.
- Its authors say the ownership checker still accepts some unsafe programs.
- Its TLS and cryptography are unaudited. Onset uses the system's for downloads, updates and services.
- Windows is experimental and has no static libraries. Windows releases stay on Rust until step 6.

## Ported

| Module | Comparisons | Speed against Rust |
|---|---|---|
| `text/phonetic` | 5.7 million, no difference | code 12 % slower, distance 32 % slower |
