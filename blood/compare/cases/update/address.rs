use crate::table::Module;
use crate::texts::Random;
use inflect_core::UpdateChannel;
use open_update::UpdatePolicy;
use open_update::check::{file_url_to_path, inside::redirected, is_allowed_redirect, is_safe_repo_url};
use serde::{Deserialize, Serialize};
use serde_json::json;

const FIRST: &[&str] = &[
    "https://github.com/steven-3/onset/releases/latest/download/onset-stable.json",
    "https://github.com/steven-3/onset/releases/download/nightly/onset-nightly.json",
    "https://github.com/steven-3/onset/releases/download/v0.2.0/Onset-0.2.0-mac-arm64.zip",
    "http://127.0.0.1:8080/onset-stable.json",
    "http://[::1]/a/b",
    "file:///tmp/feed/onset-stable.json",
];

/// An address made of parts that matter to the policy, most of the time a good one, and sometimes
/// with a character changed.
pub fn address(random: &mut Random) -> String {
    if random.one_in(4) {
        let tag = *random.pick(&["nightly", "v0.2.0", "a%20b", "\u{e9}", "a b", "%41"]);
        let name = *random.mostly(&["Onset.zip", "Onset-Setup-0.2.0.exe"], &["", "a/b", "\u{1f600}.zip", "a|b", "%20", "a%0a", "x?", "x#"]);
        return format!("https://{}/steven-3/onset/releases/download/{tag}/{name}", random.mostly(&["github.com"], &["GitHub.com", "github.com:443", "github.com:", "git\thub.com", "%67ithub.com", "\u{ff47}ithub.com"]));
    }
    let scheme = *random.mostly(&["https", "https", "http", "file"], &["HTTPS", "ftp", "ws", "javascript", "https ", "x-a", "", "File"]);
    let slashes = *random.mostly(&["://"], &[":", ":/", ":///", ":////", ":\\\\", "//", ":/\t/"]);
    let user = *random.mostly(&[""], &["", "@", "user@", "user:pass@", ":@", "github.com@", "a%40b@", "@@"]);
    let host = *random.mostly(
        &["github.com", "github.com", "127.0.0.1", "localhost", "[::1]", "objects.githubusercontent.com", ""],
        &["GitHub.com", "github.com.", "GITHUB.COM", "github.com.evil.example", "evil.example", "release-assets.githubusercontent.com",
          "127.1", "0x7f.1", "2130706433", "127.0.0.01", "127.0.0.2", "0177.0.0.1", "127.0.0.1.", "[0:0:0:0:0:0:0:1]", "[::ffff:127.0.0.1]", "[::1", "LOCALHOST",
          "%67ithub.com", "git\u{ad}hub.com", "\u{ff47}ithub.com", "github\u{3002}com", "m\u{fc}ller.example", "git hub.com", "g%00ithub.com", "github.com%2f",
          "1.2.3.4.5", "256.0.0.1", "a..b", "-a.com", "a_b.com", "127.0.0.0x1", "[fe80::1%25en0]", "[1::2::3]"],
    );
    let port = *random.mostly(&["", "", "", ":8080"], &[":443", ":80", ":", ":0", ":65536", ":08080", ":a", ":21", ":+80"]);
    let mut all = format!("{scheme}{slashes}{user}{host}{port}");
    if !random.one_in(6) {
        all.push_str(random.mostly(
            &["/steven-3/onset/releases/download/", "/steven-3/onset/releases/download/", "/steven-3/onset/releases/", "/steven-3/onset"],
            &["/Steven-3/onset/releases/download/", "/steven-3/onset//releases/download/", "//steven-3/onset/releases/download/", "/%73teven-3/onset/releases/download/", "/other/onset/releases/download/", "/a/b/"],
        ));
    }
    for _ in 0..random.below(4) {
        all.push_str(random.mostly(
            &["nightly", "v0.2.0", "Onset.zip", "/", "/", "a b"],
            &[".", "..", "%2e%2e", "%2E.", "%252e%252e", "%25252e", "%2f", "%5c", "\\", "%", "%zz", "%00", "%2500", "%ff", "%C3%A9", "\u{e9}", "%7f", "%20", "\u{1f600}", "'", "|", "C:", "+", "%c3", "%2525", "*", "^", "`"],
        ));
    }
    all.push_str(random.mostly(&["", "", "", "", ""], &["?", "?a=b", "#", "#x", "?a=https://b/..", "?../", "#/../", "/"]));
    if random.one_in(8) {
        let at = random.below(all.chars().count() + 1);
        let odd = *random.pick(&[" ", "\t", "\n", "\u{0}", "%", "@", ":", "/", ".", "\\", "\u{a0}", "\u{85}", "\u{7f}", "[", "]", "#", "?", "\u{200b}"]);
        let from = all.char_indices().nth(at).map_or(all.len(), |(at, _)| at);
        all.insert_str(from, odd);
    }
    all
}

