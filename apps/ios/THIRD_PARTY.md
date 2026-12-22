# Third-party code and data in Onset for iPhone

Onset is MIT, see [LICENSE](../../LICENSE). This page names what is in the iPhone app and was made by others, with its licence.

Rules for adding to it: MIT, Apache-2.0, BSD, CC-BY or public domain only, never GPL or AGPL. Say what it is, where it came from, which version, which licence, and what we changed. Copy the notice the licence asks for.

## Rust code in the text engine

Linked into `libinflect_mobile.a`, and from there into the app, the keyboard and the widgets. Unchanged.

| Package | Version | Licence | Notice |
| --- | --- | --- | --- |
| [uniffi, uniffi_core](https://github.com/mozilla/uniffi-rs) | 0.33.0 | MPL-2.0 | Source at the link, under the [Mozilla Public License 2.0](https://mozilla.org/MPL/2.0/) |
| [bytes](https://github.com/tokio-rs/bytes) | 1.12.2 | MIT | Copyright (c) 2018 Carl Lerche |
| [memchr](https://github.com/BurntSushi/memchr) | 2.8.4 | MIT or Unlicense | Copyright (c) 2015 Andrew Gallant |
| [static_assertions](https://github.com/nvzqz/static-assertions-rs) | 1.1.0 | MIT or Apache-2.0 | Copyright (c) 2017 Nikolai Vazquez |
| [anyhow](https://github.com/dtolnay/anyhow) | 1.0.105 | MIT or Apache-2.0 | David Tolnay |
| [thiserror](https://github.com/dtolnay/thiserror) | 2.0.21 | MIT or Apache-2.0 | David Tolnay |
| [serde, serde_core](https://github.com/serde-rs/serde) | 1.0.230 | MIT or Apache-2.0 | Erick Tryzelaar and David Tolnay |
| [Rust standard library](https://github.com/rust-lang/rust) | 1.99.1 | MIT or Apache-2.0 | The Rust Project Developers |

The MIT licence, for the packages above that are under it:

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

<!-- Each part of the app adds its own section below. -->
