//! What the bar shows while somebody speaks.

use crate::core_voice::spoken;
use crate::stt_vad::{dictation, words as made_up};
use crate::table::Module;
use open_stt::native::stream::inside::*;

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let texts = module.texts();
    module.case("words", texts.iter().cloned(), |text| words(text).join("|"));
    module.case("stray_stops", texts.iter().cloned(), |text| stray_stops(text));
    module.case("paused", texts.iter().cloned(), |text| paused(text));
    // Previews of one text that grows, each with a mistake of its own.
    let grown = |random: &mut crate::texts::Random| -> Vec<String> {
        let all = random.pick(&texts).clone();
        let ends: Vec<usize> = all.char_indices().map(|(at, _)| at).chain([all.len()]).collect();
        let step = 1 + random.below(12);
        ends.iter()
            .step_by(step)
            .take(12)
            .map(|&end| {
                let text = &all[..end];
                match random.below(8) {
                    0 => text.to_lowercase(),
                    1 => format!("{text}."),
                    2 => format!("{text} um"),
                    3 => format!("{text} thank you."),
                    4 => text.replacen(' ', ", ", 1),
                    5 => "Привет".to_owned(),
                    _ => text.to_owned(),
                }
            })
            .collect()
    };
    let previews: Vec<Vec<Seen>> = (0..20_000).map(|_| grown(&mut random).into_iter().map(|text| Seen { kind: u8::from(random.one_in(4)), text }).collect()).collect();
    module.case("finished", previews.iter().cloned(), |it| finished(it));
    let steps: Vec<Vec<Seen>> = previews.into_iter().map(|it| it.into_iter().map(|it| Seen { kind: *random.mostly(&[2], &[0, 1, 3]), ..it }).collect()).collect();
    let pairs = steps.iter().flat_map(|it| it.windows(2).map(|two| [two[0].text.clone(), two[1].text.clone()]));
    module.case("steady", pairs.collect::<Vec<_>>(), |it| steadied(&it[0], &it[1]));
    module.case("live", steps, |it| lived(it));

    let said = spoken();
    let all: Vec<Previewed> = (0..220)
        .map(|_| {
            let long = 2 + random.below(16);
            let sound = dictation(&said, long, &mut random);
            let (mut spoken, mut at) = (Vec::new(), 0);
            while at < sound.len() as u32 / 16 {
                let more = made_up(&mut random);
                let last = more.last().map_or(300, |word| word.end_ms);
                spoken.extend(more.into_iter().map(|word| Said { text: word.text, start_ms: at + word.start_ms, end_ms: at + word.end_ms }));
                at += last + 50;
            }
            Previewed {
                sound,
                part: *random.mostly(&[800, 1_600, 6_400], &[320, 24_000]),
                words: spoken,
                faults: (0..1 + random.below(9)).map(|_| *random.mostly(&[0], &[1, 2, 3, 4, 5, 6, 7])).collect(),
                pauses: (0..random.below(3)).map(|_| random.below(100)).collect(),
            }
        })
        .collect();
    let (mut windows, mut long, mut shown) = (0, 0, 0);
    for it in &all {
        for step in previewed(it).as_array().unwrap() {
            windows += 1;
            long += usize::from(step["window"][3] == 1);
            shown += usize::from(!step["shown"].is_null());
        }
    }
    assert!(windows > 2_000 && long > 200 && shown > 1_000, "{windows} previews, {long} of long ones, {shown} shown");
    module.case("previewed", all, previewed);
}
