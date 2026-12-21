# Onset macOS app

Onset is a native macOS app with a workspace and a menu bar popover. Open Onset from the Dock or switch to it with Command-Tab. Closing the window keeps dictation available. Press Command-Q to quit.

The app connects to `crates/inflect-ffi` through UniFFI and contains UI code only. Audio capture, speech recognition, text cleanup, and text insertion run inside the Rust core. See [SHELL.md](SHELL.md) for how to build, run and check it.
