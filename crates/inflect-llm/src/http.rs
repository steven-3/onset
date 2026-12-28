use inflect_core::{InflectError, Result};
use std::io::BufRead;
use std::net::IpAddr;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};
use ureq::Agent;
use ureq::config::ConfigBuilder;
use ureq::tls::{RootCerts, TlsConfig};
use ureq::typestate::AgentScope;
use url::{Host, Url};

const MAX_SSE_LINE_BYTES: usize = 4 * 1024 * 1024;
pub(crate) const ERROR_BODY_LIMIT: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionVerdict {
    Works,
    BadKey {
        detail: String,
    },
    WrongModel {
        detail: String,
    },
    Unreachable {
        detail: String,
    },
    /// The service is there and the account may not use it now, such as at a usage limit.
    NotAvailable {
        detail: String,
    },
}

#[derive(Debug, Clone)]
pub(crate) struct ValidatedBaseUrl {
    normalized: String,
    host: String,
    is_loopback: bool,
}

impl ValidatedBaseUrl {
    pub(crate) fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        let parsed = Url::parse(trimmed)
            .map_err(|err| InflectError::Llm(format!("invalid provider base URL: {err}")))?;

        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(InflectError::Llm(
                "provider base URL must not contain embedded credentials".to_owned(),
            ));
        }

        let host = parsed
            .host()
            .ok_or_else(|| InflectError::Llm("provider base URL is missing a host".to_owned()))?;
        let is_loopback = is_loopback_host(&host);

        match parsed.scheme() {
            "https" => {}
            "http" if is_loopback => {}
            "http" => {
                return Err(InflectError::Llm(
                    "non-loopback provider base URL must use https".to_owned(),
                ));
            }
            scheme => {
                return Err(InflectError::Llm(format!(
                    "unsupported provider URL scheme '{scheme}'; use https"
                )));
            }
        }

        let host_str = host.to_string().to_ascii_lowercase();
        let normalized = parsed.as_str().trim_end_matches('/').to_owned();
        Ok(Self {
            normalized,
            host: host_str,
            is_loopback,
        })
    }

    pub(crate) fn is_loopback(&self) -> bool {
        self.is_loopback
    }

    pub(crate) fn host(&self) -> &str {
        &self.host
    }

    /// The address as it was given, for one that is an endpoint already.
    pub(crate) fn as_str(&self) -> &str {
        &self.normalized
    }

    pub(crate) fn endpoint(&self, path: &str) -> String {
        let suffix = path.trim_start_matches('/');
        format!("{}/{suffix}", self.normalized)
    }
}

fn is_loopback_host(host: &Host<&str>) -> bool {
    match host {
        Host::Domain(domain) => {
            let d = domain.trim_end_matches('.');
            d.eq_ignore_ascii_case("localhost") || d.to_ascii_lowercase().ends_with(".localhost")
        }
        Host::Ipv4(ip) => IpAddr::V4(*ip).is_loopback(),
        Host::Ipv6(ip) => IpAddr::V6(*ip).is_loopback(),
    }
}

pub(crate) fn build_agent(is_loopback: bool) -> Agent {
    Agent::new_with_config(agent_config(is_loopback).build())
}

/// Keeps the one newest connection open for `idle`, so that the next request finds it.
pub(crate) fn build_agent_that_stays_connected(is_loopback: bool, idle: Duration) -> Agent {
    let config = agent_config(is_loopback)
        .max_idle_connections_per_host(1)
        .max_idle_age(idle)
        .build();
    Agent::new_with_config(config)
}

fn agent_config(is_loopback: bool) -> ConfigBuilder<AgentScope> {
    Agent::config_builder()
        .http_status_as_error(false)
        .https_only(!is_loopback)
        .max_redirects(0)
        // What the system trusts, so a company's own certificate or a security program that
        // inspects HTTPS does not stop every rewrite.
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .user_agent(concat!("inflect-llm/", env!("CARGO_PKG_VERSION")))
}

