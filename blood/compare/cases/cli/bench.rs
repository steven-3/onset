use crate::table::Module;
use crate::texts::Random;
use inflect_core::Timings;
use open_cli::bench::inside::{self as rust, Clip, Play, Row, Said};
use open_cli::metrics::{LoadAverage, MachineMetadata, ModelFileInfo, ProcessMemSnapshot};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;

#[derive(Serialize, Deserialize)]
struct Pair {
    right: Vec<String>,
    said: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Inputs {
    paths: Vec<String>,
    exact: bool,
}

fn number(random: &mut Random) -> u32 {
    match random.below(12) {
        0 => 0,
        1 => u32::MAX - random.below(2) as u32,
        _ => random.below(5_000) as u32,
    }
}

fn maybe(random: &mut Random) -> Option<u32> {
    (!random.one_in(6)).then(|| number(random))
}

fn memory(random: &mut Random) -> Option<ProcessMemSnapshot> {
    let mut bytes = || random.next() >> (20 + random.below(30));
    let text = json!({ "pid": 7, "rss_bytes": bytes(), "phys_footprint_bytes": bytes(), "peak_phys_footprint_bytes": bytes(), "pageins": bytes(), "diskio_bytesread": bytes() });
    let there = serde_json::from_value(text).unwrap();
    (!random.one_in(4)).then_some(there)
}

pub fn cases(module: &mut Module) {
    let texts = module.some_texts(3_000);
    let mut random = module.random();
    module.case("words", module.texts(), |text| rust::words(text));
    let sentences: Vec<Pair> = (0..20_000)
        .map(|_| {
            let mut some = |n: usize| (0..random.below(n)).map(|_| (*random.pick(&["a", "b", "the", "it's", "é"])).to_owned()).collect();
            Pair { right: some(14), said: some(14) }
        })
        .collect();
    module.case("errors", sentences, |it| rust::errors(&it.right, &it.said));

    let mut random = module.random();
    let plays: Vec<Play> = (0..3_000)
        .map(|_| {
            let random = &mut random;
            let clip = |random: &mut Random, n: usize| Clip { name: format!("clip_{n}"), wav: (!random.one_in(7)).then(|| format!("/x/{n}.wav")), text: random.pick(&texts).clone() };
            let rows: Vec<Row> = (0..random.below(4))
                .map(|n| Row {
                    name: format!("row_{n}{}", random.pick(&["", "|", "_a_long_name_for_a_row"])),
                    source: (*random.pick(&["fixtures", "spike:rates", ""])).to_owned(),
                    clips: (0..random.below(5)).map(|n| clip(random, n)).collect(),
                })
                .collect();
            let of_rows: Vec<String> = rows.iter().flat_map(|row| row.clips.iter().map(|clip| clip.text.clone())).collect();
            let said = (0..1 + random.below(12))
                .map(|_| Said {
                    status: (*random.pick(&["ok", "ok", "ok", "error"])).to_owned(),
                    raw: random.pick(&texts).clone(),
                    text: if of_rows.is_empty() || random.one_in(3) { random.pick(&texts).clone() } else { random.pick(&of_rows).clone() },
                    audio_ms: number(random),
                    timings: Timings {
                        key_down_to_first_sample_ms: maybe(random),
                        stt_ms: maybe(random),
                        polish_ms: maybe(random),
                        deliver_ms: maybe(random),
                        release_to_insert_ms: maybe(random),
                    },
                    main: memory(random),
                    stt: memory(random),
                    llm: memory(random),
                })
                .collect();
            let modes: Vec<String> = ["clean", "professional", "raw"][..1 + random.below(3)].iter().map(|&it| it.to_owned()).collect();
            Play {
                rows,
                modes,
                said,
                repeat: 1 + random.below(4) as u32,
                session: random.one_in(2),
                warm_repeats: random.below(8) as u32,
                cold_repeats: random.below(3) as u32,
                warmup: random.below(3) as u32,
                exact_per_clip: random.one_in(3),
                load: (!random.one_in(4)).then(|| LoadAverage { one_min: random.below(4_000) as f64 / 128.0, five_min: random.below(64) as f64 / 64.0, fifteen_min: 0.125 }),
                machine: MachineMetadata {
                    os: "macos".to_owned(),
                    os_version: (!random.one_in(3)).then(|| "27.2".to_owned()),
                    arch: "aarch64".to_owned(),
                    cpu_brand: (!random.one_in(3)).then(|| "Chip | 4".to_owned()),
                    cpu_cores: number(random),
                    total_memory_bytes: (!random.one_in(3)).then(|| random.next() >> random.below(50)),
                    gpu_adapters: if random.one_in(2) { Vec::new() } else { vec!["A".to_owned(), "B".to_owned()] },
                },
                model: (!random.one_in(3)).then(|| "a-model".to_owned()),
                model_files: (0..random.below(3))
                    .map(|n| ModelFileInfo {
                        id: format!("m{n}"),
                        kind: "speech".to_owned(),
                        name: random.pick(&texts).clone(),
                        path: format!("/m/{n}.gguf"),
                        size_bytes: random.next() >> random.below(60),
                        sha256: "ab".repeat(32),
                    })
                    .collect(),
                folders: (0..1 + random.below(2)).map(|n| format!("/fixtures {n}")).collect(),
                at: random.next() >> 22,
            }
        })
        .collect();
    module.case("report", plays, rust::report);

    // Folders and lists as they are on the disk.
    let dir = std::env::temp_dir().join(format!("onset-blood-bench-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let folder = dir.join("clips");
    fs::create_dir_all(folder.join("a_folder.wav")).unwrap();
    for (name, bytes) in [
        ("one.wav", &b"x"[..]), ("one.txt", b" It's one.\n"), ("two.txt", b"Two"), ("three.wav", b""), ("README.md", b"no"), (".hidden.wav", b"x"), (".txt", b"x"),
        ("Four.WAV", b"x"), ("five.tar.wav", b"x"), ("\u{e9}.txt", "caf\u{e9} \u{a0}".as_bytes()), ("no-end", b"x"),
    ] {
        fs::write(folder.join(name), bytes).unwrap();
    }
    let bad = dir.join("bad");
    fs::create_dir_all(&bad).unwrap();
    fs::write(bad.join("x.txt"), b"\xff\xfe").unwrap();
    fs::create_dir_all(dir.join("empty")).unwrap();
    let whole = json!({
        "duration": { "ten": { "wav": "clips/one.wav", "reference": " Ten words " }, "a": { "wav": folder.join("one.wav"), "reference": "" } },
        "synthetic_rates": [
            { "id": "r2", "rate": 200, "wav": "none.wav", "reference": "x y" }, { "id": "r1", "rate": 90, "wav": "clips/three.wav", "reference": "z" },
            { "id": "r3", "rate": 200, "wav": "clips/one.wav", "reference": "more" },
        ],
        "librispeech": [{ "id": "l", "wav": "clips/one.wav", "reference": "said it" }, { "id": "k", "wav": "../clips/one.wav", "reference": "\u{e9}" }],
        "pause": { "combined_wav": "clips/one.wav", "combined_text": "a - b" }, "more": 1,
    });
    // serde also takes a list for the whole, which Blood refuses. Nobody writes that.
    let mut lists: Vec<String> = vec!["{}".to_owned(), String::new(), "7".to_owned(), whole.to_string()];
    for lost in ["duration", "synthetic_rates", "librispeech", "pause"] {
        let mut part = whole.clone();
        part.as_object_mut().unwrap().remove(lost);
        lists.push(part.to_string());
        part[lost] = serde_json::Value::Null;
        lists.push(part.to_string());
    }
    let mut inputs: Vec<Inputs> = Vec::new();
    for (n, list) in lists.iter().enumerate() {
        let path = dir.join(format!("list_{n}.json"));
        fs::write(&path, list).unwrap();
        for exact in [false, true] {
            inputs.push(Inputs { paths: vec![path.to_string_lossy().into_owned()], exact });
        }
    }
    for name in ["clips", "clips/", "clips/.", "clips/../clips", "bad", "empty", "nowhere", ""] {
        let path = dir.join(name).to_string_lossy().into_owned();
        inputs.push(Inputs { paths: vec![path.clone()], exact: false });
        inputs.push(Inputs { paths: vec![dir.join("clips").to_string_lossy().into_owned(), path], exact: true });
    }
    inputs.push(Inputs { paths: vec!["../../fixtures".to_owned()], exact: false });
    inputs.push(Inputs { paths: vec!["fixtures".to_owned()], exact: false });
    module.case("rows", inputs, |it| match rust::rows(&it.paths, it.exact) {
        Ok(rows) => json!({ "rows": rows, "error": null }),
        // The JSON readers word what is wrong in a file differently.
        Err(error) => json!({ "rows": [], "error": first_words(&error.to_string()) }),
    });
    let _ = fs::remove_dir_all(&dir);
}

fn first_words(error: &str) -> String {
    match error.find("failed to parse fixture manifest") {
        Some(_) => "failed to parse fixture manifest".to_owned(),
        None => error.to_owned(),
    }
}
