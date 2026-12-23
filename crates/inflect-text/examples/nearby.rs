//! Puts words of a screen into dictations, for measuring. Input lines:
//! `screen<TAB>name|name<TAB>dictation`, with `\\n` for a new line on the screen. Output: the text.
use inflect_core::ScreenText;
use inflect_text::Nearby;
use std::io::BufRead;
use std::time::{Duration, Instant};

fn main() {
    let mut last = (String::new(), Nearby::default());
    let (mut picking, mut placing, mut slowest) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let mut count = 0u32;
    for line in std::io::stdin().lock().lines() {
        let line = line.expect("line");
        let mut fields = line.splitn(3, '\t');
        let screen = fields.next().unwrap_or_default().replace("\\n", "\n");
        let names: Vec<String> = fields
            .next()
            .unwrap_or_default()
            .split('|')
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .collect();
        let heard = fields.next().unwrap_or_default();
        let key = format!("{screen}\0{}", names.join("\0"));
        if last.0 != key {
            let started = Instant::now();
            let text = ScreenText {
                pieces: vec![screen.clone()],
                ..ScreenText::default()
            };
            last = (key, Nearby::new(Some(&text), &names));
            picking += started.elapsed();
        }
        let started = Instant::now();
        let right = last.1.put_right(heard, |_| false);
        let took = started.elapsed();
        placing += took;
        slowest = slowest.max(took);
        count += 1;
        println!("{}", right.as_deref().unwrap_or(heard));
    }
    eprintln!("{count} texts, picking {picking:?}, placing {placing:?}, slowest {slowest:?}");
}
