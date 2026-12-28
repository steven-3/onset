use crate::table::Module;
use crate::texts::{Random, changed_json, literals};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE};
use inflect_core::{BuildChannel, BuildInfo, UpdateChannel};
use open_update::check::inside::policy;
use open_update::{
    CheckOutcome, RELEASE_PUBLIC_KEY_B64, UpdateError, check_for_update_with_policy, check_interval, decode_signing_key, decode_verifying_key,
    encode_signature, encode_verifying_key, feed_url_for_channel, retry_delay, sign_bytes, verify_bytes,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

const BUILD: u64 = 202_612_212_230;
const FEED: &str = r#"{"schema":1,"channel":"nightly","version":"0.2.0-nightly.20261221","build":202612212230,"commit":"0123456789abcdef","published":"2026-12-21T22:30:00Z","notes_url":"https://github.com/steven-3/onset/releases/tag/nightly","min_os":{"macos":"14.0","windows":"10.0.19041"},"unknown_future":{"kept":false},"assets":{"macos-arm64":{"url":"https://github.com/steven-3/onset/releases/download/nightly/Onset.zip","size":12345678,"sha256":"3f79bb7b435b05321651daefd374cdc681dc06faa65e374e38337b88ca046dea"},"windows-x64":{"url":"https://github.com/steven-3/onset/releases/download/nightly/Onset-Setup.exe","size":100,"sha256":"0000000000000000000000000000000000000000000000000000000000000000"}}}"#;

#[derive(Serialize, Deserialize)]
struct Feed {
    key: String,
    /// Base64, because it need not be UTF-8.
    text: String,
    signature: String,
    channel: UpdateChannel,
    build: u64,
    platform: String,
}

/// What an error says, without the words that the two JSON readers find for the same fault.
pub fn plain(why: &UpdateError) -> String {
    let text = why.to_string();
    for start in ["invalid manifest: parse schema", "invalid manifest: parse manifest", "i/o error"] {
        if text.starts_with(start) {
            return start.to_owned();
        }
    }
    text
}

fn told(result: Result<CheckOutcome, UpdateError>) -> serde_json::Value {
    let (outcome, said, reason) = match result {
        Err(why) => (json!(null), plain(&why), why.reason()),
        Ok(CheckOutcome::UpToDate) => (json!("UpToDate"), String::new(), ""),
        Ok(CheckOutcome::NoAssetForPlatform { version, build, notes_url }) => {
            (json!({"NoAssetForPlatform": {"version": version, "build": build, "notes_url": notes_url}}), String::new(), "")
        }
        Ok(CheckOutcome::UnsupportedSchema { schema, releases_url }) => {
            (json!({"UnsupportedSchema": {"schema": schema, "releases_url": releases_url}}), String::new(), "")
        }
        Ok(CheckOutcome::Available(u)) => (
            json!({"Available": {"channel": u.channel, "version": u.version, "build": u.build, "commit": u.commit, "published": u.published,
                "notes_url": u.notes_url, "asset": u.asset, "asset_filename": u.asset_filename}}),
            String::new(),
            "",
        ),
    };
    json!({"outcome": outcome, "said": said, "reason": reason})
}

fn seed(n: u8) -> String {
    STANDARD.encode([n; 32])
}

fn feed(random: &mut Random, texts: &[String]) -> Feed {
    let signing = decode_signing_key(&seed(1)).unwrap();
    let other = decode_signing_key(&seed(2)).unwrap();
    let mut text = random.pick(texts).clone();
    let mut swap = |from: &str, to: &str| text = text.replacen(from, to, 1);
    for _ in 0..random.below(3) {
        match random.below(12) {
            0 => swap("\"schema\":1", random.pick(&["\"schema\":2", "\"schema\":0", "\"schema\":-1", "\"schema\":1.0", "\"schema\":\"1\"", "\"schema\":4294967296", "\"schema\":4294967295", "\"schema\":1,\"schema\":1", "\"schema\":01", "\"schema\":1e0", "\"schema\":null"])),
            1 => swap("\"nightly\"", random.pick(&["\"stable\"", "\"Nightly\"", "\"beta\"", "null", "\"night\\u006cy\""])),
            2 => swap("202612212230", random.pick(&["202612212231", "0", "18446744073709551615", "18446744073709551616", "202612212229.0", "-5", "\"5\""])),
            3 => swap("0.2.0-nightly.20261221", random.pick(&["", " ", "\u{a0}", "\\u00a0", "1 \\\"x\\\"", "\\ud800", "\\udc00", "\\ud83d\\ud83d", "\\ud83d\\ude00", "\\\\ud800"])),
            4 => swap("12345678", random.pick(&["0", "1", "-1", "3000000000", "18446744073709551615", "1.5"])),
            5 => swap("3f79", random.pick(&["3F79", " 3f79", "3g79", "", "3f790"])),
            6 => swap("dea\"", random.pick(&["dea \"", "de\"", "DEA\\n\""])),
            7 => swap("nightly/Onset.zip", random.pick(&["nightly/../Onset.zip", "nightly/", "nightly/Onset.zip?a", "nightly/%2e%2e", "nightly/a b.zip", "Onset.zip", "nightly/x/Onset.zip", "nightly/Onset.zip "])),
            8 => swap("https://github.com/steven-3/onset/releases/download", random.pick(&["http://github.com/steven-3/onset/releases/download", "https://github.com:443/steven-3/onset/releases/download", "https://evil.example/steven-3/onset/releases/download", "https://github.com/other/onset/releases/download"])),
            9 => swap("https://github.com/steven-3/onset/releases/tag/nightly", random.pick(&["https://evil.example/", "", " https://github.com/steven-3/onset ", "https://github.com/steven-3/other", "javascript:alert(1)"])),
            10 => swap("\"macos-arm64\"", random.pick(&["\"macos-x64\"", "\"windows-x64\"", "\"macos-arm64\":null,\"b\""])),
            _ => swap(",\"min_os\"", random.pick(&[",\"assets\":{},\"min_os\"", ",\"min_os\":{},\"min_os\"", ",\"build\":5,\"min_os\"", ",\"x\":[[[1]]],\"min_os\"", ",,\"min_os\"", ",\"min_os\":null,\"n\""])),
        }
    }
    let mut bytes = text.into_bytes();
    match random.below(30) {
        0 => bytes.truncate(random.below(bytes.len() + 1)),
        1 => bytes.extend(b" x"),
        2 => bytes.extend(b" \n\t"),
        3 => bytes.splice(0..0, *b"\xef\xbb\xbf").for_each(drop),
        _ => {}
    }
    let mut signature = encode_signature(&sign_bytes(if random.one_in(12) { &other } else { &signing }, &bytes));
    match random.below(24) {
        0 => {
            let at = random.below(signature.len());
            signature.replace_range(at..=at, random.pick(&["A", "/", "=", " ", "_"]));
        }
        1 => signature.truncate(random.below(signature.len())),
        2 => signature = STANDARD_NO_PAD.encode(STANDARD.decode(&signature).unwrap()),
        3 => signature = URL_SAFE.encode(STANDARD.decode(&signature).unwrap()),
        4 => signature = format!(" {signature}\r\n"),
        5 => signature = random.pick(&["", "AAAA", "not base64!!!", "=="]).to_string(),
        6 => signature.push_str(&signature.clone()),
        // The same number written another way: `S` and the order of the group above it.
        7 => signature = STANDARD.encode(above_the_order(&STANDARD.decode(&signature).unwrap())),
        _ => {}
    }
    if random.one_in(12) && !bytes.is_empty() {
        let at = random.below(bytes.len());
        bytes[at] ^= 1 << random.below(8);
    }
    let key = encode_verifying_key(&signing.verifying_key());
    Feed {
        key: match random.below(40) {
            0 => encode_verifying_key(&other.verifying_key()),
            1 => format!("{key}\n"),
            2 => key[..40].to_owned(),
            _ => key,
        },
        text: STANDARD.encode(&bytes),
        signature,
        channel: *random.mostly(&[UpdateChannel::Nightly], &[UpdateChannel::Stable]),
        build: *random.mostly(&[0, BUILD - 1], &[BUILD, BUILD + 1, u64::MAX]),
        platform: random.mostly(&["macos-arm64"], &["macos-x64", "windows-x64", "", "b"]).to_string(),
    }
}

fn above_the_order(signature: &[u8]) -> Vec<u8> {
    const ORDER: [u8; 32] = [
        0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
    ];
    let mut out = signature.to_vec();
    let mut carry = 0;
    for (byte, more) in out[32..].iter_mut().zip(ORDER) {
        let sum = u16::from(*byte) + u16::from(more) + carry;
        *byte = sum as u8;
        carry = sum >> 8;
    }
    out
}

#[derive(Serialize, Deserialize)]
struct Signed {
    seed: String,
    text: String,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut texts = vec![FEED.to_owned(); 3_000];
    texts.extend(changed_json(&[FEED.to_owned()], &literals("update"), 3_000, &mut random));
    let feeds: Vec<Feed> = (0..30_000).map(|_| feed(&mut random, &texts)).collect();
    let folder = std::env::temp_dir().join(format!("onset-compare-feed-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let base = format!("file://{}", folder.display());
    let ask = |it: &Feed| {
        let Ok(key) = decode_verifying_key(&it.key) else {
            return Err(UpdateError::InvalidSignature);
        };
        let name = folder.join(format!("onset-{}.json", it.channel));
        std::fs::write(&name, STANDARD.decode(&it.text).unwrap()).unwrap();
        std::fs::write(name.with_extension("json.sig"), &it.signature).unwrap();
        let current = BuildInfo { version: "0.1.0", build: it.build, channel: BuildChannel::Stable };
        check_for_update_with_policy(it.channel, current, &it.platform, &policy(key, base.clone()))
    };
    let offered = feeds.iter().filter(|it| matches!(ask(it), Ok(CheckOutcome::Available(_)))).count();
    assert!((2_000..25_000).contains(&offered), "{offered} feeds have an update");
    // Its time in Rust has two files written and read in it.
    module.case("judge", feeds, |it| told(ask(it)));
    std::fs::remove_dir_all(&folder).unwrap();
    // Apple mixes chance into a signature, so the question is whether Rust takes it.
    let signed = (0..200).map(|n| Signed { seed: seed(n as u8), text: random.pick(&texts).clone() });
    module.case("sign", signed, |it| encode_verifying_key(&decode_signing_key(&it.seed).unwrap().verifying_key()));
    for n in 0..200_u8 {
        let answer = module.answer("signature", &json!({"seed": seed(n), "text": texts[usize::from(n)]}).to_string());
        let signature: String = serde_json::from_str(&answer).expect(&answer);
        let key = decode_signing_key(&seed(n)).unwrap().verifying_key();
        verify_bytes(&key, texts[usize::from(n)].as_bytes(), &signature).expect("a signature by the system is good in Rust");
    }
    // A key that is rotated in one of the two only would end the updates of the other.
    module.case("release_key", [true], |_| RELEASE_PUBLIC_KEY_B64);
    module.case("feed_url", [UpdateChannel::Stable, UpdateChannel::Nightly], |&channel| feed_url_for_channel(channel));
    module.case("check_interval", [UpdateChannel::Stable, UpdateChannel::Nightly], |&channel| check_interval(channel).as_secs());
    module.case("retry_delay", (0..100).chain([u32::MAX]), |&failures| retry_delay(failures).as_secs());
}
