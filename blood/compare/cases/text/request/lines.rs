use crate::table::Module;
use crate::text_request_words::said;

use open_text::request::lines::{
    announced_count, announces_a_count, announces_with_words, decapitalized, ended, lines, spoken_list,
};
use serde::Serialize;

#[derive(Serialize)]
struct Seen {
    text: String,
    joined: String,
    marks: String,
    goes_on: Option<String>,
}

pub fn cases(module: &mut Module) {
    let texts = said(module, 20_000);
    module.case("lines", texts.iter().cloned(), |text| {
        let mark = |is: bool, mark: &str| if is { mark.to_owned() } else { String::new() };
        lines(text)
            .into_iter()
            .map(|line| Seen {
                marks: mark(line.step, "step ") + &mark(line.topic, "topic ") + &mark(line.follows, "follows ") + &mark(line.aside, "aside"),
                text: line.text,
                joined: line.joined,
                goes_on: line.goes_on,
            })
            .collect::<Vec<_>>()
    });
    module.case("spoken_list", texts.iter().cloned(), |text| spoken_list(text));
    module.case("announces_a_count", texts.iter().cloned(), |text| announces_a_count(text));
    module.case("announces_with_words", texts.iter().cloned(), |text| announces_with_words(text));
    module.case("announced_count", texts.iter().cloned(), |text| {
        announced_count(text).map(|count| count.map_or("some".to_owned(), |n| n.to_string()))
    });
    module.case("ended", texts.iter().cloned(), |text| ended(text));
    module.case("decapitalized", texts, |text| decapitalized(text));
}
