//! `Pulse --json`: the saved readings as an untranslated JSON report.
//!
//! The report never fetches or writes. It lays out each rail account with the
//! reading the caller supplies, formatting only the display strings the JSON
//! contract still carries (`creditBalance`, `settingsURL`).

use crate::{
    AccountKey, Estimate, Instant, Kind, ProviderId, ProviderUsage, UnitBalance, UsageMetric,
    UsageRoute, UsageWindow,
};
use chrono::SecondsFormat;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::Write as _;

#[derive(Clone, Default)]
pub struct StoredRail {
    pub accounts: Vec<AccountKey>,
    pub labels: BTreeMap<String, String>,
    pub pinned_windows: BTreeMap<String, String>,
}

/// Locale-specific formatting of reported balances.
///
/// The core supplies an English implementation for offline parity and default
/// use. A platform shell can inject its own implementation to pass the
/// localized `creditBalance` display strings it wants in `--json`.
pub trait BalanceFormatting {
    /// Format a monetary balance the way the shell displays it.
    fn format_credit(&self, amount: f64, currency: &str) -> String;
    /// Format a non-monetary unit balance, or `None` when the provider does
    /// not have a formatted unit-balance text.
    fn format_unit_balance(&self, provider: ProviderId, balance: &UnitBalance) -> Option<String>;
}

/// The default English formatter used by offline reports and tests.
#[derive(Clone, Copy, Default)]
pub struct EnglishBalanceFormatting;

impl BalanceFormatting for EnglishBalanceFormatting {
    fn format_credit(&self, amount: f64, currency: &str) -> String {
        format_reported(amount, currency)
    }

    fn format_unit_balance(&self, provider: ProviderId, balance: &UnitBalance) -> Option<String> {
        format_unit_balance(provider, balance.amount, balance.reserved)
    }
}

pub fn encode(
    rail: &StoredRail,
    readings: &BTreeMap<String, ProviderUsage>,
    generated_at: Instant,
) -> Option<Vec<u8>> {
    encode_with(rail, readings, generated_at, &EnglishBalanceFormatting)
}

