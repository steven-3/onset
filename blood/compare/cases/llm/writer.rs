//! The language helper from the request to the pieces of the answer and the size of every pass, with
//! a scripted model in place of llama.cpp.

use crate::table::Module;
use crate::texts::Random;
use open_llm::program::inside::{Asked, Picks, Script, answers, drafts, picks, place, texts, transcript_in, windows};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize)]
struct Wanted {
    source: Vec<i32>,
    emitted: Vec<i32>,
    cursor: Option<usize>,
    most: usize,
    place: u8,
}

const TEMPLATES: &[Option<&str>] = &[
    Some("{{ '<|im_start|>' }}"),
    Some("<|im_start|> <think>"),
    Some("<|start_of_role|>"),
    Some("anything else"),
    None,
    Some("unknown to llama.cpp"),
    Some("unknown <think>"),
];

fn script(said: &[String], random: &mut Random) -> Script {
    let system = random.pick(said).clone();
    let template = random.mostly(&TEMPLATES[..3], TEMPLATES).map(str::to_owned);
    let asks = (0..1 + random.below(5))
        .map(|_| {
            let words = random.pick(said).clone();
            Asked {
                system: if random.one_in(6) { random.pick(said).clone() } else { system.clone() },
                user: match random.below(8) {
                    0 => String::new(),
                    1 => words,
                    2 => format!("  {words}\n"),
                    _ => format!("<transcript>\n{words}\n</transcript>"),
                },
                max_tokens: *random.mostly(&[400, 60, 2_000], &[0, 1, 2, 9]),
                temperature: *random.mostly(&[0.0, 0.0, 0.7], &[-1.0, 0.3, 1.5]),
                cancel_after: random.one_in(5).then(|| random.below(12)),
            }
        })
        .collect();
    Script {
        template,
        cannot_step_back: random.one_in(2),
        context: *random.mostly(&[4_096, 1_024], &[1, 90, 300, 777]),
        batch: *random.mostly(&[512, 2_048], &[64, 100]),
        asks,
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let said: Vec<String> = module.texts().into_iter().step_by(30).filter(|text| text.len() < 700).collect();
    let scripts: Vec<Script> = (0..1_500).map(|_| script(&said, &mut random)).collect();
    // Whether the made-up model leads into every branch.
    let (mut done, mut cancelled, mut failed, mut long) = (0, 0, 0, 0);
    for script in &scripts {
        for told in answers(script).as_array().unwrap() {
            done += usize::from(!told["done"].is_null());
            cancelled += usize::from(told["cancelled"] == true);
            failed += usize::from(!told["failure"].is_null());
            long += usize::from(told["passes"].as_array().unwrap().iter().skip(3).any(|n| n.as_u64() > Some(20)));
        }
    }
    assert!([done, cancelled, failed, long].iter().all(|&n| n > 100), "{done} whole, {cancelled} cancelled, {failed} failed, {long} with long drafts");
    module.case("answers", scripts, answers);

    let rows = |random: &mut Random| -> Vec<Vec<u32>> {
        (0..1 + random.below(6))
            .map(|_| {
                let odd = random.one_in(6);
                (0..1 + random.below(300))
                    .map(|_| if odd && random.one_in(20) { *random.pick(&[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX]) } else { (random.fraction() * 30.0) as f32 }.to_bits())
                    .collect()
            })
            .collect()
    };
    let all: Vec<Picks> = (0..4_000).map(|_| Picks { temperature: *random.pick(&[0.0, 0.2, 0.7, 1.0, 3.0, 40.0]), seed: random.next(), scores: rows(&mut random) }).collect();
    module.case("picks", all, picks);

    let all: Vec<Wanted> = (0..60_000)
        .map(|_| {
            let kinds = 2 + random.below(12);
            let some = |random: &mut Random, most: usize| (0..random.below(most)).map(|_| random.below(kinds) as i32).collect::<Vec<_>>();
            let source = some(&mut random, 90);
            Wanted {
                emitted: some(&mut random, 6),
                cursor: (!random.one_in(6)).then(|| random.below(source.len() + 4)),
                most: *random.mostly(&[7, 15, 63], &[0, 1, 5]),
                place: random.below(3) as u8,
                source,
            }
        })
        .collect();
    module.case("draft", all, |it| {
        let found = drafts(&it.source, &it.emitted, it.cursor, it.most, it.place);
        json!({"draft": found[0], "cursor": found[1]})
    });
    let pieces: [&[u8]; 14] = [b"", b".", b"\n", b".\n", b" the", b"the", b",", b" ", "é".as_bytes(), b"\xc3", b"\xa9", "。".as_bytes(), b"1", b" \n"];
    let pairs = pieces.iter().flat_map(|a| pieces.iter().map(|b| [a.to_vec(), b.to_vec()]));
    module.case("place", pairs.collect::<Vec<_>>(), |it| place(&it[0], &it[1]));
    let parts: Vec<Vec<Vec<u8>>> = (0..20_000)
        .map(|_| {
            let text = random.pick(&said).as_bytes().to_vec();
            let mut bytes: Vec<u8> = "aé你🙂".bytes().chain(text.into_iter().take(12)).collect();
            for _ in 0..random.below(3) {
                let at = random.below(bytes.len());
                bytes[at] = random.next() as u8;
            }
            let long = 1 + random.below(5);
            bytes.chunks(long).map(<[u8]>::to_vec).collect()
        })
        .collect();
    module.case("texts", parts, |it| texts(it));
    let users: Vec<String> = module.texts().into_iter().flat_map(|text| [format!("<transcript>\n{text}\n</transcript>"), text]).collect();
    module.case("transcript", users, |text| {
        let part = transcript_in(text);
        let start = part.as_ptr().addr() - text.as_ptr().addr();
        json!({"start": start, "end": start + part.len()})
    });
    module.case("windows", 0..300_usize, |&n| windows(n));
}
