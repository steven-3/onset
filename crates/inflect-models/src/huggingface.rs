use crate::gguf::{GgufInspection, inspect_remote_gguf};
use inflect_core::{
    InflectError, ModelCapabilities, ModelId, ModelKind, ModelSource, ModelSpec, Result,
};
use serde::{Deserialize, Deserializer, Serialize};
use std::time::Duration;

const DEFAULT_HF_BASE_URL: &str = "https://huggingface.co";
const HF_HOSTS: &[&str] = &["huggingface.co", "www.huggingface.co", "hf.co", "www.hf.co"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HuggingFaceRef {
    pub repo: String,
    pub revision: Option<String>,
    pub filename: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HuggingFaceCandidate {
    pub repo: String,
    pub revision: String,
    pub filename: String,
    pub size_bytes: u64,
    pub sha256: Option<String>,
    pub download_url: String,
    pub license: String,
    pub languages: Vec<String>,
}

impl HuggingFaceCandidate {
    pub fn model_id(&self) -> ModelId {
        let stem = self
            .filename
            .rsplit('/')
            .next()
            .unwrap_or(&self.filename)
            .strip_suffix(".gguf")
            .or_else(|| {
                self.filename
                    .rsplit('/')
                    .next()
                    .unwrap_or(&self.filename)
                    .strip_suffix(".GGUF")
            })
            .unwrap_or(&self.filename);
        ModelId::new(format!("{}--{}", slugify(&self.repo), slugify(stem)))
    }

    pub fn to_model_spec(&self, kind: ModelKind) -> ModelSpec {
        let display_name = self
            .filename
            .rsplit('/')
            .next()
            .unwrap_or(&self.filename)
            .strip_suffix(".gguf")
            .unwrap_or(&self.filename)
            .to_owned();

        ModelSpec {
            id: self.model_id(),
            kind,
            name: display_name,
            source: ModelSource::HuggingFace {
                repo: self.repo.clone(),
                revision: self.revision.clone(),
                filename: self.filename.clone(),
            },
            sha256: self.sha256.clone(),
            size_bytes: self.size_bytes,
            license: self.license.clone(),
            languages: self.languages.clone(),
            capabilities: ModelCapabilities::default(),
            description: Some(format!("{} ({})", self.repo, self.filename)),
            recommended: false,
            benchmarks: None,
        }
    }

    pub fn to_model_spec_with_inspection(&self, inspection: &GgufInspection) -> Result<ModelSpec> {
        let kind = inspection.kind.as_model_kind().ok_or_else(|| {
            InflectError::Io(format!(
                "cannot build ModelSpec for '{}': {}",
                self.filename, inspection.reason
            ))
        })?;
        Ok(self.to_model_spec_of(kind, inspection))
    }

    /// The spec for a model known to be of `kind`, whatever `inspection` took it for.
    pub fn to_model_spec_of(&self, kind: ModelKind, inspection: &GgufInspection) -> ModelSpec {
        let mut spec = self.to_model_spec(kind);
        if let Some(name) = &inspection.name
            && !name.trim().is_empty()
        {
            spec.name = name.clone();
        }
        if !inspection.languages.is_empty() {
            spec.languages = inspection.languages.clone();
        }
        if let Some(license) = &inspection.license
            && !license.trim().is_empty()
            && spec.license == "unknown"
        {
            spec.license = license.clone();
        }
        if kind == ModelKind::Speech {
            spec.capabilities = ModelCapabilities {
                vocabulary_hints: false,
                word_timings: inspection.word_timestamps.unwrap_or(false),
                streaming: inspection.streaming.unwrap_or(false),
            };
        }
        spec
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HuggingFaceRepo {
    pub repo: String,
    pub pinned_revision: String,
    pub license: String,
    pub languages: Vec<String>,
    pub pipeline_tag: Option<String>,
    pub library_name: Option<String>,
    pub candidates: Vec<HuggingFaceCandidate>,
    pub selected: Option<HuggingFaceCandidate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HuggingFaceSearchResult {
    pub repo: String,
    pub downloads: u64,
    pub likes: u64,
    pub pipeline_tag: Option<String>,
    pub license: Option<String>,
    pub gated: bool,
}

#[derive(Debug, Clone)]
pub struct HuggingFaceClient {
    base_url: String,
    pub(crate) agent: ureq::Agent,
}

impl Default for HuggingFaceClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HuggingFaceClient {
    pub fn new() -> Self {
        Self::with_base_url(DEFAULT_HF_BASE_URL)
    }

    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        let base_url = base_url.into().trim_end_matches('/').to_owned();
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(10)
            .tls_config(crate::download::system_tls())
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(Some(Duration::from_secs(30)))
            .user_agent(concat!("inflect-models/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Self { base_url, agent }
    }

    pub fn lookup(&self, input: &str) -> Result<HuggingFaceRepo> {
        let parsed = parse_huggingface_ref(input)?;
        let info_url = match &parsed.revision {
            Some(rev) => format!(
                "{}/api/models/{}/revision/{}",
                self.base_url,
                parsed.repo,
                encode_path_segment(rev)
            ),
            None => format!("{}/api/models/{}", self.base_url, parsed.repo),
        };

        let meta: HfModelApiResponse =
            self.get_json(&info_url, &parsed.repo, parsed.revision.as_deref())?;

        if meta.private {
            return Err(InflectError::Network(format!(
                "repository '{}' is private; Onset only installs public models without a token",
                parsed.repo
            )));
        }
        if meta.disabled {
            return Err(InflectError::Network(format!(
                "repository '{}' is disabled on Hugging Face",
                parsed.repo
            )));
        }
        if meta.gated {
            return Err(InflectError::Network(format!(
                "repository '{}' is gated on Hugging Face and requires approval; Onset only installs ungated public models without login",
                parsed.repo
            )));
        }

        let pinned_revision = meta
            .sha
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                InflectError::Network(format!(
                    "Hugging Face did not return a commit SHA for '{}'",
                    parsed.repo
                ))
            })?
            .to_owned();

        let license = extract_license(&meta);
        let languages = meta
            .card_data
            .as_ref()
            .map(|c| c.language.clone())
            .unwrap_or_default();
        let library_name = meta.card_data.as_ref().and_then(|c| c.library_name.clone());

        let tree_url = format!(
            "{}/api/models/{}/tree/{}?recursive=true",
            self.base_url,
            parsed.repo,
            encode_path_segment(&pinned_revision)
        );
        let tree: Vec<HfTreeEntry> =
            self.get_json(&tree_url, &parsed.repo, Some(&pinned_revision))?;

        let mut candidates: Vec<HuggingFaceCandidate> = tree
            .into_iter()
            .filter(|entry| entry.entry_type == "file" && is_gguf_path(&entry.path))
            .map(|entry| {
                let size_bytes = entry
                    .lfs
                    .as_ref()
                    .and_then(|l| l.size)
                    .unwrap_or(entry.size);
                let sha256 = entry
                    .lfs
                    .as_ref()
                    .and_then(|l| l.oid.as_deref())
                    .filter(|oid| is_sha256_hex(oid))
                    .map(|oid| oid.to_ascii_lowercase());
                let download_url = format_hf_resolve_url(
                    &self.base_url,
                    &parsed.repo,
                    &pinned_revision,
                    &entry.path,
                );
                HuggingFaceCandidate {
                    repo: parsed.repo.clone(),
                    revision: pinned_revision.clone(),
                    filename: entry.path,
                    size_bytes,
                    sha256,
                    download_url,
                    license: license.clone(),
                    languages: languages.clone(),
                }
            })
            .collect();
        candidates.sort_by(|a, b| a.filename.cmp(&b.filename));

        let selected = if let Some(requested_file) = &parsed.filename {
            if !is_gguf_path(requested_file) {
                return Err(InflectError::Io(format!(
                    "requested file '{requested_file}' is not a .gguf model file"
                )));
            }
            let found = candidates
                .iter()
                .find(|c| c.filename == *requested_file)
                .cloned()
                .ok_or_else(|| {
                    InflectError::Network(format!(
                        "file '{requested_file}' was not found in '{}' at revision '{}'",
                        parsed.repo, pinned_revision
                    ))
                })?;
            Some(found)
        } else {
            None
        };

        Ok(HuggingFaceRepo {
            repo: parsed.repo,
            pinned_revision,
            license,
            languages,
            pipeline_tag: meta.pipeline_tag,
            library_name,
            candidates,
            selected,
        })
    }

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<HuggingFaceSearchResult>> {
        let clamped_limit = limit.clamp(1, 50);
        let trimmed = query.trim();
        let url = if trimmed.is_empty() {
            format!(
                "{}/api/models?filter=gguf&sort=downloads&direction=-1&limit={clamped_limit}",
                self.base_url
            )
        } else {
            format!(
                "{}/api/models?search={}&filter=gguf&sort=downloads&direction=-1&limit={clamped_limit}",
                self.base_url,
                encode_query_component(trimmed)
            )
        };

        let items: Vec<HfSearchItem> = self.get_json(&url, trimmed, None)?;
        Ok(items
            .into_iter()
            .filter(|item| !item.private)
            .map(|item| {
                let license = item
                    .tags
                    .iter()
                    .find_map(|tag| tag.strip_prefix("license:").map(ToOwned::to_owned));
                HuggingFaceSearchResult {
                    repo: item.id,
                    downloads: item.downloads,
                    likes: item.likes,
                    pipeline_tag: item.pipeline_tag,
                    license,
                    gated: item.gated,
                }
            })
            .collect())
    }

    pub fn inspect_candidate(&self, candidate: &HuggingFaceCandidate) -> Result<GgufInspection> {
        inspect_remote_gguf(&candidate.download_url)
    }

    fn get_json<T: for<'de> Deserialize<'de>>(
        &self,
        url: &str,
        repo: &str,
        revision: Option<&str>,
    ) -> Result<T> {
        let mut response = self
            .agent
            .get(url)
            .header("Accept", "application/json")
            .call()
            .map_err(|err| InflectError::Network(inflect_core::web_request_failure(url, &err)))?;

        let status = response.status().as_u16();
        let body = response.body_mut().read_to_string().map_err(|err| {
            InflectError::Network(format!("failed reading Hugging Face response: {err}"))
        })?;

        match status {
            200..=299 => serde_json::from_str(&body).map_err(|err| {
                InflectError::Network(format!("invalid Hugging Face JSON from '{url}': {err}"))
            }),
            401 | 403 => Err(InflectError::Network(format!(
                "repository '{repo}' is private, gated, or does not exist on Hugging Face (public repos only; no login or token is used)"
            ))),
            404 => {
                if let Some(rev) = revision {
                    Err(InflectError::Network(format!(
                        "repository '{repo}' or revision '{rev}' was not found on Hugging Face"
                    )))
                } else {
                    Err(InflectError::Network(format!(
                        "repository '{repo}' was not found on Hugging Face"
                    )))
                }
            }
            other => Err(InflectError::Network(inflect_core::copy::net_refused(
                other,
            ))),
        }
    }
}

pub fn parse_huggingface_ref(input: &str) -> Result<HuggingFaceRef> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(InflectError::Io(
            "Hugging Face reference cannot be empty".to_owned(),
        ));
    }

    let without_fragment = trimmed.split('#').next().unwrap_or(trimmed);
    let without_query = without_fragment
        .split('?')
        .next()
        .unwrap_or(without_fragment);

    let path_str = if let Some(rest) = without_query
        .strip_prefix("https://")
        .or_else(|| without_query.strip_prefix("http://"))
    {
        let (host, path) = rest.split_once('/').ok_or_else(|| {
            InflectError::Io(format!(
                "missing repository path in Hugging Face URL '{trimmed}'"
            ))
        })?;
        let host_lower = host.to_ascii_lowercase();
        if !HF_HOSTS.contains(&host_lower.as_str()) {
            return Err(InflectError::Io(format!(
                "unsupported host '{host}'; expected huggingface.co or hf.co"
            )));
        }
        path
    } else if let Some((first, rest)) = without_query.split_once('/')
        && HF_HOSTS.contains(&first.to_ascii_lowercase().as_str())
    {
        rest
    } else {
        without_query
    };

    let raw_segments: Vec<&str> = path_str.trim_end_matches('/').split('/').collect();

    if raw_segments.iter().any(|s| s.is_empty()) {
        return Err(InflectError::Io(format!(
            "malformed Hugging Face path '{trimmed}'"
        )));
    }

    let mut segments = Vec::with_capacity(raw_segments.len());
    for seg in raw_segments {
        let decoded = percent_decode(seg)?;
        if decoded.is_empty()
            || decoded == "."
            || decoded == ".."
            || decoded.contains('/')
            || decoded.contains('\\')
            || decoded.contains('\0')
        {
            return Err(InflectError::Io(format!(
                "invalid path segment in Hugging Face reference '{trimmed}'"
            )));
        }
        segments.push(decoded);
    }

    if let Some(first) = segments.first()
        && (first.eq_ignore_ascii_case("datasets") || first.eq_ignore_ascii_case("spaces"))
    {
        return Err(InflectError::Io(format!(
            "'{trimmed}' is a Hugging Face {first} link; only model repositories are supported"
        )));
    }

    if segments.len() < 2 {
        return Err(InflectError::Io(format!(
            "expected 'owner/repo' or a Hugging Face model URL, got '{trimmed}'"
        )));
    }

    let owner = &segments[0];
    let repo_name = &segments[1];
    validate_repo_component(owner, trimmed)?;
    validate_repo_component(repo_name, trimmed)?;
    let repo = format!("{owner}/{repo_name}");

    match segments.len() {
        2 => Ok(HuggingFaceRef {
            repo,
            revision: None,
            filename: None,
        }),
        4 if segments[2] == "tree" => Ok(HuggingFaceRef {
            repo,
            revision: Some(segments[3].clone()),
            filename: None,
        }),
        n if n >= 5 && (segments[2] == "blob" || segments[2] == "resolve") => Ok(HuggingFaceRef {
            repo,
            revision: Some(segments[3].clone()),
            filename: Some(segments[4..].join("/")),
        }),
        _ => Err(InflectError::Io(format!(
            "unsupported Hugging Face model link shape '{trimmed}'"
        ))),
    }
}

pub fn resolve_download_url(source: &ModelSource) -> Result<String> {
    match source {
        ModelSource::HuggingFace {
            repo,
            revision,
            filename,
        } => {
            let parsed_repo = parse_huggingface_ref(repo)?;
            if parsed_repo.revision.is_some() || parsed_repo.filename.is_some() {
                return Err(InflectError::Io(format!(
                    "ModelSource::HuggingFace repo must be 'owner/repo', got '{repo}'"
                )));
            }
            let rev = revision.trim();
            if rev.is_empty() || rev.contains('/') || rev.contains('\\') || rev == ".." {
                return Err(InflectError::Io(format!(
                    "invalid Hugging Face revision '{revision}'"
                )));
            }
            validate_relative_file_path(filename)?;
            Ok(format_hf_resolve_url(
                DEFAULT_HF_BASE_URL,
                &parsed_repo.repo,
                rev,
                filename,
            ))
        }
        ModelSource::Url { url } => {
            let trimmed = url.trim();
            if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
                return Err(InflectError::Io(format!(
                    "model URL must start with http:// or https://, got '{url}'"
                )));
            }
            Ok(trimmed.to_owned())
        }
        ModelSource::LocalFile { path } => Err(InflectError::Io(format!(
            "local model '{}' does not have a download URL",
            path.display()
        ))),
    }
}

fn format_hf_resolve_url(base_url: &str, repo: &str, revision: &str, filename: &str) -> String {
    let encoded_file = filename
        .split('/')
        .map(encode_path_segment)
        .collect::<Vec<_>>()
        .join("/");
    format!(
        "{}/{}/resolve/{}/{}",
        base_url.trim_end_matches('/'),
        repo,
        encode_path_segment(revision),
        encoded_file
    )
}

fn validate_repo_component(part: &str, original: &str) -> Result<()> {
    if part.is_empty()
        || part.starts_with('.')
        || !part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(InflectError::Io(format!(
            "invalid repository identifier in '{original}'"
        )));
    }
    Ok(())
}

