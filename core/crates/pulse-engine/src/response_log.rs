//! What the servers said during one account's check, redacted and bounded.
//! Mirrors Swift's `ResponseLog` (memory only, last check only).
use crate::Instant;
use pulse_model::{ProviderUsage, ResponseEntry};
use pulse_platform::{Request, Response};
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};

pub const BODY_LIMIT: usize = 4000;
pub const ENTRY_LIMIT: usize = 8;
pub const MASK: &str = "••••";

pub type Entry = ResponseEntry;

#[derive(Default)]
pub struct Collector {
    stored: Arc<Mutex<Vec<Entry>>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

impl Collector {
    pub fn append(&self, entry: Entry) {
        let mut stored = locked(&self.stored);
        stored.push(entry);
        if stored.len() > ENTRY_LIMIT {
            let excess = stored.len() - ENTRY_LIMIT;
            stored.drain(..excess);
        }
    }
    pub fn entries(&self) -> Vec<Entry> {
        locked(&self.stored).clone()
    }
}

pub fn capture<F>(collector: &Collector, check: F) -> ProviderUsage
where
    F: FnOnce() -> ProviderUsage,
{
    let mut reading = check();
    reading.responses = collector.entries();
    reading
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NoRequest,
    UnusableReply,
    Status(i64),
    Body(String),
}

pub fn failure(entries: &[Entry]) -> Failure {
    let failed = entries.iter().rev().find(|entry| entry.status != Some(200));
    let Some(failed) = failed else {
        return if entries.is_empty() {
            Failure::NoRequest
        } else {
            Failure::UnusableReply
        };
    };
    match failed.status {
        Some(status) => Failure::Status(status),
        None => Failure::Body(failed.body.clone()),
    }
}

pub struct ErrorInfo {
    pub domain: String,
    pub code: i64,
    pub description: String,
}

pub fn record(
    collector: Option<&Collector>,
    request: &Request,
    response: Option<&Response>,
    data: Option<&[u8]>,
    error: Option<&ErrorInfo>,
    at: Instant,
) {
    if let Some(collector) = collector {
        collector.append(entry(request, response, data, error, at));
    }
}

fn header<'a>(response: Option<&'a Response>, name: &str) -> Option<&'a str> {
    response?
        .headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

pub fn entry(
    request: &Request,
    response: Option<&Response>,
    data: Option<&[u8]>,
    error: Option<&ErrorInfo>,
    at: Instant,
) -> Entry {
    let content_type = header(response, "Content-Type").map(str::to_owned);
    let mut body = match error {
        Some(error) => format!("{} {}: {}", error.domain, error.code, error.description),
        None => text(data.unwrap_or_default(), content_type.as_deref()),
    };
    if let Some(response) = response {
        if (300..400).contains(&response.status) {
            if let Some(location) = header(Some(response), "Location") {
                let base = url::Url::parse(&request.url).ok();
                let target = url::Url::parse(location)
                    .ok()
                    .or_else(|| base.and_then(|base| base.join(location).ok()));
                if let Some(target) = target {
                    if let Some(host) = target.host_str() {
                        let prefix = format!("Location: {}://{host}", target.scheme());
                        body = if body.is_empty() {
                            prefix
                        } else {
                            format!("{prefix}\n{body}")
                        };
                    }
                }
            }
        }
    }
    body = masking(&credentials(request), &body);
    Entry {
        at,
        method: if request.method.is_empty() {
            "GET".into()
        } else {
            request.method.clone()
        },
        address: address(Some(&request.url)),
        status: response.map(|response| i64::from(response.status)),
        content_type,
        body,
        byte_count: data.map_or(0, |bytes| bytes.len() as i64),
    }
}

pub fn address(url: Option<&str>) -> String {
    let Some(url) = url else {
        return String::new();
    };
    let Ok(mut parsed) = url::Url::parse(url) else {
        return String::new();
    };
    parsed.set_query(None);
    parsed.set_fragment(None);
    let _ = parsed.set_username("");
    let _ = parsed.set_password(None);
    parsed.to_string()
}

