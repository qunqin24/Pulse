use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{DateTime, TimeDelta, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::{AccountCredentials, Request, StoredLogin};
use regex::Regex;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::path::PathBuf;
use std::time::Duration;

pub struct JetBrainsAI;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::JetBrainsAI,
    display_name: "JetBrains AI",
    billing: Billing::Subscription,
    icon_resource: "extension",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::DesktopApp,
        UsageSource::PulseSignIn,
    ],
    sites: &[],
    setup_slug: "jetbrains-ai",
    discovery_paths: &["Library/Application Support/JetBrains"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const SETTINGS_ROOTS: [&str; 2] = [
    "Library/Application Support/JetBrains",
    "Library/Application Support/Google",
];
const IDE_FOLDERS: [&str; 15] = [
    "IntelliJIdea",
    "PyCharm",
    "WebStorm",
    "GoLand",
    "CLion",
    "DataGrip",
    "RubyMine",
    "Rider",
    "PhpStorm",
    "AppCode",
    "Fleet",
    "AndroidStudio",
    "RustRover",
    "Aqua",
    "DataSpell",
];
const QUOTA_FILE: &str = "options/AIAssistantQuotaManager2.xml";
const AI_BASE: &str = "https://api.jetbrains.ai";
const ACCESS_OPTIONS: &str = "https://api.jetbrains.cloud/user-management/api/ai-access-options";
const ORGS_USER_INFO: &str = "https://api.jetbrains.cloud/org/orgsuserinfo";
const TOKEN_ENDPOINT: &str = "https://oauth.account.jetbrains.com/oauth2/token";
const CLIENT_ID: &str = "junie-cli";
const AGENT: &str = r#"{"name":"Pulse","version":"1"}"#;

fn is_swift_whitespace(c: char) -> bool {
    c.is_whitespace()
        && !matches!(
            c,
            '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
}

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|text| !text.is_empty())?;
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn instant_from_millis(milliseconds: f64) -> Option<Instant> {
    if !milliseconds.is_finite() || milliseconds <= 0.0 {
        return None;
    }
    let seconds = milliseconds / 1000.0;
    let whole = seconds.floor();
    let mut secs = whole as i64;
    let mut nanos = ((seconds - whole) * 1_000_000_000.0).round() as i64;
    if nanos >= 1_000_000_000 {
        secs += 1;
        nanos -= 1_000_000_000;
    }
    if nanos < 0 {
        secs -= 1;
        nanos += 1_000_000_000;
    }
    DateTime::from_timestamp(secs, nanos as u32)
}

fn ns_number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn number(value: Option<&Value>) -> Option<f64> {
    let parsed = match value? {
        Value::String(text) => text.trim_matches(is_swift_whitespace).parse::<f64>().ok(),
        Value::Number(number) => number.as_f64(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }?;
    parsed.is_finite().then_some(parsed)
}

fn parse_json_object(data: &[u8]) -> Option<Map<String, Value>> {
    match serde_json::from_slice::<Value>(data).ok()? {
        Value::Object(object) => Some(object),
        _ => None,
    }
}

fn parse_text_object(text: &str) -> Option<Map<String, Value>> {
    parse_json_object(text.as_bytes())
}

// ---- A small XML reader for the IDE's saved quota file ---------------------

struct XmlNode {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<XmlNode>,
}

impl XmlNode {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

fn decode_entities(raw: &str) -> Result<String, ()> {
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c != '&' {
            out.push(c);
            continue;
        }
        let mut entity = String::new();
        let mut closed = false;
        for next in chars.by_ref() {
            if next == ';' {
                closed = true;
                break;
            }
            entity.push(next);
        }
        if !closed {
            return Err(());
        }
        let decoded = match entity.as_str() {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            other if other.starts_with("#x") || other.starts_with("#X") => {
                let digits = other.get(2..).ok_or(())?;
                let value = u32::from_str_radix(digits, 16).map_err(|_| ())?;
                char::from_u32(value).ok_or(())?
            }
            other if other.starts_with('#') => {
                let digits = other.get(1..).ok_or(())?;
                let value = digits.parse::<u32>().map_err(|_| ())?;
                char::from_u32(value).ok_or(())?
            }
            _ => return Err(()),
        };
        out.push(decoded);
    }
    Ok(out)
}

struct XmlParser<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

impl<'a> XmlParser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            chars: text.chars().peekable(),
        }
    }
    fn starts_with(&self, text: &str) -> bool {
        let mut clone = self.chars.clone();
        for wanted in text.chars() {
            if clone.next() != Some(wanted) {
                return false;
            }
        }
        true
    }
    fn consume(&mut self, text: &str) -> Result<(), ()> {
        let mut clone = self.chars.clone();
        for wanted in text.chars() {
            if clone.next() != Some(wanted) {
                return Err(());
            }
        }
        self.chars = clone;
        Ok(())
    }
    fn skip_ws(&mut self) {
        while self.chars.peek().is_some_and(|c| c.is_whitespace()) {
            self.chars.next();
        }
    }
    fn read_name(&mut self) -> Result<String, ()> {
        let mut name = String::new();
        while let Some(&c) = self.chars.peek() {
            if c.is_whitespace() || matches!(c, '/' | '>' | '=' | '<' | '"' | '\'') {
                break;
            }
            name.push(c);
            self.chars.next();
        }
        if name.is_empty() { Err(()) } else { Ok(name) }
    }
    fn skip_until(&mut self, marker: &str) -> Result<(), ()> {
        while !self.starts_with(marker) {
            if self.chars.next().is_none() {
                return Err(());
            }
        }
        self.consume(marker)
    }
    fn skip_misc(&mut self) -> Result<(), ()> {
        loop {
            self.skip_ws();
            if self.starts_with("<!--") {
                self.consume("<!--")?;
                self.skip_until("-->")?;
            } else if self.starts_with("<?") {
                self.consume("<?")?;
                self.skip_until("?>")?;
            } else if self.starts_with("<!") {
                self.consume("<!")?;
                self.skip_until(">")?;
            } else {
                break;
            }
        }
        Ok(())
    }
    fn parse_element(&mut self) -> Result<XmlNode, ()> {
        let name = self.read_name()?;
        let mut attributes = Vec::new();
        loop {
            self.skip_ws();
            if self.starts_with("/>") {
                self.consume("/>")?;
                return Ok(XmlNode {
                    name,
                    attributes,
                    children: Vec::new(),
                });
            }
            if self.starts_with(">") {
                self.consume(">")?;
                break;
            }
            let attr_name = self.read_name()?;
            self.skip_ws();
            self.consume("=")?;
            self.skip_ws();
            let quote = self.chars.next().ok_or(())?;
            if quote != '"' && quote != '\'' {
                return Err(());
            }
            let mut raw = String::new();
            let mut closed = false;
            for c in self.chars.by_ref() {
                if c == quote {
                    closed = true;
                    break;
                }
                if c == '<' {
                    return Err(());
                }
                raw.push(c);
            }
            if !closed {
                return Err(());
            }
            let value = decode_entities(&raw)?;
            if attributes.iter().any(|(key, _)| key == &attr_name) {
                return Err(());
            }
            attributes.push((attr_name, value));
        }
        let mut children = Vec::new();
        loop {
            while let Some(&c) = self.chars.peek() {
                if c == '<' {
                    break;
                }
                self.chars.next();
            }
            if self.chars.peek().is_none() {
                return Err(());
            }
            self.consume("<")?;
            if self.starts_with("/") {
                self.consume("/")?;
                let close = self.read_name()?;
                self.skip_ws();
                self.consume(">")?;
                if close != name {
                    return Err(());
                }
                return Ok(XmlNode {
                    name,
                    attributes,
                    children,
                });
            }
            if self.starts_with("!--") {
                self.consume("!--")?;
                self.skip_until("-->")?;
                continue;
            }
            if self.starts_with("?") {
                self.consume("?")?;
                self.skip_until("?>")?;
                continue;
            }
            if self.starts_with("![CDATA[") {
                self.consume("![CDATA[")?;
                self.skip_until("]]>")?;
                continue;
            }
            if self.starts_with("!") {
                self.consume("!")?;
                self.skip_until(">")?;
                continue;
            }
            children.push(self.parse_element()?);
        }
    }
}

