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
- Every ported function that another module calls has a case in the comparison (below), and the behaviour that a Rust test states has a `test` in Blood.
- A bug in Blood itself: write the smallest program that shows it to `blood/compiler-bugs/`, go around it, and say so in a comment there. Do not report it anywhere outside this repository.
- `make blood` is green before every commit.

## The comparison

`make blood` runs everything, `make blood MODULE=core.settings` one module, for the loop while you port. `blood/compare` is a package of its own, so nothing of it ships.

A module is two files that only you touch, found by their place: `compare/cases/text/smart/numbers.rs` and `numbers.blood` beside it. Copy `cases/text/phonetic.*`.

```rust
pub fn cases(module: &mut Module) {
    module.case("code", inputs, |input| the_rust_function(input));   // any input that serde writes
    module.case("tidy", module.texts(), |text| tidy(text));          // every text there is
    module.saved::<Mode>("mode", &files, 20_000);                    // JSON of a saved file
}
```

```blood
priv fn table(name: str, mut c: compare.Call) {
    match name {
        "code" => c.run<Code, u64> { i => onset.text.phonetic.code(i.letters, i.fold) }
        "tidy" => c.run(onset.text.tidy)
        "mode" => c.saved<onset.core.mode.Mode>()
        _ => {}
    }
}
```

- `texts()` is every string in the Rust source of the module, all of `fixtures/`, and 20,000 changed copies. `some_texts(n)` leaves the fixtures out, `random()` makes the rest. All of it is the same in every run.
- Several inputs or results are one struct with the same field names on both sides. Neither tuples nor Rust's `Result` have a match in `std.Json`.
- A difference, a trap, a panic, a crash and an endless loop each name their input. The two time columns are for one answer without the JSON. Take them from a run of the module alone.
- `open_text` is `inflect-text` with its private modules open. A function without any `pub` in Rust is compared through what calls it.
- Fractions are the same to the last digit. Where a sum in another order makes that impossible, `near(name, apart, ..)`, with the reason beside it.
- Before you call a module done, break one line of the port and see the comparison find it.
