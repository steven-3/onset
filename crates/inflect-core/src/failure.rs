use crate::copy;
use crate::error::InflectError;
use serde::{Deserialize, Deserializer, Serialize};
use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::Path;

pub const MAX_FAILURE_DETAIL_CHARS: usize = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    Permission,
    NoModel,
    Audio,
    Stt,
    Llm,
    Delivery,
    Io,
    Network,
    NotImplemented,
    Other,
}

impl FailureKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Permission => "permission",
            Self::NoModel => "no_model",
            Self::Audio => "audio",
            Self::Stt => "stt",
            Self::Llm => "llm",
            Self::Delivery => "delivery",
            Self::Io => "io",
            Self::Network => "network",
            Self::NotImplemented => "not_implemented",
            Self::Other => "other",
        }
    }
}

/// A failure reason safe for logs and diagnostics snapshots.
///
/// Every instance passes through a single sanitizer that keeps URLs to scheme
/// and host only, replaces home directories with `~`, drops HTTP response
/// bodies, and caps length.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailureReason {
    kind: FailureKind,
    detail: String,
}

#[derive(Deserialize)]
struct RawFailureReason {
    kind: FailureKind,
    detail: String,
}

impl<'de> Deserialize<'de> for FailureReason {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = RawFailureReason::deserialize(deserializer)?;
        Ok(Self::new(raw.kind, &raw.detail))
    }
}

impl FailureReason {
    pub fn new(kind: FailureKind, raw_detail: &str) -> Self {
        Self::new_with_homes(kind, raw_detail, &[])
    }

    pub fn new_with_homes(kind: FailureKind, raw_detail: &str, extra_homes: &[&Path]) -> Self {
        Self {
            kind,
            detail: sanitize_failure_detail(raw_detail, extra_homes),
        }
    }

    pub fn from_error(err: &InflectError) -> Self {
        Self::from_error_with_homes(err, &[])
    }

    pub fn from_error_with_homes(err: &InflectError, extra_homes: &[&Path]) -> Self {
        match err {
            InflectError::Permission(kind) => Self::new_with_homes(
                FailureKind::Permission,
                &format!("missing {kind} permission"),
                extra_homes,
            ),
            InflectError::NoModel => Self::new_with_homes(
                FailureKind::NoModel,
                "no speech model configured or installed",
                extra_homes,
            ),
            InflectError::Audio(msg) => Self::new_with_homes(FailureKind::Audio, msg, extra_homes),
            InflectError::Stt(msg) => Self::new_with_homes(FailureKind::Stt, msg, extra_homes),
            InflectError::Llm(msg) => Self::new_with_homes(FailureKind::Llm, msg, extra_homes),
            InflectError::Deliver(msg) => {
                Self::new_with_homes(FailureKind::Delivery, msg, extra_homes)
            }
            InflectError::Io(msg) => Self::new_with_homes(FailureKind::Io, msg, extra_homes),
            InflectError::Network(msg) => {
                Self::new_with_homes(FailureKind::Network, msg, extra_homes)
            }
            InflectError::NotImplemented(msg) => {
                Self::new_with_homes(FailureKind::NotImplemented, msg, extra_homes)
            }
        }
    }

    pub const fn kind(&self) -> FailureKind {
        self.kind
    }

    pub fn detail(&self) -> &str {
        &self.detail
    }

    pub fn into_detail(self) -> String {
        self.detail
    }
}

/// What went wrong with a web request, read from the message this crate gave it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebFault {
    /// A server answered that nothing on this computer vouches for.
    NotTrusted,
    /// The server answered with an error.
    Refused,
    /// No answer, or one that broke off.
    NoAnswer,
}

impl WebFault {
    pub fn of(message: &str) -> Self {
        if message == copy::NET_NOT_TRUSTED {
            Self::NotTrusted
        } else if message.starts_with(copy::NET_REFUSED) {
            Self::Refused
        } else {
            Self::NoAnswer
        }
    }
}

