//! Thin Win32 sound playback (`PlaySoundW` from embedded WAV memory) running strictly on the
//! dedicated `inflect-sounds` thread.

use crate::process::append_shell_log;
use crate::sounds::{SoundCue, SoundWorker};
use std::io;
use std::path::PathBuf;
use std::ptr;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

/// Spawns the dedicated `inflect-sounds` thread and waits until it is parked and ready for cues.
/// Each cue logs its request to `onset-crash.log` (without any dictated words) and hands the
/// embedded WAV buffer to `PlaySoundW` with `SND_MEMORY | SND_ASYNC | SND_NODEFAULT`.
pub fn spawn_windows_sound_worker(logs_dir: Option<PathBuf>) -> io::Result<SoundWorker> {
    SoundWorker::spawn(move |cue| {
        append_shell_log(
            logs_dir.as_deref(),
            "sound",
            &format!("cue={}", cue.log_name()),
        );
        play_embedded_wav(cue);
    })
}

fn play_embedded_wav(cue: SoundCue) {
    let bytes = cue.wav_bytes();
    // SAFETY: `bytes` is a `'static`, 4-byte-aligned RIFF/WAVE buffer embedded in the binary, so
    // it stays valid for the entire life of the process even after `PlaySoundW` returns with
    // `SND_ASYNC`. With `SND_MEMORY`, `PlaySoundW` treats `pszSound` as a byte pointer to the WAV
    // image and ignores `hmod`.
    unsafe {
        let _ = PlaySoundW(
            bytes.as_ptr().cast(),
            ptr::null_mut(),
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}
