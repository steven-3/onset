use super::audio_mic::floats;
use crate::table::Module;
use crate::texts::Random;
use open_audio::{read_wav_16k_mono, write_wav_16k_mono};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;

/// A file as base64, and where it lies while both sides read it.
#[derive(Serialize, Deserialize)]
struct File {
    path: String,
    bytes: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct Written {
    path: String,
    sound: Vec<u32>,
}

/// A WAVE file of many kinds, most of the time a good one.
fn file(random: &mut Random) -> Vec<u8> {
    let (bits, width): (u16, u16) = *random.mostly(&[(16, 2), (16, 2), (8, 1), (24, 3), (24, 4), (32, 4)], &[(12, 2), (0, 2), (32, 3), (16, 4), (64, 8), (8, 2)]);
    let float = bits == 32 && random.one_in(2);
    let channels = *random.mostly(&[1u16, 2], &[0, 3, 6]);
    let rate = *random.mostly(&[16_000u32, 44_100, 48_000, 8_000], &[0, 700, 16_001]);
    let frame = channels.wrapping_mul(width);
    let long = usize::from(frame) * random.below(300) + random.below(2) * random.below(2);
    let wide = random.one_in(4);
    let tag = *random.mostly(&[if wide { 0xfffe } else if float { 3u16 } else { 1 }], &[2, 3, 1, 0xfffe]);
    let mut format: Vec<u8> = Vec::new();
    format.extend(tag.to_le_bytes());
    format.extend(channels.to_le_bytes());
    format.extend(rate.to_le_bytes());
    let each_second = if random.one_in(30) { 7 } else { rate.wrapping_mul(u32::from(frame)) };
    format.extend(each_second.to_le_bytes());
    format.extend(frame.to_le_bytes());
    format.extend(bits.to_le_bytes());
    if wide {
        format.extend((*random.mostly(&[22u16], &[0, 24])).to_le_bytes());
        format.extend((*random.mostly(&[bits], &[0, 20, 40])).to_le_bytes());
        format.extend(3u32.to_le_bytes());
        format.extend(if float { [3, 0] } else { [1, 0] });
        format.extend(random.mostly(&[*b"\0\0\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71"], &[*b"\0\0\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x72", *b"\x01\0\0\0\x10\0\x80\0\0\xaa\0\x38\x9b\x71"]));
    } else if random.one_in(4) {
        format.extend((*random.mostly(&[0u16], &[1, 22])).to_le_bytes());
    }
    let mut all = b"RIFF".to_vec();
    all.extend((36 + long as u32).to_le_bytes());
    all.extend(b"WAVE");
    let part = |all: &mut Vec<u8>, name: &[u8], length: usize, data: &[u8]| {
        all.extend(name);
        all.extend((length as u32).to_le_bytes());
        all.extend(data);
    };
    if random.one_in(5) {
        part(&mut all, b"LIST", 6, b"abcdef");
    }
    part(&mut all, b"fmt ", format.len(), &format);
    if random.one_in(5) {
        part(&mut all, b"fact", *random.mostly(&[4], &[8]), &[1, 2, 3, 4]);
    }
    let sound: Vec<u8> = (0..long).map(|_| random.next() as u8).collect();
    let length = if random.one_in(15) { random.below(2 * long + 9) } else { long };
    part(&mut all, b"data", length, &sound);
    if random.one_in(8) {
        all.extend(b"tail");
    }
    if random.one_in(6) {
        all.truncate(random.below(all.len() + 1));
    }
    if random.one_in(4) && !all.is_empty() {
        let at = random.below(all.len().min(80));
        all[at] = random.next() as u8;
    }
    all
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let folder = std::env::temp_dir().join(format!("onset-compare-wav-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("a.wav").to_str().unwrap().to_owned();
    let mut files: Vec<File> = (0..6_000).map(|_| File { path: path.clone(), bytes: file(&mut random) }).collect();
    files.push(File { path: folder.join("none/a.wav").to_str().unwrap().to_owned(), bytes: Vec::new() });
    module.case("read", files, |it| {
        let _ = std::fs::write(&it.path, &it.bytes);
        match read_wav_16k_mono(Path::new(&it.path)) {
            Ok(out) => json!({"out": out.iter().map(|s| s.to_bits()).collect::<Vec<_>>(), "said": ""}),
            // How the system says why comes from each language's own words.
            Err(why) => json!({"out": [], "said": why.to_string().split(": No such").next()}),
        }
    });
    let written: Vec<Written> = (0..1_000)
        .map(|_| {
            let sound = (0..random.below(400)).map(|_| if random.one_in(9) { random.next() as u32 } else { (random.fraction() as f32 * 2.2 - 1.1).to_bits() }).collect();
            Written { path: path.clone(), sound }
        })
        .collect();
    module.case("write", written, |it| {
        write_wav_16k_mono(Path::new(&it.path), &floats(&it.sound)).unwrap();
        std::fs::read(&it.path).unwrap()
    });
    std::fs::remove_dir_all(&folder).unwrap();
}
