use inflect_core::{InflectError, ModelKind, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

const GGUF_MAGIC: &[u8; 4] = b"GGUF";
const MAX_KEY_LEN: usize = 64 * 1024;
const MAX_STORED_STRING_LEN: usize = 8 * 1024;
const MAX_LANGUAGES: usize = 512;
const MAX_ARRAY_DEPTH: usize = 4;
const REMOTE_PREFIX_SIZES: [usize; 3] = [64 * 1024, 256 * 1024, 1024 * 1024];

const TRANSCRIBE_ASR_ARCHES: &[&str] = &[
    "canary",
    "canary_qwen",
    "cohere_asr",
    "cohere_v2",
    "funasr_nano",
    "gigaam",
    "granite_speech",
    "granite_speech5_ctc",
    "granite_speech_nar",
    "medasr",
    "moonshine",
    "moonshine_streaming",
    "moss",
    "parakeet",
    "qwen3_asr",
    "sensevoice",
    "voxtral",
    "voxtral_realtime",
    "whisper",
];

const TRANSCRIBE_NON_ASR_ARCHES: &[&str] = &[
    "ecapa_tdnn",
    "nemotron3_diar",
    "sava",
    "silero_vad",
    "smart_turn",
    "sortformer",
];

const NON_TEXT_LLM_ARCHES: &[&str] = &[
    "bert",
    "clip",
    "cohere_asr_v2",
    "deepseek2-ocr",
    "eurobert",
    "gemma-embedding",
    "gemma-embedding2",
    "jina-bert-v2",
    "jina-bert-v3",
    "kokoro",
    "llama-embed",
    "modern-bert",
    "moshi",
    "neo-bert",
    "nomic-bert",
    "nomic-bert-moe",
    "paddleocr",
    "pockettts",
    "qwen3tts",
    "t5encoder",
    "tiny-voca",
    "wavtokenizer-dec",
    "zonos3",
];

const KNOWN_LLM_ARCHES: &[&str] = &[
    "afmoe",
    "aion",
    "apertus",
    "arcee",
    "arctic",
    "arwkv7",
    "baichuan",
    "bailingmoe",
    "bailingmoe2",
    "bailingmoe3",
    "bitnet",
    "bloom",
    "chameleon",
    "chatglm",
    "clef",
    "clef-omni",
    "clef2",
    "clover_moe",
    "codeshell",
    "cogvlm",
    "cohere2",
    "cohere2moe",
    "command-r",
    "dbrx",
    "deci",
    "deepseek",
    "deepseek2",
    "deepseek32",
    "deepseek4",
    "deepseek41",
    "dots1",
    "dots3note",
    "dream",
    "ernie4_5",
    "ernie4_5-moe",
    "exaone",
    "exaone-moe",
    "exaone4",
    "falcon",
    "falcon-h1",
    "flint",
    "gemma",
    "gemma2",
    "gemma3",
    "gemma3n",
    "gemma4",
    "gemma4-assistant",
    "glm-dsa",
    "glm4",
    "glm4moe",
    "glm5-next",
    "gpt-oss",
    "gpt2",
    "gptj",
    "gptneox",
    "granite",
    "granite_swa",
    "granitehybrid",
    "granitemoe",
    "graniteswitch",
    "grok",
    "grovemoe",
    "hunyuan-dense",
    "hunyuan-moe",
    "hunyuan_vl",
    "hy_v3",
    "hy_v4",
    "hy_v4_flash",
    "internlm2",
    "jais",
    "jais2",
    "jamba",
    "kimi-linear",
    "lfm2",
    "lfm2moe",
    "lfm3",
    "llama",
    "llama4",
    "llada",
    "llada-moe",
    "mamba",
    "mamba2",
    "minicpm",
    "minicpm3",
    "minicpm5_moe",
    "minimax-01",
    "minimax-m2",
    "minimax-m3",
    "mistral-large4",
    "mistral3",
    "mistral4",
    "mpt",
    "nemotron",
    "nemotron_h",
    "nemotron_h_moe",
    "olmo",
    "olmo2",
    "olmoe",
    "openelm",
    "orion",
    "phi2",
    "phi3",
    "phimoe",
    "plamo",
    "plamo2",
    "plamo3",
    "qwen",
    "qwen2",
    "qwen2moe",
    "qwen2vl",
    "qwen3",
    "qwen35",
    "qwen35moe",
    "qwen3moe",
    "qwen3next",
    "qwen3vl",
    "qwen3vlmoe",
    "qwen4exp",
    "refact",
    "rwkv6",
    "rwkv6qwen2",
    "rwkv7",
    "seed_oss",
    "smallthinker",
    "smollm3",
    "stablelm",
    "starcoder",
    "starcoder2",
    "t5",
    "xverse",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClassificationKind {
    Speech,
    Llm,
    Unknown,
}

impl ClassificationKind {
    pub fn as_model_kind(self) -> Option<ModelKind> {
        match self {
            Self::Speech => Some(ModelKind::Speech),
            Self::Llm => Some(ModelKind::Llm),
            Self::Unknown => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClassificationConfidence {
    High,
    Medium,
    Low,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GgufInspection {
    pub version: u32,
    pub tensor_count: u64,
    pub kv_count: u64,
    pub kv_read: u64,
    pub truncated: bool,
    pub architecture: Option<String>,
    pub name: Option<String>,
    pub general_type: Option<String>,
    pub file_type: Option<u32>,
    pub license: Option<String>,
    pub languages: Vec<String>,
    pub streaming: Option<bool>,
    pub word_timestamps: Option<bool>,
    pub kind: ClassificationKind,
    pub confidence: ClassificationConfidence,
    pub reason: String,
}

#[derive(Default)]
struct ExtractedMetadata {
    architecture: Option<String>,
    name: Option<String>,
    general_type: Option<String>,
    file_type: Option<u32>,
    license: Option<String>,
    languages: Vec<String>,
    streaming: Option<bool>,
    word_timestamps: Option<bool>,
    has_stt_key: bool,
    has_clip_key: bool,
    seen_keys: HashSet<String>,
}

#[derive(Debug)]
enum ParseStop {
    Truncated,
    Invalid(String),
}

pub fn inspect_gguf_bytes(bytes: &[u8]) -> Result<GgufInspection> {
    let mut cursor = Cursor::new(bytes);
    Ok(inspect_reader(&mut cursor, Some(bytes.len() as u64))?.0)
}

pub fn inspect_gguf_file(path: &Path) -> Result<GgufInspection> {
    let file = File::open(path).map_err(|err| {
        InflectError::Io(format!("failed to open GGUF '{}': {err}", path.display()))
    })?;
    let file_len = file.metadata().ok().map(|m| m.len());
    let mut reader = BufReader::new(file);
    Ok(inspect_reader(&mut reader, file_len)?.0)
}

pub fn inspect_remote_gguf(url: &str) -> Result<GgufInspection> {
    let agent = remote_http_agent();
    inspect_remote_gguf_with_agent(&agent, url)
}

pub(crate) fn inspect_remote_gguf_with_agent(
    agent: &ureq::Agent,
    url: &str,
) -> Result<GgufInspection> {
    let mut last_inspection = None;

    for &prefix_size in &REMOTE_PREFIX_SIZES {
        let bytes = fetch_remote_prefix(agent, url, prefix_size)?;
        let mut cursor = Cursor::new(bytes.as_slice());
        let (inspection, can_improve) = inspect_reader(&mut cursor, Some(bytes.len() as u64))?;
        let done = !can_improve || bytes.len() < prefix_size;
        last_inspection = Some(inspection);
        if done {
            break;
        }
    }

    last_inspection
        .ok_or_else(|| InflectError::Network(format!("failed to inspect remote GGUF at '{url}'")))
}

pub(crate) fn remote_http_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .tls_config(crate::download::system_tls())
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(30)))
        .user_agent(concat!("inflect-models/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn fetch_remote_prefix(agent: &ureq::Agent, url: &str, prefix_size: usize) -> Result<Vec<u8>> {
    let range_header = format!("bytes=0-{}", prefix_size.saturating_sub(1));
    let mut response =
        crate::download::request_following_redirects(agent, url, Some(&range_header), None)?;

    let status = response.status().as_u16();
    if status != 200 && status != 206 {
        return Err(InflectError::Network(format!(
            "remote GGUF request for '{url}' returned HTTP {status}"
        )));
    }

    let mut buf = Vec::with_capacity(prefix_size.min(64 * 1024));
    response
        .body_mut()
        .as_reader()
        .take(prefix_size as u64)
        .read_to_end(&mut buf)
        .map_err(|err| {
            InflectError::Network(format!("failed reading GGUF prefix from '{url}': {err}"))
        })?;
    Ok(buf)
}

fn inspect_reader<R: Read + Seek>(
    reader: &mut R,
    known_len: Option<u64>,
) -> Result<(GgufInspection, bool)> {
    let mut header = [0u8; 24];
    reader
        .read_exact(&mut header)
        .map_err(|_| InflectError::Io("file is too short to be a GGUF header".to_owned()))?;

    if &header[0..4] != GGUF_MAGIC {
        return Err(InflectError::Io(
            "invalid GGUF magic bytes (expected 'GGUF')".to_owned(),
        ));
    }

    let version = u32::from_le_bytes(header[4..8].try_into().expect("4 bytes"));
    if version != 2 && version != 3 {
        return Err(InflectError::Io(format!(
            "unsupported GGUF version {version} (only versions 2 and 3 are supported)"
        )));
    }

    let tensor_count = u64::from_le_bytes(header[8..16].try_into().expect("8 bytes"));
    let kv_count = u64::from_le_bytes(header[16..24].try_into().expect("8 bytes"));

    let mut meta = ExtractedMetadata::default();
    let mut kv_read = 0u64;
    let mut truncated = false;

    for _ in 0..kv_count {
        match read_kv_entry(reader, known_len, &mut meta) {
            Ok(()) => kv_read += 1,
            Err(ParseStop::Truncated) => {
                truncated = true;
                break;
            }
            Err(ParseStop::Invalid(msg)) => return Err(InflectError::Io(msg)),
        }
    }

    let (kind, confidence, reason, can_improve) = classify_metadata(&meta, truncated);

    Ok((
        GgufInspection {
            version,
            tensor_count,
            kv_count,
            kv_read,
            truncated,
            architecture: meta.architecture,
            name: meta.name,
            general_type: meta.general_type,
            file_type: meta.file_type,
            license: meta.license,
            languages: meta.languages,
            streaming: meta.streaming,
            word_timestamps: meta.word_timestamps,
            kind,
            confidence,
            reason,
        },
        can_improve,
    ))
}

fn read_kv_entry<R: Read + Seek>(
    reader: &mut R,
    known_len: Option<u64>,
    meta: &mut ExtractedMetadata,
) -> std::result::Result<(), ParseStop> {
    let key = read_gguf_string(reader, MAX_KEY_LEN)?;
    let value_type = read_u32(reader)?;

    if key.starts_with("stt.") {
        meta.has_stt_key = true;
    } else if key.starts_with("clip.") {
        meta.has_clip_key = true;
    }

    let keep_key = key.ends_with(".block_count")
        || key.ends_with(".context_length")
        || key.ends_with(".embedding_length");

    match (key.as_str(), value_type) {
        ("general.architecture", 8) => {
            meta.architecture = Some(read_gguf_string(reader, MAX_STORED_STRING_LEN)?);
        }
        ("general.name", 8) => {
            meta.name = Some(read_gguf_string(reader, MAX_STORED_STRING_LEN)?);
        }
        ("general.type", 8) => {
            meta.general_type = Some(read_gguf_string(reader, MAX_STORED_STRING_LEN)?);
        }
        ("general.license", 8) => {
            meta.license = Some(read_gguf_string(reader, MAX_STORED_STRING_LEN)?);
        }
        ("general.file_type", 4) => {
            meta.file_type = Some(read_u32(reader)?);
        }
        ("stt.capability.streaming", 7) => {
            meta.streaming = Some(read_u8(reader)? != 0);
        }
        ("stt.capability.word_timestamps", 7) => {
            meta.word_timestamps = Some(read_u8(reader)? != 0);
        }
        ("general.languages", 9) => {
            let elem_type = read_u32(reader)?;
            let count = read_u64(reader)?;
            if elem_type == 8 && count <= MAX_LANGUAGES as u64 {
                let mut langs = Vec::with_capacity(count as usize);
                for _ in 0..count {
                    langs.push(read_gguf_string(reader, 128)?);
                }
                meta.languages = langs;
            } else {
                skip_array_elements(reader, known_len, elem_type, count, 1)?;
            }
        }
        _ => {
            skip_value(reader, known_len, value_type, 0)?;
        }
    }

    if keep_key {
        meta.seen_keys.insert(key);
    }

    Ok(())
}

fn classify_metadata(
    meta: &ExtractedMetadata,
    truncated: bool,
) -> (ClassificationKind, ClassificationConfidence, String, bool) {
    if let Some(general_type) = meta.general_type.as_deref()
        && !general_type.eq_ignore_ascii_case("model")
    {
        return (
            ClassificationKind::Unknown,
            ClassificationConfidence::High,
            format!("GGUF general.type is '{general_type}', not a runnable model"),
            false,
        );
    }

    let Some(arch) = meta.architecture.as_deref() else {
        return (
            ClassificationKind::Unknown,
            ClassificationConfidence::Low,
            if truncated {
                "GGUF prefix truncated before general.architecture".to_owned()
            } else {
                "GGUF header does not declare general.architecture".to_owned()
            },
            truncated,
        );
    };

    if TRANSCRIBE_NON_ASR_ARCHES.contains(&arch) {
        return (
            ClassificationKind::Unknown,
            ClassificationConfidence::High,
            format!(
                "transcribe.cpp auxiliary audio architecture '{arch}' does not transcribe speech"
            ),
            false,
        );
    }

    if TRANSCRIBE_ASR_ARCHES.contains(&arch) {
        if meta.has_stt_key {
            return (
                ClassificationKind::Speech,
                ClassificationConfidence::High,
                format!("transcribe.cpp speech architecture '{arch}' with stt.* metadata"),
                false,
            );
        }
        return (
            ClassificationKind::Speech,
            ClassificationConfidence::Medium,
            format!("transcribe.cpp speech architecture '{arch}' (no stt.* keys read)"),
            truncated,
        );
    }

    if meta.has_stt_key {
        return (
            ClassificationKind::Speech,
            ClassificationConfidence::Medium,
            format!("unlisted architecture '{arch}' carries transcribe.cpp stt.* metadata"),
            false,
        );
    }

    if NON_TEXT_LLM_ARCHES.contains(&arch) || meta.has_clip_key {
        return (
            ClassificationKind::Unknown,
            ClassificationConfidence::High,
            format!("architecture '{arch}' is not a text-generation language model"),
            false,
        );
    }

    let hparam_hits = [
        format!("{arch}.block_count"),
        format!("{arch}.context_length"),
        format!("{arch}.embedding_length"),
    ]
    .into_iter()
    .filter(|k| meta.seen_keys.contains(k))
    .count();
    let has_llm_hparams = hparam_hits >= 2;

    if KNOWN_LLM_ARCHES.contains(&arch) {
        if has_llm_hparams {
            return (
                ClassificationKind::Llm,
                ClassificationConfidence::High,
                format!(
                    "llama.cpp language model architecture '{arch}' with structural hyperparameters"
                ),
                false,
            );
        }
        return (
            ClassificationKind::Llm,
            ClassificationConfidence::Medium,
            format!("known llama.cpp architecture '{arch}' (hyperparameters not read)"),
            truncated,
        );
    }

    if has_llm_hparams {
        return (
            ClassificationKind::Llm,
            ClassificationConfidence::Medium,
            format!("unlisted architecture '{arch}' carries language-model hyperparameters"),
            false,
        );
    }

    let confidence = if truncated {
        ClassificationConfidence::Low
    } else {
        ClassificationConfidence::Medium
    };
    (
        ClassificationKind::Unknown,
        confidence,
        format!("unrecognized GGUF architecture '{arch}'"),
        truncated,
    )
}

fn fixed_scalar_width(value_type: u32) -> Option<u64> {
    match value_type {
        0 | 1 | 7 => Some(1),
        2 | 3 => Some(2),
        4..=6 => Some(4),
        10..=12 => Some(8),
        _ => None,
    }
}

fn skip_value<R: Read + Seek>(
    reader: &mut R,
    known_len: Option<u64>,
    value_type: u32,
    depth: usize,
) -> std::result::Result<(), ParseStop> {
    if let Some(width) = fixed_scalar_width(value_type) {
        return skip_bytes(reader, known_len, width);
    }

    match value_type {
        8 => {
            let len = read_u64(reader)?;
            skip_bytes(reader, known_len, len)
        }
        9 => {
            if depth >= MAX_ARRAY_DEPTH {
                return Err(ParseStop::Invalid(
                    "GGUF metadata array nesting depth exceeded".to_owned(),
                ));
            }
            let elem_type = read_u32(reader)?;
            let count = read_u64(reader)?;
            skip_array_elements(reader, known_len, elem_type, count, depth + 1)
        }
        other => Err(ParseStop::Invalid(format!(
            "unknown GGUF metadata value type {other}"
        ))),
    }
}

fn skip_array_elements<R: Read + Seek>(
    reader: &mut R,
    known_len: Option<u64>,
    elem_type: u32,
    count: u64,
    depth: usize,
) -> std::result::Result<(), ParseStop> {
    if let Some(width) = fixed_scalar_width(elem_type) {
        let total = count
            .checked_mul(width)
            .ok_or_else(|| ParseStop::Invalid("GGUF array byte length overflow".to_owned()))?;
        return skip_bytes(reader, known_len, total);
    }

    for _ in 0..count {
        skip_value(reader, known_len, elem_type, depth)?;
    }
    Ok(())
}

fn skip_bytes<R: Read + Seek>(
    reader: &mut R,
    known_len: Option<u64>,
    count: u64,
) -> std::result::Result<(), ParseStop> {
    if count == 0 {
        return Ok(());
    }
    let pos = reader
        .stream_position()
        .map_err(|err| ParseStop::Invalid(format!("failed reading GGUF offset: {err}")))?;
    let target = pos
        .checked_add(count)
        .ok_or_else(|| ParseStop::Invalid("GGUF offset overflow".to_owned()))?;
    if let Some(len) = known_len
        && target > len
    {
        return Err(ParseStop::Truncated);
    }
    reader
        .seek(SeekFrom::Start(target))
        .map_err(|err| ParseStop::Invalid(format!("failed seeking GGUF stream: {err}")))?;
    Ok(())
}

fn read_u8<R: Read>(reader: &mut R) -> std::result::Result<u8, ParseStop> {
    let mut b = [0u8; 1];
    read_exact_or_truncated(reader, &mut b)?;
    Ok(b[0])
}

fn read_u32<R: Read>(reader: &mut R) -> std::result::Result<u32, ParseStop> {
    let mut b = [0u8; 4];
    read_exact_or_truncated(reader, &mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_u64<R: Read>(reader: &mut R) -> std::result::Result<u64, ParseStop> {
    let mut b = [0u8; 8];
    read_exact_or_truncated(reader, &mut b)?;
    Ok(u64::from_le_bytes(b))
}

fn read_gguf_string<R: Read>(
    reader: &mut R,
    max_len: usize,
) -> std::result::Result<String, ParseStop> {
    let len_u64 = read_u64(reader)?;
    let len = usize::try_from(len_u64)
        .map_err(|_| ParseStop::Invalid("GGUF string length exceeds address space".to_owned()))?;
    if len > max_len {
        return Err(ParseStop::Invalid(format!(
            "GGUF string length {len} exceeds cap {max_len}"
        )));
    }
    let mut bytes = vec![0u8; len];
    read_exact_or_truncated(reader, &mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_exact_or_truncated<R: Read>(
    reader: &mut R,
    buf: &mut [u8],
) -> std::result::Result<(), ParseStop> {
    match reader.read_exact(buf) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => Err(ParseStop::Truncated),
        Err(err) => Err(ParseStop::Invalid(format!(
            "failed reading GGUF stream: {err}"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use std::thread;

    struct GgufBuilder {
        version: u32,
        tensor_count: u64,
        kvs: Vec<Vec<u8>>,
    }

    impl GgufBuilder {
        fn new(version: u32) -> Self {
            Self {
                version,
                tensor_count: 10,
                kvs: Vec::new(),
            }
        }

        fn push_str(buf: &mut Vec<u8>, s: &str) {
            buf.extend_from_slice(&(s.len() as u64).to_le_bytes());
            buf.extend_from_slice(s.as_bytes());
        }

        fn kv_string(mut self, key: &str, value: &str) -> Self {
            let mut entry = Vec::new();
            Self::push_str(&mut entry, key);
            entry.extend_from_slice(&8u32.to_le_bytes());
            Self::push_str(&mut entry, value);
            self.kvs.push(entry);
            self
        }

        fn kv_u32(mut self, key: &str, value: u32) -> Self {
            let mut entry = Vec::new();
            Self::push_str(&mut entry, key);
            entry.extend_from_slice(&4u32.to_le_bytes());
            entry.extend_from_slice(&value.to_le_bytes());
            self.kvs.push(entry);
            self
        }

        fn kv_bool(mut self, key: &str, value: bool) -> Self {
            let mut entry = Vec::new();
            Self::push_str(&mut entry, key);
            entry.extend_from_slice(&7u32.to_le_bytes());
            entry.push(u8::from(value));
            self.kvs.push(entry);
            self
        }

        fn kv_string_array(mut self, key: &str, values: &[&str]) -> Self {
            let mut entry = Vec::new();
            Self::push_str(&mut entry, key);
            entry.extend_from_slice(&9u32.to_le_bytes());
            entry.extend_from_slice(&8u32.to_le_bytes());
            entry.extend_from_slice(&(values.len() as u64).to_le_bytes());
            for v in values {
                Self::push_str(&mut entry, v);
            }
            self.kvs.push(entry);
            self
        }

        fn kv_u8_array(mut self, key: &str, len: usize) -> Self {
            let mut entry = Vec::new();
            Self::push_str(&mut entry, key);
            entry.extend_from_slice(&9u32.to_le_bytes());
            entry.extend_from_slice(&0u32.to_le_bytes());
            entry.extend_from_slice(&(len as u64).to_le_bytes());
            entry.resize(entry.len() + len, 0xAB);
            self.kvs.push(entry);
            self
        }

        fn build(self) -> Vec<u8> {
            let mut out = Vec::new();
            out.extend_from_slice(b"GGUF");
            out.extend_from_slice(&self.version.to_le_bytes());
            out.extend_from_slice(&self.tensor_count.to_le_bytes());
            out.extend_from_slice(&(self.kvs.len() as u64).to_le_bytes());
            for kv in self.kvs {
                out.extend_from_slice(&kv);
            }
            out
        }
    }

    #[test]
    fn rejects_invalid_magic_short_header_and_unsupported_version() {
        for bad in [
            b"".as_slice(),
            b"GGUF\x03\x00".as_slice(),
            b"ggml\x03\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00"
                .as_slice(),
        ] {
            let err = inspect_gguf_bytes(bad).expect_err("invalid header must fail");
            assert!(matches!(err, InflectError::Io(_)), "got {err:?}");
        }

        let v1 = GgufBuilder::new(1)
            .kv_string("general.architecture", "llama")
            .build();
        let err = inspect_gguf_bytes(&v1).expect_err("gguf v1 must fail");
        assert!(matches!(err, InflectError::Io(_)));

        let v99 = GgufBuilder::new(99)
            .kv_string("general.architecture", "llama")
            .build();
        let err = inspect_gguf_bytes(&v99).expect_err("gguf v99 must fail");
        assert!(matches!(err, InflectError::Io(_)));
    }

    #[test]
    fn classifies_transcribe_cpp_speech_architectures_with_high_confidence() {
        for arch in [
            "cohere_v2",
            "parakeet",
            "whisper",
            "moonshine",
            "qwen3_asr",
            "granite_speech",
        ] {
            let bytes = GgufBuilder::new(3)
                .kv_string("general.architecture", arch)
                .kv_string("general.name", "Sample Speech")
                .kv_string("general.license", "apache-2.0")
                .kv_string_array("general.languages", &["en", "fr"])
                .kv_u32("stt.frontend.sample_rate", 16000)
                .kv_bool("stt.capability.streaming", arch == "parakeet")
                .kv_bool("stt.capability.word_timestamps", true)
                .kv_u32("general.file_type", 7)
                .build();

            let info = inspect_gguf_bytes(&bytes).expect("inspect speech");
            assert_eq!(info.kind, ClassificationKind::Speech, "arch={arch}");
            assert_eq!(
                info.confidence,
                ClassificationConfidence::High,
                "arch={arch}"
            );
            assert_eq!(info.architecture.as_deref(), Some(arch));
            assert_eq!(info.name.as_deref(), Some("Sample Speech"));
            assert_eq!(info.license.as_deref(), Some("apache-2.0"));
            assert_eq!(info.languages, vec!["en", "fr"]);
            assert_eq!(info.streaming, Some(arch == "parakeet"));
            assert_eq!(info.word_timestamps, Some(true));
            assert_eq!(info.file_type, Some(7));
            assert!(!info.truncated);
        }
    }

    #[test]
    fn classifies_unlisted_speech_arch_with_stt_keys_and_rejects_non_asr_audio_utils() {
        let future_stt = GgufBuilder::new(3)
            .kv_string("general.architecture", "future_asr_v9")
            .kv_u32("stt.frontend.sample_rate", 16000)
            .build();
        let info = inspect_gguf_bytes(&future_stt).expect("inspect future stt");
        assert_eq!(info.kind, ClassificationKind::Speech);
        assert_eq!(info.confidence, ClassificationConfidence::Medium);

        for aux in [
            "silero_vad",
            "sortformer",
            "nemotron3_diar",
            "ecapa_tdnn",
            "smart_turn",
            "sava",
        ] {
            let bytes = GgufBuilder::new(3)
                .kv_string("general.architecture", aux)
                .kv_u32("stt.frontend.sample_rate", 16000)
                .build();
            let info = inspect_gguf_bytes(&bytes).expect("inspect aux audio");
            assert_eq!(info.kind, ClassificationKind::Unknown, "aux={aux}");
            assert_eq!(info.confidence, ClassificationConfidence::High, "aux={aux}");
        }
    }

    #[test]
    fn classifies_llama_cpp_llms_and_future_llms_while_excluding_non_text_models() {
        for arch in [
            "llama", "qwen2", "qwen3", "gemma3", "phi3", "granite", "cohere2",
        ] {
            let bytes = GgufBuilder::new(3)
                .kv_string("general.architecture", arch)
                .kv_string("general.type", "model")
                .kv_string("general.name", "Sample LLM")
                .kv_u32(&format!("{arch}.block_count"), 24)
                .kv_u32(&format!("{arch}.context_length"), 32768)
                .kv_u32(&format!("{arch}.embedding_length"), 1024)
                .build();
            let info = inspect_gguf_bytes(&bytes).expect("inspect llm");
            assert_eq!(info.kind, ClassificationKind::Llm, "arch={arch}");
            assert_eq!(
                info.confidence,
                ClassificationConfidence::High,
                "arch={arch}"
            );
        }

        let future_llm = GgufBuilder::new(2)
            .kv_string("general.architecture", "hyperion9")
            .kv_u32("hyperion9.block_count", 32)
            .kv_u32("hyperion9.context_length", 131072)
            .kv_u32("hyperion9.embedding_length", 4096)
            .build();
        let info = inspect_gguf_bytes(&future_llm).expect("inspect future llm");
        assert_eq!(info.version, 2);
        assert_eq!(info.kind, ClassificationKind::Llm);
        assert_eq!(info.confidence, ClassificationConfidence::Medium);

        for non_model_type in ["adapter", "imatrix", "mmproj"] {
            let bytes = GgufBuilder::new(3)
                .kv_string("general.architecture", "llama")
                .kv_string("general.type", non_model_type)
                .kv_u32("llama.block_count", 24)
                .kv_u32("llama.context_length", 8192)
                .kv_u32("llama.embedding_length", 2048)
                .build();
            let info = inspect_gguf_bytes(&bytes).expect("inspect non-model");
            assert_eq!(
                info.kind,
                ClassificationKind::Unknown,
                "type={non_model_type}"
            );
            assert_eq!(info.confidence, ClassificationConfidence::High);
        }

        for non_llm_arch in ["clip", "bert", "gemma-embedding", "kokoro", "cohere_asr_v2"] {
            let bytes = GgufBuilder::new(3)
                .kv_string("general.architecture", non_llm_arch)
                .kv_u32(&format!("{non_llm_arch}.block_count"), 12)
                .kv_u32(&format!("{non_llm_arch}.context_length"), 512)
                .kv_u32(&format!("{non_llm_arch}.embedding_length"), 768)
                .build();
            let info = inspect_gguf_bytes(&bytes).expect("inspect non-llm");
            assert_eq!(
                info.kind,
                ClassificationKind::Unknown,
                "arch={non_llm_arch}"
            );
            assert_eq!(info.confidence, ClassificationConfidence::High);
        }
    }

    #[test]
    fn truncated_prefix_mid_tokenizer_array_still_classifies_cleanly() {
        let mut full = GgufBuilder::new(3)
            .kv_string("general.architecture", "qwen2")
            .kv_string("general.type", "model")
            .kv_u32("qwen2.block_count", 24)
            .kv_u32("qwen2.context_length", 32768)
            .kv_u32("qwen2.embedding_length", 896)
            .kv_u8_array("tokenizer.ggml.tokens_blob", 200_000)
            .build();
        full.truncate(4096);

        let info = inspect_gguf_bytes(&full).expect("truncated prefix parses");
        assert!(info.truncated);
        assert_eq!(info.kind, ClassificationKind::Llm);
        assert_eq!(info.confidence, ClassificationConfidence::High);
        assert_eq!(info.architecture.as_deref(), Some("qwen2"));
    }

    #[test]
    fn inspect_gguf_file_reads_from_disk_and_skips_large_arrays() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("sample.gguf");
        let bytes = GgufBuilder::new(3)
            .kv_string("general.architecture", "parakeet")
            .kv_u32("stt.frontend.sample_rate", 16000)
            .kv_u8_array("tokenizer.blob", 128_000)
            .kv_bool("stt.capability.streaming", true)
            .build();
        std::fs::write(&path, &bytes).expect("write gguf");

        let info = inspect_gguf_file(&path).expect("inspect file");
        assert_eq!(info.kind, ClassificationKind::Speech);
        assert_eq!(info.confidence, ClassificationConfidence::High);
        assert_eq!(info.streaming, Some(true));
        assert!(!info.truncated);
    }

    #[test]
    fn inspect_remote_gguf_uses_range_requests_and_expands_when_arch_follows_large_kv() {
        let payload = GgufBuilder::new(3)
            .kv_u8_array("leading.padding", 70_000)
            .kv_string("general.architecture", "cohere_v2")
            .kv_u32("stt.frontend.sample_rate", 16000)
            .kv_u8_array("weights.padding", 500_000)
            .build();
        let total_len = payload.len();
        let served_bytes = Arc::new(AtomicUsize::new(0));
        let request_count = Arc::new(AtomicUsize::new(0));

        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let served_clone = Arc::clone(&served_bytes);
        let req_clone = Arc::clone(&request_count);
        let payload_clone = payload.clone();

        let server = thread::spawn(move || {
            for _ in 0..3 {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut req_buf = [0u8; 4096];
                let n = stream.read(&mut req_buf).unwrap_or(0);
                let req_text = String::from_utf8_lossy(&req_buf[..n]);
                let first_line = req_text.lines().next().unwrap_or("");
                req_clone.fetch_add(1, Ordering::SeqCst);

                if first_line.contains("/missing.gguf") {
                    let _ = stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    continue;
                }

                let mut start = 0usize;
                let mut end = payload_clone.len() - 1;
                let mut is_range = false;
                for line in req_text.lines() {
                    let lower = line.to_ascii_lowercase();
                    if let Some(rest) = lower.strip_prefix("range: bytes=") {
                        is_range = true;
                        let parts: Vec<&str> = rest.trim().split('-').collect();
                        if parts.len() == 2 {
                            start = parts[0].parse().unwrap_or(0);
                            if !parts[1].is_empty() {
                                end = parts[1]
                                    .parse::<usize>()
                                    .unwrap_or(payload_clone.len() - 1)
                                    .min(payload_clone.len() - 1);
                            }
                        }
                    }
                }
                let slice = &payload_clone[start..=end];
                served_clone.fetch_add(slice.len(), Ordering::SeqCst);
                let header = if is_range {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total_len}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        slice.len()
                    )
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        slice.len()
                    )
                };
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(slice);
            }
        });

        let info = inspect_remote_gguf(&format!("http://{addr}/model.gguf"))
            .expect("remote gguf inspection");
        assert_eq!(info.kind, ClassificationKind::Speech);
        assert_eq!(info.confidence, ClassificationConfidence::High);
        assert_eq!(info.architecture.as_deref(), Some("cohere_v2"));
        assert!(
            served_bytes.load(Ordering::SeqCst) < total_len,
            "must not download full payload"
        );
        assert_eq!(request_count.load(Ordering::SeqCst), 2);

        let err =
            inspect_remote_gguf(&format!("http://{addr}/missing.gguf")).expect_err("404 must fail");
        assert!(matches!(err, InflectError::Network(_)));

        server.join().expect("server thread");
    }
}