fn validate_relative_file_path(path: &str) -> Result<()> {
    let trimmed = path.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
    {
        return Err(InflectError::Io(format!("invalid model filename '{path}'")));
    }
    for segment in trimmed.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(InflectError::Io(format!("invalid model filename '{path}'")));
        }
    }
    Ok(())
}

fn is_gguf_path(path: &str) -> bool {
    path.len() > 5 && path.to_ascii_lowercase().ends_with(".gguf")
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn slugify(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').to_owned()
}

fn encode_path_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(hex_upper(byte >> 4));
            out.push(hex_upper(byte & 0x0f));
        }
    }
    out
}

fn encode_query_component(input: &str) -> String {
    encode_path_segment(input)
}

fn hex_upper(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        10..=15 => char::from(b'A' + (nibble - 10)),
        _ => unreachable!(),
    }
}

fn percent_decode(input: &str) -> Result<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(InflectError::Io(format!(
                    "truncated percent-encoding in '{input}'"
                )));
            }
            let hi = from_hex(bytes[i + 1])?;
            let lo = from_hex(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out)
        .map_err(|err| InflectError::Io(format!("invalid UTF-8 in URL path '{input}': {err}")))
}

fn from_hex(byte: u8) -> Result<u8> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(InflectError::Io("invalid hex escape in URL".to_owned())),
    }
}