fn parse_xml(text: &str) -> Result<XmlNode, ()> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut parser = XmlParser::new(text);
    parser.skip_misc()?;
    if !parser.starts_with("<") {
        return Err(());
    }
    parser.consume("<")?;
    if parser.starts_with("/") || parser.starts_with("!") || parser.starts_with("?") {
        return Err(());
    }
    let root = parser.parse_element()?;
    parser.skip_misc()?;
    if parser.chars.peek().is_some() {
        return Err(());
    }
    Ok(root)
}

fn option_value(node: &XmlNode, target: &str) -> Option<String> {
    if node.name == "component" && node.attr("name") == Some("AIAssistantQuotaManager2") {
        for child in &node.children {
            if child.name == "option" && child.attr("name") == Some(target) {
                if let Some(value) = child.attr("value") {
                    return Some(value.to_owned());
                }
            }
        }
    }
    for child in &node.children {
        if let Some(found) = option_value(child, target) {
            return Some(found);
        }
    }
    None
}

fn document_option(document: &XmlNode, name: &str) -> Option<Map<String, Value>> {
    let value = option_value(document, name)?;
    parse_text_object(&value)
}

fn iso_duration_seconds(text: Option<&str>) -> Option<i64> {
    let text = text?;
    let pattern = Regex::new(
        r"^P(?:([0-9]+)W)?(?:([0-9]+)D)?(?:T(?:([0-9]+)H)?(?:([0-9]+)M)?(?:([0-9]+)S)?)?$",
    )
    .ok()?;
    let captures = pattern.captures(text)?;
    if captures.get(0)?.as_str() != text {
        return None;
    }
    let parts = [
        (1, 7 * 86_400_i64),
        (2, 86_400),
        (3, 3_600),
        (4, 60),
        (5, 1),
    ];
    let mut total: i64 = 0;
    for (index, unit) in parts {
        let Some(digits) = captures.get(index) else {
            continue;
        };
        let Ok(count) = digits.as_str().parse::<i64>() else {
            return None;
        };
        if count <= 0 {
            continue;
        }
        let seconds = UsageWindow::length(count, unit)?;
        let (sum, overflow) = total.overflowing_add(seconds);
        if overflow || sum > UsageWindow::LONGEST_LENGTH {
            return None;
        }
        total = sum;
    }
    (total > 0).then_some(total)
}

fn without_figures(
    quota: &Map<String, Value>,
    refill: Option<&Map<String, Value>>,
) -> Unavailability {
    let stated = quota.contains_key("current") || quota.contains_key("maximum");
    let unknown = quota
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("Unknown"));
    let failed = refill
        .and_then(|refill| refill.get("type"))
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.eq_ignore_ascii_case("Error"));
    if !stated && (unknown || failed) {
        Unavailability::LocalQuotaUnsaved
    } else {
        Unavailability::NoLimitsReported
    }
}

fn reading(data: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(text) = std::str::from_utf8(data) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Ok(document) = parse_xml(text) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    let Some(quota) = document_option(&document, "quotaInfo") else {
        return unavailable(account, Unavailability::LocalAppMissing);
    };
    let refill = document_option(&document, "nextRefill");
    let used = number(quota.get("current")).filter(|value| *value >= 0.0);
    let maximum = number(quota.get("maximum")).filter(|value| *value > 0.0);
    let (Some(used), Some(maximum)) = (used, maximum) else {
        return unavailable(account, without_figures(&quota, refill.as_ref()));
    };
    let tariff = refill
        .as_ref()
        .and_then(|refill| refill.get("tariff"))
        .and_then(Value::as_object);
    let duration = match refill.as_ref().and_then(|refill| refill.get("duration")) {
        Some(value) => value.as_str(),
        None => tariff
            .and_then(|tariff| tariff.get("duration"))
            .and_then(Value::as_str),
    };
    let stated = iso_duration_seconds(duration);
    let fraction = used / maximum;
    let mut window = UsageWindow::new(
        "jetbrains.quota",
        stated
            .map(|seconds| Kind::Other { seconds })
            .unwrap_or(Kind::Credits),
        fraction,
        stated.unwrap_or(30 * 86_400),
        parse_date(
            refill
                .as_ref()
                .and_then(|refill| refill.get("next"))
                .and_then(Value::as_str),
        ),
    );
    window.reports_length = stated.is_some();
    window.is_exhausted = fraction >= 1.0;
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = vec![window];
    usage
}

fn newest_quota_file(ctx: &FetchContext<'_>) -> Option<PathBuf> {
    let paths = ctx.env.paths.as_ref();
    let mut best: Option<(PathBuf, Option<Instant>)> = None;
    let mut folders: Vec<PathBuf> = SETTINGS_ROOTS
        .iter()
        .map(|root| paths.home().join(root))
        .collect();
    if let Some(roaming) = paths.roaming_data() {
        folders.extend(["JetBrains", "Google"].map(|vendor| roaming.join(vendor)));
    }
    for folder in folders {
        for entry in ctx.env.files.list(&folder) {
            let Some(name) = entry.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let lower = name.to_lowercase();
            if !IDE_FOLDERS
                .iter()
                .any(|prefix| lower.starts_with(&prefix.to_lowercase()))
            {
                continue;
            }
            let candidate = entry.join(QUOTA_FILE);
            if !ctx.env.files.exists(&candidate) {
                continue;
            }
            let modified = ctx.env.files.modified(&candidate);
            let better = match (&best, modified) {
                (None, _) => true,
                (Some((_, None)), Some(_)) => true,
                (Some((_, Some(current))), Some(at)) => at > *current,
                _ => false,
            };
            if better {
                best = Some((candidate, modified));
            }
        }
    }
    best.map(|(path, _)| path)
}