/// Encodes a report while delegating balance display text to the shell's
/// formatter. Cached legacy balance text and unit precedence still follow the
/// Swift report and cache rules.
pub fn encode_with(
    rail: &StoredRail,
    readings: &BTreeMap<String, ProviderUsage>,
    generated_at: Instant,
    formatting: &dyn BalanceFormatting,
) -> Option<Vec<u8>> {
    if readings.values().any(|reading| !finite_reading(reading)) {
        return None;
    }
    let report = ReportOut {
        generated_at: iso_seconds(generated_at),
        accounts: rail
            .accounts
            .iter()
            .map(|account| account_out(rail, account, readings, generated_at, formatting))
            .collect(),
    };
    let value = serde_json::to_value(report).ok()?;
    serde_json::to_vec_pretty(&value).ok()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReportOut {
    generated_at: String,
    accounts: Vec<AccountOut>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AccountOut {
    id: String,
    provider: String,
    name: String,
    label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    credit_balance: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unit_balance: Option<UnitBalanceOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    observed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    age_seconds: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(rename = "settingsURL")]
    settings_url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    headline: Option<HeadlineOut>,
    windows: Vec<WindowOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    metrics: Option<Vec<MetricOut>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UnitBalanceOut {
    amount: f64,
    unit: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    reserved: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HeadlineOut {
    window_id: String,
    used_percent: u8,
    exhausted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    resets_at: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WindowOut {
    id: String,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    used_percent: u8,
    used_fraction: f64,
    exhausted: bool,
    window_seconds: i64,
    reports_length: bool,
    estimated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    estimated_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resets_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expiring_amount: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MetricOut {
    id: String,
    label: String,
    value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    history: Option<Vec<PointOut>>,
}

#[derive(Serialize)]
struct PointOut {
    t: String,
    v: f64,
}

fn account_out(
    rail: &StoredRail,
    account: &AccountKey,
    readings: &BTreeMap<String, ProviderUsage>,
    generated_at: Instant,
    formatting: &dyn BalanceFormatting,
) -> AccountOut {
    let id = account.id();
    let provider = account.provider;
    let name = display_name(provider);
    let reading = readings.get(&id);
    let label = rail
        .labels
        .get(&id)
        .cloned()
        .unwrap_or_else(|| name.to_owned());
    let pin = rail.pinned_windows.get(&id).map(String::as_str);
    let windows = reading
        .map(|reading| reading.windows.iter().map(window_out).collect())
        .unwrap_or_default();
    let headline = reading
        .and_then(|reading| reading.headline_window(pin))
        .map(headline_out);
    let metrics = reading.and_then(|reading| {
        (!reading.metrics.is_empty()).then(|| reading.metrics.iter().map(metric_out).collect())
    });
    let unit_balance = reading
        .and_then(|reading| reading.unit_balance.as_ref())
        .map(|balance| UnitBalanceOut {
            amount: balance.amount,
            unit: balance.unit.clone(),
            reserved: balance.reserved,
        });
    let settings_url = format!("pulse://account/{}", encode_path(&id));
    AccountOut {
        id,
        provider: provider.raw().to_owned(),
        name: name.to_owned(),
        label,
        plan: reading.and_then(|reading| reading.plan.clone()),
        credit_balance: reading.and_then(|reading| balance_text(reading, formatting)),
        unit_balance,
        observed_at: reading
            .and_then(|reading| reading.observed_at)
            .map(iso_seconds),
        age_seconds: reading
            .and_then(|reading| reading.observed_at)
            .and_then(|at| age_seconds(generated_at, at)),
        source: reading
            .and_then(|reading| reading.origin)
            .map(|route| route_token(route).to_owned()),
        settings_url,
        headline,
        windows,
        metrics,
    }
}

fn headline_out(window: &UsageWindow) -> HeadlineOut {
    HeadlineOut {
        window_id: window.id.clone(),
        used_percent: window.percent_value(false),
        exhausted: window.is_exhausted,
        resets_at: window.resets_at.map(iso_seconds),
    }
}

fn window_out(window: &UsageWindow) -> WindowOut {
    WindowOut {
        id: window.id.clone(),
        kind: kind_token(&window.kind).to_owned(),
        scope: window.scope.clone(),
        label: window.label.clone(),
        used_percent: window.percent_value(false),
        used_fraction: window.used_fraction,
        exhausted: window.is_exhausted,
        window_seconds: window.window_seconds,
        reports_length: window.reports_length,
        estimated: window.is_estimated(),
        estimated_from: window
            .estimate
            .map(|estimate| estimate_token(estimate).to_owned()),
        resets_at: window.resets_at.map(iso_seconds),
        expires_at: window
            .next_expiry
            .as_ref()
            .map(|expiry| iso_seconds(expiry.at)),
        expiring_amount: window.next_expiry.as_ref().map(|expiry| expiry.amount),
    }
}

fn metric_out(metric: &UsageMetric) -> MetricOut {
    MetricOut {
        id: metric.id.clone(),
        label: metric.label.clone(),
        value: metric.value,
        unit: metric.unit.clone(),
        history: (!metric.history.is_empty()).then(|| {
            metric
                .history
                .iter()
                .map(|point| PointOut {
                    t: iso_seconds(point.at),
                    v: point.value,
                })
                .collect()
        }),
    }
}

pub fn balance_text(reading: &ProviderUsage, formatting: &dyn BalanceFormatting) -> Option<String> {
    if let Some(unit) = reading.unit_balance.as_ref() {
        if let Some(text) = formatting.format_unit_balance(reading.provider(), unit) {
            return Some(text);
        }
    }
    if let Some(text) = reading
        .cached_balance_text
        .as_ref()
        .filter(|s| !s.is_empty())
    {
        return Some(text.clone());
    }
    reading
        .credit_remaining
        .as_ref()
        .map(|remaining| formatting.format_credit(remaining.amount, &remaining.currency))
}

fn format_unit_balance(provider: ProviderId, amount: f64, reserved: Option<f64>) -> Option<String> {
    match provider {
        ProviderId::Meshy => Some(format!("{} credits", number(amount, 0))),
        ProviderId::Poe => Some(format!("{} points", number(amount, 0))),
        ProviderId::Tripo => {
            let mut text = format!("{} credits", number(amount, 2));
            if let Some(reserved) = reserved {
                let _ = write!(text, ", {} reserved", number(reserved, 2));
            }
            Some(text)
        }
        ProviderId::Hyper => Some(format!("{} HC", number(amount, 2))),
        _ => None,
    }
}

/// The reported balance as `Money.reported` writes it in the English locale
/// used by `--json`: never converted, cents where the currency has them.
pub fn format_reported(amount: f64, code: &str) -> String {
    let decimals = if crate::money::Money::has_cents(&code.to_uppercase()) {
        2
    } else {
        0
    };
    format_amount(amount, code, decimals)
}

/// The currency's sign and the figure, with thousands grouped.
pub fn format_amount(amount: f64, code: &str, decimals: usize) -> String {
    let code = code.to_uppercase();
    let figure = number_fixed(amount, decimals);
    let sign = if amount.is_sign_negative() { "-" } else { "" };
    match currency_symbol(&code) {
        Some(symbol) => format!("{sign}{symbol}{figure}"),
        None => format!("{sign}{code}\u{a0}{figure}"),
    }
}

pub fn currency_symbol(code: &str) -> Option<&'static str> {
    Some(match code {
        "USD" => "$",
        "CNY" => "¥",
        "JPY" => "¥",
        "KRW" => "₩",
        "HKD" => "HK$",
        "TWD" => "NT$",
        "RUB" => "₽",
        "EUR" => "€",
        "GBP" => "£",
        "INR" => "₹",
        _ => return None,
    })
}

fn number_fixed(amount: f64, decimals: usize) -> String {
    let abs = amount.abs();
    let text = round_decimal(abs, decimals);
    grouped(&text)
}

fn number(amount: f64, max_decimals: usize) -> String {
    let abs = amount.abs();
    let text = if max_decimals == 0 {
        round_decimal(abs, 0)
    } else {
        let fixed = round_decimal(abs, max_decimals);
        let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
        if trimmed.is_empty() {
            "0".to_owned()
        } else {
            trimmed.to_owned()
        }
    };
    let grouped = grouped(&text);
    if amount.is_sign_negative() && amount != 0.0 {
        format!("-{grouped}")
    } else {
        grouped
    }
}

/// Rounds at decimal precision the way Foundation's format style does: from
/// the shortest decimal spelling, with ties going to the even digit.
fn round_decimal(value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return "0".into();
    }
    let text = format!("{}", value.abs());
    let (integer, fraction) = text.split_once('.').unwrap_or((text.as_str(), ""));
    let mut digits: Vec<u8> = integer.bytes().collect();
    for index in 0..decimals {
        digits.push(fraction.as_bytes().get(index).copied().unwrap_or(b'0'));
    }
    let round_up = if fraction.len() > decimals {
        let dropped: Vec<u8> = fraction.bytes().skip(decimals).collect();
        let first = dropped.first().copied().unwrap_or(b'0');
        if first > b'5' {
            true
        } else if first < b'5' {
            false
        } else if dropped.iter().skip(1).any(|digit| *digit != b'0') {
            true
        } else {
            digits.last().is_some_and(|digit| (digit - b'0') % 2 == 1)
        }
    } else {
        false
    };
    if round_up {
        let mut carry = true;
        for digit in digits.iter_mut().rev() {
            if !carry {
                break;
            }
            if *digit == b'9' {
                *digit = b'0';
            } else {
                *digit += 1;
                carry = false;
            }
        }
        if carry {
            digits.insert(0, b'1');
        }
    }
    if decimals == 0 {
        return String::from_utf8_lossy(&digits).into_owned();
    }
    let split = digits.len().saturating_sub(decimals);
    let mut out = String::new();
    if let Some(whole) = digits.get(..split) {
        out.push_str(&String::from_utf8_lossy(whole));
    } else {
        out.push('0');
    }
    out.push('.');
    if let Some(frac) = digits.get(split..) {
        out.push_str(&String::from_utf8_lossy(frac));
    } else {
        for _ in 0..decimals {
            out.push('0');
        }
    }
    out
}

fn grouped(text: &str) -> String {
    let (integer, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits: Vec<char> = integer.chars().collect();
    let mut out = String::new();
    for (index, digit) in digits.iter().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(*digit);
    }
    if !fraction.is_empty() {
        out.push('.');
        out.push_str(fraction);
    }
    out
}

fn route_token(route: UsageRoute) -> &'static str {
    match route {
        UsageRoute::Endpoint => "endpoint",
        UsageRoute::StatusLine => "statusLine",
        UsageRoute::DesktopSession => "desktopSession",
        UsageRoute::AppServer => "appServer",
        UsageRoute::KiroACP => "kiroACP",
        UsageRoute::LanguageServer => "languageServer",
        UsageRoute::WebSession => "webSession",
        UsageRoute::ArkCLI => "arkCLI",
        UsageRoute::AntigravityCLI => "antigravityCLI",
        UsageRoute::AppCache => "appCache",
        UsageRoute::ExtensionProgram => "extension",
    }
}

fn estimate_token(estimate: Estimate) -> &'static str {
    match estimate {
        Estimate::PlanPrice => "planPrice",
        Estimate::SinceTopUp => "sinceTopUp",
        Estimate::YourBudget => "yourBudget",
    }
}

fn kind_token(kind: &Kind) -> String {
    match kind {
        Kind::FiveHour => "fiveHour".into(),
        Kind::Weekly => "weekly".into(),
        Kind::Spend => "spend".into(),
        Kind::Balance => "balance".into(),
        Kind::Daily => "daily".into(),
        Kind::Messages => "messages".into(),
        Kind::Monthly => "monthly".into(),
        Kind::TopUp => "topUp".into(),
        Kind::Credits => "credits".into(),
        Kind::SharedCredits => "sharedCredits".into(),
        Kind::PlanCredits => "planCredits".into(),
        Kind::DedicatedCredits => "dedicatedCredits".into(),
        Kind::RewardCredits => "rewardCredits".into(),
        Kind::Other { seconds } => format!("other:{seconds}"),
    }
}

pub fn display_name(provider: ProviderId) -> &'static str {
    use ProviderId::*;
    match provider {
        ClaudeCode => "Claude Code",
        Codex => "Codex",
        Kiro => "Kiro",
        Antigravity => "Antigravity",
        Cursor => "Grok Build",
        OpenCodeGo => "OpenCode Go",
        KimiCode => "Kimi Code",
        OllamaCloud => "Ollama Cloud",
        Zai => "z.ai",
        GlmCoding => "Zhipu",
        Minimax => "MiniMax",
        Copilot => "GitHub Copilot",
        Grok => "Grok",
        GrokBot => "Grok Bot",
        Volcengine => "Volcengine",
        CommandCode => "Command Code",
        DeepSeek => "DeepSeek",
        Devin => "Devin",
        XiaomiMiMo => "Xiaomi Coding Plan",
        Sub2api => "sub2api",
        NewAPI => "New API",
        V2ex => "V2EX",
        Qoder => "Qoder",
        StepFun => "StepFun",
        ClinePass => "ClinePass",
        DimAgent => "DimAgent",
        AlibabaCodingPlan => "Alibaba Coding Plan",
        AlibabaTokenPlan => "Alibaba Token Plan",
        QwenCloud => "Qwen Cloud",
        Factory => "Factory",
        Gemini => "Gemini CLI",
        KiloCode => "Kilo Code",
        Augment => "Augment Code",
        JetBrainsAI => "JetBrains AI",
        T3Chat => "T3 Chat",
        Synthetic => "Synthetic",
        ElevenLabs => "ElevenLabs",
        Warp => "Warp",
        Windsurf => "Windsurf",
        Bifrost => "Bifrost",
        Chutes => "Chutes",
        LongCat => "LongCat",
        ZoomMate => "ZoomMate",
        NotionAI => "Notion AI",
        IbmBob => "IBM Bob",
        NousPortal => "Nous Portal",
        RaycastAI => "Raycast AI",
        GitKraken => "GitKraken AI",
        XKiro => "xKiro",
        Abacus => "Abacus AI",
        Moonshot => "Moonshot",
        Hyper => "Hyper",
        AtlasCloud => "Atlas Cloud",
        Poe => "Poe",
        Venice => "Venice",
        OpenAIPlatform => "OpenAI API",
        Amp => "Amp",
        Zed => "Zed",
        Sakana => "Sakana AI",
        Mistral => "Mistral",
        Codebuff => "Codebuff",
        LlmProxy => "LLM API Key Proxy",
        LiteLLM => "LiteLLM",
        Aixy => "Aixy",
        Neuralwatt => "Neuralwatt",
        ClawRouter => "ClawRouter",
        ZenMux => "ZenMux",
        V0 => "v0",
        DevPass => "DevPass",
        Perplexity => "Perplexity",
        Manus => "Manus",
        HuggingFace => "Hugging Face",
        DeepInfra => "DeepInfra",
        XaiAPI => "xAI API",
        Replicate => "Replicate",
        TypeSafe => "TypeSafe",
        VercelAIGateway => "Vercel AI Gateway",
        OpenDesign => "Open Design",
        TrustedRouter => "TrustedRouter",
        SiliconFlow => "SiliconFlow",
        Tripo => "Tripo",
        WorkBuddy => "WorkBuddy",
        Helmcode => "Helmcode",
        SiliconFlowChina => "SiliconFlow (China)",
        Meshy => "Meshy",
        Muse => "Muse",
        OmpPass => "omp pass",
        PulseExtension => "Extension",
    }
}

