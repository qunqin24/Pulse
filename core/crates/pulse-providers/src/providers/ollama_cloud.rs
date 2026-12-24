use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use pulse_platform::{Headers, Request};
use regex::Regex;
use std::collections::HashSet;
use std::time::Duration;

pub struct OllamaCloud;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::OllamaCloud,
    display_name: "Ollama Cloud",
    billing: Billing::Subscription,
    icon_resource: "ollama",
    credential: Credential::SessionCookie {
        host: "ollama.com",
        cookies: &[
            "wos-session",
            "__Secure-session",
            "__Secure-next-auth.session-token",
            "next-auth.session-token",
        ],
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "ollama-cloud",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const SETTINGS_URL: &str = "https://ollama.com/settings";
const MAXIMUM_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OllamaError {
    MissingCookie,
    InvalidCookie,
    SignedOut,
    RateLimited,
    ServerError,
    InvalidPage,
    Unreachable,
}

const SESSION_NAMES: [&str; 4] = [
    "wos-session",
    "__Secure-session",
    "__Secure-next-auth.session-token",
    "next-auth.session-token",
];

fn recognized_name(name: &str) -> bool {
    SESSION_NAMES.iter().any(|base| {
        if name == *base {
            return true;
        }
        let Some(suffix) = name
            .strip_prefix(base)
            .and_then(|rest| rest.strip_prefix('.'))
        else {
            return false;
        };
        !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn trim_spaces(text: &str) -> &str {
    text.trim_matches(' ')
}

pub(crate) fn normalize_cookie(input: &str) -> Result<String, OllamaError> {
    if input.chars().any(|c| {
        let value = c as u32;
        !(32..=126).contains(&value)
    }) {
        return Err(OllamaError::InvalidCookie);
    }
    let trimmed = trim_spaces(input);
    let header = if trimmed
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("cookie:"))
    {
        trim_spaces(trimmed.get(7..).unwrap_or(""))
    } else {
        trimmed
    };
    if header.is_empty() {
        return Err(OllamaError::MissingCookie);
    }
    if header.len() > 32_768 {
        return Err(OllamaError::InvalidCookie);
    }
    let mut found: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for pair in header.split(';').filter(|pair| !pair.is_empty()) {
        let Some((name, value)) = pair.split_once('=') else {
            return Err(OllamaError::InvalidCookie);
        };
        let name = trim_spaces(name);
        let value = trim_spaces(value);
        if !recognized_name(name) {
            continue;
        }
        if value.is_empty() || value.contains('"') || value.contains('\\') || value.contains(' ') {
            return Err(OllamaError::InvalidCookie);
        }
        if !seen.insert(name.to_owned()) {
            continue;
        }
        found.push(format!("{name}={value}"));
    }
    if found.is_empty() {
        return Err(OllamaError::InvalidCookie);
    }
    Ok(found.join("; "))
}

#[derive(Clone, Copy, PartialEq)]
struct WindowSnapshot {
    used_fraction: f64,
    resets_at: Option<Instant>,
}
struct Snapshot {
    session: WindowSnapshot,
    weekly: WindowSnapshot,
}

struct Node {
    tag: Option<String>,
    text: String,
    attrs: Vec<(String, String)>,
    children: Vec<usize>,
    parent: Option<usize>,
}
impl Node {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}
struct Dom {
    nodes: Vec<Node>,
}

fn is_tag_name_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b':' | b'_' | b'.')
}

fn is_void(tag: &str) -> bool {
    matches!(
        tag,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn find_bytes(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() {
        return None;
    }
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|offset| from + offset)
}

fn decode_entity(name: &str) -> Option<String> {
    let named = match name {
        "amp" => Some("&"),
        "lt" => Some("<"),
        "gt" => Some(">"),
        "quot" => Some("\""),
        "apos" => Some("'"),
        "nbsp" => Some("\u{00A0}"),
        _ => None,
    };
    if let Some(value) = named {
        return Some(value.to_owned());
    }
    let digits = name.strip_prefix('#')?;
    let value = if let Some(hex) = digits
        .strip_prefix('x')
        .or_else(|| digits.strip_prefix('X'))
    {
        u32::from_str_radix(hex, 16).ok()?
    } else {
        digits.parse::<u32>().ok()?
    };
    char::from_u32(value).map(|c| c.to_string())
}

fn decode_entities(text: &str) -> String {
    let mut output = String::new();
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        let (before, after) = rest.split_at(index);
        output.push_str(before);
        let after = after.get(1..).unwrap_or("");
        if let Some(end) = after.find(';') {
            if end <= 16 {
                if let Some(candidate) = after.get(..end) {
                    if let Some(decoded) = decode_entity(candidate) {
                        output.push_str(&decoded);
                        rest = after.get(end + 1..).unwrap_or("");
                        continue;
                    }
                }
            }
        }
        output.push('&');
        rest = after;
    }
    output.push_str(rest);
    output
}

fn lower_ascii(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .bytes()
        .map(|byte| byte.to_ascii_lowercase() as char)
        .collect()
}

fn slice_text(bytes: &[u8], start: usize, end: usize) -> &str {
    bytes
        .get(start..end)
        .and_then(|slice| std::str::from_utf8(slice).ok())
        .unwrap_or("")
}

fn byte_at(bytes: &[u8], index: usize) -> Option<u8> {
    bytes.get(index).copied()
}

fn find_closing_tag(bytes: &[u8], from: usize, tag: &str) -> Option<usize> {
    let mut at = from;
    while let Some(found) = find_bytes(bytes, at, b"</") {
        let name_start = found + 2;
        let mut name_end = name_start;
        while byte_at(bytes, name_end).is_some_and(is_tag_name_byte) {
            name_end += 1;
        }
        if lower_ascii(bytes.get(name_start..name_end).unwrap_or(&[])) == tag {
            return Some(found);
        }
        at = found + 2;
    }
    None
}

fn add_text(dom: &mut Dom, stack: &[usize], text: &str) {
    if text.is_empty() {
        return;
    }
    let parent = stack.last().copied().unwrap_or(0);
    let decoded = decode_entities(text);
    if decoded.is_empty() {
        return;
    }
    let index = dom.nodes.len();
    dom.nodes.push(Node {
        tag: None,
        text: decoded,
        attrs: vec![],
        children: vec![],
        parent: Some(parent),
    });
    if let Some(node) = dom.nodes.get_mut(parent) {
        node.children.push(index);
    }
}

fn parse_html(html: &str) -> Dom {
    let bytes = html.as_bytes();
    let mut dom = Dom {
        nodes: vec![Node {
            tag: None,
            text: String::new(),
            attrs: vec![],
            children: vec![],
            parent: None,
        }],
    };
    let mut stack: Vec<usize> = vec![0];
    let mut position = 0;
    while position < bytes.len() {
        let Some(relative) = html.get(position..).and_then(|rest| rest.find('<')) else {
            add_text(&mut dom, &stack, html.get(position..).unwrap_or(""));
            break;
        };
        let lt = position + relative;
        if lt > position {
            add_text(&mut dom, &stack, html.get(position..lt).unwrap_or(""));
        }
        let following = bytes.get(lt + 1).copied();
        if following == Some(b'!') {
            if bytes.get(lt + 2) == Some(&b'-') && bytes.get(lt + 3) == Some(&b'-') {
                if let Some(end) = find_bytes(bytes, lt + 4, b"-->") {
                    position = end + 3;
                } else {
                    position = bytes.len();
                }
            } else {
                let mut index = lt + 2;
                let mut quote: Option<u8> = None;
                let mut bracket = 0usize;
                while let Some(byte) = byte_at(bytes, index) {
                    match quote {
                        Some(mark) if byte == mark => quote = None,
                        Some(_) => (),
                        None => match byte {
                            b'"' | b'\'' => quote = Some(byte),
                            b'[' => bracket += 1,
                            b']' => bracket = bracket.saturating_sub(1),
                            b'>' if bracket == 0 => {
                                index += 1;
                                break;
                            }
                            _ => (),
                        },
                    }
                    index += 1;
                }
                position = index;
            }
            continue;
        }
        if following == Some(b'?') {
            position = find_bytes(bytes, lt + 2, b"?>")
                .map(|end| end + 2)
                .unwrap_or(bytes.len());
            continue;
        }
        if following == Some(b'/') {
            let mut index = lt + 2;
            while byte_at(bytes, index).is_some_and(|byte| byte.is_ascii_whitespace()) {
                index += 1;
            }
            let start = index;
            while byte_at(bytes, index).is_some_and(is_tag_name_byte) {
                index += 1;
            }
            let name = lower_ascii(bytes.get(start..index).unwrap_or(&[]));
            position = find_bytes(bytes, index, b">")
                .map(|end| end + 1)
                .unwrap_or(bytes.len());
            if !name.is_empty() {
                if let Some(found) = stack.iter().rposition(|&node_index| {
                    dom.nodes
                        .get(node_index)
                        .and_then(|node| node.tag.as_deref())
                        == Some(name.as_str())
                }) {
                    if found > 0 {
                        stack.truncate(found);
                    }
                }
            }
            continue;
        }
        let Some(first) = following else {
            add_text(&mut dom, &stack, "<");
            break;
        };
        if !first.is_ascii_alphabetic() {
            add_text(&mut dom, &stack, "<");
            position = lt + 1;
            continue;
        }
        let mut index = lt + 1;
        let name_start = index;
        while byte_at(bytes, index).is_some_and(is_tag_name_byte) {
            index += 1;
        }
        let tag = lower_ascii(bytes.get(name_start..index).unwrap_or(&[]));
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;
        loop {
            while byte_at(bytes, index).is_some_and(|byte| byte.is_ascii_whitespace()) {
                index += 1;
            }
            let Some(byte) = byte_at(bytes, index) else {
                break;
            };
            if byte == b'>' {
                index += 1;
                break;
            }
            if byte == b'/' {
                self_closing = true;
                index += 1;
                continue;
            }
            let attr_start = index;
            while byte_at(bytes, index).is_some_and(|byte| {
                !byte.is_ascii_whitespace() && !matches!(byte, b'=' | b'>' | b'/')
            }) {
                index += 1;
            }
            if index == attr_start {
                index += 1;
                continue;
            }
            let attr_name = lower_ascii(bytes.get(attr_start..index).unwrap_or(&[]));
            while byte_at(bytes, index).is_some_and(|byte| byte.is_ascii_whitespace()) {
                index += 1;
            }
            let mut value = String::new();
            if byte_at(bytes, index) == Some(b'=') {
                index += 1;
                while byte_at(bytes, index).is_some_and(|byte| byte.is_ascii_whitespace()) {
                    index += 1;
                }
                match byte_at(bytes, index) {
                    Some(quote @ (b'"' | b'\'')) => {
                        index += 1;
                        let value_start = index;
                        while byte_at(bytes, index).is_some_and(|byte| byte != quote) {
                            index += 1;
                        }
                        value = decode_entities(slice_text(bytes, value_start, index));
                        if index < bytes.len() {
                            index += 1;
                        }
                    }
                    _ => {
                        let value_start = index;
                        while byte_at(bytes, index)
                            .is_some_and(|byte| !byte.is_ascii_whitespace() && byte != b'>')
                        {
                            index += 1;
                        }
                        value = decode_entities(slice_text(bytes, value_start, index));
                    }
                }
            }
            if !attr_name.is_empty() && !attrs.iter().any(|(key, _)| key == &attr_name) {
                attrs.push((attr_name, value));
            }
        }
        if tag == "template" {
            // libxml's HTML parser treats template as an empty element, so its
            // children remain siblings after the template node is detached.
            position = index;
            continue;
        }
        if matches!(tag.as_str(), "script" | "style") {
            if !self_closing {
                if let Some(close) = find_closing_tag(bytes, index, &tag) {
                    index = find_bytes(bytes, close, b">")
                        .map(|end| end + 1)
                        .unwrap_or(bytes.len());
                } else {
                    index = bytes.len();
                }
            }
            position = index;
            continue;
        }
        if !tag.is_empty() {
            let parent = stack.last().copied().unwrap_or(0);
            let node_index = dom.nodes.len();
            dom.nodes.push(Node {
                tag: Some(tag.clone()),
                text: String::new(),
                attrs,
                children: vec![],
                parent: Some(parent),
            });
            if let Some(node) = dom.nodes.get_mut(parent) {
                node.children.push(node_index);
            }
            if !self_closing && !is_void(&tag) {
                stack.push(node_index);
            }
        }
        position = index;
    }
    dom
}

fn normalize_space(text: &str) -> String {
    text.split([' ', '\t', '\n', '\r'])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn first_text_child(dom: &Dom, node_index: usize) -> Option<&str> {
    dom.nodes
        .get(node_index)?
        .children
        .iter()
        .find_map(|&child| {
            dom.nodes
                .get(child)
                .filter(|node| node.tag.is_none())
                .map(|node| node.text.as_str())
        })
}

fn label_matches(dom: &Dom, node_index: usize, label: &str) -> bool {
    let Some(node) = dom.nodes.get(node_index) else {
        return false;
    };
    node.tag.is_some()
        && first_text_child(dom, node_index).is_some_and(|text| normalize_space(text) == label)
}

fn collect_texts<'a>(dom: &'a Dom, node_index: usize, output: &mut Vec<&'a str>) {
    let Some(node) = dom.nodes.get(node_index) else {
        return;
    };
    for &child in &node.children {
        if let Some(child_node) = dom.nodes.get(child) {
            if child_node.tag.is_none() {
                output.push(child_node.text.as_str());
            } else {
                collect_texts(dom, child, output);
            }
        }
    }
}

fn collect_data_times(dom: &Dom, node_index: usize, output: &mut Vec<String>) {
    let Some(node) = dom.nodes.get(node_index) else {
        return;
    };
    for &child in &node.children {
        if let Some(child_node) = dom.nodes.get(child) {
            if child_node.tag.is_some() {
                if let Some(value) = child_node.attr("data-time") {
                    output.push(value.to_owned());
                }
            }
            collect_data_times(dom, child, output);
        }
    }
}

fn has_descendant_label(dom: &Dom, node_index: usize, label: &str) -> bool {
    let Some(node) = dom.nodes.get(node_index) else {
        return false;
    };
    for &child in &node.children {
        let Some(child_node) = dom.nodes.get(child) else {
            continue;
        };
        if child_node.tag.is_some() && label_matches(dom, child, label) {
            return true;
        }
        if has_descendant_label(dom, child, label) {
            return true;
        }
    }
    false
}

fn percentage(dom: &Dom, node_index: usize) -> Result<Option<f64>, OllamaError> {
    let mut texts = Vec::new();
    collect_texts(dom, node_index, &mut texts);
    let expression = Regex::new(r"(?i)^\s*([0-9]+(?:\.[0-9]+)?)\s*%\s*used\s*$")
        .map_err(|_| OllamaError::InvalidPage)?;
    let mut values: Vec<f64> = Vec::new();
    for text in texts {
        let Some(captures) = expression.captures(text) else {
            continue;
        };
        let Some(number) = captures.get(1).map(|found| found.as_str()) else {
            continue;
        };
        let number: f64 = number.parse().map_err(|_| OllamaError::InvalidPage)?;
        if !number.is_finite() || !(0.0..=100.0).contains(&number) {
            return Err(OllamaError::InvalidPage);
        }
        values.push(number);
    }
    if values.len() > 1 {
        return Err(OllamaError::InvalidPage);
    }
    Ok(values.first().copied())
}

fn parse_timestamp(text: &str) -> Option<Instant> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn window(dom: &Dom, label: &str, other: &str) -> Result<WindowSnapshot, OllamaError> {
    let labels: Vec<usize> = dom
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(index, _)| label_matches(dom, index, label).then_some(index))
        .collect();
    if labels.len() != 1 {
        return Err(OllamaError::InvalidPage);
    }
    let label_node = *labels.first().ok_or(OllamaError::InvalidPage)?;
    let mut result: Option<WindowSnapshot> = None;
    let mut candidate = dom.nodes.get(label_node).and_then(|node| node.parent);
    while let Some(index) = candidate {
        let Some(container) = dom.nodes.get(index) else {
            break;
        };
        if container.tag.is_none() {
            break;
        }
        if has_descendant_label(dom, index, other) {
            break;
        }
        if let Some(percent) = percentage(dom, index)? {
            let mut times = Vec::new();
            collect_data_times(dom, index, &mut times);
            if times.len() > 1 {
                return Err(OllamaError::InvalidPage);
            }
            let reset = match times.first() {
                Some(text) => Some(parse_timestamp(text).ok_or(OllamaError::InvalidPage)?),
                None => None,
            };
            result = Some(WindowSnapshot {
                used_fraction: percent / 100.0,
                resets_at: reset,
            });
            if container.attr("data-usage-meter").is_some() {
                break;
            }
        }
        candidate = container.parent;
    }
    result.ok_or(OllamaError::InvalidPage)
}

