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
- Every ported function that another module calls has a case in the comparison (below), and the behaviour that a Rust test states has a `test` in Blood, in `numbers_tests.blood` beside `numbers.blood`. Such a file sees what is private in the module, may use `?`, and may read `fixtures/` inside `provide { std.sys.Host }`.
- A bug in Blood itself: write the smallest program that shows it to `blood/compiler-bugs/`, go around it, and say so in a comment there. Do not report it anywhere outside this repository.
- `make blood` is green before every commit.

## The comparison

`make blood` runs everything, `make blood MODULE=core.settings` one module, for the loop while you port. `blood/compare` is a package of its own, so nothing of it ships. All of it needs up to 6 GB of memory, 3.4 of them for compiling the tests, so give a tool that limits memory that much (`heavy test --max-gb 6 make blood`).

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
- `open_text` is `inflect-text` with its private modules open, and so are `open_update`, `open_audio` and `open_platform`. A function without any `pub` in Rust is compared through what calls it, or opened by a file such as `compare/open-audio/inside/mic.rs`, which becomes `mic::inside` and sees all of `mic`.
- What touches the system gets it in the case: `provide` the layers in the `@export` function and give `compare.answer` a closure, as `cases/update/download.blood` does. Write files there with `std.sys.Fs.write_atomic`: `write` waits for the disk and takes 30 ms.
- Needs a window or keys: `platform/macos/window.rs` reads one of its own off the screen, and `hotkey.rs` hands made-up events to the callback. Nothing is sent to another app, and the clipboard of the user is never touched.
- `values::<T>(&files, n)` reads saved files and `n` changed copies of them as `T`, for functions that take one. `saved` holds the pretty and the compact JSON to the byte. `random().mostly(often, seldom)` makes rare inputs. Case files may use each other (`crate::core_settings::files()`, `compare.core.style.App`).
- A variant with one value in parentheses is `{"Name":v}` for serde and `{"Name":{"0":v}}` for `std.Json`. `case` takes the two as equal, `saved` does not (see "saved files" below).
- `json!` turns an `f32` into an `f64`, which then differs. Answer with a `#[derive(Serialize)]` struct.
- What Rust's standard library does and Blood's does not is a module without a Rust file: `core.chars`.
- Fractions are the same to the last digit. Where a sum in another order makes that impossible, `near(name, apart, ..)`, with the reason beside it.
- Before you call a module done, break one line of the port and see the comparison find it.

## Word lists

| | A lookup | In the program |
|---|---|---|
| `match word { "a" \| "about" => true ... }` | 2.5 ns for 40 words, 5.5 for 1,084 | 27 bytes a word |
| `[str; N]` with a binary search | 14 and 21 ns | 30 bytes a word |
| one sorted text, `onset.core.strings.has_line` | 43 ns for 1,084 words, 91 for 26,192 | the letters and one byte |
| Rust, `binary_search` in a slice | 16 to 40 ns | 16 bytes a word and the letters |

None of them builds anything or asks for memory at run time.

- A list up to about 1,000 words is a `match`, also one that gives a value: `-> Option<str>`. Above that Blood refuses it with `unsupported budget`; `common_words.blood` is two.
- `scripts/blood-data.py --list crates/inflect-text/src/letter.rs GREETINGS` prints a Rust list of words, or of pairs of words, as that `match`. It leaves out a word that is there twice, which Blood refuses. Do not type lists.
- The four files in `crates/inflect-text/data` are `blood/text/data/*.blood`, written by `scripts/blood-data.py`. `make blood` fails when they are stale.
- Bytes are a constant too, up to 1 MB each: `sound_alikes/network.bin` is `onset.text.data.network`, in the four parts that `network.rs` reads. It is 6 MB of source, so git ignores it. Run `scripts/blood-data.py` or `make blood` once in a new worktree before `blood check`.

## Texts between functions

- A `str` parameter lends. A function that makes text gives a `str`. One that may leave the text alone gives `Option<str>`, with `None` for "as it was", where Rust has a `Cow` or an `Option<String>`.
- What is a part of the text that was given is a `view str`, also in a struct: `smart.words.Word` is four of them in 64 bytes and copies nothing. Such a `Vec<Word>` lives as long as the text. Say `from { text }` when the function takes more than one text, or the result also borrows the others, a literal included.
- A `view str` local, or one in a struct, handed to a function whose result is kept counts as lent for as long as the result. When Blood refuses that, hand it to a small function that takes `str` and gives a `str`, or push it into a new `str`.
- A struct that holds a list of somebody else's has a `[Word]` field. With `view [Word]` its length is refused (`blood/compiler-bugs/length-of-a-view-field.md`).
- Where words stand is a `Span` of bytes. Words in lower case are a `Vec<str>`, handed on as `[str]`: up to 23 bytes ask for no memory.
- `Option<&str>` where nothing and an empty text mean the same is a `str`: `onset.core.strings.at(words, i)` is the word or "".
- A `Result` that is always `Ok` in Rust is the plain value here.
- `onset.core.strings` has `split_whitespace`, `trim_matches`, `find`, `strip_suffix` and so on with a closure or a set of characters, for every script. Those of `std.text` know ASCII, or copy.
- `VocabMatcher.empty()` answers as the Rust one does without words, so a test that needs no vocabulary passes that.

