use crate::table::Module;
use inflect_core::WebPage;
use inflect_core::page::{is_browser, web_host};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize)]
struct Pages {
    now: Vec<String>,
    earlier: Vec<String>,
}

/// What a page title says is a part of `core.style.told`.
pub fn cases(module: &mut Module) {
    let mut texts = module.texts();
    let ids = crate::core_style::known_ids(&mut module.random());
    module.case("is_browser", ids.iter().chain(&texts).cloned(), |id| is_browser(id));
    let mut random = module.random();
    let made: Vec<String> = (0..40_000).map(|_| {
        let host = random.mostly(&ids, &texts);
        let before = random.pick(&["https://", "HTTP://WWW.", "https://me:k@", "file:///", "", " wss://", "https:///"]);
        let after = random.pick(&["", "/", ":443/a?b", "?q=a@b.com", "#x", "..", ":", "/a@b", "[::1]:80"]);
        format!("{before}{host}{after}")
    }).collect();
    texts.extend(made);
    module.case("web_host", texts.iter().cloned(), |address| web_host(address));
    let mut some = |most: usize| -> Vec<String> {
        (0..random.below(most)).map(|_| random.pick(&texts).clone()).collect()
    };
    let lists: Vec<Vec<String>> = (0..10_000).map(|_| some(5)).collect();
    module.case("from_addresses", lists.iter().cloned(), |list| {
        let page = WebPage::from_addresses(true, list);
        json!({"in_browser": page.in_browser, "hosts": page.hosts})
    });
    let mut random = module.random();
    let pages: Vec<Pages> = lists
        .iter()
        .map(|earlier| Pages {
            now: if random.one_in(4) {
                random.pick(&lists).clone()
            } else {
                earlier[random.below(earlier.len() + 1)..].to_vec()
            },
            earlier: earlier.clone(),
        })
        .collect();
    module.case("may_be", pages, |p| {
        WebPage::from_addresses(true, &p.now).may_be(&WebPage::from_addresses(false, &p.earlier))
    });
}