fn has_signin_form(dom: &Dom) -> bool {
    dom.nodes.iter().any(|node| {
        node.tag.as_deref() == Some("form")
            && node.attr("action").is_some_and(|action| {
                let action = action.to_lowercase();
                action.contains("signin") || action.contains("login")
            })
    })
}

fn parse_page(data: &[u8]) -> Result<Snapshot, OllamaError> {
    if data.len() > MAXIMUM_BYTES {
        return Err(OllamaError::InvalidPage);
    }
    let html = std::str::from_utf8(data).map_err(|_| OllamaError::InvalidPage)?;
    if html.to_lowercase().contains("<!entity") {
        return Err(OllamaError::InvalidPage);
    }
    let dom = parse_html(html);
    if has_signin_form(&dom) {
        return Err(OllamaError::SignedOut);
    }
    Ok(Snapshot {
        session: window(&dom, "Session usage", "Weekly usage")?,
        weekly: window(&dom, "Weekly usage", "Session usage")?,
    })
}

fn validate(status: u16, url: &str, content_type: Option<&str>) -> Result<(), OllamaError> {
    match status {
        200 => {
            let parsed = url::Url::parse(url).map_err(|_| OllamaError::InvalidPage)?;
            let host = parsed.host_str().ok_or(OllamaError::InvalidPage)?;
            let mime = content_type
                .and_then(|value| value.split(';').next())
                .map(str::trim)
                .unwrap_or("text/html");
            if parsed.scheme() == "https"
                && host == "ollama.com"
                && parsed.path() == "/settings"
                && mime.eq_ignore_ascii_case("text/html")
            {
                Ok(())
            } else {
                Err(OllamaError::InvalidPage)
            }
        }
        300..=399 | 401 | 403 => Err(OllamaError::SignedOut),
        429 => Err(OllamaError::RateLimited),
        _ => Err(OllamaError::ServerError),
    }
}