/// What to report about a web request that got no answer. `err` is the HTTP library's own words.
pub fn web_request_failure(url: &str, err: &dyn fmt::Display) -> String {
    let detail = err.to_string();
    // How rustls starts every complaint about a certificate, whoever checked it.
    if detail.contains("invalid peer certificate") {
        copy::NET_NOT_TRUSTED.to_owned()
    } else {
        format!("HTTP request failed for '{url}': {detail}")
    }
}

impl fmt::Display for FailureReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.detail.is_empty() {
            f.write_str(self.kind.as_str())
        } else {
            write!(f, "{}: {}", self.kind.as_str(), self.detail)
        }
    }
}

fn sanitize_failure_detail(raw: &str, extra_homes: &[&Path]) -> String {
    sanitize_failure_detail_with_env(raw, extra_homes, HomeRedactionMode::current(), |name| {
        env::var_os(name)
    })
}

fn sanitize_failure_detail_with_env(
    raw: &str,
    extra_homes: &[&Path],
    mode: HomeRedactionMode,
    env_var: impl Fn(&str) -> Option<OsString>,
) -> String {
    let normalized = normalize_single_line(raw);
    let without_body = drop_response_bodies(&normalized);
    let redacted_urls = redact_urls(&without_body);
    let redacted_queries = strip_relative_path_queries(&redacted_urls);
    let replaced_homes =
        replace_home_folders_with_env(&redacted_queries, extra_homes, mode, env_var);
    cap_chars(replaced_homes.trim(), MAX_FAILURE_DETAIL_CHARS)
}

fn normalize_single_line(input: &str) -> String {
    let mut out = String::with_capacity(input.len().min(256));
    let mut prev_space = false;
    for ch in input.chars() {
        let mapped = match ch {
            '\n' | '\r' | '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        };
        let Some(c) = mapped else {
            continue;
        };
        if c == ' ' {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn drop_response_bodies(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') || trimmed.starts_with('<') {
        return "response body omitted".to_owned();
    }

    let mut cut = trimmed.len();

    // Pattern: "... (HTTP 401): <body>" or "... (HTTP 429, retry-after 30s): <body>"
    if let Some(pos) = find_ascii_case_insensitive(trimmed, "(http ") {
        let after = &trimmed[pos + 6..];
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 3
            && let Some(close_rel) = after[digits..].find(')')
        {
            let close_idx = pos + 6 + digits + close_rel + 1;
            let rest = trimmed[close_idx..].trim_start();
            if rest.starts_with(':') {
                cut = cut.min(close_idx);
            }
        }
    }

    // Pattern: "HTTP 500: <body>"
    if let Some(pos) = find_http_status_colon(trimmed) {
        cut = cut.min(pos);
    }

    // Pattern: explicit "response body:" / "response:" / "body:"
    for marker in ["response body:", "response body=", "response:", "body:"] {
        if let Some(pos) = find_ascii_case_insensitive(trimmed, marker) {
            cut = cut.min(pos);
        }
    }

    // Pattern: inline JSON or HTML body after a colon (": {", ": [", ": <")
    if let Some(pos) = find_colon_payload_start(trimmed) {
        cut = cut.min(pos);
    }

    trimmed[..cut]
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ':' | ';' | ',' | '-'))
        .to_owned()
}

fn find_http_status_colon(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i + 8 < bytes.len() {
        let boundary = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if boundary
            && bytes[i..i + 5].eq_ignore_ascii_case(b"http ")
            && bytes[i + 5].is_ascii_digit()
            && bytes[i + 6].is_ascii_digit()
            && bytes[i + 7].is_ascii_digit()
            && bytes[i + 8] == b':'
        {
            return Some(i + 8);
        }
        i += 1;
    }
    None
}

fn find_colon_payload_start(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b':' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j < bytes.len() && matches!(bytes[j], b'{' | b'[' | b'<') {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    for i in 0..=h.len() - n.len() {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) {
            return Some(i);
        }
    }
    None
}

fn redact_urls(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;

    while let Some(rel) = input[cursor..].find("://") {
        let sep = cursor + rel;
        let scheme_start = find_scheme_start(bytes, cursor, sep);
        let Some(scheme_start) = scheme_start else {
            out.push_str(&input[cursor..sep + 3]);
            cursor = sep + 3;
            continue;
        };

        out.push_str(&input[cursor..scheme_start]);
        let scheme = &input[scheme_start..sep];

        let after_sep = sep + 3;
        let raw_end = find_url_end(bytes, after_sep);
        let mut url_end = raw_end;
        while url_end > after_sep && matches!(bytes[url_end - 1], b'.' | b':') {
            url_end -= 1;
        }

        let rest = &input[after_sep..url_end];
        let host = extract_host_only(rest);
        out.push_str(&scheme.to_ascii_lowercase());
        out.push_str("://");
        out.push_str(host);

        cursor = url_end;
    }

    out.push_str(&input[cursor..]);
    out
}

fn find_scheme_start(bytes: &[u8], min_start: usize, sep: usize) -> Option<usize> {
    if sep == min_start {
        return None;
    }
    let mut start = sep;
    while start > min_start {
        let b = bytes[start - 1];
        if b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.') {
            start -= 1;
        } else {
            break;
        }
    }
    if start == sep || !bytes[start].is_ascii_alphabetic() {
        return None;
    }
    Some(start)
}

