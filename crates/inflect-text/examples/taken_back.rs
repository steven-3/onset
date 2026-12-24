//! Prints what each line of stdin loses because the speaker took it back, as "before => after",
//! and says nothing about the lines that stay. Ordinary text should come out empty: what is
//! printed for it is a false alarm.
//!
//!   cargo run --release -p inflect-text --example taken_back < sentences.txt

use inflect_text::without_what_was_taken_back;
use std::borrow::Cow;
use std::io::BufRead;

fn main() {
    let (mut lines, mut changed) = (0_usize, 0_usize);
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        lines += 1;
        if let Cow::Owned(after) = without_what_was_taken_back(&line) {
            changed += 1;
            println!("{line}\n    => {after}");
        }
    }
    eprintln!("{changed} of {lines} lines changed");
}