fn iso_seconds(at: Instant) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn age_seconds(generated_at: Instant, observed_at: Instant) -> Option<i64> {
    let whole = generated_at
        .timestamp()
        .checked_sub(observed_at.timestamp())? as f64;
    let nanos = f64::from(generated_at.timestamp_subsec_nanos())
        - f64::from(observed_at.timestamp_subsec_nanos());
    let diff = whole + nanos / 1e9;
    if !diff.is_finite() {
        return None;
    }
    let rounded = diff.round();
    if (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&rounded) {
        Some(rounded as i64)
    } else {
        None
    }
}

/// A part of a `pulse://` link, percent-encoded as Swift encodes a path.
pub fn encode_path(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        let ch = byte as char;
        let allowed = ch.is_ascii_alphanumeric()
            || matches!(
                ch,
                '-' | '.'
                    | '_'
                    | '~'
                    | '!'
                    | '$'
                    | '&'
                    | '\''
                    | '('
                    | ')'
                    | '*'
                    | '+'
                    | ','
                    | ';'
                    | '='
                    | ':'
                    | '@'
                    | '/'
            );
        if allowed {
            out.push(ch);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn finite_reading(reading: &ProviderUsage) -> bool {
    if let Some(unit) = &reading.unit_balance {
        if !unit.amount.is_finite() || unit.reserved.is_some_and(|v| !v.is_finite()) {
            return false;
        }
    }
    if let Some(credit) = &reading.credit_remaining {
        if !credit.amount.is_finite() {
            return false;
        }
    }
    if let Some(share) = &reading.product_share {
        if share.rows.iter().any(|row| !row.percent.is_finite()) {
            return false;
        }
    }
    if reading.metrics.iter().any(|metric| {
        !metric.value.is_finite() || metric.history.iter().any(|p| !p.value.is_finite())
    }) {
        return false;
    }
    reading.windows.iter().all(|window| {
        window.used_fraction.is_finite()
            && window
                .balance_denominator
                .as_ref()
                .is_none_or(|d| d.amount.is_finite())
            && window
                .next_expiry
                .as_ref()
                .is_none_or(|e| e.amount.is_finite() && e.total_amount.is_none_or(f64::is_finite))
            && window.amounts.as_ref().is_none_or(|a| {
                a.used.is_finite() && a.remaining.is_none_or(f64::is_finite) && a.limit.is_finite()
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Point, ProductRow, ProductShare, State};
    use serde_json::Value;
    use std::collections::BTreeMap;

    fn at(seconds: i64) -> Instant {
        Instant::from_timestamp(seconds, 0).unwrap()
    }

    fn generated_at() -> Instant {
        at(1_800_000_000)
    }

    #[allow(clippy::too_many_arguments)]
    fn window(
        id: &str,
        kind: Kind,
        used: f64,
        scope: Option<&str>,
        seconds: i64,
        reports_length: bool,
        estimate: Option<Estimate>,
        resets_at: Option<Instant>,
    ) -> UsageWindow {
        let mut window = UsageWindow::new(id, kind, used, seconds, resets_at);
        window.scope = scope.map(str::to_owned);
        window.reports_length = reports_length;
        window.estimate = estimate;
        window
    }

    fn reading(
        account: AccountKey,
        windows: Vec<UsageWindow>,
        observed_at: Instant,
    ) -> ProviderUsage {
        let mut reading = ProviderUsage::new(account, State::Stale, Some(observed_at));
        reading.windows = windows;
        reading.plan = Some("Max 5x".into());
        reading
    }

    fn encode_value(rail: StoredRail, readings: BTreeMap<String, ProviderUsage>) -> Value {
        let bytes = encode(&rail, &readings, generated_at()).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn assert_matches(expected: &Value, actual: &Value, path: &str) {
        match (expected, actual) {
            (Value::Object(a), Value::Object(b)) => {
                assert_eq!(a.len(), b.len(), "{path}: object size");
                for (key, value) in a {
                    let other = b
                        .get(key)
                        .unwrap_or_else(|| panic!("{path}: missing {key}"));
                    assert_matches(value, other, &format!("{path}.{key}"));
                }
            }
            (Value::Array(a), Value::Array(b)) => {
                assert_eq!(a.len(), b.len(), "{path}: array length");
                for (i, (x, y)) in a.iter().zip(b).enumerate() {
                    assert_matches(x, y, &format!("{path}[{i}]"));
                }
            }
            (Value::Number(a), Value::Number(b)) if a.is_f64() || b.is_f64() => {
                let (x, y) = (a.as_f64().unwrap(), b.as_f64().unwrap());
                assert!(
                    (x - y).abs() <= 1e-9 * x.abs().max(y.abs()),
                    "{path}: {x} != {y}"
                );
            }
            _ => assert_eq!(expected, actual, "{path}"),
        }
    }

    fn check_report_sample(text: &str) {
        let sample: Value = serde_json::from_str(text).unwrap();
        let input = &sample["input"];
        let now: Instant = input["now"].as_str().unwrap().parse().unwrap();
        let account: AccountKey = input["account"].as_str().unwrap().parse().unwrap();
        let labels = input
            .get("labels")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        let pinned_windows = input
            .get("pinnedWindows")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                    .collect()
            })
            .unwrap_or_default();
        let rail = StoredRail {
            accounts: vec![account.clone()],
            labels,
            pinned_windows,
        };
        let mut readings = BTreeMap::new();
        if let Some(report) = input.get("report") {
            let bytes = match report.get("text").and_then(Value::as_str) {
                Some(text) => text.as_bytes().to_vec(),
                None => serde_json::to_vec(&report["json"]).unwrap(),
            };
            let usage =
                crate::pulse_extension::ExtensionReport::reading(&bytes, account.clone(), now);
            readings.insert(account.id(), usage);
        }
        let actual: Value =
            serde_json::from_slice(&encode(&rail, &readings, now).unwrap()).unwrap();
        assert_matches(&sample["expected"], &actual, "expected");
    }

    // UsageReportTests.railOrderAndGaps
    #[test]
    fn rail_order_and_gaps() {
        let claude = AccountKey::primary(ProviderId::ClaudeCode);
        let codex = AccountKey::primary(ProviderId::Codex);
        let rail = StoredRail {
            accounts: vec![codex.clone(), claude.clone()],
            labels: BTreeMap::new(),
            pinned_windows: BTreeMap::new(),
        };
        let mut readings = BTreeMap::new();
        readings.insert(
            claude.id(),
            reading(
                claude.clone(),
                vec![window(
                    "w",
                    Kind::Weekly,
                    0.5,
                    None,
                    7 * 86_400,
                    true,
                    None,
                    None,
                )],
                generated_at(),
            ),
        );
        let root = encode_value(rail, readings);
        let accounts = root["accounts"].as_array().unwrap();
        assert_eq!(
            accounts
                .iter()
                .map(|row| row["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["codex", "claudeCode"]
        );
        assert!(accounts[0].get("observedAt").is_none());
        assert!(accounts[0]["windows"].as_array().unwrap().is_empty());
        assert!(accounts[0].get("headline").is_none());
    }

    // UsageReportTests.serviceUnits
    #[test]
    fn service_units() {
        let meshy = AccountKey::primary(ProviderId::Meshy);
        let tripo = AccountKey::primary(ProviderId::Tripo);
        let hyper = AccountKey::primary(ProviderId::Hyper);
        let poe = AccountKey::primary(ProviderId::Poe);
        let cases = [
            (
                meshy.clone(),
                meshy,
                Some((0.0, "credits", None)),
                "0 credits",
            ),
            (
                tripo.clone(),
                tripo,
                Some((10_000.0, "credits", Some(200.0))),
                "10,000 credits, 200 reserved",
            ),
            (hyper.clone(), hyper, Some((0.0, "HC", None)), "0 HC"),
            (
                poe.clone(),
                poe,
                Some((250.0, "points", None)),
                "250 points",
            ),
        ];
        let mut readings = BTreeMap::new();
        let mut accounts = Vec::new();
        for (account, reading_account, unit, _) in &cases {
            accounts.push(account.clone());
            let mut value =
                ProviderUsage::new(reading_account.clone(), State::Stale, Some(generated_at()));
            value.has_balance = true;
            if let Some((amount, unit, reserved)) = unit {
                value.unit_balance = Some(crate::UnitBalance {
                    amount: *amount,
                    unit: (*unit).into(),
                    reserved: *reserved,
                });
            }
            readings.insert(account.id(), value);
        }
        let root = encode_value(
            StoredRail {
                accounts,
                ..Default::default()
            },
            readings,
        );
        let rows = root["accounts"].as_array().unwrap();
        for (row, (_, _, unit, expected_text)) in rows.iter().zip(cases.iter()) {
            assert_eq!(row["creditBalance"].as_str(), Some(*expected_text));
            if let Some((amount, unit_name, reserved)) = unit {
                let value = row["unitBalance"].as_object().unwrap();
                assert_eq!(value["unit"].as_str(), Some(*unit_name));
                assert_eq!(value["amount"].as_f64(), Some(*amount));
                assert_eq!(value.get("reserved").and_then(Value::as_f64), *reserved);
                assert_eq!(value.contains_key("reserved"), reserved.is_some());
            }
        }

        // The cached balance text in another language does not replace the
        // unit balance's live formatted text.
        let mut cached_readings = BTreeMap::new();
        let mut cached_accounts = Vec::new();
        for (account, reading_account, unit, _) in &cases {
            cached_accounts.push(account.clone());
            let mut value =
                ProviderUsage::new(reading_account.clone(), State::Stale, Some(generated_at()));
            value.has_balance = true;
            value.cached_balance_text = Some("previous language".into());
            if let Some((amount, unit, reserved)) = unit {
                value.unit_balance = Some(crate::UnitBalance {
                    amount: *amount,
                    unit: (*unit).into(),
                    reserved: *reserved,
                });
            }
            cached_readings.insert(account.id(), value);
        }
        let root = encode_value(
            StoredRail {
                accounts: cached_accounts,
                ..Default::default()
            },
            cached_readings,
        );
        for (row, (_, _, _, expected_text)) in root["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .zip(cases.iter())
        {
            assert_eq!(row["creditBalance"].as_str(), Some(*expected_text));
        }

        // With the unit balance gone, the legacy cache's own text is restored
        // verbatim.
        let mut legacy_readings = BTreeMap::new();
        let mut legacy_accounts = Vec::new();
        for (account, reading_account, _, _) in &cases {
            legacy_accounts.push(account.clone());
            let mut value =
                ProviderUsage::new(reading_account.clone(), State::Stale, Some(generated_at()));
            value.has_balance = true;
            value.cached_balance_text = Some("previous language".into());
            legacy_readings.insert(account.id(), value);
        }
        let root = encode_value(
            StoredRail {
                accounts: legacy_accounts,
                ..Default::default()
            },
            legacy_readings,
        );
        for row in root["accounts"].as_array().unwrap() {
            assert_eq!(row["creditBalance"].as_str(), Some("previous language"));
        }

        // The same legacy text rule applies to a monetary balance's cached
        // display string.
        let account = AccountKey::primary(ProviderId::DeepInfra);
        let mut value = ProviderUsage::new(account.clone(), State::Stale, Some(generated_at()));
        value.has_balance = true;
        value.credit_remaining = Some(crate::CreditAmount {
            amount: 12.5,
            currency: "USD".into(),
        });
        value.cached_balance_text = Some("previous language".into());
        let mut legacy_readings = BTreeMap::new();
        legacy_readings.insert(account.id(), value);
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            legacy_readings,
        );
        assert_eq!(
            root["accounts"][0]["creditBalance"].as_str(),
            Some("previous language")
        );
    }

    struct ShellFormatting;
    impl BalanceFormatting for ShellFormatting {
        fn format_credit(&self, amount: f64, currency: &str) -> String {
            format!("{currency}:{amount:.2}")
        }

        fn format_unit_balance(
            &self,
            provider: ProviderId,
            balance: &UnitBalance,
        ) -> Option<String> {
            match provider {
                ProviderId::Meshy => Some(format!("{} 积分", number(balance.amount, 0))),
                _ => None,
            }
        }
    }

    // UsageReportTests.serviceUnits with an injected shell formatter
    #[test]
    fn injectable_balance_formatting() {
        let meshy = AccountKey::primary(ProviderId::Meshy);
        let deep_infra = AccountKey::primary(ProviderId::DeepInfra);
        let legacy = AccountKey::primary(ProviderId::Tripo);
        let mut unit = ProviderUsage::new(meshy.clone(), State::Live, Some(generated_at()));
        unit.has_balance = true;
        unit.unit_balance = Some(crate::UnitBalance {
            amount: 50.0,
            unit: "credits".into(),
            reserved: None,
        });
        let mut money = ProviderUsage::new(deep_infra.clone(), State::Live, Some(generated_at()));
        money.has_balance = true;
        // A cache marker without display text must not hide a numeric balance.
        money.cached_balance_text = Some(String::new());
        money.credit_remaining = Some(crate::CreditAmount {
            amount: 12.5,
            currency: "USD".into(),
        });
        let mut old = ProviderUsage::new(legacy.clone(), State::Stale, Some(generated_at()));
        old.has_balance = true;
        old.cached_balance_text = Some("previous language".into());
        let rail = StoredRail {
            accounts: vec![meshy.clone(), deep_infra.clone(), legacy.clone()],
            ..Default::default()
        };
        let mut readings = BTreeMap::new();
        readings.insert(meshy.id(), unit);
        readings.insert(deep_infra.id(), money);
        readings.insert(legacy.id(), old);

        let default: Value =
            serde_json::from_slice(&encode(&rail, &readings, generated_at()).unwrap()).unwrap();
        assert_eq!(
            default["accounts"][0]["creditBalance"].as_str(),
            Some("50 credits")
        );
        assert_eq!(
            default["accounts"][1]["creditBalance"].as_str(),
            Some("$12.50")
        );
        assert_eq!(
            default["accounts"][2]["creditBalance"].as_str(),
            Some("previous language")
        );

        let shell: Value = serde_json::from_slice(
            &encode_with(&rail, &readings, generated_at(), &ShellFormatting).unwrap(),
        )
        .unwrap();
        assert_eq!(
            shell["accounts"][0]["creditBalance"].as_str(),
            Some("50 积分")
        );
        assert_eq!(
            shell["accounts"][1]["creditBalance"].as_str(),
            Some("USD:12.50")
        );
        assert_eq!(
            shell["accounts"][2]["creditBalance"].as_str(),
            Some("previous language")
        );
    }

    // UsageReportTests.percentagesFollowTheDisplayRule
    #[test]
    fn percentages_follow_the_display_rule() {
        let account = AccountKey::primary(ProviderId::Cursor);
        let mut readings = BTreeMap::new();
        readings.insert(
            account.id(),
            reading(
                account.clone(),
                vec![
                    window(
                        "tiny",
                        Kind::Weekly,
                        0.0003,
                        None,
                        7 * 86_400,
                        true,
                        None,
                        None,
                    ),
                    window(
                        "nearly",
                        Kind::Weekly,
                        0.996,
                        None,
                        7 * 86_400,
                        true,
                        None,
                        None,
                    ),
                ],
                generated_at(),
            ),
        );
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            readings,
        );
        let windows = root["accounts"][0]["windows"].as_array().unwrap();
        assert_eq!(windows[0]["usedPercent"].as_i64(), Some(1));
        assert_eq!(windows[1]["usedPercent"].as_i64(), Some(99));
        assert_eq!(windows[0]["usedFraction"].as_f64(), Some(0.0003));
    }

    // UsageReportTests.headlineFollowsThePin
    #[test]
    fn headline_follows_the_pin() {
        let account = AccountKey::primary(ProviderId::Codex);
        let mut readings = BTreeMap::new();
        readings.insert(
            account.id(),
            reading(
                account.clone(),
                vec![
                    window(
                        "small",
                        Kind::Weekly,
                        0.2,
                        None,
                        7 * 86_400,
                        true,
                        None,
                        None,
                    ),
                    window("big", Kind::Weekly, 0.8, None, 7 * 86_400, true, None, None),
                ],
                generated_at(),
            ),
        );
        let default_root = encode_value(
            StoredRail {
                accounts: vec![account.clone()],
                ..Default::default()
            },
            readings.clone(),
        );
        assert_eq!(
            default_root["accounts"][0]["headline"]["windowId"].as_str(),
            Some("big")
        );
        assert_eq!(
            default_root["accounts"][0]["headline"]["usedPercent"].as_i64(),
            Some(80)
        );
        let mut pinned_windows = BTreeMap::new();
        pinned_windows.insert(account.id(), "small".to_owned());
        let pinned_root = encode_value(
            StoredRail {
                accounts: vec![account],
                labels: BTreeMap::new(),
                pinned_windows,
            },
            readings,
        );
        assert_eq!(
            pinned_root["accounts"][0]["headline"]["windowId"].as_str(),
            Some("small")
        );
    }

    // UsageReportTests.kindTokens
    #[test]
    fn kind_tokens_test() {
        let account = AccountKey::primary(ProviderId::OpenCodeGo);
        let mut readings = BTreeMap::new();
        readings.insert(
            account.id(),
            reading(
                account.clone(),
                vec![
                    window("a", Kind::FiveHour, 0.1, None, 18_000, true, None, None),
                    window("b", Kind::Weekly, 0.1, None, 604_800, true, None, None),
                    window("c", Kind::Spend, 0.1, None, 86_400, true, None, None),
                    window("d", Kind::Monthly, 0.1, None, 2_592_000, true, None, None),
                    window(
                        "e",
                        Kind::Other { seconds: 10_800 },
                        0.1,
                        None,
                        10_800,
                        true,
                        None,
                        None,
                    ),
                ],
                generated_at(),
            ),
        );
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            readings,
        );
        let kinds: Vec<_> = root["accounts"][0]["windows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|window| window["kind"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            ["fiveHour", "weekly", "spend", "monthly", "other:10800"]
        );
    }

    #[test]
    fn all_kind_tokens() {
        let account = AccountKey::primary(ProviderId::Cursor);
        let kinds = [
            Kind::FiveHour,
            Kind::Weekly,
            Kind::Spend,
            Kind::Balance,
            Kind::Daily,
            Kind::Messages,
            Kind::Monthly,
            Kind::TopUp,
            Kind::Credits,
            Kind::SharedCredits,
            Kind::PlanCredits,
            Kind::DedicatedCredits,
            Kind::RewardCredits,
            Kind::Other { seconds: 42 },
        ];
        let windows = kinds
            .iter()
            .enumerate()
            .map(|(index, kind)| {
                window(
                    &format!("w{index}"),
                    *kind,
                    0.1,
                    None,
                    86_400,
                    true,
                    None,
                    None,
                )
            })
            .collect();
        let mut readings = BTreeMap::new();
        readings.insert(
            account.id(),
            reading(account.clone(), windows, generated_at()),
        );
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            readings,
        );
        let tokens: Vec<_> = root["accounts"][0]["windows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|window| window["kind"].as_str().unwrap())
            .collect();
        assert_eq!(
            tokens,
            [
                "fiveHour",
                "weekly",
                "spend",
                "balance",
                "daily",
                "messages",
                "monthly",
                "topUp",
                "credits",
                "sharedCredits",
                "planCredits",
                "dedicatedCredits",
                "rewardCredits",
                "other:42"
            ]
        );
    }

    // UsageReportTests.nothingLocalizedLeaks
    #[test]
    fn nothing_localized_leaks() {
        let account = AccountKey::primary(ProviderId::ClaudeCode);
        let mut readings = BTreeMap::new();
        readings.insert(
            account.id(),
            reading(
                account.clone(),
                vec![window(
                    "w",
                    Kind::Weekly,
                    0.5,
                    Some("Opus"),
                    7 * 86_400,
                    true,
                    None,
                    None,
                )],
                generated_at(),
            ),
        );
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            readings,
        );
        let window = &root["accounts"][0]["windows"][0];
        assert!(window.get("name").is_none());
        assert_eq!(window["scope"].as_str(), Some("Opus"));
    }

    // UsageReportTests.ageIsReported
    #[test]
    fn age_is_reported() {
        let account = AccountKey::primary(ProviderId::Codex);
        let mut readings = BTreeMap::new();
        readings.insert(
            account.id(),
            reading(
                account.clone(),
                vec![window(
                    "w",
                    Kind::Weekly,
                    0.5,
                    None,
                    7 * 86_400,
                    true,
                    None,
                    None,
                )],
                generated_at() - chrono::TimeDelta::seconds(900),
            ),
        );
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            readings,
        );
        let entry = &root["accounts"][0];
        assert_eq!(entry["ageSeconds"].as_i64(), Some(900));
        assert_eq!(entry["observedAt"].as_str(), Some("2027-01-15T07:45:00Z"));
        assert_eq!(root["generatedAt"].as_str(), Some("2027-01-15T08:00:00Z"));
    }

    // UsageReportTests.sortKeysAreFlagged
    #[test]
    fn sort_keys_are_flagged() {
        let account = AccountKey::primary(ProviderId::KimiCode);
        let mut readings = BTreeMap::new();
        readings.insert(
            account.id(),
            reading(
                account.clone(),
                vec![window(
                    "rolling",
                    Kind::Weekly,
                    0.3,
                    None,
                    7 * 86_400,
                    false,
                    None,
                    None,
                )],
                generated_at(),
            ),
        );
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            readings,
        );
        assert_eq!(
            root["accounts"][0]["windows"][0]["reportsLength"].as_bool(),
            Some(false)
        );
    }

    // UsageReportTests.inferredDenominatorsAreFlagged
    #[test]
    fn inferred_denominators_are_flagged() {
        let account = AccountKey::primary(ProviderId::CommandCode);
        let mut readings = BTreeMap::new();
        readings.insert(
            account.id(),
            reading(
                account.clone(),
                vec![
                    window(
                        "five-hour",
                        Kind::FiveHour,
                        0.25,
                        None,
                        5 * 3_600,
                        true,
                        None,
                        None,
                    ),
                    window(
                        "monthly",
                        Kind::Monthly,
                        0.58,
                        None,
                        30 * 86_400,
                        true,
                        Some(Estimate::PlanPrice),
                        None,
                    ),
                ],
                generated_at(),
            ),
        );
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            readings,
        );
        let windows = root["accounts"][0]["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 2);
        assert!(
            windows
                .iter()
                .all(|window| window.get("estimated").is_some())
        );
        let five = windows
            .iter()
            .find(|w| w["id"].as_str() == Some("five-hour"))
            .unwrap();
        let monthly = windows
            .iter()
            .find(|w| w["id"].as_str() == Some("monthly"))
            .unwrap();
        assert_eq!(five["estimated"].as_bool(), Some(false));
        assert_eq!(monthly["estimated"].as_bool(), Some(true));
        assert_eq!(monthly["estimatedFrom"].as_str(), Some("planPrice"));
        assert!(five.get("estimatedFrom").is_none());
        assert!(windows.iter().all(|window| window.get("scope").is_none()));
    }

    // UsageReportTests.extensionAccount
    #[test]
    fn extension_account() {
        let account = AccountKey {
            provider: ProviderId::PulseExtension,
            slot: "acme".into(),
        };
        let mut limit = window(
            "extension.month",
            Kind::Other { seconds: 0 },
            0.4,
            None,
            0,
            false,
            None,
            None,
        );
        limit.label = Some("Monthly requests".into());
        let mut value = reading(account.clone(), vec![limit], generated_at());
        value.origin = Some(UsageRoute::ExtensionProgram);
        let mut labels = BTreeMap::new();
        labels.insert(account.id(), "Acme Quota".to_owned());
        let mut readings = BTreeMap::new();
        readings.insert(account.id(), value);
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                labels,
                pinned_windows: BTreeMap::new(),
            },
            readings,
        );
        let entry = &root["accounts"][0];
        assert_eq!(entry["id"].as_str(), Some("extension#acme"));
        assert_eq!(entry["provider"].as_str(), Some("extension"));
        assert_eq!(entry["label"].as_str(), Some("Acme Quota"));
        assert_eq!(entry["source"].as_str(), Some("extension"));
        assert_eq!(
            entry["settingsURL"].as_str(),
            Some("pulse://account/extension%23acme")
        );
        assert_eq!(
            entry["windows"][0]["label"].as_str(),
            Some("Monthly requests")
        );
        assert_eq!(entry["windows"][0]["reportsLength"].as_bool(), Some(false));
        assert!(entry.get("metrics").is_none());
    }

    // UsageReportTests.extensionMetrics
    #[test]
    fn extension_metrics() {
        let account = AccountKey {
            provider: ProviderId::PulseExtension,
            slot: "relay".into(),
        };
        let mut value = reading(account.clone(), Vec::new(), generated_at());
        value.metrics = vec![
            UsageMetric {
                id: "ttft".into(),
                label: "首字时间".into(),
                value: 320.25,
                unit: Some("ms".into()),
                history: vec![
                    Point {
                        at: generated_at() - chrono::TimeDelta::seconds(3600),
                        value: 410.0,
                    },
                    Point {
                        at: generated_at(),
                        value: 320.25,
                    },
                ],
            },
            UsageMetric {
                id: "1".into(),
                label: "Output rate".into(),
                value: 87.4,
                unit: None,
                history: Vec::new(),
            },
        ];
        let mut readings = BTreeMap::new();
        readings.insert(account.id(), value);
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            readings,
        );
        let metrics = root["accounts"][0]["metrics"].as_array().unwrap();
        assert_eq!(
            metrics
                .iter()
                .map(|m| m["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["ttft", "1"]
        );
        assert_eq!(metrics[0]["label"].as_str(), Some("首字时间"));
        assert_eq!(metrics[0]["value"].as_f64(), Some(320.25));
        assert_eq!(metrics[0]["unit"].as_str(), Some("ms"));
        let history = metrics[0]["history"].as_array().unwrap();
        assert_eq!(
            history
                .iter()
                .map(|p| p["v"].as_f64().unwrap())
                .collect::<Vec<_>>(),
            [410.0, 320.25]
        );
        assert!(history.iter().all(|p| p["t"].is_string()));
        assert!(metrics[1].get("unit").is_none());
        assert!(metrics[1].get("history").is_none());
    }

    // UsageReportTests.addedAccountsCarryTheirLabel
    #[test]
    fn added_accounts_carry_their_label() {
        let extra = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "work".into(),
        };
        let mut labels = BTreeMap::new();
        labels.insert(extra.id(), "Work".to_owned());
        let root = encode_value(
            StoredRail {
                accounts: vec![extra.clone()],
                labels,
                pinned_windows: BTreeMap::new(),
            },
            BTreeMap::new(),
        );
        let entry = &root["accounts"][0];
        assert_eq!(entry["id"].as_str(), Some("claudeCode#work"));
        assert_eq!(entry["label"].as_str(), Some("Work"));
        assert_eq!(entry["name"].as_str(), Some("Claude Code"));
        assert_eq!(entry["provider"].as_str(), Some("claudeCode"));
        assert_eq!(
            entry["settingsURL"].as_str(),
            Some("pulse://account/claudeCode%23work")
        );
        assert!(entry.get("source").is_none());
    }

    // UsageReportTests.actualSource
    #[test]
    fn actual_source() {
        let account = AccountKey::primary(ProviderId::ClaudeCode);
        let mut value = reading(
            account.clone(),
            vec![window(
                "w",
                Kind::Weekly,
                0.5,
                None,
                7 * 86_400,
                true,
                None,
                None,
            )],
            generated_at(),
        );
        value.origin = Some(UsageRoute::DesktopSession);
        let mut readings = BTreeMap::new();
        readings.insert(account.id(), value);
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            readings,
        );
        let entry = &root["accounts"][0];
        assert_eq!(entry["source"].as_str(), Some("desktopSession"));
        assert_eq!(
            entry["settingsURL"].as_str(),
            Some("pulse://account/claudeCode")
        );
    }

    // UsageReportTests example samples exported by ParityExport.samples
    #[test]
    fn report_samples() {
        for text in [
            include_str!("../../../parity/samples/engine-04/report-extension-limits.json"),
            include_str!("../../../parity/samples/engine-04/report-extension-pinned.json"),
            include_str!("../../../parity/samples/engine-04/report-extension-balance.json"),
            include_str!("../../../parity/samples/engine-04/report-extension-balance-metrics.json"),
            include_str!("../../../parity/samples/engine-04/report-extension-error.json"),
            include_str!("../../../parity/samples/engine-04/report-extension-unreadable.json"),
            include_str!("../../../parity/samples/engine-04/report-missing-reading.json"),
            include_str!("../../../parity/samples/engine-04/report-added-account.json"),
        ] {
            check_report_sample(text);
        }
    }

    #[test]
    fn product_share_and_pinned_extension_window() {
        let mut product = ProductShare::new(
            vec![ProductRow {
                name: "Opus".into(),
                percent: 60.0,
            }],
            Some(generated_at()),
        )
        .unwrap();
        product.as_of = Some(generated_at());
        let mut window = window(
            "w",
            Kind::Weekly,
            0.25,
            None,
            7 * 86_400,
            true,
            None,
            Some(generated_at()),
        );
        window.next_expiry = Some(crate::Expiry {
            amount: 10.0,
            at: generated_at(),
            covers_remainder: Some(true),
            lots: None,
            total_amount: None,
        });
        let account = AccountKey::primary(ProviderId::ClaudeCode);
        let mut value = reading(account.clone(), vec![window], generated_at());
        value.product_share = Some(product);
        let mut readings = BTreeMap::new();
        readings.insert(account.id(), value);
        let root = encode_value(
            StoredRail {
                accounts: vec![account],
                ..Default::default()
            },
            readings,
        );
        assert_eq!(
            root["accounts"][0]["windows"][0]["expiringAmount"].as_f64(),
            Some(10.0)
        );
        assert_eq!(
            root["accounts"][0]["windows"][0]["expiresAt"].as_str(),
            Some("2027-01-15T08:00:00Z")
        );
        assert_eq!(
            root["accounts"][0]["headline"]["resetsAt"].as_str(),
            Some("2027-01-15T08:00:00Z")
        );
    }

    #[test]
    fn currency_formatting() {
        assert_eq!(format_reported(16.33538288, "usd"), "$16.34");
        assert_eq!(format_reported(-2.0, "CNY"), "-¥2.00");
        assert_eq!(format_reported(1234.5, "JPY"), "¥1,234");
        assert_eq!(format_reported(1500.0, "KRW"), "₩1,500");
        assert_eq!(format_reported(12.5, "HKD"), "HK$12.50");
        assert_eq!(format_reported(12.5, "TWD"), "NT$12.50");
        assert_eq!(format_reported(12.345, "ABC"), "ABC\u{a0}12.34");
        assert_eq!(format_reported(1.005, "USD"), "$1.00");
    }
}