## From Rust to Blood

| Rust | Here |
|---|---|
| enum with data | `enum E { A, B { x: u64 }, C(str) }`, matched as `.B { x }`. `match` is an expression, a missing case is an error |
| `Option<T>` changed in place | A pattern cannot change what it looks at. Take the value out, or keep a plain field and a flag |
| `Result`, `?` | `fn f() -> T fails { InflectError }`, `f()?`, `f() ?? fallback`. To look at it: `(try f()) is .Err(e)`, `(try f()).ok()`, with the brackets |
| trait of the engine's surroundings | a `service`, see below. A trait for data: `impl Show for T`, `impl std.Json for T` |
| `&str`, `String` | A `str` parameter only lends. To keep it: `.clone()`, or `.to_owned()` for a `view str`. `trim`, `ascii_lower_str` and `replace` may give a view: `onset.core.chars` has `trimmed` and `ascii_lowercase` that own |
| iterator chain | a `for` loop into a `Vec`. `any` and `sort` are there |
| closure in a variable | Only if it captures nothing. One that captures goes straight into a call whose parameter is `f: T -> R`; otherwise write a `priv fn` |
| `..Default::default()` | `Settings { mode: m, ..old }`. Defaults stand beside the fields, so `Settings {}` is the default |
| `Range<usize>` | `onset.core.voice.Span` |
| newtype | `@std.Json(transparent) pub struct ModeId { pub text: str }` |
| `const LIST: &[&str]` asked with `contains` or `binary_search` | a function with a `match`, see "Word lists" |
| `const LIST: &[&str]` that is walked | `[str; N]`. A constant holds no slices |
| `LazyLock` | There are no globals. A constant, a `match` on what the Rust computed, or a field of what the caller keeps, such as `VocabMatcher` |

Saved files:

- `@derive(std.Json)` writes structs, plain variants, `rename_all`, `tag` and `None` as serde does. A default beside the field is `#[serde(default)]`. `rename: "x"` is there, `omit_empty` leaves out an empty `Option`, `str`, `Vec` or `Map`.
- By hand, with `onset.core.wire`: a variant with a value in parentheses, `skip_serializing_if` on a `bool`, and whatever falls back to a default for a value it does not know. `RewriteOutcome` and `HistoryEntry` in `core/history.blood` show all three.
- Not ported: serde also reads a struct from a list. Nothing of ours writes that.

Traps that cost time:

- `out.push(s[a..b])` into a `Vec<view str>` is refused. Give it a name first: `let word: view str = s[a..b]`.
- `??` binds looser than `==`: `(a ?? b) == c`.
- `std.text.ascii_lower_str` may lend what it was given, and then the result counts as a loan. `onset.core.chars.lowercase` and `ascii_lowercase` own theirs.
- A text cannot be cut short in place: `out = out[..n].clone()`.
- `assert` takes no message. `std.test.assert_eq(label, got, want)` names the word that failed.
- `std.text.trim`, `split_whitespace`, `lower` and `upper` know ASCII or one letter for one. Use `onset.core.chars`. Blood has Unicode 18 and Rust 1.99 has 17, so the tables there are Rust's (`compare/src/bin/char-tables.rs`).
- A list of numbers needs a type: `[0.5f32, 1.0]`. A list of `.Variant`s needs it on the `let`.
- `for x in T {}.f()` reads `{}` as the body: `(T {}).f()`.
- `a[i]` and arithmetic that overflows trap, in a release too. Say `wrapping_add` or `saturating_sub` where Rust does.
- `pow` and `exp` are not the same functions as Rust's and differ in the last bits. `sqrt`, sums and `std.simd.f32x8` in the order of Rust's eight sums are the same.
- Copying a struct over 64 bytes is a lint finding: lend it. A small one without `@derive(Copy)` is one too. Lint stays at none.
- A stack overflow is a crash and not a trap.
- A `std.sync.Channel` closes for good when its last `Sink` goes, also between two sends. Keep one for as long as somebody listens.
- `Shared` has to be handed on or given back: `.share()`, `Shared.release_with`.
- A function that fails in two ways needs its type: `let x: Option<T> = try ...`.

## What the engine asks of the system

`core/ports.blood`. The Rust has a trait and an `Arc<dyn ..>` for each.

- What there is one of is a `service`: `AudioSource`, `SttEngine`, `LlmProvider`, `FrontApp`, `TextInjector` and so on. The engine says what it `needs`, the program provides it once, and a test provides a fake as a layer. A method with a body in Rust is one here.
- What comes and goes while it runs, a speech stream or a field that was pasted into, is a small handle that copies. Its functions are on the service that made it, which also frees it (`drop_stream`, `forget_field`).
- What another thread calls is a `shareable service` of its own (`SttInterrupt`, `LlmInterrupt`). What another thread reports comes through a `std.sync.Sink<T>` into the one queue of the engine.
- There is one `LlmProvider`, and its functions take the `ProviderId`. `on_token` gives `false` to stop. A deadline is a time of the clock in nanoseconds, and whoever needs the time now is given it.
- `core` reads no environment, clock, random numbers or files: `DataPaths.resolve`, `unique_id` and `FailureReason.new` are given them.
