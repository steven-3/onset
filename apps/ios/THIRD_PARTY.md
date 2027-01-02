# Third-party code and data in Onset for iPhone

Onset itself is under the [MIT license](../../LICENSE). This page names what is in the iPhone app and was made by others, with its license.

## Blood in the text engine

The text engine is written in [Blood](https://github.com/anomalyco/blood) 0.0.25, whose standard library and runtime are linked with it into the app and the keyboard. MIT, Copyright (c) 2026 Anomaly, under the text below. Its Unicode tables are Copyright © 1991-2026 Unicode, Inc., under the [Unicode License V3](https://www.unicode.org/license.txt).

## Rust code in the text engine

Only in an app that was built with `ONSET_TEXT_ENGINE=rust`. Linked into `libinflect_mobile.a`, and from there into the app, the keyboard and the widgets. Unchanged.

| Package | Version | License | Notice |
| --- | --- | --- | --- |
| [uniffi, uniffi_core](https://github.com/mozilla/uniffi-rs) | 0.33.0 | MPL-2.0 | Source at the link, under the [Mozilla Public License 2.0](https://mozilla.org/MPL/2.0/) |
| [bytes](https://github.com/tokio-rs/bytes) | 1.12.2 | MIT | Copyright (c) 2018 Carl Lerche |
| [memchr](https://github.com/BurntSushi/memchr) | 2.8.4 | MIT or Unlicense | Copyright (c) 2015 Andrew Gallant |
| [static_assertions](https://github.com/nvzqz/static-assertions-rs) | 1.1.0 | MIT or Apache-2.0 | Copyright (c) 2017 Nikolai Vazquez |
| [anyhow](https://github.com/dtolnay/anyhow) | 1.0.105 | MIT or Apache-2.0 | David Tolnay |
| [thiserror](https://github.com/dtolnay/thiserror) | 2.0.21 | MIT or Apache-2.0 | David Tolnay |
| [serde, serde_core](https://github.com/serde-rs/serde) | 1.0.230 | MIT or Apache-2.0 | Erick Tryzelaar and David Tolnay |
| [Rust standard library](https://github.com/rust-lang/rust) | 1.99.1 | MIT or Apache-2.0 | The Rust Project Developers |

The MIT license, for Blood and the packages above that are under it:

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## The word list, `Keyboard/Keys/words.bin`

Built by `scripts/ios-words/build.py`. The file holds words, how common they are and which word follows which. It holds no sentences.

| Source | Used for | License |
|---|---|---|
| Android Open Source Project, LatinIME dictionaries `en` and `en_US` | words, how common they are, which are offensive | Apache License 2.0. Copyright 2008 The Android Open Source Project |
| ENABLE word list | words the list above lacks | Public domain |
| US Census Bureau, frequent names of 1990 | names | Public domain, work of the US government |
| Tatoeba, English sentences, https://tatoeba.org | how common words and pairs are | CC BY 2.0 FR. Copyright the contributors of Tatoeba |
| SODA, https://huggingface.co/datasets/allenai/soda | how common words and pairs are | CC BY 4.0. Hyunwoo Kim and others, Allen Institute for AI |
| OpenAssistant Conversations (OASST1), https://huggingface.co/datasets/OpenAssistant/oasst1 | how common words and pairs are | Apache License 2.0. Copyright the OpenAssistant contributors |

`Keyboard/Keys/letters.bin` is made from this file by `scripts/ios-words/letters.py`: how likely each letter is after two others.

Changes: words that need keys other than letters are left out, counts from the sources are mixed, words are marked hidden, and some newer words were added by hand (`scripts/ios-words/modern.txt`).

## The network for words that sound the same, `crates/inflect-text/src/smart/sound_alikes/network.bin`

Our own, trained from nothing by `scripts/sound-alikes`. It is in the text engine, so the Mac and Windows apps have it too. The files hold word numbers, how common some words are, and weights. They hold no sentences.

| Source of the text it learned from | License |
|---|---|
| Tatoeba, English sentences, https://tatoeba.org | CC BY 2.0 FR. Copyright the contributors of Tatoeba |
| SODA, https://huggingface.co/datasets/allenai/soda | CC BY 4.0. Hyunwoo Kim and others, Allen Institute for AI |
| OpenAssistant Conversations (OASST1), https://huggingface.co/datasets/OpenAssistant/oasst1 | Apache License 2.0. Copyright the OpenAssistant contributors |
| Cosmopedia 100k, https://huggingface.co/datasets/HuggingFaceTB/cosmopedia-100k | Apache License 2.0. Hugging Face |
| Glaive code assistant, https://huggingface.co/datasets/glaiveai/glaive-code-assistant | Apache License 2.0. Glaive AI |
| UltraChat 200k, https://huggingface.co/datasets/HuggingFaceH4/ultrachat_200k | MIT. Ning Ding and others, Tsinghua University, and Hugging Face |

## The swipe model, `Keyboard/Keys/swipes.bin`, and the swipes in `Tests/Keys`

The model is our own, trained from nothing by `scripts/ios-words/train.py` on swipes from https://huggingface.co/datasets/futo-org/swipe.futo.org. No FUTO model or library is used. `human-swipes.bin` and `everyday-swipes.bin` hold 600 of those swipes each, for the tests.

> MIT License
>
> Copyright (c) 2025 FUTO
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## The model that tells voices apart, `Model/SpeakerVoice.mlpackage`

ReDimNet2-B0, the weights `b0-vox2-lm.pt` of release 1.0.0 of https://github.com/PalabraAI/redimnet2, for "Write only my voice". Trained by its authors on VoxCeleb2, https://www.robots.ox.ac.uk/~vgg/data/voxceleb (CC BY 4.0).

Changes: converted to Core ML by `scripts/ios-own-voice/convert.py`, for 2 seconds of sound at a time, the network in 16 bits. SHA-256 of the weights it was made from: `4b5a8c00f813ab0d92fc81ea7c504475d8201bed608fb2c6aaba65be723e9c61`.

> MIT License
>
> Copyright (c) 2026 Palabra.ai
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## The emoji, `Keyboard/Keys/emoji.txt`

Built by `scripts/ios-words/emoji.py` from Unicode's list of emoji, https://www.unicode.org/Public/18.0.0/emoji/emoji-test.txt, and the English names and search words of the Unicode CLDR, https://github.com/unicode-org/cldr-json. The file holds characters and words; the pictures are iOS's own.

Changes: the emoji are grouped as on Apple's keyboard, those with a skin tone are left out and made from the plain one, and words that repeat the name are dropped.

> UNICODE LICENSE V3
>
> COPYRIGHT AND PERMISSION NOTICE
>
> Copyright © 1991-2026 Unicode, Inc.
>
> NOTICE TO USER: Carefully read the following legal agreement. BY DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of data files and any associated documentation (the "Data Files") or software and any associated documentation (the "Software") to deal in the Data Files or Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, and/or sell copies of the Data Files or Software, and to permit persons to whom the Data Files or Software are furnished to do so, provided that either (a) this copyright and permission notice appear with all copies of the Data Files or Software, or (b) this copyright and permission notice appear in associated Documentation.
>
> THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF THIRD PARTY RIGHTS.
>
> IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES, OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA FILES OR SOFTWARE.
>
> Except as contained in this notice, the name of a copyright holder shall not be used in advertising or otherwise to promote the sale, use or other dealings in these Data Files or Software without prior written authorization of the copyright holder.
