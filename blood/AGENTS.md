# Porting Onset to Blood

`docs/BLOOD.md` has the goal, the order and the limits. This page is for whoever writes `.blood` files here.

- Read the skill of the installed compiler first: `~/.blood/toolchains/v0.0.25/share/skill/SKILL.md` and its `references/`. `blood guide <topic>` and `blood show --docs <name>` answer the rest. Blood is new: look things up, do not guess from Rust.
- One package, `onset`. A crate is a namespace (`onset.core`, `onset.text`), a Rust module a namespace below it, in a file of the same name: `crates/inflect-text/src/smart/numbers.rs` is `blood/text/smart/numbers.blood`. One agent writes in a namespace at a time.
- Port what the code does, not how it reads. Same results for the same input, in the plainest Blood. Leave out what only served Rust.
- Names, shared words and saved files stay the same byte for byte: settings, vocabulary and History written by one version must load in the other.
- `pub` only for what another namespace uses. `needs` as narrow as it goes: `core` and `text` need nothing.
- A trap ends the app. Text comes from a recognizer and may be anything, so slice only at checked places, and turn what can fail into a failure or an `Option`.
- `std.Map` keeps insertion order and Rust's does not promise any. Where order reaches the result, sort as the Rust does.
- No C code and no `std.Unsafe` outside `onset.os` and the exports.
- Every ported function that another module calls has a case in the comparison, and the behaviour that a Rust test states has a `test` in Blood.
- A bug in Blood itself: write the smallest program that shows it to `blood/compiler-bugs/`, go around it, and say so in a comment there. Do not report it anywhere outside this repository.
- `make blood` is green before every commit.
