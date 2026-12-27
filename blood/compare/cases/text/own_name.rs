use crate::table::Module;
use crate::text_letter::{ACCOUNTS, mails};
use crate::texts;

use open_text::own_name::OwnName;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Heard {
    account: String,
    text: String,
    to_mail: bool,
}

/// Names and others that sound like them or nearly so.
const ALIKE: &[&str] = &[
    "Sofia", "Sophia", "Sofie", "Robin", "Robyn", "Rob", "Hale", "Hail", "Hall", "Dana", "Donna", "Dan", "Sean", "Shawn", "Shaun", "John", "Jon", "Joan", "June",
    "Reid", "Reed", "Read", "Marsh", "March", "Catherine", "Kathryn", "Katherine", "Geoff", "Jeff", "Lee", "Leigh", "Neil", "Niall", "Tomas", "Thomas", "Will", "Bill",
    "Marie", "Mary", "Jane", "Zoë", "Zoe", "Zooey", "O'Neill", "Дмитрий", "Li", "Bo", "Beau", "Phoebe", "Joe", "Jo", "Paul", "Pawel", "Sara", "Sarah", "Best", "Love",
];

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut heard = Vec::new();
    for account in module.literals().iter().chain(&texts::fixtures()).map(String::as_str).chain(ACCOUNTS.iter().copied()) {
        heard.push(Heard { account: account.to_owned(), text: account.to_owned(), to_mail: true });
    }
    let said = module.some_texts(10_000);
    for text in said.into_iter().chain(mails(10_000, &mut random)) {
        let account = format!("{} {}", random.pick(ALIKE), random.pick(ALIKE));
        heard.push(Heard { account, text, to_mail: random.one_in(2) });
    }
    for _ in 0..80_000 {
        let account = format!("{} {}", random.pick(ALIKE), random.pick(ALIKE));
        let mut name = (*random.pick(ALIKE)).to_owned();
        if random.one_in(2) {
            name = format!("{name} {}", random.pick(ALIKE));
        }
        if random.one_in(10) {
            name = name.to_lowercase();
        }
        let before = random.pick(&[
            "My name is ", "I'm ", "I’m ", "This is ", "this is ", "I am ", "My name's ", "It is done. Best, ", "See you then. ", "Thanks, ", "Hi Bea, it is done. Thanks for all your help, ",
            "Hi Sophia, it works. Best, uh, ", "I'm Best ", "Ask ",
        ]);
        let after = random.pick(&[".", "", ",", " she runs the shop.", ", who is late.", " from the bakery.", "'s desk.", "?", " and I bake."]);
        let tells = random.pick(&["he", "he's", "she", "she's", "they", "who", "whom", "my", "our", "your", "it", "we"]);
        let after = if random.one_in(4) { format!(", {tells} runs the shop.") } else { (*after).to_owned() };
        heard.push(Heard { account, text: format!("{before}{name}{after}"), to_mail: random.one_in(2) });
    }
    module.case("put_right", heard, |it| {
        OwnName::from_account(&it.account).map(|name| name.put_right(&it.text, it.to_mail).unwrap_or_default())
    });
}
