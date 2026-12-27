use crate::table::Module;
use crate::text_request_words::said;

use open_text::request::layout::{Block, blocks};
use open_text::request::lines::lines;
use serde::Serialize;

#[derive(Serialize)]
struct Seen {
    lines: Vec<usize>,
    items: Option<Vec<Vec<usize>>>,
}

pub fn cases(module: &mut Module) {
    let mut texts = said(module, 20_000);
    // A draft without a line is its words.
    texts.retain(|text| !lines(text).is_empty());
    // Both sides make the lines of the text first.
    module.case("blocks", texts, |text| {
        blocks(&lines(text))
            .into_iter()
            .map(|block| match block {
                Block::Paragraph(lines) => Seen { lines, items: None },
                Block::List(lines, items) => Seen { lines, items: Some(items) },
            })
            .collect::<Vec<_>>()
    });
}