fn find_url_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    let mut in_bracket = false;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'[' {
            in_bracket = true;
            i += 1;
            continue;
        }
        if b == b']' && in_bracket {
            in_bracket = false;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() || matches!(b, b'\'' | b'"' | b')' | b']' | b'>' | b',' | b';') {
            break;
        }
        i += 1;
    }
    i
}

fn extract_host_only(rest: &str) -> &str {
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let hostport = match authority.rfind('@') {
        Some(at) => &authority[at + 1..],
        None => authority,
    };
    if let Some(after_open) = hostport.strip_prefix('[') {
        if let Some(close) = after_open.find(']') {
            return &hostport[..close + 2];
        }
        return hostport;
    }
    match hostport.find(':') {
        Some(colon) => &hostport[..colon],
        None => hostport,
    }
}

fn strip_relative_path_queries(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'?' {
            // Strip query strings attached to path-like tokens (e.g. '/redirect?sig=SECRET').
            let ends_token = |c: char| {
                c.is_whitespace() || matches!(c, '\'' | '"' | '(' | '[' | '<' | ',' | ';')
            };
            let token_start = input[..i]
                .rfind(ends_token)
                .map_or(0, |at| input.ceil_char_boundary(at + 1));
            let token_prefix = &input[token_start..i];
            if token_prefix.contains('/') {
                let end = find_url_end(bytes, i + 1);
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().expect("valid utf-8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HomeRedactionMode {
    case_insensitive: bool,
    equivalent_separators: bool,
    macos_private_aliases: bool,
    windows_verbatim_aliases: bool,
}

impl HomeRedactionMode {
    const fn current() -> Self {
        Self {
            case_insensitive: cfg!(windows),
            equivalent_separators: cfg!(windows),
            macos_private_aliases: cfg!(target_os = "macos"),
            windows_verbatim_aliases: cfg!(windows),
        }
    }
}

fn replace_home_folders_with_env(
    input: &str,
    extra_homes: &[&Path],
    mode: HomeRedactionMode,
    env_var: impl Fn(&str) -> Option<OsString>,
) -> String {
    let prefixes = collect_home_prefixes_with_env(extra_homes, mode, env_var);
    if prefixes.is_empty() {
        return input.to_owned();
    }

    let mut current = input.to_owned();
    for prefix in prefixes {
        current = replace_path_prefix(
            &current,
            &prefix,
            "~",
            mode.case_insensitive,
            mode.equivalent_separators,
        );
    }
    current
}

fn collect_home_prefixes_with_env(
    extra_homes: &[&Path],
    mode: HomeRedactionMode,
    env_var: impl Fn(&str) -> Option<OsString>,
) -> Vec<String> {
    let mut prefixes = Vec::new();
    for &path in extra_homes {
        push_home_variants(path, mode, &mut prefixes);
    }
    if let Some(home) = env_var("HOME") {
        push_home_variants(Path::new(&home), mode, &mut prefixes);
    }
    if mode.windows_verbatim_aliases
        && let Some(user_profile) = env_var("USERPROFILE")
    {
        push_home_variants(Path::new(&user_profile), mode, &mut prefixes);
    }
    if let Some(inflect_home) = env_var("INFLECT_HOME") {
        push_home_variants(Path::new(&inflect_home), mode, &mut prefixes);
    }
    prefixes.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    prefixes.dedup();
    prefixes
}

fn push_home_variants(path: &Path, mode: HomeRedactionMode, out: &mut Vec<String>) {
    let raw = path.to_string_lossy();
    push_single_home(&raw, mode, out);

    if let Ok(canon) = fs::canonicalize(path) {
        let canon_str = canon.to_string_lossy();
        push_single_home(&canon_str, mode, out);
    }

    if mode.macos_private_aliases {
        let trimmed = raw.trim_end_matches('/');
        if trimmed.starts_with("/var/") || trimmed.starts_with("/tmp/") {
            push_single_home(&format!("/private{trimmed}"), mode, out);
        } else if let Some(stripped) = trimmed.strip_prefix("/private")
            && (stripped.starts_with("/var/") || stripped.starts_with("/tmp/"))
        {
            push_single_home(stripped, mode, out);
        }
    }
}

fn push_single_home(raw: &str, mode: HomeRedactionMode, out: &mut Vec<String>) {
    let normalized = normalize_single_line(raw);
    let trimmed = normalized.trim_end_matches(['/', '\\']);
    if trimmed.len() < 2 {
        return;
    }
    out.push(trimmed.to_owned());

    if !mode.windows_verbatim_aliases {
        return;
    }

    if let Some(unc_rest) = trimmed.strip_prefix(r"\\?\UNC\") {
        if !unc_rest.is_empty() {
            out.push(format!(r"\\{unc_rest}"));
        }
    } else if let Some(stripped) = trimmed.strip_prefix(r"\\?\") {
        if stripped.len() >= 2 {
            out.push(stripped.to_owned());
            if stripped.contains('\\') {
                out.push(stripped.replace('\\', "/"));
            }
        }
    } else if is_windows_drive_path(trimmed) {
        let backslashed = trimmed.replace('/', "\\");
        out.push(format!(r"\\?\{backslashed}"));
        if backslashed != trimmed {
            out.push(backslashed);
        } else if trimmed.contains('\\') {
            out.push(trimmed.replace('\\', "/"));
        }
    }
}

fn is_windows_drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

fn find_prefix_match(
    slice: &str,
    prefix: &str,
    case_insensitive: bool,
    equivalent_separators: bool,
) -> Option<(usize, usize)> {
    if !case_insensitive && !equivalent_separators {
        let rel = slice.find(prefix)?;
        return Some((rel, prefix.len()));
    }
    for (rel, _) in slice.char_indices() {
        if let Some(matched_len) = match_prefix_flexible(
            &slice[rel..],
            prefix,
            case_insensitive,
            equivalent_separators,
        ) {
            return Some((rel, matched_len));
        }
    }
    None
}

fn match_prefix_flexible(
    slice: &str,
    prefix: &str,
    case_insensitive: bool,
    equivalent_separators: bool,
) -> Option<usize> {
    let mut slice_chars = slice.char_indices();
    let mut end = 0;
    for p_ch in prefix.chars() {
        let (idx, s_ch) = slice_chars.next()?;
        let matched =
            if equivalent_separators && matches!(s_ch, '/' | '\\') && matches!(p_ch, '/' | '\\') {
                true
            } else if !case_insensitive {
                s_ch == p_ch
            } else if s_ch.is_ascii() && p_ch.is_ascii() {
                s_ch.eq_ignore_ascii_case(&p_ch)
            } else {
                s_ch == p_ch || s_ch.to_lowercase().eq(p_ch.to_lowercase())
            };
        if !matched {
            return None;
        }
        end = idx + s_ch.len_utf8();
    }
    Some(end)
}

fn replace_path_prefix(
    haystack: &str,
    prefix: &str,
    replacement: &str,
    case_insensitive: bool,
    equivalent_separators: bool,
) -> String {
    let mut out = String::with_capacity(haystack.len());
    let mut cursor = 0;
    while let Some((rel, matched_len)) = find_prefix_match(
        &haystack[cursor..],
        prefix,
        case_insensitive,
        equivalent_separators,
    ) {
        let start = cursor + rel;
        let end = start + matched_len;
        let before_ok = haystack[..start].chars().next_back().is_none_or(|c| {
            !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\'))
        });
        let after_ok = haystack[end..].chars().next().is_none_or(|c| {
            c.is_whitespace()
                || matches!(
                    c,
                    '/' | '\\' | '\'' | '"' | ')' | ']' | '}' | ',' | ';' | ':'
                )
        });
        if before_ok && after_ok {
            out.push_str(&haystack[cursor..start]);
            out.push_str(replacement);
            cursor = end;
        } else {
            let step = haystack[start..].chars().next().map_or(1, char::len_utf8);
            out.push_str(&haystack[cursor..start + step]);
            cursor = start + step;
        }
    }
    out.push_str(&haystack[cursor..]);
    out
}

fn cap_chars(input: &str, max_chars: usize) -> String {
    if max_chars <= 3 {
        return input.chars().take(max_chars).collect();
    }
    let count = input.chars().count();
    if count <= max_chars {
        return input.to_owned();
    }
    let mut out: String = input.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    // Failure modes covered:
    // 1. Signed redirect or download URL leaks query parameters, path, port, or userinfo.
    // 2. Relative redirect with query string leaks `?sig=...`.
    // 3. Home path (raw or macOS `/private` canonical alias) leaks into failure detail.
    // 4. Short prefix `/Users/al` corrupts `/Users/alice` when boundary check is missing.
    // 5. Remote provider HTTP error body, raw JSON/HTML body, or labeled body leaks into detail.
    // 6. Unbounded error strings blow past the length cap or split multi-byte UTF-8.
    // 7. Deserialized `FailureReason` bypasses the sanitizer.

    #[test]
    fn keeps_url_scheme_and_host_only() {
        let reason = FailureReason::new(
            FailureKind::Network,
            "HTTP 403 downloading 'http://127.0.0.1:54321/models/nano.gguf?sig=SECRET123&x=1#frag'",
        );
        assert_eq!(reason.kind(), FailureKind::Network);
        assert_eq!(reason.detail(), "HTTP 403 downloading 'http://127.0.0.1'");
        assert!(!reason.detail().contains("SECRET123"));
        assert!(!reason.detail().contains("54321"));
        assert!(!reason.detail().contains("nano.gguf"));

        let userinfo = FailureReason::new(
            FailureKind::Network,
            "request failed for https://user:pw@cdn-lfs.hf.co:443/a/b?token=TOPSECRET: reset",
        );
        assert_eq!(
            userinfo.detail(),
            "request failed for https://cdn-lfs.hf.co: reset"
        );
        assert!(!userinfo.detail().contains("user"));
        assert!(!userinfo.detail().contains("TOPSECRET"));

        let ipv6 = FailureReason::new(
            FailureKind::Network,
            "failed for http://[::1]:8080/dl?sig=SECRET123",
        );
        assert_eq!(ipv6.detail(), "failed for http://[::1]");

        let relative = FailureReason::new(
            FailureKind::Network,
            "cannot resolve relative redirect '/signed/file.gguf?sig=SECRET123' against 'https://hf.co/r?k=1'",
        );
        assert!(!relative.detail().contains("SECRET123"));
        assert!(relative.detail().contains("https://hf.co"));

        // A no-break space takes two bytes, and the path starts right behind it.
        let after_wide_space =
            FailureReason::new(FailureKind::Network, "moved to\u{a0}/signed?sig=SECRET123");
        assert_eq!(after_wide_space.detail(), "moved to\u{a0}/signed");
    }

    #[test]
    fn replaces_home_folders_with_tilde_and_respects_boundaries() {
        let direct_home = PathBuf::from("/var/folders/ab/cd/T/inflect-temp-home");
        let direct = FailureReason::new_with_homes(
            FailureKind::Stt,
            "failed opening '/var/folders/ab/cd/T/inflect-temp-home/models/missing.gguf': No such file",
            &[direct_home.as_path()],
        );
        assert_eq!(direct.kind(), FailureKind::Stt);
        assert!(
            direct.detail().contains("~/models/missing.gguf"),
            "detail={}",
            direct.detail()
        );
        assert!(!direct.detail().contains("inflect-temp-home"));

        #[cfg(target_os = "macos")]
        {
            let mac_alias = FailureReason::new_with_homes(
                FailureKind::Stt,
                "failed opening '/private/var/folders/ab/cd/T/inflect-temp-home/models/missing.gguf': No such file",
                &[direct_home.as_path()],
            );
            assert!(
                mac_alias.detail().contains("~/models/missing.gguf"),
                "detail={}",
                mac_alias.detail()
            );
            assert!(!mac_alias.detail().contains("inflect-temp-home"));
        }

        // Must not corrupt sibling path with a longer username.
        let short_home = PathBuf::from("/Users/alice");
        let sibling = FailureReason::new_with_homes(
            FailureKind::Io,
            "missing /Users/alicex/file.bin and /Users/alice/file.bin",
            &[short_home.as_path()],
        );
        assert!(sibling.detail().contains("/Users/alicex/file.bin"));
        assert!(sibling.detail().contains("~/file.bin"));
    }

    // Failure modes covered:
    // 1. Windows USERPROFILE is ignored when HOME is unset.
    // 2. Different letter case in a Windows path bypasses redaction.
    // 3. `\\?\` extended-length canonical paths leak usernames or fail boundary checks.
    // 4. Case-insensitive matching corrupts sibling usernames (`C:\Users\AliceX`).
    // 5. Multi-byte UTF-8 characters (like `Élodie` or `İ`) panic during case-insensitive scan.
    #[test]
    fn windows_redaction_handles_userprofile_case_insensitivity_verbatim_paths_and_unicode() {
        let win_mode = HomeRedactionMode {
            case_insensitive: true,
            equivalent_separators: true,
            macos_private_aliases: false,
            windows_verbatim_aliases: true,
        };
        let fake_env = |name: &str| match name {
            "USERPROFILE" => Some(OsString::from(r"C:\Users\Alice")),
            _ => None,
        };

        let local_root = PathBuf::from(r"C:\Users\Alice\AppData\Local\Onset");
        let roaming_root = PathBuf::from(r"C:\Users\Alice\AppData\Roaming\Onset");

        let plain = replace_home_folders_with_env(
            r"failed reading 'c:\users\alice\Downloads\custom.gguf'",
            &[],
            win_mode,
            fake_env,
        );
        assert_eq!(plain, r"failed reading '~\Downloads\custom.gguf'");

        let verbatim = replace_home_folders_with_env(
            r"cannot open '\\?\C:\USERS\ALICE\Downloads\model.gguf'",
            &[],
            win_mode,
            fake_env,
        );
        assert_eq!(verbatim, r"cannot open '~\Downloads\model.gguf'");

        let from_canonical_extra = PathBuf::from(r"\\?\C:\Users\Alice\AppData\Local\Onset");
        let stripped = replace_home_folders_with_env(
            r"missing C:\Users\Alice\AppData\Local\Onset\models\nano.gguf",
            &[from_canonical_extra.as_path()],
            win_mode,
            fake_env,
        );
        assert_eq!(stripped, r"missing ~\models\nano.gguf");

        let longest_wins = replace_home_folders_with_env(
            r"local c:\users\alice\appdata\local\onset\models\a.gguf roaming C:\Users\Alice\AppData\Roaming\Onset\settings.json home C:\Users\Alice\Desktop\b.wav",
            &[roaming_root.as_path(), local_root.as_path()],
            win_mode,
            fake_env,
        );
        assert_eq!(
            longest_wins,
            r"local ~\models\a.gguf roaming ~\settings.json home ~\Desktop\b.wav"
        );

        let sibling = replace_home_folders_with_env(
            r"missing c:\users\alicex\file.bin and C:\USERS\ALICE\file.bin",
            &[],
            win_mode,
            fake_env,
        );
        assert_eq!(sibling, r"missing c:\users\alicex\file.bin and ~\file.bin");

        let unicode_env = |name: &str| match name {
            "USERPROFILE" => Some(OsString::from(r"C:\Users\Élodie")),
            _ => None,
        };
        let unicode_redacted = replace_home_folders_with_env(
            "prefix İstanbul c:\\users\\élodie\\Downloads\\m.gguf and C:\\Users\\ÉlodieX\\n.gguf",
            &[],
            win_mode,
            unicode_env,
        );
        assert_eq!(
            unicode_redacted,
            r"prefix İstanbul ~\Downloads\m.gguf and C:\Users\ÉlodieX\n.gguf"
        );
    }

    // Failure modes covered:
    // 1. Windows profile containing multiple internal spaces (`C:\Users\Jo  Li`) misses redaction
    //    because detail text collapses whitespace while prefixes keep raw spaces.
    // 2. Mixed `/` and `\` separators (`C:/Users\Alice\Downloads\a.gguf`) bypass Windows redaction.
    // 3. Mixed separators or normalized whitespace break component boundary checks or longest-prefix
    //    precedence, corrupting sibling usernames (`C:/Users\AliceX\...`, `C:\Users\Jo  LiX\...`).
    // 4. Unix redaction falsely treats `/` and `\` as equivalent separators.
    #[test]
    fn windows_redaction_normalizes_prefix_whitespace_and_matches_mixed_separators() {
        let win_mode = HomeRedactionMode {
            case_insensitive: true,
            equivalent_separators: true,
            macos_private_aliases: false,
            windows_verbatim_aliases: true,
        };

        let multi_space_env = |name: &str| match name {
            "USERPROFILE" => Some(OsString::from(r"C:\Users\Jo  Li")),
            _ => None,
        };
        let multi_space = sanitize_failure_detail_with_env(
            r"failed opening 'C:\Users\Jo  Li\Downloads\model.gguf' and 'C:\Users\Jo  LiX\other.gguf'",
            &[],
            win_mode,
            multi_space_env,
        );
        assert_eq!(
            multi_space,
            r"failed opening '~\Downloads\model.gguf' and 'C:\Users\Jo LiX\other.gguf'"
        );

        let mixed_env = |name: &str| match name {
            "USERPROFILE" => Some(OsString::from(r"C:\Users\Alice")),
            _ => None,
        };
        let local_root = PathBuf::from(r"C:\Users\Alice\AppData\Local\Onset");
        let mixed = sanitize_failure_detail_with_env(
            r"open 'C:/Users\Alice\Downloads\a.gguf' and 'c:\users/alice/AppData\Local/Onset\models/b.gguf' and 'C:/Users\AliceX\c.gguf'",
            &[local_root.as_path()],
            win_mode,
            mixed_env,
        );
        assert_eq!(
            mixed,
            r"open '~\Downloads\a.gguf' and '~\models/b.gguf' and 'C:/Users\AliceX\c.gguf'"
        );

        let unicode_mixed_env = |name: &str| match name {
            "USERPROFILE" => Some(OsString::from(r"C:\Users\Élodie  B")),
            _ => None,
        };
        let unicode_mixed = sanitize_failure_detail_with_env(
            r"err c:/users\élodie  b/models\x.gguf",
            &[],
            win_mode,
            unicode_mixed_env,
        );
        assert_eq!(unicode_mixed, r"err ~/models\x.gguf");

        // Unix mode keeps `/` and `\` distinct while still normalizing repeated spaces in prefixes.
        let unix_mode = HomeRedactionMode {
            case_insensitive: false,
            equivalent_separators: false,
            macos_private_aliases: true,
            windows_verbatim_aliases: false,
        };
        let unix_env = |name: &str| match name {
            "HOME" => Some(OsString::from("/Users/Jo  Li")),
            _ => None,
        };
        let unix_sanitized = sanitize_failure_detail_with_env(
            r"missing /Users/Jo  Li/a.gguf and \Users\Jo  Li\b.gguf",
            &[],
            unix_mode,
            unix_env,
        );
        assert_eq!(unix_sanitized, r"missing ~/a.gguf and \Users\Jo Li\b.gguf");
    }

    #[cfg(windows)]
    #[test]
    fn windows_failure_reason_matches_case_insensitively_and_verbatim_paths() {
        let home = PathBuf::from(r"C:\Users\Alice");
        let reason = FailureReason::new_with_homes(
            FailureKind::Io,
            r"cannot open '\\?\c:\users\alice\models\test.gguf' or c:\users\alicex\keep.gguf",
            &[home.as_path()],
        );
        assert!(
            reason.detail().contains(r"~\models\test.gguf"),
            "detail={}",
            reason.detail()
        );
        assert!(
            reason.detail().contains(r"c:\users\alicex\keep.gguf"),
            "detail={}",
            reason.detail()
        );
    }

    #[test]
    fn drops_remote_provider_response_bodies() {
        let http_err = FailureReason::from_error(&InflectError::Llm(
            "OpenAI authentication failed (HTTP 401): {\"error\":{\"message\":\"Bad key sk-SECRET\"}}"
                .to_owned(),
        ));
        assert_eq!(http_err.kind(), FailureKind::Llm);
        assert_eq!(http_err.detail(), "OpenAI authentication failed (HTTP 401)");
        assert!(!http_err.detail().contains("sk-SECRET"));

        let rate_err = FailureReason::from_error(&InflectError::Llm(
            "Anthropic rate limited (HTTP 429, retry-after 12s): raw prompt echo".to_owned(),
        ));
        assert_eq!(
            rate_err.detail(),
            "Anthropic rate limited (HTTP 429, retry-after 12s)"
        );
        assert!(!rate_err.detail().contains("raw prompt echo"));

        let bare_http = FailureReason::new(
            FailureKind::Network,
            "HTTP 502: <html><body>secret backend stacktrace</body></html>",
        );
        assert_eq!(bare_http.detail(), "HTTP 502");
        assert!(!bare_http.detail().contains("stacktrace"));

        let raw_json =
            FailureReason::new(FailureKind::Llm, "{\"error\":\"echoed transcript secret\"}");
        assert_eq!(raw_json.detail(), "response body omitted");
        assert!(!raw_json.detail().contains("transcript"));
    }

    #[test]
    fn caps_length_and_sanitizes_deserialized_reasons() {
        let huge = "é".repeat(500);
        let capped = FailureReason::new(FailureKind::Io, &huge);
        assert_eq!(capped.detail().chars().count(), MAX_FAILURE_DETAIL_CHARS);
        assert!(capped.detail().ends_with("..."));

        let raw_json = r#"{"kind":"network","detail":"HTTP 403 downloading 'https://cdn.hf.co/x?sig=SECRET123'"}"#;
        let parsed: FailureReason = serde_json::from_str(raw_json).expect("deserialize");
        assert_eq!(parsed.detail(), "HTTP 403 downloading 'https://cdn.hf.co'");
        assert!(!parsed.detail().contains("SECRET123"));
    }
}
