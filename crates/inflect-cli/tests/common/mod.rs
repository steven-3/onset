use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

static PASTEBOARD_SEQ: AtomicU64 = AtomicU64::new(0);

/// Resolves `inflect` (preferring `CARGO_BIN_EXE_inflect` when present on the current machine,
/// and falling back to sibling/parent directories of the test executable when cross-compiled tests
/// run in a separate environment such as Wine). `INFLECT_TEST_BIN` names another program to test,
/// such as the port in `blood/`.
fn inflect_bin() -> PathBuf {
    if let Some(other) = std::env::var_os("INFLECT_TEST_BIN") {
        return other.into();
    }
    let compiled = PathBuf::from(env!("CARGO_BIN_EXE_inflect"));
    if compiled.is_file() {
        return compiled;
    }
    let bin_name = format!("inflect{}", std::env::consts::EXE_SUFFIX);
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        for candidate in [
            exe_dir.join(&bin_name),
            exe_dir
                .parent()
                .map(|p| p.join(&bin_name))
                .unwrap_or_else(|| exe_dir.join(&bin_name)),
        ] {
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    compiled
}

/// Launches the CLI with clipboard-only delivery pointed at a private pasteboard, so running the
/// tests never replaces what the person last copied. Each launch gets its own pasteboard: a write
/// fails when another process takes the same pasteboard between its clear and its write.
pub fn inflect_cmd() -> Command {
    let mut cmd = Command::new(inflect_bin());
    cmd.env(
        "INFLECT_PASTEBOARD",
        format!(
            "app.inflect.tests.{}.{}",
            std::process::id(),
            PASTEBOARD_SEQ.fetch_add(1, Ordering::Relaxed)
        ),
    );
    cmd
}

pub fn unique_temp_dir(label: &str) -> PathBuf {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "inflect-e2e-{label}-{}-{nanos}-{seq}",
        std::process::id(),
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

pub fn write_minimal_wav(path: &Path, num_samples: usize) {
    let sample_rate: u32 = 16_000;
    let data_bytes = (num_samples * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..num_samples {
        let t = i as f32 / sample_rate as f32;
        let sample = ((t * 440.0 * std::f32::consts::TAU).sin() * 0.25 * i16::MAX as f32) as i16;
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    fs::write(path, wav).expect("write minimal wav");
}

pub fn write_minimal_speech_gguf(path: &Path) {
    let mut gguf = Vec::new();
    gguf.extend_from_slice(b"GGUF");
    gguf.extend_from_slice(&3_u32.to_le_bytes());
    gguf.extend_from_slice(&0_u64.to_le_bytes());
    gguf.extend_from_slice(&1_u64.to_le_bytes());
    let key = b"general.architecture";
    gguf.extend_from_slice(&(key.len() as u64).to_le_bytes());
    gguf.extend_from_slice(key);
    gguf.extend_from_slice(&8_u32.to_le_bytes());
    let val = b"whisper";
    gguf.extend_from_slice(&(val.len() as u64).to_le_bytes());
    gguf.extend_from_slice(val);
    fs::write(path, &gguf).expect("write minimal gguf");
}