pub fn credentials(request: &Request) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (name, value) in &request.headers {
        let lowered = name.to_lowercase();
        match lowered.as_str() {
            "authorization" | "proxy-authorization" => {
                found.push(value.clone());
                if let Some(space) = value.find(' ') {
                    let after = value.get(space + 1..).unwrap_or("").trim().to_string();
                    found.push(after);
                }
            }
            "cookie" => {
                for pair in value.split(';') {
                    if let Some(equals) = pair.find('=') {
                        let after = pair.get(equals + 1..).unwrap_or("").trim().to_string();
                        found.push(after);
                    }
                }
            }
            _ if lowered.contains("key")
                || lowered.contains("token")
                || lowered.contains("secret")
                || lowered.contains("jwt") =>
            {
                found.push(value.clone());
            }
            _ => {}
        }
    }
    if let Ok(url) = url::Url::parse(&request.url) {
        if let Some(query) = url.query() {
            for (_, value) in url::form_urlencoded::parse(query.as_bytes()) {
                found.push(value.into_owned());
            }
        }
    }
    let unique: BTreeSet<String> = found
        .into_iter()
        .filter(|value| value.chars().count() >= 8)
        .collect();
    let mut values: Vec<String> = unique.into_iter().collect();
    values.sort_by(|a, b| {
        b.chars()
            .count()
            .cmp(&a.chars().count())
            .then_with(|| a.cmp(b))
    });
    values
}

pub fn masking(values: &[String], text: &str) -> String {
    let mut out = text.to_owned();
    for value in values {
        if !value.is_empty() {
            out = out.replace(value, MASK);
        }
    }
    out
}

pub fn is_secret_name(name: &str) -> bool {
    let lowered = name.to_lowercase();
    [
        "token",
        "secret",
        "password",
        "passwd",
        "cookie",
        "session",
        "credential",
        "signature",
        "authorization",
        "apikey",
        "api_key",
        "api-key",
        "private",
        "jwt",
        "bearer",
        "otp",
    ]
    .iter()
    .any(|part| lowered.contains(part))
        || lowered == "key"
        || lowered.ends_with("_key")
        || (lowered.ends_with("key") && lowered.chars().count() <= 12)
}

pub fn redacted_value(object: &Value, under_secret: bool) -> Value {
    match object {
        Value::Object(map) => {
            let mut result = Map::new();
            for (name, value) in map {
                let secret = under_secret || is_secret_name(name);
                result.insert(name.clone(), redacted_value(value, secret));
            }
            Value::Object(result)
        }
        Value::Array(array) => Value::Array(
            array
                .iter()
                .map(|v| redacted_value(v, under_secret))
                .collect(),
        ),
        Value::String(text) => {
            if under_secret {
                Value::String(MASK.into())
            } else {
                Value::String(redacted_text(text))
            }
        }
        other => other.clone(),
    }
}

pub const CREDENTIAL_PREFIXES: &[&str] = &[
    "sk-",
    "sk_",
    "pk_",
    "rk_",
    "oc_sk",
    "xai-",
    "gsk_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "hf_",
    "AIza",
    "eyJ",
    "xoxb-",
    "xoxp-",
    "xoxa-",
    "xoxs-",
    "ya29.",
];

pub fn looks_like_credential(run: &str) -> bool {
    let digits = run.chars().any(|c| c.is_ascii_digit());
    let count = run.chars().count();
    if count >= 40 && digits {
        return true;
    }
    if count >= 24
        && digits
        && run.chars().any(|c| c.is_ascii_uppercase())
        && run.chars().any(|c| c.is_ascii_lowercase())
    {
        return true;
    }
    if CREDENTIAL_PREFIXES
        .iter()
        .any(|prefix| run.starts_with(prefix))
    {
        return true;
    }
    run.split(['-', '_', '.', '~', '+', '/', '=']).any(|piece| {
        let len = piece.chars().count();
        len >= 16
            && piece.chars().any(|c| c.is_ascii_digit())
            && piece.chars().any(|c| c.is_ascii_alphabetic())
    })
}