fn header<'a>(headers: &'a Headers, name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

async fn fetch_snapshot(ctx: &FetchContext<'_>, raw_cookie: &str) -> Result<Snapshot, OllamaError> {
    let cookie = normalize_cookie(raw_cookie)?;
    let mut request = Request::get(SETTINGS_URL);
    request.timeout = Duration::from_secs(20);
    request.headers.insert("Cookie".into(), cookie);
    request.headers.insert("Accept".into(), "text/html".into());
    request
        .headers
        .insert("Accept-Language".into(), "en-US,en;q=0.9".into());
    let reply = ctx
        .env
        .http
        .send(request)
        .await
        .map_err(|_| OllamaError::Unreachable)?;
    validate(
        reply.status,
        SETTINGS_URL,
        header(&reply.headers, "Content-Type"),
    )?;
    if reply.body.len() > MAXIMUM_BYTES {
        return Err(OllamaError::InvalidPage);
    }
    parse_page(&reply.body)
}

fn windows_from(snapshot: &Snapshot) -> Vec<UsageWindow> {
    let mut session = UsageWindow::new(
        "ollama.session",
        Kind::FiveHour,
        snapshot.session.used_fraction,
        5 * 3_600,
        snapshot.session.resets_at,
    );
    session.is_exhausted = snapshot.session.used_fraction >= 1.0;
    let mut weekly = UsageWindow::new(
        "ollama.weekly",
        Kind::Weekly,
        snapshot.weekly.used_fraction,
        7 * 86_400,
        snapshot.weekly.resets_at,
    );
    weekly.is_exhausted = snapshot.weekly.used_fraction >= 1.0;
    vec![session, weekly]
}

