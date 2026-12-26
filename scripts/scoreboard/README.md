# The scoreboard

One test that says how good Onset is, from speech to finished text. A change to the rules, a prompt,
a model or the speech path is judged by all of it, not by the phrase that prompted it.

```sh
cargo build --release -p inflect-stt --features native --bin inflect-stt-worker
cargo build --release -p inflect-llm --features local-llama-worker --bin inflect-llm-worker
cargo build --release -p inflect-engine --example scoreboard

scripts/scoreboard/score.py run --label rules --llm none    # rules alone, about a second
scripts/scoreboard/score.py run --label base                # with the recommended language model
scripts/scoreboard/score.py run --label mine --bin path/to/other/target/release
scripts/scoreboard/score.py compare base mine
scripts/scoreboard/score.py show mine mail-04
scripts/scoreboard/score.py check                           # after editing the cases
scripts/scoreboard/score.py rejudge base mine               # after editing cases or points, without a run
```

Runs go to `.audit/scoreboard/runs` (or `SCOREBOARD_OUT`), as a page to read and a file with every
case. Models come from the app's models folder (or `SCOREBOARD_MODELS`) and are never changed: each
run works on a temporary copy that takes no space, with its own `INFLECT_HOME` and pasteboard.

## The dictations

`fixtures/scoreboard/open.txt` and `held.txt` hold 327 made-up dictations, about half each, from one word to two minutes. People
and companies are invented; tools have their real names. English only.

**Tune on `open.txt`. Never read `held.txt` while you work, and never print its texts.** The page
shows the worst cases of the open half only. When `open` goes up and `held` does not, the change
learned the test.

```
@ mail-16 mail scratch                 the id, where it goes (places.tsv), tags
said: Can we push the review ...       what was said, as a perfect recognizer that changes nothing
                                       would write it: numbers in words, fillers and restarts in place
want: Let's keep the review ...        what an excellent assistant would have written
or: Let's keep it tomorrow ...         another text that is just as good
must: only if; don't                   words that carry meaning and must be there (a ~ b for either)
never: scratch that; next week         words that must be gone
```

In `want`, `[so]` may be there or not, and `{pm|p.m.}` may be either. Names, numbers, files, versions
and addresses in `want` are found by themselves and need no `must`.

## Points

Each dictation starts with 100. A part that does not apply (no name in it, no filler said) is left
out, and the rest counts for more.

| Part | Weight | Counts |
|---|---|---|
| words | 30 | word errors against the closest right text. One in three wrong is worth nothing |
| names and numbers | 20 | share that is right. Right and written another way ("use effect") is worth half |
| meaning | 20 | half is lost for each needed word gone, taken-back word left, or word nobody said |
| filler | 10 | share of the fillers and doubled words that is gone |
| layout | 10 | list and its length, greeting and sign-off on their own lines, paragraphs |
| marks | 10 | full stops, question marks, capitals; a comma counts a quarter |

*Ready* is the share of dictations with nothing to correct, commas aside. In chat and messages, full
stops, commas and first capitals are free either way. In a search field capitals and the question mark
are free, and a full stop is a mistake. Numbers up to a hundred and round ones may be words.

In a run with speech every loss is laid at the door of the speech model (it was said and not heard)
or of the clean-up (it was heard and did not come out).

`compare` draws the cases again 2,000 times. "Sure" means the change keeps its sign in 95 of 100
draws; anything else may be chance.

By default the language model may take its time, so that a busy computer does not change the texts,
and the page says how many rewrites took longer than the app waits (Clean and
Prompt 400 ms, others 2,500 ms).
`--limits` holds it to those.

## Speech

```sh
scripts/scoreboard/score.py speak                                            # system voices
scripts/scoreboard/score.py trouble                                          # every 4th clip made hard
scripts/scoreboard/score.py run --label s-base --wavs .audit/scoreboard/wav
scripts/scoreboard/score.py run --label s-pk --wavs .audit/scoreboard/wav --speech parakeet-unified-en-0.6b
scripts/scoreboard/score.py run --label s-noise --wavs .audit/scoreboard/wav-noise     # wav-soft, wav-voice
scripts/scoreboard/score.py run --label mine --heard s-base                  # clean up the same words again
scripts/scoreboard/score.py run --label time --wavs .audit/scoreboard/wav --session --every 12
```

`trouble` needs numpy. It mixes a cafe 8 dB under the speaker, a voice at -45 dBFS with hiss, and
another person 9 dB under the speaker. The words come from the fixed seeds in `trouble.py`.

A tsv works in place of the folder: columns `file` (or `wav`) and `reference` (or `text`), and if you
like `id`, `kind` and `split`. Its clips are judged on words and names only.

Files are transcribed whole. A model that streams in the app (Parakeet) can write slightly other text
there; `--session` plays the clip at speaking pace through a real dictation and shows both the text
and the time from release to text. The key goes up with the last word: the silence at the end is cut.
On 30 clips the two ways wrote the same text 24 times, with 13 and 15 wrong words in all. System voices speak more clearly than people. They compare
versions and models on the same words; real recordings say how good a speech model is.

Memory is what Activity Monitor counts for each process at its highest. Model files that are only
mapped are not in it.

## Any other model

```sh
--llm any.gguf | none          --speech any.gguf          --words names.tsv
--clean-cmd 'python3 my_model.py'      in place of the language model
--stt-cmd 'my-recognizer {in}'         in place of the speech model
```

A command with `{in}` runs once per case, with the path of a text or wav file there, and prints the
text. Without, it runs once, reads a JSON object per line (`id`, and `wav` or `text`, `app`, `place`,
`style`) and writes one per line (`id`, `text`, and `ms` if it likes). `--clean-input` says whether a
clean-up command gets what the rules wrote (`rules`) or what was heard (`heard`).