/// Leaves a connection to the service open, so that the next request of `agent` finds it. It asks
/// for nothing and says nothing: no key, no model, no words.
pub(crate) fn open_connection(
    agent: &Agent,
    base_url: &ValidatedBaseUrl,
    deadline: Instant,
) -> Result<()> {
    // Whatever it answers, an answer to HEAD has no body, and the connection is free again.
    agent
        .head(base_url.as_str())
        .config()
        .timeout_global(Some(remaining_or_expired(deadline)?))
        .build()
        .call()
        .map(drop)
        .map_err(|err| map_transport_error(err, deadline))
}

pub(crate) fn remaining_or_expired(deadline: Instant) -> Result<Duration> {
    let now = Instant::now();
    if now >= deadline {
        return Err(InflectError::Network("request deadline expired".to_owned()));
    }
    Ok(deadline.saturating_duration_since(now))
}

/// The service stopped at the token limit, so the end of the text is missing. The caller has the
/// whole dictation and is better off with that.
pub(crate) fn cut_off() -> InflectError {
    InflectError::Llm("the answer was cut off at its length limit".to_owned())
}

/// The answer ended and nothing in it said that it is whole, as when the connection broke where
/// that does not show.
pub(crate) fn broken_off() -> InflectError {
    InflectError::Network("the answer stopped before it was complete".to_owned())
}

pub(crate) fn map_transport_error(err: ureq::Error, deadline: Instant) -> InflectError {
    if Instant::now() >= deadline {
        return InflectError::Network("request deadline expired".to_owned());
    }
    match err {
        ureq::Error::Timeout(_) => InflectError::Network("request deadline expired".to_owned()),
        other => InflectError::Network(format!("HTTP request failed: {other}")),
    }
}

pub(crate) fn read_bounded_string(body: &mut ureq::Body, limit: usize) -> String {
    body.with_config()
        .limit(limit as u64)
        .read_to_string()
        .unwrap_or_default()
}

pub(crate) fn extract_error_message(body: &str) -> Option<String> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) {
        if let Some(msg) = value
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(serde_json::Value::as_str)
        {
            return Some(msg.to_owned());
        }
        if let Some(msg) = value.get("error").and_then(serde_json::Value::as_str) {
            return Some(msg.to_owned());
        }
        if let Some(msg) = value.get("message").and_then(serde_json::Value::as_str) {
            return Some(msg.to_owned());
        }
    }
    let snippet: String = trimmed.chars().take(240).collect();
    Some(snippet)
}

pub(crate) fn map_http_status_error(
    provider: &str,
    status: u16,
    body: &str,
    retry_after: Option<&str>,
) -> InflectError {
    let detail = extract_error_message(body).unwrap_or_else(|| "empty error response".to_owned());
    match status {
        401 | 403 => InflectError::Llm(format!(
            "{provider} authentication failed (HTTP {status}): {detail}"
        )),
        429 => {
            if let Some(wait) = retry_after {
                InflectError::Llm(format!(
                    "{provider} rate limited (HTTP 429, retry-after {wait}s): {detail}"
                ))
            } else {
                InflectError::Llm(format!("{provider} rate limited (HTTP 429): {detail}"))
            }
        }
        500..=599 => {
            InflectError::Network(format!("{provider} server error (HTTP {status}): {detail}"))
        }
        _ => InflectError::Llm(format!(
            "{provider} request failed (HTTP {status}): {detail}"
        )),
    }
}

