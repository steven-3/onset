//! The link of a video call in what an event says. Only those of known services count, because Join
//! opens the link without showing it.

/// A service: its host, whether names before that host count too, and how the path of a call starts.
const SERVICES: &[(&str, bool, &[&str])] = &[
    ("zoom.us", true, &["/j/", "/my/", "/s/", "/w/"]),
    ("zoomgov.com", true, &["/j/", "/my/", "/s/", "/w/"]),
    ("meet.google.com", false, &["/"]),
    ("teams.microsoft.com", false, &["/l/meetup-join/", "/meet/"]),
    ("teams.live.com", false, &["/meet/"]),
    (
        "webex.com",
        true,
        &["/meet/", "/join/", "/wbxmjs/", "/webappng/"],
    ),
    ("facetime.apple.com", false, &["/join"]),
    ("whereby.com", true, &["/"]),
    ("meet.jit.si", false, &["/"]),
    ("meet.goto.com", false, &["/"]),
    ("app.slack.com", false, &["/huddle/"]),
];

/// The first link of a known service in `texts`, as it is to be opened.
pub(super) fn meeting_link<'a>(texts: impl Iterator<Item = &'a str>) -> Option<String> {
    texts.flat_map(links).find(|link| is_meeting(link))
}

/// Every `https://…` in a text, which may be HTML.
fn links(text: &str) -> impl Iterator<Item = String> {
    text.match_indices("https://").map(|(at, _)| {
        let rest = &text[at..];
        let end = rest
            .find(|c: char| {
                c.is_whitespace()
                    || c.is_control()
                    || !c.is_ascii()
                    || matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | '[' | ']' | '\\')
            })
            .unwrap_or(rest.len());
        rest[..end]
            .trim_end_matches(['.', ',', ';', ':', '!'])
            .replace("&amp;", "&")
    })
}

fn is_meeting(link: &str) -> bool {
    let Some(rest) = link.strip_prefix("https://") else {
        return false;
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, path) = rest.split_at(end);
    let host = host.to_ascii_lowercase();
    // A name or a port before the path can make another host look like this one.
    if host.contains(['@', ':']) {
        return false;
    }
    SERVICES.iter().any(|(service, names, starts)| {
        let there = host == *service
            || *names
                && host
                    .strip_suffix(service)
                    .is_some_and(|before| before.ends_with('.'));
        there
            && starts
                .iter()
                .any(|start| path.starts_with(start) && path.len() > "/".len())
    })
}
