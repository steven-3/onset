# transcribe-cpp-sys, with two changes

`transcribe-cpp-sys/` is release 0.6.0 of [transcribe.cpp](https://github.com/handy-computer/transcribe.cpp)
as published on crates.io (MIT, `transcribe-cpp-sys/LICENSE`; what it contains of others is in
`THIRD-PARTY-LICENSES.md` and `ggml/LICENSE`), without the graphics and accelerator code that no
build of Onset turns on. `Cargo.toml` puts it in place of the published crate with
`[patch.crates-io]`.

**What was changed.** `transcribe-cpp-sys.patch` is all of it. Cohere Transcribe 2 and its Nano
take a vocabulary, which the library offers only for other models. `src/arch/cohere_v2/names.h`
says how, `model.cpp` asks it for each piece, and `capabilities.cpp` says that the model can.
With an empty list the decoder does what it did before.

**Why.** Onset knows the words its user taught it and the names in the window in front. Rules
write a name right when what was heard still sounds like it. This has the recognizer hear it.

**The second change** is in `ggml/src/ggml-metal/ggml-metal-device.m`, and does nothing unless
`GGML_METAL_PACKED` is set, as the helpers in Blood do. It loads kernels that `scripts/metal-pack.py`
compiled, and compiles from text only what is not among them. Why, and how to check it after a new
release, is in `docs/BLOOD.md` under "Metal, already compiled".

**A new release.** `scripts/vendor-transcribe-cpp.sh <version>` fetches it, leaves out the same
parts and applies the change, or stops when it no longer fits. Then hear the same recordings with
and without a list (`crates/inflect-stt/examples/hint_batch.rs`). When the library has a vocabulary
for this model of its own, compare the two and drop this one if it is no better.

**Undoing it.** Delete this folder, `scripts/vendor-transcribe-cpp.sh`, and the `[patch.crates-io]`
and `exclude` lines in `Cargo.toml`. The published library says that the model takes no
vocabulary, and Onset then gives it none.
