# `ordinary_words.txt`

About 26,000 lower-case English words, sorted, one a line. `src/learn/ordinary.rs` asks it whether a word Onset heard is an ordinary one, so that learning a name never rewrites that word everywhere.

It is a part of the iPhone keyboard's word file (`apps/ios/Keyboard/Keys/words.bin`, built by `scripts/ios-words/build.py`): the lower-case words with a score of 60 or more, without the ones marked offensive and without a few first names. It holds no sentences. The sources and their licences are in [`apps/ios/THIRD_PARTY.md`](../../../apps/ios/THIRD_PARTY.md), under "The word list".

# `known_names.txt`

Countries and who comes from them, American states, large cities and common English first names, in lower case, sorted, one a line, written down for Onset. A recognizer that writes "Germany" did hear Germany: with "Gemini" in the window in front, `src/nearby/place.rs` leaves it alone unless the two sound almost the same.