pub(crate) fn classify_http_verdict(
    status: u16,
    body: &str,
    check_google_bad_key: bool,
) -> ConnectionVerdict {
    if (200..300).contains(&status) {
        return ConnectionVerdict::Works;
    }

    let detail = extract_error_message(body).unwrap_or_else(|| format!("HTTP {status}"));
    let lower_body = body.to_ascii_lowercase();
    let lower_detail = detail.to_ascii_lowercase();

    if status == 401 || status == 403 {
        return ConnectionVerdict::BadKey { detail };
    }

    if check_google_bad_key
        && status == 400
        && (lower_body.contains("api_key_invalid")
            || lower_detail.contains("api key not valid")
            || lower_detail.contains("invalid api key"))
    {
        return ConnectionVerdict::BadKey { detail };
    }

    // A model that thinks before it writes has no room to answer in the probe's one token. It
    // took the key and the name.
    if status == 400 && lower_detail.contains("model output limit was reached") {
        return ConnectionVerdict::Works;
    }

    let mentions_model = lower_body.contains("model_not_found")
        || lower_body.contains("invalid_model")
        || lower_detail.contains("model")
        || (status == 404 && lower_detail.contains("not found"));

    if (status == 404 || status == 400) && mentions_model {
        return ConnectionVerdict::WrongModel { detail };
    }

    ConnectionVerdict::Unreachable {
        detail: format!("HTTP {status}: {detail}"),
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SseEvent {
    pub(crate) event: Option<String>,
    pub(crate) data: String,
}

pub(crate) fn read_sse_events<R: BufRead>(
    mut reader: R,
    deadline: Instant,
    on_event: &mut dyn FnMut(SseEvent) -> Result<ControlFlow<()>>,
) -> Result<()> {
    let mut current_event: Option<String> = None;
    let mut data_lines: Vec<String> = Vec::new();
    let mut raw_line = Vec::with_capacity(512);

    loop {
        if Instant::now() >= deadline {
            return Err(InflectError::Network("request deadline expired".to_owned()));
        }

        raw_line.clear();
        let read_result = read_line_bounded(&mut reader, &mut raw_line, MAX_SSE_LINE_BYTES);
        if Instant::now() >= deadline {
            return Err(InflectError::Network("request deadline expired".to_owned()));
        }

        let bytes_read = match read_result {
            Ok(n) => n,
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(InflectError::Network("request deadline expired".to_owned()));
            }
            Err(err) => {
                return Err(InflectError::Network(format!(
                    "failed reading response stream: {err}"
                )));
            }
        };

        if bytes_read == 0 {
            if !data_lines.is_empty() {
                let event = SseEvent {
                    event: current_event.take(),
                    data: data_lines.join("\n"),
                };
                data_lines.clear();
                let _ = on_event(event)?;
            }
            return Ok(());
        }

        let line = std::str::from_utf8(&raw_line)
            .map_err(|err| InflectError::Llm(format!("invalid UTF-8 in SSE stream: {err}")))?
            .trim_end_matches(['\r', '\n']);

        if line.is_empty() {
            if !data_lines.is_empty() {
                let event = SseEvent {
                    event: current_event.take(),
                    data: data_lines.join("\n"),
                };
                data_lines.clear();
                if matches!(on_event(event)?, ControlFlow::Break(())) {
                    return Ok(());
                }
            } else {
                current_event = None;
            }
            continue;
        }

        if line.starts_with(':') {
            continue;
        }

        let (field, value) = match line.split_once(':') {
            Some((k, v)) => (k, v.strip_prefix(' ').unwrap_or(v)),
            None => (line, ""),
        };

        match field {
            "event" => current_event = Some(value.to_owned()),
            "data" => data_lines.push(value.to_owned()),
            _ => {}
        }
    }
}

fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max_bytes: usize,
) -> std::io::Result<usize> {
    let mut total = 0usize;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(total);
        }
        let newline_pos = available.iter().position(|&b| b == b'\n');
        let take = match newline_pos {
            Some(pos) => pos + 1,
            None => available.len(),
        };
        if total + take > max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "SSE line exceeds maximum allowed length",
            ));
        }
        buf.extend_from_slice(&available[..take]);
        reader.consume(take);
        total += take;
        if newline_pos.is_some() {
            return Ok(total);
        }
    }
}

pub(crate) fn elapsed_ms_u32(start: Instant) -> u32 {
    u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_service_is_trusted_as_the_system_trusts_it() {
        let agent = build_agent(false);
        let roots = agent.config().tls_config().root_certs();
        assert!(matches!(roots, RootCerts::PlatformVerifier));
    }
}
