use crate::table::Module;

use open_text::accept::prompt::{
    ends_in_a_title, list_marker_len, lower_words, sentence_len, so_says_what_for, word_spans,
    word_stem,
};

pub fn cases(module: &mut Module) {
    let mut texts = module.texts();
    let mut random = module.random();
    for at in 0..texts.len() {
        let mark = random.pick(&["- ", "  - ", "12. ", "\t3. ", "-", "4.", "Dr. ", "\"Mrs. ", "é. ", "x?  "]);
        texts.push(format!("{mark}{}", texts[at]));
    }
    module.case("word_spans", texts.iter().cloned(), |text| {
        let spans = word_spans(text);
        spans.into_iter().map(|(start, end)| start..end).collect::<Vec<_>>()
    });
    module.case("lower_words", texts.iter().cloned(), |text| lower_words(text));
    module.case("list_marker_len", texts.iter().cloned(), |text| {
        list_marker_len(text)
    });
    module.case("sentence_len", texts.iter().cloned(), |text| sentence_len(text));
    let starts = texts.iter().flat_map(|text| {
        let ends = text.match_indices(' ').take(20);
        ends.map(|(at, _)| text[..at].to_owned()).collect::<Vec<_>>()
    });
    module.case("ends_in_a_title", starts, |text| ends_in_a_title(text));
    let words = crate::text_learn_ordinary::words(module);
    module.case("word_stem", words, |word| word_stem(word).to_owned());
    // Every pair of words the rule reads, with some behind it.
    let someone = ["it", "we", "nobody", "the", "you"];
    let may = ["can", "can't", "don't", "won't", "have", "would", "wouldn't", ""];
    let does = ["think", "know", "see", "want", "like", "go", "really", ""];
    let mut rests = vec![Vec::new(), vec!["it".to_owned()], vec!["it".to_owned(), "can".to_owned()]];
    for a in someone {
        for b in may {
            rests.extend(does.map(|c| [a, b, c].map(str::to_owned).to_vec()));
        }
    }
    rests.extend(texts.iter().take(20_000).map(|text| lower_words(text)));
    module.case("so_says_what_for", rests, |rest| so_says_what_for(rest));
}