pub fn redacted_text(text: &str) -> String {
    let Ok(pattern) = Regex::new(r"[A-Za-z0-9\-_.~+/=]{16,}") else {
        return text.to_owned();
    };
    pattern
        .replace_all(text, |caps: &regex::Captures<'_>| {
            let run = caps.get(0).map_or("", |m| m.as_str());
            if looks_like_credential(run) {
                MASK.to_owned()
            } else {
                run.to_owned()
            }
        })
        .into_owned()
}

fn escape_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn indent(level: usize) -> String {
    "  ".repeat(level)
}

fn pretty(value: &Value, level: usize) -> String {
    match value {
        Value::Object(map) => {
            if map.is_empty() {
                return format!("{{\n\n{}}}", indent(level));
            }
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let rows: Vec<String> = keys
                .into_iter()
                .filter_map(|key| {
                    map.get(key).map(|child| {
                        format!(
                            "{}{} : {}",
                            indent(level + 1),
                            escape_string(key),
                            pretty(child, level + 1)
                        )
                    })
                })
                .collect();
            format!("{{\n{}\n{}}}", rows.join(",\n"), indent(level))
        }
        Value::Array(items) => {
            if items.is_empty() {
                return format!("[\n\n{}]", indent(level));
            }
            let rows: Vec<String> = items
                .iter()
                .map(|child| format!("{}{}", indent(level + 1), pretty(child, level + 1)))
                .collect();
            format!("[\n{}\n{}]", rows.join(",\n"), indent(level))
        }
        Value::String(text) => escape_string(text),
        Value::Number(number) => number.to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Null => "null".into(),
    }
}

fn cut(text: &str) -> String {
    if text.chars().count() > BODY_LIMIT {
        let mut truncated: String = text.chars().take(BODY_LIMIT).collect();
        truncated.push_str("\n…");
        truncated
    } else {
        text.to_owned()
    }
}

