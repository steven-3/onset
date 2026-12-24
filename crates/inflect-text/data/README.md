# `ordinary_words.txt`

About 26,000 lower-case English words, sorted, one a line. `src/learn/ordinary.rs` asks it whether a word Onset heard is an ordinary one, so that learning a name never rewrites that word everywhere.

It is a part of the iPhone keyboard's word file (`apps/ios/Keyboard/Keys/words.bin`, built by `scripts/ios-words/build.py`): the lower-case words with a score of 60 or more, without the ones marked offensive and without a few first names. It holds no sentences. The sources and their licences are in [`apps/ios/THIRD_PARTY.md`](../../../apps/ios/THIRD_PARTY.md), under "The word list".

# `everyday_words.txt`

About 7,600 of the words above, the ones with a score of 95 or more: what people say every day. A word that is ordinary and not in here ("clawed") may be a misheard name, one that is in here ("cloud") is most likely meant.

# `known_names.txt`

About 1,900 names in lower case that are no ordinary word, sorted: the words with a capital and a score of 75 or more in the same file, and countries, who comes from them, American states, large cities and common first names that are not in it, written down for Onset. A recognizer knows how to write these and heard what it wrote. So `src/vocab.rs` does not take one for a misheard name of the vocabulary, and with "Gemini" in the window in front `src/nearby/place.rs` leaves "Germany" alone.
