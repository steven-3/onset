use crate::table::Module;
use crate::text_accept::{edited, edits, test_texts};

use open_text::accept::prompt::{
    asks_for_an_action, corrects_itself, dropped_qualifier, empty_tag, ends_in_a_title, list_marker_len,
    lost_a_question, lower_words, opens_a_question, sentence_len, so_says_what_for, without_fluff,
    without_opener, word_spans, word_stem,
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

    let mut said = test_texts();
    let long: Vec<String> = said.iter().filter(|text| text.contains(' ')).cloned().collect();
    for _ in 0..20_000 {
        let times = 1 + random.below(4);
        let from = random.pick(&long).clone();
        said.push(edited(&from, times, &mut random));
    }
    said.extend(module.some_texts(3_000));
    module.case("without_opener", said.iter().cloned(), |text| without_opener(text));
    module.case("corrects_itself", said.iter().cloned(), |text| corrects_itself(text));
    module.case("asks_for_an_action", said.iter().cloned(), |text| asks_for_an_action(text));
    module.case("opens_a_question", said.iter().cloned(), |text| opens_a_question(&lower_words(text)));
    module.case("fluff", said.iter().cloned(), |text| without_fluff(text, false));
    module.case("fluff_of_a_list", said.iter().cloned(), |text| without_fluff(text, true));
    let edits = edits(module, 20_000);
    module.case("lost_a_question", edits.iter().cloned(), |edit| lost_a_question(&edit.raw, &edit.wrote));
    module.case("dropped_qualifier", edits.iter().cloned(), |edit| dropped_qualifier(&edit.raw, &edit.wrote));
    let tags = edits.into_iter().map(|mut edit| {
        edit.raw += random.pick(&[", right?", ", you know what I mean?", ", Right? ", " right?", ""]);
        edit
    });
    module.case("empty_tag", tags.collect::<Vec<_>>(), |edit| {
        empty_tag(&edit.raw, Some(edit.wrote.as_str()).filter(|next| !next.is_empty()))
    });
}