fn reason(error: OllamaError) -> Unavailability {
    match error {
        OllamaError::MissingCookie | OllamaError::InvalidCookie => {
            Unavailability::OllamaSessionMissing
        }
        OllamaError::SignedOut => Unavailability::OllamaSessionExpired,
        OllamaError::RateLimited => Unavailability::RateLimited,
        OllamaError::ServerError => Unavailability::ServerError,
        OllamaError::InvalidPage => Unavailability::OllamaPageChanged,
        OllamaError::Unreachable => Unavailability::Unreachable,
    }
}

#[async_trait]
impl UsageProvider for OllamaCloud {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx
            .credential
            .as_deref()
            .filter(|cookie| !cookie.is_empty())
        else {
            return ProviderUsage::unavailable(
                ctx.account.clone(),
                Unavailability::OllamaSessionMissing,
            );
        };
        match fetch_snapshot(&ctx, cookie).await {
            Ok(snapshot) => {
                let mut usage =
                    ProviderUsage::new(ctx.account.clone(), State::Live, Some(ctx.env.clock.now()));
                usage.windows = windows_from(&snapshot);
                usage
            }
            Err(error) => ProviderUsage::unavailable(ctx.account.clone(), reason(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(name: &str) -> &'static str {
        match name {
            "normal" => {
                include_str!("../../../../../Tests/PulseTests/Fixtures/ollama-page-normal.html")
            }
            "no-reset" => {
                include_str!("../../../../../Tests/PulseTests/Fixtures/ollama-page-no-reset.html")
            }
            "only-session" => include_str!(
                "../../../../../Tests/PulseTests/Fixtures/ollama-page-only-session.html"
            ),
            "changed" => {
                include_str!("../../../../../Tests/PulseTests/Fixtures/ollama-page-changed.html")
            }
            "duplicate-label" => include_str!(
                "../../../../../Tests/PulseTests/Fixtures/ollama-page-duplicate-label.html"
            ),
            "ambiguous-percent" => include_str!(
                "../../../../../Tests/PulseTests/Fixtures/ollama-page-ambiguous-percent.html"
            ),
            "percent-out-of-range" => include_str!(
                "../../../../../Tests/PulseTests/Fixtures/ollama-page-percent-out-of-range.html"
            ),
            "multiple-times" => include_str!(
                "../../../../../Tests/PulseTests/Fixtures/ollama-page-multiple-times.html"
            ),
            "malformed-time" => include_str!(
                "../../../../../Tests/PulseTests/Fixtures/ollama-page-malformed-time.html"
            ),
            "no-percent" => {
                include_str!("../../../../../Tests/PulseTests/Fixtures/ollama-page-no-percent.html")
            }
            "signed-out" => {
                include_str!("../../../../../Tests/PulseTests/Fixtures/ollama-page-signed-out.html")
            }
            "entity-injection" => include_str!(
                "../../../../../Tests/PulseTests/Fixtures/ollama-page-entity-injection.html"
            ),
            _ => "",
        }
    }

    // OllamaCloudParsingTests.normalPageGivesBothWindows
    #[test]
    fn normal_page_gives_both_windows() {
        let snapshot = parse_page(page("normal").as_bytes()).unwrap();
        assert!((snapshot.session.used_fraction - 0.12).abs() < 0.000_001);
        assert_eq!(
            snapshot.session.resets_at,
            DateTime::from_timestamp(1_767_830_400, 0)
        );
        assert!((snapshot.weekly.used_fraction - 0.345).abs() < 0.000_001);
        assert_eq!(
            snapshot.weekly.resets_at,
            DateTime::from_timestamp(1_768_435_200, 0)
        );
        let windows = windows_from(&snapshot);
        assert_eq!(
            windows.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
            vec!["ollama.session", "ollama.weekly"]
        );
        assert_eq!(windows[0].kind, Kind::FiveHour);
        assert_eq!(windows[0].window_seconds, 5 * 3_600);
        assert_eq!(windows[1].kind, Kind::Weekly);
        assert_eq!(windows[1].window_seconds, 7 * 86_400);
        assert!(windows.iter().all(|w| !w.is_exhausted));
    }

    // OllamaCloudParsingTests.windowWithNoDataTimeHasNoReset
    #[test]
    fn window_with_no_data_time_has_no_reset() {
        let snapshot = parse_page(page("no-reset").as_bytes()).unwrap();
        assert_eq!(snapshot.session.resets_at, None);
        assert_ne!(snapshot.weekly.resets_at, None);
    }

    // OllamaCloudParsingTests.fullyUsedMarksExhausted
    #[test]
    fn fully_used_marks_exhausted() {
        let snapshot = Snapshot {
            session: WindowSnapshot {
                used_fraction: 1.0,
                resets_at: None,
            },
            weekly: WindowSnapshot {
                used_fraction: 0.5,
                resets_at: None,
            },
        };
        let windows = windows_from(&snapshot);
        assert!(windows[0].is_exhausted);
        assert!(!windows[1].is_exhausted);
    }

    // OllamaCloudParsingTests.pageMissingOneWindowIsUnreadable
    // OllamaCloudParsingTests.pageWithNeitherLabelIsUnreadable
    // OllamaCloudParsingTests.duplicatedLabelIsRefused
    // OllamaCloudParsingTests.twoPercentagesInOneSectionAreRefused
    // OllamaCloudParsingTests.outOfRangePercentageIsRefused
    // OllamaCloudParsingTests.multipleDataTimeCandidatesAreRefused
    // OllamaCloudParsingTests.malformedTimestampIsRefused
    // OllamaCloudParsingTests.labelWithoutAPercentageIsRefused
    // OllamaCloudParsingTests.entityDeclarationIsRefused
    #[test]
    fn invalid_pages_are_refused() {
        for name in [
            "only-session",
            "changed",
            "duplicate-label",
            "ambiguous-percent",
            "percent-out-of-range",
            "multiple-times",
            "malformed-time",
            "no-percent",
            "entity-injection",
        ] {
            assert_eq!(
                parse_page(page(name).as_bytes()).err(),
                Some(OllamaError::InvalidPage),
                "{name}"
            );
        }
    }

    // OllamaCloudParsingTests.signInFormMeansSignedOut
    #[test]
    fn sign_in_form_means_signed_out() {
        assert_eq!(
            parse_page(page("signed-out").as_bytes()).err(),
            Some(OllamaError::SignedOut)
        );
    }

    // OllamaCloudParsingTests.oversizedPageIsRefused
    #[test]
    fn oversized_page_is_refused() {
        let oversized = vec![0x41; MAXIMUM_BYTES + 1];
        assert_eq!(parse_page(&oversized).err(), Some(OllamaError::InvalidPage));
    }

    // OllamaCloudParsingTests.okOnTheRightURLValidates
    // OllamaCloudParsingTests.okFromTheWrongPlaceIsUnreadable
    #[test]
    fn validate_checks_url_and_mime() {
        assert_eq!(validate(200, SETTINGS_URL, Some("text/html")), Ok(()));
        assert_eq!(
            validate(200, "https://evil.example/settings", Some("text/html")),
            Err(OllamaError::InvalidPage)
        );
        assert_eq!(
            validate(200, "https://ollama.com/login", Some("text/html")),
            Err(OllamaError::InvalidPage)
        );
        assert_eq!(
            validate(200, SETTINGS_URL, Some("application/json")),
            Err(OllamaError::InvalidPage)
        );
        assert_eq!(
            validate(200, SETTINGS_URL, Some("text/html; charset=utf-8")),
            Ok(())
        );
        // HTTPURLResponse reports text/html in the replay when no header was given.
        assert_eq!(validate(200, SETTINGS_URL, None), Ok(()));
    }

    // OllamaCloudParsingTests.redirectOr401Or403MeansSignedOut
    #[test]
    fn redirect_or_401_or_403_means_signed_out() {
        for status in [300, 302, 401, 403] {
            assert_eq!(
                validate(status, SETTINGS_URL, Some("text/html")),
                Err(OllamaError::SignedOut)
            );
        }
    }

    // OllamaCloudParsingTests.statusMapping
    #[test]
    fn status_mapping() {
        assert_eq!(
            validate(429, SETTINGS_URL, Some("text/html")),
            Err(OllamaError::RateLimited)
        );
        assert_eq!(
            validate(500, SETTINGS_URL, Some("text/html")),
            Err(OllamaError::ServerError)
        );
        assert_eq!(
            validate(404, SETTINGS_URL, Some("text/html")),
            Err(OllamaError::ServerError)
        );
    }

    // OllamaCloudParsingTests.everyErrorMapsToItsOwnReason
    #[test]
    fn every_error_maps_to_its_own_reason() {
        assert_eq!(
            reason(OllamaError::MissingCookie),
            Unavailability::OllamaSessionMissing
        );
        assert_eq!(
            reason(OllamaError::InvalidCookie),
            Unavailability::OllamaSessionMissing
        );
        assert_eq!(
            reason(OllamaError::SignedOut),
            Unavailability::OllamaSessionExpired
        );
        assert_eq!(
            reason(OllamaError::RateLimited),
            Unavailability::RateLimited
        );
        assert_eq!(
            reason(OllamaError::ServerError),
            Unavailability::ServerError
        );
        assert_eq!(
            reason(OllamaError::InvalidPage),
            Unavailability::OllamaPageChanged
        );
    }

    // OllamaCloudParsingTests.normalizeDropsAnalytics
    #[test]
    fn normalize_drops_analytics() {
        assert_eq!(
            normalize_cookie("_ga=GA1.1.1; wos-session=abc; _gid=x").unwrap(),
            "wos-session=abc"
        );
    }

    // OllamaCloudParsingTests.numberedChunkIsRecognized
    #[test]
    fn numbered_chunk_is_recognized() {
        assert_eq!(
            normalize_cookie("next-auth.session-token.0=part1; next-auth.session-token.1=part2")
                .unwrap(),
            "next-auth.session-token.0=part1; next-auth.session-token.1=part2"
        );
    }

    // OllamaCloudParsingTests.pastedHeaderIsAccepted
    #[test]
    fn pasted_header_is_accepted() {
        assert_eq!(
            normalize_cookie("Cookie: wos-session=abc").unwrap(),
            "wos-session=abc"
        );
    }

    // OllamaCloudParsingTests.controlCharacterIsRefused
    #[test]
    fn control_character_is_refused() {
        assert_eq!(
            normalize_cookie("wos-session=abc\r\nX-Injected: 1"),
            Err(OllamaError::InvalidCookie)
        );
    }

    // OllamaCloudParsingTests.nothingRecognizedIsInvalid
    #[test]
    fn nothing_recognized_is_invalid() {
        assert_eq!(
            normalize_cookie("_ga=1; _gid=2"),
            Err(OllamaError::InvalidCookie)
        );
    }

    // OllamaCloudParsingTests.emptyHeaderIsMissing
    #[test]
    fn empty_header_is_missing() {
        assert_eq!(
            normalize_cookie("Cookie: "),
            Err(OllamaError::MissingCookie)
        );
    }

    // OllamaCloudParsingTests.repeatedNameKeepsFirst
    #[test]
    fn repeated_name_keeps_first() {
        assert_eq!(
            normalize_cookie("wos-session=first; wos-session=second").unwrap(),
            "wos-session=first"
        );
    }

    // OllamaCloudParsingTests.valueWithQuoteOrSpaceIsRefused
    #[test]
    fn value_with_quote_or_space_is_refused() {
        assert_eq!(
            normalize_cookie("wos-session=\"abc\""),
            Err(OllamaError::InvalidCookie)
        );
        assert_eq!(
            normalize_cookie("wos-session=a b"),
            Err(OllamaError::InvalidCookie)
        );
    }

    #[test]
    fn scripts_and_styles_are_ignored() {
        let html = r#"
        <html><body>
        <script>document.write("Session usage 99% used Weekly usage 99% used")</script>
        <style>.x::after { content: "Weekly usage"; }</style>
        <div data-usage-meter>
          <h3> Session   usage </h3>
          <p>12% used</p>
          <span data-time="2026-01-08T00:00:00.000Z">Jan 8</span>
        </div>
        <div>
          <h3>Weekly usage</h3>
          <p>34.5% used</p>
          <span data-time="2026-01-15T00:00:00Z">Jan 15</span>
        </div>
        </body></html>
        "#;
        let snapshot = parse_page(html.as_bytes()).unwrap();
        assert!((snapshot.session.used_fraction - 0.12).abs() < 0.000_001);
        assert!((snapshot.weekly.used_fraction - 0.345).abs() < 0.000_001);
    }

    #[test]
    fn template_children_remain_visible_to_the_html_parser() {
        let html = r#"
        <html><body>
        <template><div><h3>Session usage</h3><p>1% used</p></div></template>
        <div>
          <h3>Session usage</h3><p>12% used</p>
        </div>
        <div>
          <h3>Weekly usage</h3><p>34.5% used</p>
        </div>
        </body></html>
        "#;
        assert_eq!(
            parse_page(html.as_bytes()).err(),
            Some(OllamaError::InvalidPage)
        );
    }
}
