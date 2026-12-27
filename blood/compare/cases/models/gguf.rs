use crate::table::Module;
use crate::texts::Random;
use crate::wire::{Reply, Seen, Server, Told};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use open_models::gguf::{inspect_gguf_bytes, inspect_gguf_file, inspect_remote_gguf};
use serde::{Deserialize, Serialize};

/// One value with its type, and lists of them.
fn value(random: &mut Random, words: &[String], of: u32, depth: usize) -> Vec<u8> {
    let mut out = Vec::new();
    match of {
        0 | 1 => out.push(random.next() as u8),
        7 => out.push(*random.pick(&[0, 1, 1, 2, 255])),
        2 | 3 => out.extend((random.next() as u16).to_le_bytes()),
        4..=6 => out.extend((random.next() as u32).to_le_bytes()),
        10..=12 => out.extend(random.next().to_le_bytes()),
        8 => out.extend(text(random, words)),
        9 => {
            let of: u32 = if depth > 5 { 0 } else { *random.mostly(&[8, 0, 4, 5], &[9, 9, 9, 12, 77]) };
            let count = random.below(6);
            out.extend(of.to_le_bytes());
            out.extend(length(random, count));
            for _ in 0..count {
                out.extend(value(random, words, of, depth + 1));
            }
        }
        _ => {}
    }
    out
}

/// A length, now and then one that is not true.
fn length(random: &mut Random, len: usize) -> [u8; 8] {
    let wrong = [0, 1, 511, 513, 65_537, 8_193, 1 << 31, 1 << 40, 1 << 61, 1 << 62, 1 << 63, u64::MAX, u64::MAX - 7, u64::MAX / 8 + 1];
    if random.one_in(250) { random.pick(&wrong).to_le_bytes() } else { (len as u64).to_le_bytes() }
}

fn text(random: &mut Random, words: &[String]) -> Vec<u8> {
    let mut text = if random.one_in(40) { "x".repeat(*random.pick(&[127, 128, 129, 8_192, 8_193, 65_536, 65_537])).into_bytes() } else { random.pick(words).clone().into_bytes() };
    if random.one_in(40) {
        text.push(0xff);
    }
    let mut out = length(random, text.len()).to_vec();
    out.extend(text);
    out
}

fn file(random: &mut Random, arches: &[String], words: &[String]) -> Vec<u8> {
    let arch = random.pick(arches).clone();
    let mut notes: Vec<Vec<u8>> = Vec::new();
    let mut note = |random: &mut Random, key: &str, of: u32, seldom: &[u32]| {
        let of = if random.one_in(12) { *random.pick(seldom) } else { of };
        let mut out = length(random, key.len()).to_vec();
        out.extend(key.as_bytes());
        out.extend(of.to_le_bytes());
        out.extend(if key == "general.architecture" && of == 8 {
            let mut out = (arch.len() as u64).to_le_bytes().to_vec();
            out.extend(arch.as_bytes());
            out
        } else if key == "general.type" && of == 8 && !random.one_in(4) {
            let mut out = 5_u64.to_le_bytes().to_vec();
            out.extend(random.pick(&[b"model", b"Model", b"MODEL"]).as_slice());
            out
        } else {
            value(random, words, of, 0)
        });
        notes.push(out);
    };
    let odd = [0, 1, 2, 4, 6, 7, 8, 9, 10, 12, 13, 99];
    let some = |random: &mut Random| !random.one_in(3);
    if !random.one_in(12) { note(random, "general.architecture", 8, &odd) }
    for key in ["general.name", "general.license"] { if some(random) { note(random, key, 8, &odd) } }
    if random.one_in(3) { note(random, "general.type", 8, &odd) }
    if some(random) { note(random, "general.file_type", 4, &odd) }
    if some(random) { note(random, "general.languages", 9, &odd) }
    for key in ["stt.capability.streaming", "stt.capability.word_timestamps"] { if random.one_in(3) { note(random, key, 7, &odd) } }
    for key in [".block_count", ".context_length", ".embedding_length"] { if some(random) { note(random, &format!("{arch}{key}"), 4, &odd) } }
    for _ in 0..random.below(4) {
        let key = random.pick(words).clone();
        let of = *random.pick(&odd[..10]);
        note(random, &key, of, &odd);
    }
    if random.one_in(12) { note(random, "clip.vision", 7, &odd) }
    if random.one_in(6) { note(random, "tokenizer.tokens", 9, &odd) }
    for _ in 0..random.below(4) {
        let (a, b) = (random.below(notes.len()), random.below(notes.len()));
        notes.swap(a, b);
    }
    let mut out = random.mostly(&[*b"GGUF"], &[*b"GGUF", *b"GGML", *b"gguf"]).to_vec();
    out.extend(random.mostly(&[3_u32], &[2, 2, 1, 4, 0x0300_0000]).to_le_bytes());
    out.extend(random.mostly(&[7_u64], &[0, u64::MAX]).to_le_bytes());
    let count = notes.len() as u64;
    out.extend(random.mostly(&[count], &[0, count + 1, u64::MAX, count.saturating_sub(1)]).to_le_bytes());
    out.extend(notes.concat());
    match random.below(12) {
        0 => out.truncate(random.below(out.len() + 1)),
        1 => {
            let at = random.below(out.len());
            out[at] ^= 1 << random.below(8);
        }
        2 => out.extend([0; 100]),
        _ => {}
    }
    out
}

