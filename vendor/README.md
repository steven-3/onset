# transcribe-cpp-sys, with two changes

`transcribe-cpp-sys/` is release 0.6.0 of [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp)
as published on crates.io (MIT, `transcribe-cpp-sys/LICENSE`; what it contains of others is in
`THIRD-PARTY-LICENSES.md` and `ggml/LICENSE`), without the graphics and accelerator code that no
build of Onset turns on. `Cargo.toml` puts it in place of the published crate with
`[patch.crates-io]`.

**What was changed.** `transcribe-cpp-sys.patch` is all of it.

1. Vocabulary. Cohere Transcribe 2 and its Nano take one, which the library offers only for other
   models. `src/arch/cohere_v2/names.h` says how, `model.cpp` asks it for each piece, and
   `capabilities.cpp` says that the model can. With an empty list the decoder does what it did before.
2. Rest. ggml keeps the model's memory in place with a thread that wakes about 140 times a
   second. Some four minutes after the last pass it has nothing left to do, and it went on waking. In
   `ggml/src/ggml-metal/ggml-metal-device.m` it now waits until there is work.
   `scripts/prove-idle.sh` with a recording checks it. llama.cpp in the rewrite helper has the same
   code and still wakes.

**Why the vocabulary.** Onset knows the words its user taught it and the names in the window in
front. Rules write a name right when what was heard still sounds like it. This has the recognizer
hear it.

**A new release.** `scripts/vendor-transcribe-cpp.sh <version>` fetches it, leaves out the same
parts and applies the change, or stops when it no longer fits. Then hear the same recordings with
and without a list (`crates/inflect-stt/examples/hint_batch.rs`). When the library has a vocabulary
for this model of its own, compare the two and drop this one if it is no better.

**Undoing it.** Delete this folder, `scripts/vendor-transcribe-cpp.sh`, and the `[patch.crates-io]`
and `exclude` lines in `Cargo.toml`. The published library says that the model takes no
vocabulary, and Onset then gives it none.