pub fn text(data: &[u8], _content_type: Option<&str>) -> String {
    if data.is_empty() {
        return String::new();
    }
    if let Ok(value) = serde_json::from_slice::<Value>(data) {
        let redacted = redacted_value(&value, false);
        return cut(&pretty(&redacted, 0));
    }
    match String::from_utf8(data.to_vec()) {
        Ok(text) => cut(&redacted_text(&text)),
        Err(_) => format!("{} bytes, not text", data.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::{Headers, Request, Response};
    use std::time::Duration;

    fn now() -> Instant {
        chrono::DateTime::parse_from_rfc3339("2026-12-20T08:00:00Z")
            .map(|d| d.with_timezone(&chrono::Utc))
            .unwrap_or(Instant::UNIX_EPOCH)
    }

    fn request(url: &str, method: &str) -> Request {
        Request {
            method: method.into(),
            url: url.into(),
            headers: Headers::new(),
            body: None,
            timeout: Duration::from_secs(15),
        }
    }

    fn response(status: u16, headers: Headers, body: &[u8]) -> Response {
        Response {
            status,
            headers,
            body: body.to_vec(),
        }
    }

    // ResponseLogTests.capturedDuringACheck
    #[test]
    fn captured_during_a_check() {
        let mut req = request(
            "https://opencode.ai/zen/go/v1/usage?key=secret-in-query",
            "GET",
        );
        req.headers.insert(
            "Authorization".into(),
            "Bearer oc_sk_should_never_be_kept".into(),
        );
        let body = br#"{"type":"error","error":{"type":"EntitlementError","message":"OpenCode Go subscription required."}}"#;
        let mut headers = Headers::new();
        headers.insert("Content-Type".into(), "application/json".into());
        let reply = response(403, headers, body);
        let collector = Collector::default();
        let reading = capture(&collector, || {
            record(
                Some(&collector),
                &req,
                Some(&reply),
                Some(body),
                None,
                now(),
            );
            ProviderUsage::unavailable(
                pulse_model::AccountKey::primary(pulse_model::ProviderId::OpenCodeGo),
                pulse_model::Unavailability::NoPlan,
            )
        });
        let entry = reading.responses.first().expect("entry");
        assert_eq!(reading.responses.len(), 1);
        assert_eq!(entry.status, Some(403));
        assert_eq!(entry.address, "https://opencode.ai/zen/go/v1/usage");
        assert_eq!(entry.content_type.as_deref(), Some("application/json"));
        assert!(entry.body.contains("OpenCode Go subscription required."));
        assert!(!entry.body.contains("oc_sk"));
        assert!(!entry.address.contains("secret"));
        record(None, &req, Some(&reply), Some(body), None, now());
        assert_eq!(collector.entries().len(), 1);
    }

    // ResponseLogTests.jsonRedaction
    #[test]
    fn json_redaction() {
        let body = br#"{"access_token":"abc","refresh_token":"def","session":"s","api_key":"k","input_tokens":1200,
         "model":"claude-opus-4-6-20260101","email":"me@example.com","nested":{"secret":"x","plan":"Pro"}}"#;
        let text = text(body, Some("application/json"));
        assert!(!text.contains("\"abc\"") && !text.contains("\"def\"") && !text.contains("\"k\""));
        assert!(text.contains(&format!("\"access_token\" : \"{MASK}\"")));
        assert!(text.contains("\"input_tokens\" : 1200"));
        assert!(text.contains("claude-opus-4-6-20260101"));
        assert!(text.contains("me@example.com"));
        assert!(text.contains("\"plan\" : \"Pro\""));
    }

    // ResponseLogTests.textRedaction
    #[test]
    fn text_redaction() {
        let key = "sk-proj-Ab3dEf6hIj9kLm2nOp5qRs8tUv1wXy4z";
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        let text = redacted_text(&format!(
            "Incorrect key {key}; token {jwt}; model gpt-5.6-codex-max-2026-10-01; id 123e4567-e89b-12d3-a456-426614174000"
        ));
        assert!(!text.contains(key));
        assert!(!text.contains("eyJhbGci"));
        assert!(text.contains("gpt-5.6-codex-max-2026-10-01"));
        assert!(text.contains("123e4567-e89b-12d3-a456-426614174000"));
    }

    // ResponseLogTests.failure
    #[test]
    fn failure_entry() {
        let req = request("https://example.com/v1/usage", "GET");
        let error = ErrorInfo {
            domain: "NSURLErrorDomain".into(),
            code: -1001,
            description: "The request timed out.".into(),
        };
        let entry = entry(&req, None, None, Some(&error), now());
        assert_eq!(entry.status, None);
        assert!(entry.body.contains("-1001"));
    }

    // ResponseLogTests.limits
    #[test]
    fn limits() {
        let long = text("a ".repeat(5000).as_bytes(), Some("text/plain"));
        assert!(long.chars().count() <= BODY_LIMIT + 2);
        assert!(!text(&[0xFF, 0xFE, 0x00, 0x81], None).is_empty());
    }

    // ResponseLogTests.failureLine
    #[test]
    fn failure_line() {
        let req = request("https://status.example.com/api/status", "GET");
        let ok = Entry {
            at: now(),
            method: "GET".into(),
            address: "a".into(),
            status: Some(200),
            content_type: None,
            body: "{}".into(),
            byte_count: 2,
        };
        let refused = Entry {
            at: now(),
            method: "GET".into(),
            address: "b".into(),
            status: Some(503),
            content_type: None,
            body: String::new(),
            byte_count: 0,
        };
        let error = ErrorInfo {
            domain: "NSURLErrorDomain".into(),
            code: -1001,
            description: "timed out".into(),
        };
        let dropped = entry(&req, None, None, Some(&error), now());
        assert_eq!(failure(&[ok.clone(), refused]), Failure::Status(503));
        assert!(matches!(failure(&[dropped]), Failure::Body(body) if body.contains("-1001")));
        assert_ne!(failure(&[ok]), failure(&[]));
    }

    // ResponseLogTests.reviewLeaks
    #[test]
    fn review_leaks() {
        let hex_key = format!("sk-{}", "a1b2c3d4".repeat(4));
        assert!(!redacted_text(&format!("Invalid key {hex_key}")).contains(&hex_key));
        let body =
            br#"{"tokens":["abc123","def456"],"session":{"id":"s-1"},"usage":{"input_tokens":12}}"#;
        let text = text(body, Some("application/json"));
        assert!(!text.contains("abc123") && !text.contains("def456") && !text.contains("s-1"));
        assert!(text.contains("\"input_tokens\" : 12"));
        assert!(!redacted_text("ghp_abcdefghijklmnop").contains("ghp_"));
    }

    // JetBrainsAIOnlineTests.diagnosticsMask
    #[test]
    fn jetbrains_quota_header_is_masked() {
        let mut req = request("https://example.invalid/quota", "POST");
        let value = "test-grazie-jwt-value";
        req.headers
            .insert("Grazie-Authenticate-JWT".into(), value.into());
        assert!(credentials(&req).iter().any(|v| v == value));
        assert!(
            !entry(&req, None, Some(value.as_bytes()), None, now())
                .body
                .contains(value)
        );
    }

    // ResponseLogTests.echoedCredentials
    #[test]
    fn echoed_credentials() {
        let mut req = request(
            "https://example.com/v1/usage?api_key=plainwordsecret",
            "GET",
        );
        req.headers
            .insert("Authorization".into(), "Bearer shortsecretvalue".into());
        req.headers
            .insert("Cookie".into(), "session=cookievalue123; theme=dark".into());
        let reply =
            br#"{"error":"bad token shortsecretvalue for plainwordsecret, cookie cookievalue123"}"#;
        let entry = entry(&req, None, Some(reply), None, now());
        assert!(!entry.body.contains("shortsecretvalue"));
        assert!(!entry.body.contains("plainwordsecret"));
        assert!(!entry.body.contains("cookievalue123"));
        assert!(entry.body.contains("bad token"));
    }

    // ResponseLogTests.redirectTarget
    #[test]
    fn redirect_target() {
        let url = "https://example.com/app";
        let mut headers = Headers::new();
        headers.insert(
            "Location".into(),
            "https://accounts.example.com/s/AKfycbz7Q2mN9xR4tLpW8vK3jH6/signin?continue=secret"
                .into(),
        );
        let reply = response(302, headers, &[]);
        let recorded = entry(&request(url, "GET"), Some(&reply), Some(&[]), None, now());
        assert_eq!(recorded.body, "Location: https://accounts.example.com");
        let mut relative = Headers::new();
        relative.insert("Location".into(), "/app/".into());
        let reply = response(301, relative, &[]);
        assert_eq!(
            entry(&request(url, "GET"), Some(&reply), Some(&[]), None, now()).body,
            "Location: https://example.com"
        );
    }

    #[test]
    fn collector_keeps_the_last_entries() {
        let collector = Collector::default();
        for index in 0..10 {
            collector.append(Entry {
                at: now(),
                method: "GET".into(),
                address: format!("a{index}"),
                status: Some(200),
                content_type: None,
                body: String::new(),
                byte_count: 0,
            });
        }
        let entries = collector.entries();
        assert_eq!(entries.len(), ENTRY_LIMIT);
        assert_eq!(entries.first().map(|e| e.address.as_str()), Some("a2"));
    }
}