#[derive(Serialize, Deserialize)]
struct Redirect {
    first: String,
    base: String,
    location: String,
}

/// `file:////a` is the same file as `file:///a`. Rust's `url` leaves out the slash and Blood's keeps
/// it, as the standard says.
fn one_slash(url: &str) -> String {
    let Some(rest) = url.strip_prefix("file://") else { return url.to_owned() };
    let Some(at) = rest.find('/') else { return url.to_owned() };
    format!("file://{}/{}", &rest[..at], rest[at..].trim_start_matches('/'))
}

fn said<T: Serialize>(result: Result<T, open_update::UpdateError>) -> serde_json::Value {
    match result {
        Ok(value) => json!({"ok": Some(value), "said": ""}),
        Err(why) => json!({"ok": Option::<T>::None, "said": why.to_string()}),
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut all = crate::texts::literals("update");
    all.extend(crate::texts::with_changed_copies(all.clone(), 20_000, &mut random));
    all.extend((0..150_000).map(|_| address(&mut random)));
    let github = UpdatePolicy::production_with_feed_override(None).unwrap();
    let good = all.iter().filter(|url| github.validate_asset_url(url).is_ok()).count();
    assert!(good > 1_000, "only {good} good addresses");
    module.case("asset_name", all.iter().cloned(), |url| said(github.validate_asset_url(url)));
    module.case("is_repo_page", all.iter().cloned(), |url| is_safe_repo_url(url));
    // A name with joined emoji is refused by both, in other words.
    let local = all.iter().filter(|url| !url.contains('\u{200d}')).cloned();
    module.case("check_local_feed", local, |url| {
        said(UpdatePolicy::production_with_feed_override(Some(url.clone())).map(|_| true))
    });
    // The feeds that are asked for: one in a folder that `check_local_feed` lets pass, or on GitHub.
    let on_github = FIRST[0].to_owned();
    let feeds = all.iter().chain([&on_github]).filter_map(|url| {
        let policy = UpdatePolicy::production_with_feed_override(Some(url.trim().to_owned())).ok()?;
        Some(policy.feed_url(UpdateChannel::Stable))
    });
    module.case("file_path", feeds, |url| {
        file_url_to_path(url).map(|path| path.to_str().map(|path| format!("/{}", path.trim_start_matches('/'))))
    });
    let redirects: Vec<Redirect> = (0..150_000)
        .map(|_| {
            let first = (*random.pick(FIRST)).to_owned();
            let base = if random.one_in(5) { address(&mut random) } else { first.clone() };
            let location = match random.below(4) {
                0 => {
                    let whole = address(&mut random);
                    let from = whole.find("//").map_or(0, |at| at + 2 * random.below(2));
                    whole[from..].to_owned()
                }
                1 => (*random.pick(&["", " ", "/there", "there", "../x", "./x", "?q", "#f", "//127.0.0.1:8080/x", "//github.com:443/steven-3/onset/releases/x", "/x?u=https://a/b", " /x ", "https:x", "http:/x", "file:x"])).to_owned(),
                _ => address(&mut random),
            };
            Redirect { first, base, location }
        })
        .collect();
    module.case("redirected", redirects, |it| {
        let to = redirected(&it.base, &it.location).ok()?;
        is_allowed_redirect(&it.first, &to).then(|| one_slash(&to))
    });
}