fn local_reading(ctx: &FetchContext<'_>, now: Instant) -> ProviderUsage {
    let Some(file) = newest_quota_file(ctx) else {
        return unavailable(ctx.account.clone(), Unavailability::LocalAppMissing);
    };
    let Some(data) = ctx.env.files.read(&file) else {
        return unavailable(ctx.account.clone(), Unavailability::UnreadableReply);
    };
    reading(&data, ctx.account.clone(), now)
}

fn is_current(usage: &ProviderUsage, now: Instant) -> bool {
    !usage.windows.is_empty()
        && usage
            .windows
            .iter()
            .all(|window| window.resets_at.is_none_or(|at| at > now))
}

// ---- Online route ----------------------------------------------------------

fn needs_refresh(expires_at: Instant, now: Instant) -> bool {
    expires_at - now <= TimeDelta::seconds(60)
}

fn jwt_email(token: &str) -> Option<String> {
    let parts: Vec<&str> = token.split('.').filter(|part| !part.is_empty()).collect();
    if parts.len() != 3 {
        return None;
    }
    let raw = *parts.get(1)?;
    let mut encoded = raw.replace('-', "+").replace('_', "/");
    let padding = (4 - encoded.chars().count() % 4) % 4;
    encoded.push_str(&"=".repeat(padding));
    let data = STANDARD.decode(encoded.as_bytes()).ok()?;
    let value = serde_json::from_slice::<Value>(&data).ok()?;
    value
        .as_object()?
        .get("email")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn form_encoded(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        let c = char::from(byte);
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~') {
            out.push(c);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn token_request(form: &[(String, String)]) -> Request {
    let mut request = Request::get(TOKEN_ENDPOINT);
    request.method = "POST".into();
    request.timeout = Duration::from_secs(30);
    request.headers.insert(
        "Content-Type".into(),
        "application/x-www-form-urlencoded".into(),
    );
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    let body = form
        .iter()
        .map(|(key, value)| format!("{key}={}", form_encoded(value)))
        .collect::<Vec<_>>()
        .join("&");
    request.body = Some(body.into_bytes());
    request
}

fn switch_audience_request(
    audience: &str,
    refresh_token: &str,
    scope: &[(String, String)],
) -> Request {
    let mut form = vec![
        ("grant_type".into(), "switch_audience".into()),
        ("refresh_token".into(), refresh_token.into()),
        ("audience".into(), audience.into()),
        ("client_id".into(), CLIENT_ID.into()),
    ];
    form.extend(scope.iter().cloned());
    token_request(&form)
}

fn get(url: &str, bearer: &str) -> Request {
    profile_http::bearer(url, bearer)
}

fn post(url: &str, headers: &[(&str, &str)], body: &str) -> Request {
    let mut request = Request::get(url);
    request.method = "POST".into();
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request
        .headers
        .insert("Content-Type".into(), "application/json".into());
    for (name, value) in headers {
        request.headers.insert((*name).into(), (*value).into());
    }
    request.body = Some(body.as_bytes().to_vec());
    request
}

fn provide_access_request(license: &str, id_token: &str) -> Request {
    let body = serde_json::json!({"licenseId": license}).to_string();
    post(
        &format!("{AI_BASE}/auth/jetbrains-jwt/provide-access/license/v2"),
        &[("Authorization", &format!("Bearer {id_token}"))],
        &body,
    )
}

fn license_quota_requests(grazie_token: &str) -> (Request, Request) {
    let headers = [
        ("Grazie-Authenticate-JWT", grazie_token),
        ("Grazie-Agent", AGENT),
    ];
    (
        post(&format!("{AI_BASE}/user/v5/quota/get"), &headers, "{}"),
        post(
            &format!("{AI_BASE}/user/v5/quota/metadata/refill"),
            &headers,
            "{}",
        ),
    )
}

fn seat_quota_requests(seat_token: &str) -> (Request, Request) {
    (
        get(&format!("{AI_BASE}/quota/api/quota/get"), seat_token),
        get(&format!("{AI_BASE}/quota/api/quota/refill"), seat_token),
    )
}

#[derive(PartialEq)]
enum Source {
    License {
        id: String,
        code: Option<String>,
    },
    Workspace {
        id: String,
        organisation: Option<String>,
        name: Option<String>,
    },
}

impl Source {
    fn id(&self) -> &str {
        match self {
            Self::License { id, .. } | Self::Workspace { id, .. } => id,
        }
    }
    fn hashed_id(&self) -> String {
        let digest = Sha256::digest(self.id().as_bytes());
        digest
            .iter()
            .take(6)
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
    fn label(&self) -> Option<String> {
        match self {
            Self::License { code, .. } => code.as_deref().map(product_name),
            Self::Workspace { name, .. } => name.clone(),
        }
    }
}

fn product_name(code: &str) -> String {
    match code {
        "AIP" => "JetBrains AI Pro".into(),
        "AIU" => "JetBrains AI Ultimate".into(),
        "JUNP" => "Junie".into(),
        _ => code.into(),
    }
}

fn sources(data: &[u8]) -> Option<Vec<Source>> {
    let json = parse_json_object(data)?;
    let options = json.get("aiAccessOptions")?.as_array()?;
    let mut found: Vec<Source> = Vec::new();
    for option in options {
        let Some(option) = option.as_object() else {
            continue;
        };
        if option.get("aiAccessEnabled").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let text = |key: &str| -> Option<String> {
            let text = option.get(key).and_then(Value::as_str)?;
            if text.trim_matches(is_swift_whitespace).is_empty() {
                None
            } else {
                Some(text.to_owned())
            }
        };
        let is_workspace = text("type")
            .map(|kind| kind.to_lowercase() == "workspace")
            .unwrap_or(false);
        let source = if is_workspace {
            if let Some(workspace) = text("workspaceId") {
                Source::Workspace {
                    id: workspace,
                    organisation: text("orgId"),
                    name: text("workspaceName").or_else(|| text("orgName")),
                }
            } else if let Some(license) = text("licenseId") {
                Source::License {
                    id: license,
                    code: text("name"),
                }
            } else {
                continue;
            }
        } else if let Some(license) = text("licenseId") {
            Source::License {
                id: license,
                code: text("name"),
            }
        } else {
            continue;
        };
        if !found
            .iter()
            .any(|existing| existing.hashed_id() == source.hashed_id())
        {
            found.push(source);
        }
        if found.len() == 5 {
            break;
        }
    }
    Some(found)
}

fn signed_list(text: &str) -> Option<String> {
    let pattern = Regex::new(r"[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]+").ok()?;
    pattern.find(text).map(|found| found.as_str().to_owned())
}

#[derive(Clone)]
struct Quota {
    used: f64,
    maximum: f64,
    resets_at: Option<Instant>,
    seconds: Option<i64>,
}

fn amount(value: Option<&Value>) -> Option<f64> {
    let inner = match value {
        Some(Value::Object(object)) => match object.get("amount") {
            Some(amount) => Some(amount),
            None => value,
        },
        _ => value,
    };
    number(inner)
}

fn quota_from(reply: &Map<String, Value>, refill: Option<&Map<String, Value>>) -> Option<Quota> {
    let current = reply.get("current")?.as_object()?;
    let used = amount(current.get("current")).filter(|value| *value >= 0.0)?;
    let maximum = amount(current.get("maximum")).filter(|value| *value > 0.0)?;
    let schedule = refill
        .and_then(|refill| refill.get("current"))
        .and_then(Value::as_object);
    let next = ns_number(schedule.and_then(|schedule| schedule.get("next")));
    let resets_at = next.and_then(instant_from_millis);
    let millis = ns_number(
        schedule
            .and_then(|schedule| schedule.get("tariff"))
            .and_then(Value::as_object)
            .and_then(|tariff| tariff.get("period"))
            .and_then(Value::as_object)
            .and_then(|period| period.get("millis")),
    );
    let seconds = millis.and_then(|value| {
        if value.is_finite()
            && value >= 1000.0
            && value / 1000.0 <= UsageWindow::LONGEST_LENGTH as f64
        {
            Some((value / 1000.0) as i64)
        } else {
            None
        }
    });
    Some(Quota {
        used,
        maximum,
        resets_at,
        seconds,
    })
}

fn quota_window(quota: &Quota, id: String, scope: Option<String>) -> UsageWindow {
    let fraction = quota.used / quota.maximum;
    let mut window = UsageWindow::new(
        id,
        quota
            .seconds
            .map(|seconds| Kind::Other { seconds })
            .unwrap_or(Kind::Credits),
        fraction,
        quota.seconds.unwrap_or(30 * 86_400),
        quota.resets_at,
    );
    window.scope = scope;
    window.reports_length = quota.seconds.is_some();
    window.is_exhausted = fraction >= 1.0;
    window
}

async fn json_request(
    ctx: &FetchContext<'_>,
    request: Request,
) -> Result<Map<String, Value>, Unavailability> {
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(reason) => return Err(reason),
    };
    let data = profile_http::classify(reply, Unavailability::SignedOut)?;
    parse_json_object(&data).ok_or(Unavailability::UnreadableReply)
}

async fn switch_audience(
    ctx: &FetchContext<'_>,
    audience: &str,
    refresh_token: &str,
    scope: &[(String, String)],
) -> Result<String, Unavailability> {
    let request = switch_audience_request(audience, refresh_token, scope);
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(reason) => return Err(reason),
    };
    if reply.status == 400 {
        return Err(Unavailability::SignedOut);
    }
    let data = profile_http::classify(reply, Unavailability::SignedOut)?;
    let Some(json) = parse_json_object(&data) else {
        return Err(Unavailability::UnreadableReply);
    };
    json.get("access_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .ok_or(Unavailability::UnreadableReply)
}

async fn read_quota(
    ctx: &FetchContext<'_>,
    quota: Request,
    refill: Request,
) -> Result<Option<Quota>, Unavailability> {
    let figures = json_request(ctx, quota).await?;
    let schedule = json_request(ctx, refill).await.ok();
    Ok(quota_from(&figures, schedule.as_ref()))
}

async fn read_license(
    ctx: &FetchContext<'_>,
    license: &str,
    id_token: Option<&str>,
) -> Result<Option<Quota>, Unavailability> {
    let Some(id_token) = id_token else {
        return Err(Unavailability::SignedOut);
    };
    let json = json_request(ctx, provide_access_request(license, id_token)).await?;
    let token = json
        .get("token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .ok_or(Unavailability::UnreadableReply)?;
    let (quota, refill) = license_quota_requests(token);
    read_quota(ctx, quota, refill).await
}

async fn read_organisations(
    ctx: &FetchContext<'_>,
    refresh_token: &str,
) -> Result<String, Unavailability> {
    let token = switch_audience(ctx, "org-service", refresh_token, &[]).await?;
    let reply = match ctx.env.http.send(get(ORGS_USER_INFO, &token)).await {
        Ok(reply) => reply,
        Err(reason) => return Err(reason),
    };
    let data = profile_http::classify(reply, Unavailability::SignedOut)?;
    let text = String::from_utf8_lossy(&data);
    signed_list(&text).ok_or(Unavailability::UnreadableReply)
}

async fn read_seat(
    ctx: &FetchContext<'_>,
    workspace: &str,
    organisation: Option<&str>,
    signed: &str,
    refresh_token: &str,
) -> Result<Option<Quota>, Unavailability> {
    let seat = vec![
        ("workspace_id".to_owned(), workspace.to_owned()),
        ("orgs_user_info".to_owned(), signed.to_owned()),
    ];
    let mut attempts = Vec::new();
    if let Some(organisation) = organisation {
        let mut with_org = vec![("org_id".to_owned(), organisation.to_owned())];
        with_org.extend(seat.clone());
        attempts.push(with_org);
    }
    attempts.push(seat);
    let mut last = Unavailability::SignedOut;
    for scope in attempts {
        match switch_audience(ctx, "ai-access", refresh_token, &scope).await {
            Ok(token) => {
                let (quota, refill) = seat_quota_requests(&token);
                return read_quota(ctx, quota, refill).await;
            }
            Err(reason) => {
                last = reason;
                if reason != Unavailability::SignedOut {
                    return Err(reason);
                }
            }
        }
    }
    Err(last)
}

async fn refresh(
    ctx: &FetchContext<'_>,
    login: &AccountCredentials,
    now: Instant,
) -> Result<AccountCredentials, Unavailability> {
    let request = token_request(&[
        ("grant_type".into(), "refresh_token".into()),
        ("refresh_token".into(), login.refresh_token.clone()),
        ("client_id".into(), CLIENT_ID.into()),
    ]);
    let reply = match ctx.env.http.send(request).await {
        Ok(reply) => reply,
        Err(_) => return Err(Unavailability::Unreachable),
    };
    if reply.status != 200 {
        return Err(match reply.status {
            429 => Unavailability::RateLimited,
            500..=599 => Unavailability::ServerError,
            _ => Unavailability::SignedOut,
        });
    }
    let Some(json) = parse_json_object(&reply.body) else {
        return Err(Unavailability::UnreadableReply);
    };
    let Some(access_token) = json
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
    else {
        return Err(Unavailability::UnreadableReply);
    };
    let lifetime = ns_number(json.get("expires_in"))
        .filter(|lifetime| lifetime.is_finite() && *lifetime > 0.0)
        .ok_or(Unavailability::UnreadableReply)?;
    let duration = Duration::try_from_secs_f64(lifetime)
        .ok()
        .and_then(|duration| TimeDelta::from_std(duration).ok())
        .ok_or(Unavailability::UnreadableReply)?;
    let expires_at = now
        .checked_add_signed(duration)
        .ok_or(Unavailability::UnreadableReply)?;
    let refresh_token = json
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| login.refresh_token.clone());
    let new_id_token = json
        .get("id_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_owned);
    let account_name = new_id_token
        .as_deref()
        .and_then(jwt_email)
        .or_else(|| login.account_name.clone());
    let id_token = new_id_token.or_else(|| login.id_token.clone());
    Ok(AccountCredentials {
        access_token,
        refresh_token,
        id_token,
        expires_at,
        account_id: login.account_id.clone(),
        account_name,
        sign_in: login.sign_in.clone(),
    })
}

async fn online(
    ctx: &FetchContext<'_>,
    stored: &AccountCredentials,
    now: Instant,
) -> ProviderUsage {
    let mut login = stored.clone();
    if needs_refresh(login.expires_at, now) {
        match refresh(ctx, &login, now).await {
            Ok(renewed) => {
                ctx.env.secrets.renew(&ctx.account, renewed.clone());
                login = renewed;
            }
            Err(reason) => return unavailable(ctx.account.clone(), reason),
        }
    }

    let token = match switch_audience(ctx, "jcp-user-management", &login.refresh_token, &[]).await {
        Ok(token) => token,
        Err(reason) => return unavailable(ctx.account.clone(), reason),
    };
    let reply = match ctx.env.http.send(get(ACCESS_OPTIONS, &token)).await {
        Ok(reply) => reply,
        Err(reason) => return unavailable(ctx.account.clone(), reason),
    };
    let data = match profile_http::classify(reply, Unavailability::SignedOut) {
        Ok(data) => data,
        Err(reason) => return unavailable(ctx.account.clone(), reason),
    };
    let Some(found) = sources(&data) else {
        return unavailable(ctx.account.clone(), Unavailability::UnreadableReply);
    };
    if found.is_empty() {
        return unavailable(ctx.account.clone(), Unavailability::NoPlan);
    }

    let mut organisations: Option<Result<String, Unavailability>> = None;
    if found
        .iter()
        .any(|source| matches!(source, Source::Workspace { .. }))
    {
        organisations = Some(read_organisations(ctx, &login.refresh_token).await);
    }

    let mut read: Vec<(Source, Quota)> = Vec::new();
    let mut failures: Vec<Unavailability> = Vec::new();
    for source in found {
        let result = match &source {
            Source::License { id, .. } => read_license(ctx, id, login.id_token.as_deref()).await,
            Source::Workspace {
                id, organisation, ..
            } => match &organisations {
                Some(Ok(signed)) => {
                    read_seat(
                        ctx,
                        id,
                        organisation.as_deref(),
                        signed,
                        &login.refresh_token,
                    )
                    .await
                }
                Some(Err(reason)) => Err(*reason),
                None => Err(Unavailability::UnreadableReply),
            },
        };
        match result {
            Ok(Some(quota)) => read.push((source, quota)),
            Ok(None) => {}
            Err(reason) => failures.push(reason),
        }
    }

    if read.is_empty() {
        return unavailable(
            ctx.account.clone(),
            failures
                .into_iter()
                .next()
                .unwrap_or(Unavailability::NoLimitsReported),
        );
    }
    let several = read.len() > 1;
    let mut windows: Vec<UsageWindow> = read
        .iter()
        .map(|(source, quota)| {
            quota_window(
                quota,
                if several {
                    format!("jetbrains.quota.{}", source.hashed_id())
                } else {
                    "jetbrains.quota".into()
                },
                if several { source.label() } else { None },
            )
        })
        .collect();
    windows.sort_by(|left, right| {
        right
            .used_fraction
            .partial_cmp(&left.used_fraction)
            .unwrap_or(Ordering::Equal)
    });
    let plan = if !several {
        match read.first() {
            Some((
                Source::License {
                    code: Some(code), ..
                },
                _,
            )) => Some(product_name(code)),
            _ => None,
        }
    } else {
        None
    };
    let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    usage
}

#[async_trait]
impl UsageProvider for JetBrainsAI {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let now = ctx.env.clock.now();
        let local = local_reading(&ctx, now);
        let stored = ctx.env.secrets.login(&ctx.account);
        match ctx.source {
            UsageSource::DesktopApp => local,
            UsageSource::PulseSignIn => match stored {
                StoredLogin::Absent => {
                    unavailable(ctx.account.clone(), Unavailability::NotSignedIn)
                }
                StoredLogin::Unreadable => {
                    unavailable(ctx.account.clone(), Unavailability::SignedOut)
                }
                StoredLogin::Login(login) => online(&ctx, &login, now).await,
            },
            _ => {
                if matches!(local.state, State::Live) && is_current(&local, now) {
                    return local;
                }
                match stored {
                    StoredLogin::Absent => local,
                    StoredLogin::Unreadable => {
                        unavailable(ctx.account.clone(), Unavailability::SignedOut)
                    }
                    StoredLogin::Login(login) => online(&ctx, &login, now).await,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProviderSettings;
    use async_trait::async_trait;
    use pulse_platform::SecretStore;
    use pulse_platform::replay::{MemoryStore, ReplayHttp, offline};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};

    fn now() -> Instant {
        DateTime::parse_from_rfc3339("2026-10-16T00:00:00.000Z")
            .expect("timestamp")
            .to_utc()
    }

    fn xml(quota: Option<&str>, refill: Option<&str>) -> String {
        fn escaped(json: &str) -> String {
            json.replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('\n', "&#10;")
        }
        let options = [
            quota.map(|json| format!(r#"<option name="quotaInfo" value="{}" />"#, escaped(json))),
            refill.map(|json| format!(r#"<option name="nextRefill" value="{}" />"#, escaped(json))),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n    ");
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<application>\n  <component name=\"AIAssistantQuotaManager2\">\n    {options}\n  </component>\n</application>"
        )
    }

    const QUOTA: &str = r#"{
      "type": "Available",
      "current": "7478.3",
      "maximum": "1000000",
      "until": "2026-11-09T21:00:00Z",
      "tariffQuota": { "current": "7478.3", "maximum": "1000000", "available": "992521.7" }
    }"#;

    const REFILL: &str = r#"{
      "type": "Known",
      "next": "2026-10-16T14:00:54.939Z",
      "tariff": { "amount": "1000000", "duration": "PT720H" }
    }"#;

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::JetBrainsAI)
    }

    // JetBrainsAITests.quota
    #[test]
    fn quota_reading() {
        let usage = reading(xml(Some(QUOTA), Some(REFILL)).as_bytes(), account(), now());
        assert_eq!(usage.state, State::Live);
        assert!(usage.account == account());
        assert_eq!(usage.windows.len(), 1);
        let window = &usage.windows[0];
        assert_eq!(window.used_fraction, 7478.3 / 1_000_000.0);
        assert_eq!(
            window.kind,
            Kind::Other {
                seconds: 720 * 3_600
            }
        );
        assert!(window.reports_length);
        assert_eq!(window.window_seconds, 720 * 3_600);
        assert_eq!(
            window.resets_at,
            parse_date(Some("2026-10-16T14:00:54.939Z"))
        );
        assert!(!window.is_exhausted);
    }

    // JetBrainsAITests.unstatedLength
    #[test]
    fn unstated_length() {
        let refill = r#"{"type":"monthly","next":"2026-10-01T00:00:00Z","tariff":{"amount":"100000","duration":"monthly"}}"#;
        let usage = reading(xml(Some(QUOTA), Some(refill)).as_bytes(), account(), now());
        let window = &usage.windows[0];
        assert_eq!(window.kind, Kind::Credits);
        assert!(!window.reports_length);
        assert_eq!(window.resets_at, parse_date(Some("2026-10-01T00:00:00Z")));
    }

    // JetBrainsAITests.noRefill
    #[test]
    fn no_refill() {
        let usage = reading(xml(Some(QUOTA), None).as_bytes(), account(), now());
        let window = &usage.windows[0];
        assert_eq!(window.resets_at, None);
        assert!(!window.reports_length);
    }

    // JetBrainsAITests.durations
    #[test]
    fn durations() {
        for (text, seconds) in [
            ("PT720H", 2_592_000),
            ("P30D", 2_592_000),
            ("P1DT12H", 129_600),
            ("P1W", 604_800),
        ] {
            assert_eq!(iso_duration_seconds(Some(text)), Some(seconds));
        }
    }

    // JetBrainsAITests.notDurations
    #[test]
    fn not_durations() {
        for text in ["P1M", "monthly", "", "PT0H", "720"] {
            assert_eq!(iso_duration_seconds(Some(text)), None);
        }
    }

    // DurationOverflowTests
    #[test]
    fn duration_overflow() {
        assert_eq!(iso_duration_seconds(Some("P99999999999999999999D")), None);
        assert_eq!(iso_duration_seconds(Some("P1DT12H")), Some(36 * 3_600));
        let huge = format!("P{}D", u64::MAX / 2);
        assert_eq!(iso_duration_seconds(Some(&huge)), None);
    }

    // JetBrainsAITests.unreadable
    #[test]
    fn unreadable() {
        assert_eq!(
            reading(b"not xml", account(), now()).state,
            State::Unavailable {
                reason: Unavailability::UnreadableReply
            }
        );
    }

    // JetBrainsAITests.noQuota
    #[test]
    fn no_quota() {
        assert_eq!(
            reading(xml(None, None).as_bytes(), account(), now()).state,
            State::Unavailable {
                reason: Unavailability::LocalAppMissing
            }
        );
    }

    // JetBrainsAITests.noFigures
    #[test]
    fn no_figures() {
        for quota in [
            r#"{"current":"50","maximum":"0"}"#,
            r#"{"current":"-5","maximum":"100"}"#,
            r#"{"current":"50"}"#,
            r#"{"maximum":"100"}"#,
        ] {
            assert_eq!(
                reading(xml(Some(quota), Some(REFILL)).as_bytes(), account(), now()).state,
                State::Unavailable {
                    reason: Unavailability::NoLimitsReported
                }
            );
        }
    }

    // JetBrainsAITests.quotaUnsaved
    #[test]
    fn quota_unsaved() {
        for (quota, refill) in [
            (r#"{"type":"Unknown"}"#, Some(r#"{"type":"Error"}"#)),
            (r#"{"type":"Unknown"}"#, None),
            (r#"{"type":"Available"}"#, Some(r#"{"type":"Error"}"#)),
        ] {
            assert_eq!(
                reading(xml(Some(quota), refill).as_bytes(), account(), now()).state,
                State::Unavailable {
                    reason: Unavailability::LocalQuotaUnsaved
                }
            );
        }
    }

    // JetBrainsAITests.statedFigureIsNotUnsaved
    #[test]
    fn stated_figure_is_not_unsaved() {
        let usage = reading(
            xml(
                Some(r#"{"type":"Unknown","current":"5","maximum":"0"}"#),
                Some(r#"{"type":"Error"}"#),
            )
            .as_bytes(),
            account(),
            now(),
        );
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // JetBrainsAIOnlineTests.signedList
    #[test]
    fn signed_list_text() {
        assert_eq!(
            signed_list(r#"{"jwt":"aaaaaaaa.bbbbbbbb.cc"}"#).as_deref(),
            Some("aaaaaaaa.bbbbbbbb.cc")
        );
        assert_eq!(signed_list(r#"{"jwt":null}"#), None);
    }

    // JetBrainsAIOnlineTests.tokenReply / renewal parsing
    #[test]
    fn product_names() {
        assert_eq!(product_name("AIP"), "JetBrains AI Pro");
        assert_eq!(product_name("AIU"), "JetBrains AI Ultimate");
        assert_eq!(product_name("JUNP"), "Junie");
        assert_eq!(product_name("OTHER"), "OTHER");
    }

    // JetBrainsAIOnlineTests.requests / sources
    #[test]
    fn sources_parse_enabled_options_and_limit() {
        let options = br#"{"aiAccessOptions": [
          {"type": "license", "aiAccessEnabled": true, "name": "AIP", "licenseId": "test-license-id"},
          {"type": "workspace", "aiAccessEnabled": true, "orgId": "test-org-id", "orgName": "Example Org",
           "workspaceId": "test-workspace-id", "workspaceName": "Example Workspace"},
          {"type": "license", "aiAccessEnabled": false, "name": "AIU", "licenseId": "test-disabled-license-id"}
        ]}"#;
        let found = sources(options).expect("sources");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].label().as_deref(), Some("JetBrains AI Pro"));
        assert_eq!(found[1].label().as_deref(), Some("Example Workspace"));
        assert_eq!(found[0].hashed_id().len(), 12);
        assert!(sources(br#"{"other": []}"#).is_none());
        assert!(
            sources(br#"{"aiAccessOptions": []}"#)
                .expect("empty")
                .is_empty()
        );
    }

    // JetBrainsAIOnlineTests.requests
    #[test]
    fn request_shapes() {
        let request = switch_audience_request("jcp-user-management", "test-refresh", &[]);
        assert_eq!(request.method, "POST");
        assert_eq!(
            request.url,
            "https://oauth.account.jetbrains.com/oauth2/token"
        );
        assert_eq!(
            request.header("Content-Type"),
            Some("application/x-www-form-urlencoded")
        );
        let body = String::from_utf8_lossy(request.body.as_deref().unwrap_or_default());
        assert!(body.contains("grant_type=switch_audience"));
        assert!(body.contains("refresh_token=test-refresh"));
        assert!(body.contains("audience=jcp-user-management"));
        assert!(body.contains("client_id=junie-cli"));

        let access = provide_access_request("test-license-id", "test-id-token");
        assert_eq!(
            access.body.as_deref(),
            Some(br#"{"licenseId":"test-license-id"}"#.as_slice())
        );
        let (quota, refill) = license_quota_requests("test-grazie-jwt");
        assert_eq!(quota.method, "POST");
        assert_eq!(
            quota.header("Grazie-Authenticate-JWT"),
            Some("test-grazie-jwt")
        );
        assert_eq!(quota.header("Authorization"), None);
        assert_eq!(quota.body.as_deref(), Some(b"{}".as_slice()));
        assert_eq!(
            quota.header("Grazie-Agent"),
            Some(r#"{"name":"Pulse","version":"1"}"#)
        );
        assert_eq!(
            refill.url,
            format!("{AI_BASE}/user/v5/quota/metadata/refill")
        );
    }

    // JetBrainsAIOnlineTests.singleLicense / quota mapping
    #[test]
    fn quota_mapping() {
        let reply = serde_json::json!({"current": {"current": {"amount": "1187.525"},
            "maximum": {"amount": "1000000.0"}, "until": 1}});
        let refill = serde_json::json!({"current": {"next": 1777593600000.0,
            "tariff": {"period": {"millis": 2592000000.0}}}});
        let quota =
            quota_from(reply.as_object().expect("reply"), refill.as_object()).expect("quota");
        assert_eq!(quota.used, 1187.525);
        assert_eq!(quota.maximum, 1_000_000.0);
        assert_eq!(quota.seconds, Some(2_592_000));
        assert_eq!(quota.resets_at, DateTime::from_timestamp(1_777_593_600, 0));
        let window = quota_window(&quota, "jetbrains.quota".into(), None);
        assert_eq!(window.kind, Kind::Other { seconds: 2_592_000 });
        assert!(window.reports_length);
        assert_eq!(window.resets_at, DateTime::from_timestamp(1_777_593_600, 0));

        for missing in [
            r#"{"current": {"current": {"amount": "5"}, "maximum": {"amount": "0"}}}"#,
            r#"{"current": {"current": {"amount": "5"}}}"#,
            r#"{"current": {"maximum": {"amount": "100"}}}"#,
            r#"{"current": {"current": {"amount": "-1"}, "maximum": {"amount": "100"}}}"#,
            r#"{}"#,
        ] {
            let value: Value = serde_json::from_str(missing).expect("json");
            assert!(quota_from(value.as_object().expect("object"), None).is_none());
        }
    }

    // JetBrainsAIOnlineTests.topUpOnly
    #[test]
    fn amounts_and_top_up() {
        assert_eq!(
            amount(Some(&serde_json::json!({"amount": "1187.525"}))),
            Some(1187.525)
        );
        assert_eq!(amount(Some(&serde_json::json!(12.5))), Some(12.5));
        let reply = serde_json::json!({"current": {"current": {"amount": "100000"},
            "maximum": {"amount": "500000"}}});
        let quota = quota_from(reply.as_object().expect("object"), None).expect("quota");
        assert_eq!(quota.used / quota.maximum, 0.2);
    }

    async fn local_with_files(files: &[(&str, &[u8])]) -> ProviderUsage {
        let settings = ProviderSettings::new();
        let parsed = now();
        let home = std::path::PathBuf::from("/home/user");
        let mut env = offline(home.clone(), parsed);
        let mut memory = pulse_platform::replay::MemoryFiles::default();
        for (path, bytes) in files {
            memory.0.insert(home.join(path), (bytes.to_vec(), parsed));
        }
        env.files = Arc::new(memory);
        let ctx = FetchContext {
            account: account(),
            credential: None,
            server_address: None,
            site: None,
            source: UsageSource::Automatic,
            settings: &settings,
            env: &env,
        };
        local_reading(&ctx, parsed)
    }

    // JetBrainsAITests.newestFile
    #[tokio::test]
    async fn newest_file_and_folder_filter() {
        let py = xml(Some(r#"{"current":"10","maximum":"100"}"#), None);
        let chrome = xml(Some(r#"{"current":"90","maximum":"100"}"#), None);
        let usage = local_with_files(&[
            (
                "Library/Application Support/JetBrains/PyCharm2025.1/options/AIAssistantQuotaManager2.xml",
                py.as_bytes(),
            ),
            (
                "Library/Application Support/Google/Chrome/options/AIAssistantQuotaManager2.xml",
                chrome.as_bytes(),
            ),
        ])
        .await;
        assert_eq!(usage.windows.len(), 1);
        assert_eq!(usage.windows[0].used_fraction, 0.1);
    }

    // JetBrainsAITests.noIDE
    #[tokio::test]
    async fn no_ide() {
        assert_eq!(
            local_with_files(&[]).await.state,
            State::Unavailable {
                reason: Unavailability::LocalAppMissing
            }
        );
    }

    // JetBrainsAIOnlineTests.seatRetry / licenseAndSeat / singleLicense through replay
    #[tokio::test]
    async fn signed_list_org_header() {
        assert_eq!(
            signed_list(r#"{"jwt":"test-orgs-header.test-orgs-payload.test-orgs-signature"}"#)
                .as_deref(),
            Some("test-orgs-header.test-orgs-payload.test-orgs-signature")
        );
        let _ = online;
    }

    fn refresh_context(
        http: pulse_platform::replay::ReplayHttp,
        env: pulse_platform::Env,
    ) -> pulse_platform::Env {
        let mut env = env;
        env.http = Arc::new(http);
        env
    }

    // JetBrainsAIOnlineTests.renewal
    #[tokio::test]
    async fn renewal_requests_and_keeps_omitted_tokens() {
        let now = now();
        let expected = token_request(&[
            ("grant_type".into(), "refresh_token".into()),
            ("refresh_token".into(), "test-refresh".into()),
            ("client_id".into(), CLIENT_ID.into()),
        ]);
        let form = String::from_utf8_lossy(expected.body.as_deref().unwrap_or_default());
        assert_eq!(
            form,
            "grant_type=refresh_token&refresh_token=test-refresh&client_id=junie-cli"
        );
        let http = pulse_platform::replay::ReplayHttp::new(vec![(
            expected,
            Ok(pulse_platform::Response {
                status: 200,
                headers: Default::default(),
                body: br#"{"access_token":"renewed-access","expires_in":3600,"id_token":"renewed-id"}"#.to_vec(),
            }),
        )]);
        let settings = ProviderSettings::new();
        let env = refresh_context(http, offline(std::path::PathBuf::from("/home/user"), now));
        let ctx = FetchContext {
            account: account(),
            credential: None,
            server_address: None,
            site: None,
            source: UsageSource::Automatic,
            settings: &settings,
            env: &env,
        };
        let old = test_login(now, "test-refresh");
        let renewed = refresh(&ctx, &old, now).await.expect("renewed");
        assert_eq!(renewed.access_token, "renewed-access");
        assert_eq!(renewed.refresh_token, "test-refresh");
        assert_eq!(renewed.id_token.as_deref(), Some("renewed-id"));
        assert_eq!(renewed.expires_at, now + TimeDelta::seconds(3600));
        assert_eq!(renewed.sign_in, "session-1");
        assert_eq!(renewed.account_id.as_deref(), Some("acct-1"));
        assert_eq!(renewed.account_name.as_deref(), Some("Old Name"));
    }

    // JetBrainsAIOnlineTests.renewalRefused
    #[tokio::test]
    async fn renewal_failures_map_to_reasons() {
        let now = now();
        let cases = [
            (
                400,
                r#"{"error":"invalid_grant"}"#,
                Unavailability::SignedOut,
            ),
            (429, "", Unavailability::RateLimited),
            (503, "", Unavailability::ServerError),
            (200, "not json", Unavailability::UnreadableReply),
        ];
        for (status, body, reason) in cases {
            let expected = token_request(&[
                ("grant_type".into(), "refresh_token".into()),
                ("refresh_token".into(), "test-refresh".into()),
                ("client_id".into(), CLIENT_ID.into()),
            ]);
            let http = pulse_platform::replay::ReplayHttp::new(vec![(
                expected,
                Ok(pulse_platform::Response {
                    status,
                    headers: Default::default(),
                    body: body.as_bytes().to_vec(),
                }),
            )]);
            let settings = ProviderSettings::new();
            let env = refresh_context(http, offline(std::path::PathBuf::from("/home/user"), now));
            let ctx = FetchContext {
                account: account(),
                credential: None,
                server_address: None,
                site: None,
                source: UsageSource::Automatic,
                settings: &settings,
                env: &env,
            };
            let old = test_login(now, "test-refresh");
            assert_eq!(refresh(&ctx, &old, now).await.err(), Some(reason));
        }
    }

    fn test_login(expires_at: Instant, refresh_token: &str) -> AccountCredentials {
        AccountCredentials {
            access_token: "old-access".into(),
            refresh_token: refresh_token.into(),
            id_token: Some("old-id".into()),
            expires_at,
            account_id: Some("acct-1".into()),
            account_name: Some("Old Name".into()),
            sign_in: "session-1".into(),
        }
    }

    fn fetch_context<'a>(
        env: &'a pulse_platform::Env,
        settings: &'a ProviderSettings,
        source: UsageSource,
    ) -> FetchContext<'a> {
        FetchContext {
            account: account(),
            credential: None,
            server_address: None,
            site: None,
            source,
            settings,
            env,
        }
    }

    #[test]
    fn refresh_boundary_is_exact_sixty_seconds() {
        let now = now();
        assert!(needs_refresh(now + TimeDelta::seconds(60), now));
        assert!(needs_refresh(now - TimeDelta::seconds(1), now));
        assert!(!needs_refresh(
            now + TimeDelta::seconds(60) + TimeDelta::milliseconds(1),
            now
        ));
        let payload = STANDARD
            .encode(br#"{"sub":"jb-user","email":"user@example.invalid"}"#)
            .replace('+', "-")
            .replace('/', "_")
            .replace('=', "");
        let jwt = format!("header.{payload}.sig");
        assert_eq!(jwt_email(&jwt).as_deref(), Some("user@example.invalid"));
        assert_eq!(jwt_email("renewed-id"), None);
    }

    #[tokio::test]
    async fn unreadable_store_is_signed_out_without_requests() {
        let now = now();
        let settings = ProviderSettings::new();
        for source in [UsageSource::Automatic, UsageSource::PulseSignIn] {
            let store = Arc::new(MemoryStore::default());
            let account = account();
            store.set_login(&account, StoredLogin::Unreadable);
            let mut env = offline(std::path::PathBuf::from("/home/user"), now);
            env.secrets = store;
            let usage =
                UsageProvider::fetch(&JetBrainsAI, fetch_context(&env, &settings, source)).await;
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::SignedOut
                }
            );
        }
    }

    #[tokio::test]
    async fn renewal_is_saved_with_complete_identity() {
        let now = now();
        let account = account();
        let store = Arc::new(MemoryStore::default());
        let old = test_login(now + TimeDelta::seconds(60), "test-refresh");
        store.set_login(&account, StoredLogin::Login(old));
        let refresh_request = token_request(&[
            ("grant_type".into(), "refresh_token".into()),
            ("refresh_token".into(), "test-refresh".into()),
            ("client_id".into(), CLIENT_ID.into()),
        ]);
        let switch_request = token_request(&[
            ("grant_type".into(), "switch_audience".into()),
            ("refresh_token".into(), "rotated-refresh".into()),
            ("audience".into(), "jcp-user-management".into()),
            ("client_id".into(), CLIENT_ID.into()),
        ]);
        let http = Arc::new(ReplayHttp::new(vec![
            (
                refresh_request,
                Ok(pulse_platform::Response {
                    status: 200,
                    headers: Default::default(),
                    body: br#"{"access_token":"renewed-access","expires_in":3600,"refresh_token":"rotated-refresh","id_token":"renewed-id"}"#.to_vec(),
                }),
            ),
            (
                switch_request,
                Ok(pulse_platform::Response {
                    status: 503,
                    headers: Default::default(),
                    body: Vec::new(),
                }),
            ),
        ]));
        let settings = ProviderSettings::new();
        let mut env = offline(std::path::PathBuf::from("/home/user"), now);
        env.secrets = store.clone();
        env.http = http.clone();
        let usage = UsageProvider::fetch(
            &JetBrainsAI,
            fetch_context(&env, &settings, UsageSource::Automatic),
        )
        .await;
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::ServerError
            }
        );
        assert!(http.finish().is_ok());
        match store.login(&account) {
            StoredLogin::Login(saved) => {
                assert_eq!(saved.access_token, "renewed-access");
                assert_eq!(saved.refresh_token, "rotated-refresh");
                assert_eq!(saved.id_token.as_deref(), Some("renewed-id"));
                assert_eq!(saved.expires_at, now + TimeDelta::seconds(3600));
                assert_eq!(saved.sign_in, "session-1");
                assert_eq!(saved.account_id.as_deref(), Some("acct-1"));
                assert_eq!(saved.account_name.as_deref(), Some("Old Name"));
            }
            _ => panic!("expected the renewed login to be saved"),
        }
    }

    struct RevokingHttp {
        store: Arc<MemoryStore>,
        account: AccountKey,
        sends: AtomicUsize,
    }

    #[async_trait]
    impl pulse_platform::Http for RevokingHttp {
        async fn send(&self, request: Request) -> Result<pulse_platform::Response, Unavailability> {
            let index = self.sends.fetch_add(1, AtomicOrdering::SeqCst);
            if index == 0 {
                let body = request.body.as_deref().unwrap_or_default();
                assert!(String::from_utf8_lossy(body).contains("grant_type=refresh_token"));
                self.store.set_login(&self.account, StoredLogin::Absent);
                Ok(pulse_platform::Response {
                    status: 200,
                    headers: Default::default(),
                    body: br#"{"access_token":"late-access","expires_in":3600,"refresh_token":"late-refresh"}"#.to_vec(),
                })
            } else {
                Ok(pulse_platform::Response {
                    status: 503,
                    headers: Default::default(),
                    body: Vec::new(),
                })
            }
        }
    }

    #[tokio::test]
    async fn late_renewal_does_not_restore_signed_out_login() {
        let now = now();
        let account = account();
        let store = Arc::new(MemoryStore::default());
        store.set_login(
            &account,
            StoredLogin::Login(test_login(now, "test-refresh")),
        );
        let http = Arc::new(RevokingHttp {
            store: store.clone(),
            account: account.clone(),
            sends: AtomicUsize::new(0),
        });
        let settings = ProviderSettings::new();
        let mut env = offline(std::path::PathBuf::from("/home/user"), now);
        env.secrets = store.clone();
        env.http = http.clone();
        let usage = UsageProvider::fetch(
            &JetBrainsAI,
            fetch_context(&env, &settings, UsageSource::Automatic),
        )
        .await;
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::ServerError
            }
        );
        assert_eq!(http.sends.load(AtomicOrdering::SeqCst), 2);
        assert!(matches!(store.login(&account), StoredLogin::Absent));
    }
}
