use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Sound comes in, then a look at it up to some sample that finds others, or fails.
#[derive(Serialize, Deserialize)]
pub struct Step {
    pub sound: usize,
    pub look: usize,
    pub others: Vec<(usize, usize)>,
    pub alone: bool,
    pub fails: bool,
}

pub fn followed(steps: &[Step]) -> Value {
    let mut heard = Heard::default();
    let mut at = 0;
    let after = |step: &Step| {
        let sound: Vec<f32> = (at..at + step.sound).map(|i| (i % 8_191) as f32).collect();
        at += step.sound;
        heard.hear(&sound);
        let overdue = heard.overdue();
        let look = heard.look(step.look);
        if let Some(look) = &look {
            let voices = Voices {
                others: step.others.iter().map(|&(start, end)| start..end).collect(),
                alone: step.alone.then(|| vec![step.look as f32]),
            };
            heard.learn(look.start, look.end(), (!step.fails).then_some(voices));
        }
        json!({
            "end": heard.end(),
            "overdue": overdue,
            "look": look.map(|look| json!([look.start, look.end(), look.sound[0] as usize, look.sound[look.sound.len() - 1] as usize])),
            "others": heard.others.iter().map(|part| json!({"start": part.start, "end": part.end})).collect::<Vec<_>>(),
            "alone": heard.alone,
        })
    };
    steps.iter().map(after).collect::<Vec<_>>().into()
}