fn extract_license(meta: &HfModelApiResponse) -> String {
    if let Some(card) = &meta.card_data {
        if let Some(name) = &card.license_name
            && !name.trim().is_empty()
        {
            return name.trim().to_owned();
        }
        if let Some(lic) = &card.license
            && !lic.trim().is_empty()
        {
            return lic.trim().to_owned();
        }
    }
    if let Some(tag_license) = meta
        .tags
        .iter()
        .find_map(|tag| tag.strip_prefix("license:"))
    {
        return tag_license.to_owned();
    }
    "unknown".to_owned()
}

#[derive(Debug, Deserialize)]
struct HfModelApiResponse {
    sha: Option<String>,
    #[serde(default, deserialize_with = "deserialize_gated")]
    gated: bool,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    disabled: bool,
    pipeline_tag: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(rename = "cardData")]
    card_data: Option<HfCardData>,
}

#[derive(Debug, Deserialize)]
struct HfCardData {
    license: Option<String>,
    license_name: Option<String>,
    library_name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    language: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct HfTreeEntry {
    #[serde(rename = "type")]
    entry_type: String,
    path: String,
    #[serde(default)]
    size: u64,
    lfs: Option<HfLfsInfo>,
}

#[derive(Debug, Deserialize)]
struct HfLfsInfo {
    oid: Option<String>,
    size: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct HfSearchItem {
    id: String,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    likes: u64,
    #[serde(default)]
    private: bool,
    #[serde(default, deserialize_with = "deserialize_gated")]
    gated: bool,
    pipeline_tag: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
}

fn deserialize_gated<'de, D>(deserializer: D) -> std::result::Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let val = serde_json::Value::deserialize(deserializer)?;
    Ok(match val {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(b) => b,
        serde_json::Value::String(s) => !s.is_empty() && !s.eq_ignore_ascii_case("false"),
        _ => true,
    })
}

fn deserialize_string_or_vec<'de, D>(deserializer: D) -> std::result::Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let val = serde_json::Value::deserialize(deserializer)?;
    Ok(match val {
        serde_json::Value::String(s) => vec![s],
        serde_json::Value::Array(arr) => arr
            .into_iter()
            .filter_map(|item| item.as_str().map(ToOwned::to_owned))
            .collect(),
        _ => Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use std::thread;

    #[test]
    fn a_file_name_in_any_language_is_looked_at() {
        assert!(is_gguf_path("模型.gguf") && is_gguf_path("q8/Model.GGUF"));
        assert!(!is_gguf_path("说明文件") && !is_gguf_path(".gguf"));
    }

    #[test]
    fn parses_short_form_repo_links_tree_blob_and_resolve_urls() {
        assert_eq!(
            parse_huggingface_ref("handy-computer/cohere-transcribe-2.0-nano-gguf")
                .expect("short form"),
            HuggingFaceRef {
                repo: "handy-computer/cohere-transcribe-2.0-nano-gguf".to_owned(),
                revision: None,
                filename: None,
            }
        );

        assert_eq!(
            parse_huggingface_ref(
                "  https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano/  "
            )
            .expect("repo url"),
            HuggingFaceRef {
                repo: "CohereLabs/cohere-transcribe-2.0-nano".to_owned(),
                revision: None,
                filename: None,
            }
        );

        assert_eq!(
            parse_huggingface_ref("https://www.huggingface.co/owner/repo?tab=files#readme")
                .expect("www repo url with query"),
            HuggingFaceRef {
                repo: "owner/repo".to_owned(),
                revision: None,
                filename: None,
            }
        );

        assert_eq!(
            parse_huggingface_ref("https://hf.co/owner/repo").expect("hf.co"),
            HuggingFaceRef {
                repo: "owner/repo".to_owned(),
                revision: None,
                filename: None,
            }
        );

        assert_eq!(
            parse_huggingface_ref("huggingface.co/owner/repo").expect("bare host"),
            HuggingFaceRef {
                repo: "owner/repo".to_owned(),
                revision: None,
                filename: None,
            }
        );

        assert_eq!(
            parse_huggingface_ref(
                "https://huggingface.co/owner/repo/tree/e964315c3683c5c767418452ccce0819f455ac11"
            )
            .expect("tree url"),
            HuggingFaceRef {
                repo: "owner/repo".to_owned(),
                revision: Some("e964315c3683c5c767418452ccce0819f455ac11".to_owned()),
                filename: None,
            }
        );

        assert_eq!(
            parse_huggingface_ref("https://huggingface.co/owner/repo/blob/main/nested/dir/my%20model-Q4_K_M.gguf?raw=1#L1")
                .expect("blob url"),
            HuggingFaceRef {
                repo: "owner/repo".to_owned(),
                revision: Some("main".to_owned()),
                filename: Some("nested/dir/my model-Q4_K_M.gguf".to_owned()),
            }
        );

        assert_eq!(
            parse_huggingface_ref("https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/e964315c3683c5c767418452ccce0819f455ac11/cohere-transcribe-2.0-nano-Q8_0.gguf?download=true")
                .expect("resolve url"),
            HuggingFaceRef {
                repo: "handy-computer/cohere-transcribe-2.0-nano-gguf".to_owned(),
                revision: Some("e964315c3683c5c767418452ccce0819f455ac11".to_owned()),
                filename: Some("cohere-transcribe-2.0-nano-Q8_0.gguf".to_owned()),
            }
        );
    }

    #[test]
    fn rejects_invalid_non_hf_dataset_space_and_traversal_inputs() {
        for bad in [
            "",
            "   ",
            "single-segment",
            "a/b/c",
            "https://github.com/owner/repo",
            "https://example.com/owner/repo",
            "https://huggingface.co/datasets/owner/repo",
            "https://huggingface.co/spaces/owner/repo",
            "https://huggingface.co/owner/repo/blob/main",
            "https://huggingface.co/owner/repo/resolve/main/",
            "https://huggingface.co/owner/repo/resolve/main/../../etc/passwd",
            "https://huggingface.co/owner/repo/unknown/main/model.gguf",
            "../evil/repo",
            "owner/..",
        ] {
            let err =
                parse_huggingface_ref(bad).expect_err(&format!("expected failure for {bad:?}"));
            assert!(
                !matches!(err, InflectError::NotImplemented(_)),
                "unexpected not_implemented for {bad:?}"
            );
        }
    }

    #[test]
    fn resolve_download_url_handles_hf_url_and_rejects_local_and_traversal() {
        let hf = ModelSource::HuggingFace {
            repo: "handy-computer/cohere-transcribe-2.0-nano-gguf".to_owned(),
            revision: "e964315c3683c5c767418452ccce0819f455ac11".to_owned(),
            filename: "sub dir/model Q8.gguf".to_owned(),
        };
        assert_eq!(
            resolve_download_url(&hf).expect("hf url"),
            "https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf/resolve/e964315c3683c5c767418452ccce0819f455ac11/sub%20dir/model%20Q8.gguf"
        );

        let direct = ModelSource::Url {
            url: "https://cdn.example.com/model.gguf".to_owned(),
        };
        assert_eq!(
            resolve_download_url(&direct).expect("direct url"),
            "https://cdn.example.com/model.gguf"
        );

        let local = ModelSource::LocalFile {
            path: PathBuf::from("/tmp/model.gguf"),
        };
        assert!(matches!(
            resolve_download_url(&local),
            Err(InflectError::Io(_))
        ));

        let bad_traversal = ModelSource::HuggingFace {
            repo: "owner/repo".to_owned(),
            revision: "main".to_owned(),
            filename: "../secret.gguf".to_owned(),
        };
        assert!(matches!(
            resolve_download_url(&bad_traversal),
            Err(InflectError::Io(_))
        ));
    }

    fn spawn_mock_hf_server(
        expected_requests: usize,
        saw_auth: Arc<AtomicBool>,
    ) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock hf");
        let addr = listener.local_addr().expect("addr");
        let base = format!("http://{addr}");

        let handle = thread::spawn(move || {
            for _ in 0..expected_requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                if req.to_ascii_lowercase().contains("\nauthorization:") {
                    saw_auth.store(true, Ordering::SeqCst);
                }
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");

                let (status, body) = match path {
                    "/api/models/acme/demo-gguf" | "/api/models/acme/demo-gguf/revision/main" => (
                        "200 OK",
                        r#"{
                            "id": "acme/demo-gguf",
                            "sha": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                            "gated": false,
                            "private": false,
                            "disabled": false,
                            "pipeline_tag": "automatic-speech-recognition",
                            "cardData": {
                                "license": "apache-2.0",
                                "library_name": "transcribe.cpp",
                                "language": ["en", "es"]
                            }
                        }"#,
                    ),
                    "/api/models/acme/demo-gguf/tree/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa?recursive=true" => {
                        (
                            "200 OK",
                            r#"[
                            {"type": "file", "path": "README.md", "size": 1200},
                            {"type": "directory", "path": "quant", "size": 0},
                            {
                                "type": "file",
                                "path": "demo-Q4_K_M.gguf",
                                "size": 12345,
                                "lfs": {
                                    "oid": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                                    "size": 12345
                                }
                            },
                            {
                                "type": "file",
                                "path": "quant/demo-Q8_0.gguf",
                                "size": 23456,
                                "lfs": {
                                    "oid": "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210",
                                    "size": 23456
                                }
                            }
                        ]"#,
                        )
                    }
                    "/api/models/meta-llama/gated-repo" => (
                        "200 OK",
                        r#"{"id":"meta-llama/gated-repo","sha":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","gated":"manual","private":false,"disabled":false}"#,
                    ),
                    "/api/models/secret/private-repo" => (
                        "401 Unauthorized",
                        r#"{"error":"Invalid username or password."}"#,
                    ),
                    "/api/models/missing/repo" => ("404 Not Found", r#"{"error":"Not Found"}"#),
                    p if p.starts_with("/api/models?search=qwen%20mini") => (
                        "200 OK",
                        r#"[
                            {"id":"acme/qwen-mini-gguf","downloads":5000,"likes":42,"private":false,"gated":false,"pipeline_tag":"text-generation","tags":["gguf","license:apache-2.0"]},
                            {"id":"secret/private-hit","downloads":9999,"likes":1,"private":true,"gated":false,"tags":["gguf"]},
                            {"id":"gated/model-gguf","downloads":100,"likes":2,"private":false,"gated":"auto","tags":["gguf"]}
                        ]"#,
                    ),
                    _ => ("404 Not Found", r#"{"error":"unexpected route"}"#),
                };

                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        (base, handle)
    }

    #[test]
    fn lookup_pins_commit_lists_ggufs_selects_blob_file_and_rejects_gated_private_missing() {
        let saw_auth = Arc::new(AtomicBool::new(false));
        let (base, server) = spawn_mock_hf_server(8, Arc::clone(&saw_auth));
        let client = HuggingFaceClient::with_base_url(&base);

        let repo = client.lookup("acme/demo-gguf").expect("lookup short form");
        assert_eq!(repo.repo, "acme/demo-gguf");
        assert_eq!(
            repo.pinned_revision,
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
        assert_eq!(repo.license, "apache-2.0");
        assert_eq!(repo.languages, vec!["en", "es"]);
        assert_eq!(repo.candidates.len(), 2);
        assert!(repo.selected.is_none());
        assert_eq!(repo.candidates[0].filename, "demo-Q4_K_M.gguf");
        assert_eq!(repo.candidates[0].size_bytes, 12345);
        assert_eq!(
            repo.candidates[0].sha256.as_deref(),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef")
        );
        assert_eq!(
            repo.candidates[0].download_url,
            format!(
                "{base}/acme/demo-gguf/resolve/aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/demo-Q4_K_M.gguf"
            )
        );

        let file_lookup = client
            .lookup("https://huggingface.co/acme/demo-gguf/blob/main/quant/demo-Q8_0.gguf")
            .expect("lookup blob file");
        let selected = file_lookup.selected.expect("selected file");
        assert_eq!(selected.filename, "quant/demo-Q8_0.gguf");
        assert_eq!(
            selected.revision,
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        );
        let spec = selected.to_model_spec(ModelKind::Speech);
        assert_eq!(spec.kind, ModelKind::Speech);
        assert_eq!(spec.size_bytes, 23456);
        assert_eq!(
            spec.sha256.as_deref(),
            Some("fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210")
        );

        let gated_err = client
            .lookup("meta-llama/gated-repo")
            .expect_err("gated must fail");
        assert!(
            gated_err.to_string().to_ascii_lowercase().contains("gated"),
            "got: {gated_err}"
        );

        let private_err = client
            .lookup("secret/private-repo")
            .expect_err("private must fail");
        assert!(
            private_err
                .to_string()
                .to_ascii_lowercase()
                .contains("private"),
            "got: {private_err}"
        );

        let missing_err = client
            .lookup("missing/repo")
            .expect_err("missing must fail");
        assert!(matches!(missing_err, InflectError::Network(_)));

        let hits = client.search("qwen mini", 5).expect("search");
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].repo, "acme/qwen-mini-gguf");
        assert_eq!(hits[0].downloads, 5000);
        assert_eq!(hits[0].license.as_deref(), Some("apache-2.0"));
        assert!(!hits[0].gated);
        assert_eq!(hits[1].repo, "gated/model-gguf");
        assert!(hits[1].gated);

        assert!(
            !saw_auth.load(Ordering::SeqCst),
            "must never send auth header"
        );
        server.join().expect("mock server");
    }
}
