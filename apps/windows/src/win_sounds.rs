//! Plays the recording sounds with `PlaySoundW`, on the `inflect-sounds` thread only.

use crate::process::append_shell_log;
use crate::sounds::{SoundWorker, play_logged};
use std::io;
use std::path::PathBuf;
use std::ptr;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

/// Starts the sound thread. Each cue leaves a `[sound]` line in `onset-crash.log`.
pub fn spawn_windows_sound_worker(logs_dir: Option<PathBuf>) -> io::Result<SoundWorker> {
    SoundWorker::spawn(move |cue| {
        play_logged(cue, play_wav, |line| {
            append_shell_log(logs_dir.as_deref(), "sound", line);
        });
    })
}

fn play_wav(wav: &'static [u8]) -> bool {
    // SAFETY: With `SND_MEMORY` the name is a pointer to a WAV file in memory. `SND_ASYNC` reads
    // it after the call returns, and `wav` lives as long as the process.
    unsafe {
        PlaySoundW(
            wav.as_ptr().cast(),
            ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        ) != 0
    }
}
