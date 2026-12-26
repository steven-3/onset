use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

static PASTEBOARD_SEQ: AtomicU64 = AtomicU64::new(0);

/// Resolves `inflect` (preferring `CARGO_BIN_EXE_inflect` when present on the current machine,
/// and falling back to sibling/parent directories of the test executable when cross-compiled tests
/// run in a separate environment such as Wine).
fn inflect_bin() -> PathBuf {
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
fn inflect_cmd() -> Command {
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

/// The `fake_stt_bench_worker` example from this build, in `examples/` beside the `deps/` folder
/// that holds this test. `cargo test -p inflect-cli` builds it. A targeted `cargo test --test
/// cli_bench` does not, and would find a missing or older binary, so the fake must start and report
/// the hash of the source this test was built with.
fn fake_stt_worker_bin() -> PathBuf {
    static CHECKED: OnceLock<PathBuf> = OnceLock::new();
    CHECKED
        .get_or_init(|| {
            let bin_name = format!("fake_stt_bench_worker{}", std::env::consts::EXE_SUFFIX);
            let exe = std::env::current_exe().expect("test executable path");
            let path = exe
                .parent()
                .and_then(Path::parent)
                .expect("target profile folder")
                .join("examples")
                .join(&bin_name);
            let rebuild = concat!(
                "build it with `cargo build -p inflect-cli --example fake_stt_bench_worker`, ",
                "or run `cargo test -p inflect-cli`"
            );
            assert!(path.is_file(), "{} is missing; {rebuild}", path.display());
            let out = Command::new(&path)
                .arg("--self-check")
                .output()
                .unwrap_or_else(|err| panic!("{} did not start: {err}", path.display()));
            let expected = format!(
                "ready {:016x}",
                source_hash(include_bytes!("../examples/fake_stt_bench_worker.rs"))
            );
            let said = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success() && said.trim() == expected,
                "{} did not start as expected: {}, stdout {:?}, stderr {:?}. A binary built from \
                 other source reports another hash; {rebuild}",
                path.display(),
                out.status,
                said.trim(),
                String::from_utf8_lossy(&out.stderr).trim()
            );
            path
        })
        .clone()
}

/// FNV-1a, as the fake computes it.
fn source_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn unique_temp_dir(label: &str) -> PathBuf {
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

fn write_minimal_wav(path: &Path, num_samples: usize) {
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

fn write_minimal_speech_gguf(path: &Path) {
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

fn setup_imported_speech_model(home_dir: &Path, models_dir: &Path, worker: &Path, gguf: &Path) {
    let import_out = inflect_cmd()
        .env("INFLECT_HOME", home_dir)
        .env("INFLECT_MODELS_DIR", models_dir)
        .env("INFLECT_STT_WORKER", worker)
        .args([
            "models",
            "import",
            gguf.to_str().unwrap(),
            "--kind",
            "speech",
        ])
        .output()
        .expect("import model");
    assert!(
        import_out.status.success(),
        "models import failed: {}",
        String::from_utf8_lossy(&import_out.stderr)
    );

    let use_out = inflect_cmd()
        .env("INFLECT_HOME", home_dir)
        .env("INFLECT_MODELS_DIR", models_dir)
        .env("INFLECT_STT_WORKER", worker)
        .args(["models", "use", "local-tiny-stt"])
        .output()
        .expect("select model");
    assert!(
        use_out.status.success(),
        "models use failed: {}",
        String::from_utf8_lossy(&use_out.stderr)
    );
}

#[test]
fn transcribe_and_dictate_work_end_to_end_with_fake_worker_and_fail_cleanly_without_model() {
    let root = unique_temp_dir("transcribe-dictate");
    let home_dir = root.join("home");
    let models_dir = root.join("models");
    let wav_path = root.join("sample.wav");
    write_minimal_wav(&wav_path, 3_200);
    let worker = fake_stt_worker_bin();

    // Without any model installed, transcribe fails with NoModel.
    let no_model = inflect_cmd()
        .env("INFLECT_HOME", &home_dir)
        .env("INFLECT_MODELS_DIR", &models_dir)
        .env("INFLECT_STT_WORKER", &worker)
        .args(["transcribe", wav_path.to_str().unwrap()])
        .output()
        .expect("run inflect transcribe");
    assert!(!no_model.status.success());
    let stderr = String::from_utf8_lossy(&no_model.stderr);
    assert!(
        stderr.contains("no speech model"),
        "expected missing model error, got: {stderr}"
    );

    // Import and select a tiny speech GGUF, add NoteSector vocab, and test transcribe + dictate.
    let gguf = root.join("tiny-stt.gguf");
    write_minimal_speech_gguf(&gguf);
    setup_imported_speech_model(&home_dir, &models_dir, &worker, &gguf);

    let vocab_add = inflect_cmd()
        .env("INFLECT_HOME", &home_dir)
        .env("INFLECT_MODELS_DIR", &models_dir)
        .args(["vocab", "add", "NoteSector", "--heard", "note secret"])
        .output()
        .expect("vocab add");
    assert!(vocab_add.status.success());

    let transcribe = inflect_cmd()
        .env("INFLECT_HOME", &home_dir)
        .env("INFLECT_MODELS_DIR", &models_dir)
        .env("INFLECT_STT_WORKER", &worker)
        .args(["transcribe", wav_path.to_str().unwrap(), "--mode", "clean"])
        .output()
        .expect("run transcribe");
    assert!(
        transcribe.status.success(),
        "transcribe failed: {}",
        String::from_utf8_lossy(&transcribe.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&transcribe.stdout).trim(),
        "Open NoteSector and check the crawl errors"
    );

    // Full real-time session via `inflect dictate --wav ... --mode raw --no-paste`.
    let dictate_raw = inflect_cmd()
        .env("INFLECT_HOME", &home_dir)
        .env("INFLECT_MODELS_DIR", &models_dir)
        .env("INFLECT_STT_WORKER", &worker)
        .args([
            "dictate",
            "--wav",
            wav_path.to_str().unwrap(),
            "--mode",
            "raw",
            "--no-paste",
        ])
        .output()
        .expect("run dictate raw");
    assert!(
        dictate_raw.status.success(),
        "dictate failed: {}",
        String::from_utf8_lossy(&dictate_raw.stderr)
    );
    let dictate_stdout = String::from_utf8_lossy(&dictate_raw.stdout);
    let first_line = dictate_stdout.lines().next().unwrap_or("");
    assert_eq!(first_line, "um open NoteSector and check the crawl errors");
    assert!(
        dictate_stdout.contains("delivery=clipboard"),
        "expected clipboard delivery report: {dictate_stdout}"
    );
    assert!(
        dictate_stdout.contains("release_to_insert_ms="),
        "expected timings line: {dictate_stdout}"
    );

    let _ = fs::remove_dir_all(&root);
}

/// A home with a speech model, whose helper hears `heard` in every recording.
struct Setup {
    root: PathBuf,
    home: PathBuf,
    models: PathBuf,
    wav: PathBuf,
    heard: &'static str,
}

impl Setup {
    fn new(label: &str, wav_samples: usize, heard: &'static str) -> Self {
        let root = unique_temp_dir(label);
        let setup = Self {
            home: root.join("home"),
            models: root.join("models"),
            wav: root.join("sample.wav"),
            root,
            heard,
        };
        write_minimal_wav(&setup.wav, wav_samples);
        let gguf = setup.root.join("tiny-stt.gguf");
        write_minimal_speech_gguf(&gguf);
        setup_imported_speech_model(&setup.home, &setup.models, &fake_stt_worker_bin(), &gguf);
        setup
    }

    fn start(&self, args: &[&str]) -> Child {
        inflect_cmd()
            .env("INFLECT_HOME", &self.home)
            .env("INFLECT_MODELS_DIR", &self.models)
            .env("INFLECT_STT_WORKER", fake_stt_worker_bin())
            .env("FAKE_STT_TEXT", self.heard)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start inflect")
    }

    /// Speaks for half a second, then presses Enter. Stops a command that hangs.
    fn listen(&self, args: &[&str]) -> Output {
        let wav = self.wav.to_str().unwrap();
        let mut child = self.start(&[&["--audio-wav", wav, "listen"], args].concat());
        std::thread::sleep(Duration::from_millis(500));
        // A command that refused its options has ended by now.
        let _ = child.stdin.take().unwrap().write_all(b"\n");
        for _ in 0..300 {
            if child.try_wait().unwrap().is_some() {
                return child.wait_with_output().unwrap();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        child.kill().unwrap();
        let out = child.wait_with_output().unwrap();
        panic!("listen hangs: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn settings(&self) -> String {
        fs::read_to_string(self.home.join("settings.json")).expect("settings.json")
    }
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn options_of_one_run_do_not_become_the_users_settings() {
    let setup = Setup::new("one-run", 32_000, "um hello there");
    let before = setup.settings();

    let wav = setup.wav.to_str().unwrap();
    let dictate = setup
        .start(&["dictate", "--wav", wav, "--mode", "raw", "--no-paste"])
        .wait_with_output()
        .unwrap();
    assert!(dictate.status.success(), "{dictate:?}");
    assert!(String::from_utf8_lossy(&dictate.stdout).starts_with("um hello there\n"));
    assert_eq!(setup.settings(), before, "after dictate");

    let listen = setup.listen(&["--mode", "raw"]);
    assert_eq!(String::from_utf8_lossy(&listen.stdout), "um hello there\n");
    assert_eq!(setup.settings(), before, "after listen");

    let unknown = setup.listen(&["--mode", "no-such-mode"]);
    assert!(!unknown.status.success());
}

#[test]
fn a_bench_that_is_stopped_leaves_the_users_settings() {
    let setup = Setup::new("bench-stopped", 32_000, "hello there");
    let before = setup.settings();
    let clips = setup.root.join("clips");
    fs::create_dir_all(&clips).unwrap();
    fs::copy(&setup.wav, clips.join("sample.wav")).unwrap();

    let report = setup.root.join("report");
    let mut bench = setup.start(&[
        "bench",
        clips.to_str().unwrap(),
        "--session",
        "--mode",
        "raw",
        "--report",
        report.to_str().unwrap(),
    ]);
    let mut progress = BufReader::new(bench.stderr.take().unwrap()).lines();
    assert!(progress.any(|line| line.unwrap().starts_with("[bench warmup")));
    std::thread::sleep(Duration::from_millis(200));
    bench.kill().unwrap();
    bench.wait().unwrap();
    assert_eq!(setup.settings(), before);
}

#[test]
fn listen_ends_with_an_error_when_nothing_was_said() {
    let setup = Setup::new("listen-silence", 32_000, "");
    let out = setup.listen(&[]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("no words were heard"), "{stderr}");
}

#[test]
fn listen_writes_for_the_app_named_on_the_command_line() {
    let setup = Setup::new("listen-app", 32_000, "hello there");
    let out = setup.listen(&["--app", "com.example.notes"]);
    assert!(out.status.success(), "{out:?}");
    let history = fs::read_to_string(setup.home.join("history.jsonl")).unwrap();
    assert!(history.contains("com.example.notes"), "{history}");
}

#[test]
fn bench_offline_and_session_write_reports_with_real_metrics_hashes_and_warm_cold_phases() {
    let root = unique_temp_dir("bench-session");
    let fixtures_dir = root.join("fixtures");
    let report_dir = root.join("report");
    let session_report_dir = root.join("session-report");
    let home_dir = root.join("home");
    let models_dir = root.join("models");
    fs::create_dir_all(&fixtures_dir).expect("create fixtures dir");

    fs::write(
        fixtures_dir.join("sample.txt"),
        "Open NoteSector and check the crawl errors.\n",
    )
    .expect("write transcript");
    write_minimal_wav(&fixtures_dir.join("sample.wav"), 3_200);

    let worker = fake_stt_worker_bin();
    let gguf = root.join("tiny-stt.gguf");
    write_minimal_speech_gguf(&gguf);
    setup_imported_speech_model(&home_dir, &models_dir, &worker, &gguf);

    let vocab_add = inflect_cmd()
        .env("INFLECT_HOME", &home_dir)
        .env("INFLECT_MODELS_DIR", &models_dir)
        .args(["vocab", "add", "NoteSector", "--heard", "note secret"])
        .output()
        .expect("vocab add");
    assert!(vocab_add.status.success());

    // 1. Offline bench mode succeeds with status "ok" and real WER/timings.
    let output = inflect_cmd()
        .env("INFLECT_HOME", &home_dir)
        .env("INFLECT_MODELS_DIR", &models_dir)
        .env("INFLECT_STT_WORKER", &worker)
        .args([
            "bench",
            fixtures_dir.to_str().unwrap(),
            "--report",
            report_dir.to_str().unwrap(),
            "--mode",
            "clean",
        ])
        .output()
        .expect("run inflect bench offline");
    assert!(
        output.status.success(),
        "bench offline failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let parsed: Value =
        serde_json::from_str(&fs::read_to_string(report_dir.join("report.json")).unwrap())
            .expect("parse report.json");
    assert_eq!(parsed["inflect_home"], home_dir.to_string_lossy().as_ref());
    assert_eq!(parsed["summary"]["total_fixtures"], 1);
    assert_eq!(parsed["fixtures"][0]["name"], "sample");
    assert_eq!(parsed["fixtures"][0]["status"], "ok");
    assert_eq!(parsed["fixtures"][0]["wer"], 0.0);
    assert_eq!(parsed["fixtures"][0]["timings"]["stt_ms"], 12);
    assert_eq!(parsed["model_files"].as_array().unwrap().len(), 1);
    assert_eq!(
        parsed["model_files"][0]["sha256"].as_str().unwrap().len(),
        64
    );

    // 2. Full session bench mode runs warm and cold phases across modes and records memory + metadata.
    let session_out = inflect_cmd()
        .env("INFLECT_HOME", &home_dir)
        .env("INFLECT_MODELS_DIR", &models_dir)
        .env("INFLECT_STT_WORKER", &worker)
        .args([
            "bench",
            fixtures_dir.to_str().unwrap(),
            "--session",
            "--warm-repeats",
            "2",
            "--cold-repeats",
            "1",
            "--warmup",
            "1",
            "--mode",
            "raw",
            "--mode",
            "clean",
            "--report",
            session_report_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run inflect bench session");
    assert!(
        session_out.status.success(),
        "bench session failed: {}",
        String::from_utf8_lossy(&session_out.stderr)
    );

    let session_json: Value =
        serde_json::from_str(&fs::read_to_string(session_report_dir.join("report.json")).unwrap())
            .expect("parse session report.json");
    assert_eq!(session_json["session_mode"], true);
    assert_eq!(session_json["warm_repeats"], 2);
    assert_eq!(session_json["cold_repeats"], 1);
    assert!(session_json["machine"]["cpu_cores"].as_u64().unwrap() >= 1);
    #[cfg(unix)]
    {
        assert!(session_json["load_avg_start"].is_object());
        assert!(session_json["load_avg_end"].is_object());
    }
    #[cfg(not(unix))]
    {
        assert!(session_json["load_avg_start"].is_null());
        assert!(session_json["load_avg_end"].is_null());
    }
    assert!(
        !session_json["methodology"]["includes"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        !session_json["methodology"]["excludes"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    let rows = session_json["fixtures"].as_array().unwrap();
    // 2 modes (raw, clean) x 2 phases (warm, cold) = 4 rows.
    assert_eq!(rows.len(), 4);
    for row in rows {
        assert_eq!(row["status"], "ok");
        assert!(row["timings"]["release_to_insert_ms"].is_number());
        assert!(row["timings"]["stt_ms"].is_number());
        assert!(row["timings"]["polish_ms"].is_number());
        assert!(row["timings"]["deliver_ms"].is_number());
    }
    let clean_warm = rows
        .iter()
        .find(|r| r["phase"] == "warm" && r["mode"] == "clean")
        .unwrap();
    assert_eq!(clean_warm["sample_count"], 2);
    assert_eq!(clean_warm["wer"], 0.0);

    let md_text = fs::read_to_string(session_report_dir.join("report.md")).unwrap();
    assert!(md_text.contains("## Environment"));
    assert!(md_text.contains("## Models"));
    assert!(md_text.contains("## What each number includes and excludes"));
    assert!(md_text.contains("| warm |"));
    assert!(md_text.contains("| cold |"));

    let _ = fs::remove_dir_all(&root);
}