#[derive(Serialize, Deserialize)]
struct Remote {
    base: String,
    path: String,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let words: Vec<String> = module.literals().iter().filter(|word| !word.contains(' ') && word.len() < 40).cloned().collect();
    let arches: Vec<String> = words.iter().filter(|word| word.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')).cloned().collect();
    let files: Vec<Vec<u8>> = (0..20_000).map(|_| file(&mut random, &arches, &words)).collect();
    let known = files.iter().filter(|file| inspect_gguf_bytes(file).is_ok_and(|found| found.kind.as_model_kind().is_some())).count();
    assert!((3_000..17_000).contains(&known), "{known} files hold a model");
    module.case("bytes", files.iter().map(|file| STANDARD.encode(file)), |file| {
        Told::new(inspect_gguf_bytes(&STANDARD.decode(file).unwrap()), Vec::new())
    });

    let folder = std::env::temp_dir().join(format!("onset-compare-gguf-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let long = |random: &mut Random, size: usize| {
        // A long list first, so that what matters is far into the file.
        let mut out = b"GGUF\x03\0\0\0\x01\0\0\0\0\0\0\0\x02\0\0\0\0\0\0\0\x01\0\0\0\0\0\0\0k\x09\0\0\0\0\0\0\0".to_vec();
        out.extend((size as u64).to_le_bytes());
        out.resize(out.len() + size, 7);
        out.extend(20_u64.to_le_bytes());
        out.extend(b"general.architecture\x08\0\0\0");
        let arch = random.pick(&["whisper", "qwen3", "bert"]);
        out.extend((arch.len() as u64).to_le_bytes());
        out.extend(arch.as_bytes());
        out
    };
    let mut paths: Vec<String> = files.iter().take(400).enumerate().map(|(n, file)| {
        let path = folder.join(format!("{n}.gguf"));
        std::fs::write(&path, file).unwrap();
        path.to_str().unwrap().to_owned()
    }).collect();
    for size in [0, 100, 8_000, 8_192, 100_000, 3_000_000] {
        let path = folder.join(format!("long-{size}.gguf"));
        std::fs::write(&path, long(&mut random, size)).unwrap();
        paths.push(path.to_str().unwrap().to_owned());
    }
    paths.extend([folder.join("none.gguf"), folder.clone()].map(|path| path.to_str().unwrap().to_owned()));
    module.case("file", paths, |path| Told::new(inspect_gguf_file(path.as_ref()), Vec::new()));
    std::fs::remove_dir_all(&folder).unwrap();

    let server = Server::start();
    let mut remotes: Vec<Remote> = Vec::new();
    for n in 0..160 {
        let file = if n % 4 == 0 { let size = *random.pick(&[10, 65_000, 70_000, 260_000, 900_000, 1_100_000, 2_000_000]); long(&mut random, size) } else { files[n].clone() };
        let ranges = !random.one_in(5);
        let odd = *random.mostly(&[0], &[404, 416, 500]);
        let how = Reply::new(0, vec![0; 50]).sent(&mut random);
        let hops = *random.mostly(&[0], &[1, 3, 10, 11]);
        let lost = random.one_in(20);
        let base = server.script(move |seen: &Seen, _| {
            let hop: usize = seen.path.rsplit('/').next().unwrap().parse().unwrap_or(0);
            if hop < hops {
                let reply = Reply::new(302, "moved");
                return if lost { reply } else { reply.header("location", &format!("{{here}}/go/{}", hop + 1)) };
            }
            if odd != 0 { return Reply::new(odd, "no") }
            let end = seen.headers.iter().find(|(name, _)| name == "range").and_then(|(_, range)| range.strip_prefix("bytes=0-")?.parse::<usize>().ok());
            let body = match end { Some(end) if ranges => file[..file.len().min(end + 1)].to_vec(), _ => file.clone() };
            let mut reply = Reply { status: if ranges { 206 } else { 200 }, ..how.clone() };
            reply.body = body;
            reply
        });
        // The path that a relative redirect leads to starts at the root of the server.
        remotes.push(Remote { path: "/go/0".to_owned(), base });
    }
    module.case("remote", remotes, |it| Told::new(inspect_remote_gguf(&format!("{}{}", it.base, it.path)), server.seen(&it.base)));
}
