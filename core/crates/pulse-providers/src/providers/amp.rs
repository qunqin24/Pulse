use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use serde::Deserialize;
use std::collections::HashSet;

pub struct Amp;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Amp,
    display_name: "Amp",
    billing: Billing::Subscription,
    icon_resource: "amp",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "amp",
    discovery_paths: &[".local/share/amp", ".config/amp"],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://ampcode.com/api/internal?userDisplayBalanceInfo";
const REQUEST_BODY: &[u8] = br#"{"method":"userDisplayBalanceInfo","params":{}}"#;

fn unavailable(account: AccountKey, reason: Unavailability) -> ProviderUsage {
    ProviderUsage::unavailable(account, reason)
}

fn is_space(c: char) -> bool {
    c.is_whitespace()
}

fn is_swift_whitespace(c: char) -> bool {
    c.is_whitespace()
        && !matches!(
            c,
            '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
}

fn trim_whitespace(text: &str) -> &str {
    text.trim_matches(is_swift_whitespace)
}

fn capture(chars: &[char]) -> String {
    let raw: String = chars.iter().collect();
    trim_whitespace(&raw).to_owned()
}

fn starts_ci(chars: &[char], pos: usize, literal: &str) -> bool {
    let mut at = pos;
    for expected in literal.chars() {
        let Some(actual) = chars.get(at) else {
            return false;
        };
        if !actual.eq_ignore_ascii_case(&expected) {
            return false;
        }
        at += 1;
    }
    true
}

fn skip_spaces(chars: &[char], mut pos: usize) -> usize {
    while chars.get(pos).copied().is_some_and(is_space) {
        pos += 1;
    }
    pos
}

fn require_spaces(chars: &[char], pos: usize) -> Option<usize> {
    let next = skip_spaces(chars, pos);
    (next > pos).then_some(next)
}

fn scan_number(chars: &[char], pos: usize) -> Option<(String, usize)> {
    if !chars.get(pos).is_some_and(char::is_ascii_digit) {
        return None;
    }
    let start = pos;
    let mut at = pos + 1;
    while chars
        .get(at)
        .is_some_and(|c| c.is_ascii_digit() || *c == ',')
    {
        at += 1;
    }
    if chars.get(at) == Some(&'.') && chars.get(at + 1).is_some_and(char::is_ascii_digit) {
        at += 2;
        while chars.get(at).is_some_and(char::is_ascii_digit) {
            at += 1;
        }
    }
    Some((chars.get(start..at)?.iter().collect(), at))
}

fn amount(text: &str) -> Option<f64> {
    let cleaned = text.replace(',', "");
    cleaned.parse::<f64>().ok()
}

fn used_fraction(remaining: Option<f64>, limit: Option<f64>) -> Option<f64> {
    let remaining = remaining?;
    let limit = limit?;
    if !remaining.is_finite() || !limit.is_finite() || remaining < 0.0 || limit <= 0.0 {
        return None;
    }
    Some(((limit - remaining).max(0.0)) / limit)
}

fn monthly(id: &str, scope: Option<&str>, used: f64, resets_at: Option<Instant>) -> UsageWindow {
    let mut window = UsageWindow::new(id, Kind::Monthly, used, 30 * 86_400, resets_at);
    window.scope = scope.map(str::to_owned);
    window.reports_length = false;
    window.is_exhausted = used >= 1.0;
    window
}

fn free_dollars(line: &str) -> Option<UsageWindow> {
    let chars: Vec<char> = line.chars().collect();
    let pos = skip_spaces(&chars, 0);
    if !starts_ci(&chars, pos, "Amp Free:") {
        return None;
    }
    let mut at = skip_spaces(&chars, pos + 9);
    if chars.get(at) == Some(&'$') {
        at += 1;
    }
    let (remaining_text, next) = scan_number(&chars, at)?;
    at = skip_spaces(&chars, next);
    if chars.get(at) != Some(&'/') {
        return None;
    }
    at = skip_spaces(&chars, at + 1);
    if chars.get(at) == Some(&'$') {
        at += 1;
    }
    let (limit_text, next) = scan_number(&chars, at)?;
    at = require_spaces(&chars, next)?;
    if !starts_ci(&chars, at, "remaining") {
        return None;
    }
    let used = used_fraction(
        amount(trim_whitespace(&remaining_text)),
        amount(trim_whitespace(&limit_text)),
    )?;
    let mut window = UsageWindow::new("amp.free", Kind::Credits, used, 86_400, None);
    window.scope = Some("Amp Free".into());
    window.reports_length = false;
    window.is_exhausted = used >= 1.0;
    Some(window)
}

fn free_percent(line: &str) -> Option<UsageWindow> {
    let chars: Vec<char> = line.chars().collect();
    let pos = skip_spaces(&chars, 0);
    if !starts_ci(&chars, pos, "Amp Free:") {
        return None;
    }
    let mut at = skip_spaces(&chars, pos + 9);
    let (remaining_text, next) = scan_number(&chars, at)?;
    at = skip_spaces(&chars, next);
    if chars.get(at) != Some(&'%') {
        return None;
    }
    at = require_spaces(&chars, at + 1)?;
    if !starts_ci(&chars, at, "remaining") {
        return None;
    }
    at += "remaining".len();
    let mut today = false;
    let after_today = require_spaces(&chars, at).filter(|next| starts_ci(&chars, *next, "today"));
    if let Some(end) = after_today {
        today = true;
        at = end + "today".len();
    }
    let mut resets_daily = false;
    let after_reset = skip_spaces(&chars, at);
    if starts_ci(&chars, after_reset, "(resets daily)") {
        resets_daily = true;
    }
    let remaining = amount(trim_whitespace(&remaining_text))?;
    if remaining < 0.0 {
        return None;
    }
    let used = (100.0 - remaining.min(100.0)).max(0.0) / 100.0;
    let mut window = UsageWindow::new("amp.free", Kind::Daily, used, 86_400, None);
    window.scope = Some("Amp Free".into());
    window.reports_length = today || resets_daily;
    window.is_exhausted = used >= 1.0;
    Some(window)
}

fn period_end(text: &str) -> Option<Instant> {
    let chars: Vec<char> = text.chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    for start in 0..chars.len() {
        if start > 0 && chars.get(start - 1).copied().is_some_and(is_word) {
            continue;
        }
        if !starts_ci(&chars, start, "period") {
            continue;
        }
        let mut at = start + "period".len();
        let Some(next) = require_spaces(&chars, at) else {
            continue;
        };
        at = next;
        let date_at = |mut pos: usize| -> Option<(String, usize)> {
            for _ in 0..4 {
                if !chars.get(pos).is_some_and(char::is_ascii_digit) {
                    return None;
                }
                pos += 1;
            }
            if chars.get(pos) != Some(&'-') {
                return None;
            }
            pos += 1;
            for _ in 0..2 {
                if !chars.get(pos).is_some_and(char::is_ascii_digit) {
                    return None;
                }
                pos += 1;
            }
            if chars.get(pos) != Some(&'-') {
                return None;
            }
            pos += 1;
            for _ in 0..2 {
                if !chars.get(pos).is_some_and(char::is_ascii_digit) {
                    return None;
                }
                pos += 1;
            }
            Some((chars.get(pos.checked_sub(10)?..pos)?.iter().collect(), pos))
        };
        let Some((start_text, next)) = date_at(at) else {
            continue;
        };
        at = require_spaces(&chars, next).unwrap_or(usize::MAX);
        if at == usize::MAX || !starts_ci(&chars, at, "to") {
            continue;
        }
        at += 2;
        let Some(next) = require_spaces(&chars, at) else {
            continue;
        };
        at = next;
        let Some((end_text, next)) = date_at(at) else {
            continue;
        };
        if chars.get(next).copied().is_some_and(is_word) {
            continue;
        }
        let Ok(start_date) = NaiveDate::parse_from_str(&start_text, "%Y-%m-%d") else {
            return None;
        };
        let Ok(end_date) = NaiveDate::parse_from_str(&end_text, "%Y-%m-%d") else {
            return None;
        };
        if end_date.format("%Y-%m-%d").to_string() != end_text || end_date <= start_date {
            return None;
        }
        let midnight = end_date.and_hms_opt(0, 0, 0)?;
        return Some(DateTime::from_naive_utc_and_offset(midnight, Utc));
    }
    None
}

fn orb_usage(rest: &str) -> Option<(String, String)> {
    let chars: Vec<char> = rest.chars().collect();
    let parse_at = |start: usize| -> Option<(String, String)> {
        let mut at = require_spaces(&chars, start + "orb usage".len())?;
        let (used_text, next) = scan_number(&chars, at)?;
        at = next;
        if !starts_ci(&chars, at, "h") {
            return None;
        }
        at += 1;
        at = require_spaces(&chars, at)?;
        if !starts_ci(&chars, at, "of") {
            return None;
        }
        at += 2;
        at = require_spaces(&chars, at)?;
        let (limit_text, next) = scan_number(&chars, at)?;
        at = next;
        if !starts_ci(&chars, at, "h") {
            return None;
        }
        at += 1;
        at = require_spaces(&chars, at)?;
        if !starts_ci(&chars, at, "a1.small orb hours remaining") {
            return None;
        }
        at += "a1.small orb hours remaining".len();
        if chars
            .get(at)
            .copied()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
        {
            return None;
        }
        Some((
            trim_whitespace(&used_text).to_owned(),
            trim_whitespace(&limit_text).to_owned(),
        ))
    };
    for start in 0..chars.len() {
        if start > 0
            && chars
                .get(start - 1)
                .copied()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        {
            continue;
        }
        if !starts_ci(&chars, start, "orb usage") {
            continue;
        }
        if let Some(found) = parse_at(start) {
            return Some(found);
        }
    }
    None
}

fn tier(line: &str) -> Option<(String, Vec<UsageWindow>)> {
    let chars: Vec<char> = line.chars().collect();
    let pos = skip_spaces(&chars, 0);
    if !starts_ci(&chars, pos, "Amp") {
        return None;
    }
    let plan_start = require_spaces(&chars, pos + "Amp".len())?;
    for split in (plan_start + 1)..chars.len() {
        if !chars.get(split).copied().is_some_and(is_space) {
            continue;
        }
        let Some(mut at) = require_spaces(&chars, split) else {
            continue;
        };
        if !starts_ci(&chars, at, "Tier:") {
            continue;
        }
        at += "Tier:".len();
        at = skip_spaces(&chars, at);
        if !starts_ci(&chars, at, "agent usage") {
            continue;
        }
        let Some(next) = require_spaces(&chars, at + "agent usage".len()) else {
            continue;
        };
        at = next;
        if chars.get(at) != Some(&'$') {
            continue;
        }
        at += 1;
        let Some((remaining_text, next)) = scan_number(&chars, at) else {
            continue;
        };
        at = next;
        let Some(next) = require_spaces(&chars, at) else {
            continue;
        };
        if !starts_ci(&chars, next, "of") {
            continue;
        }
        at = next + 2;
        let Some(next) = require_spaces(&chars, at) else {
            continue;
        };
        at = next;
        if chars.get(at) != Some(&'$') {
            continue;
        }
        at += 1;
        let Some((limit_text, next)) = scan_number(&chars, at) else {
            continue;
        };
        at = next;
        let Some(next) = require_spaces(&chars, at) else {
            continue;
        };
        if !starts_ci(&chars, next, "remaining") {
            continue;
        }
        at = next + "remaining".len();
        if chars
            .get(at)
            .copied()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
        {
            continue;
        }
        let plan = capture(chars.get(plan_start..split)?);
        let rest = capture(chars.get(at..).unwrap_or(&[]));
        let resets_at = period_end(&rest);
        let mut windows = vec![];
        if let Some(used) = used_fraction(amount(&remaining_text), amount(&limit_text)) {
            windows.push(monthly("amp.agent", None, used, resets_at));
        }
        if let Some((orb_used, orb_limit)) = orb_usage(&rest) {
            if let Some(used) = used_fraction(amount(&orb_used), amount(&orb_limit)) {
                windows.push(monthly("amp.orb", Some("Orb"), used, resets_at));
            }
        }
        return Some((plan, windows));
    }
    None
}

fn parse_subscription_tail(chars: &[char], start: usize) -> Option<(String, String)> {
    if chars.get(start) != Some(&':') {
        return None;
    }
    let mut at = skip_spaces(chars, start + 1);
    let (other_text, next) = scan_number(chars, at)?;
    at = skip_spaces(chars, next);
    if chars.get(at) != Some(&'%') {
        return None;
    }
    at = require_spaces(chars, at + 1)?;
    if !starts_ci(chars, at, "other usage and") {
        return None;
    }
    at = require_spaces(chars, at + "other usage and".len())?;
    let (orb_text, next) = scan_number(chars, at)?;
    at = skip_spaces(chars, next);
    if chars.get(at) != Some(&'%') {
        return None;
    }
    at = require_spaces(chars, at + 1)?;
    if !starts_ci(chars, at, "orb usage remaining") {
        return None;
    }
    Some((
        trim_whitespace(&other_text).to_owned(),
        trim_whitespace(&orb_text).to_owned(),
    ))
}

fn subscription(line: &str) -> Option<(String, Vec<UsageWindow>)> {
    let chars: Vec<char> = line.chars().collect();
    let pos = skip_spaces(&chars, 0);
    let mut parsed: Option<(String, String, String)> = None;
    if starts_ci(&chars, pos, "Amp") {
        if let Some(plan_start) = require_spaces(&chars, pos + "Amp".len()) {
            for split in (plan_start + 1)..chars.len() {
                if !chars.get(split).copied().is_some_and(is_space) {
                    continue;
                }
                let Some(mut at) = require_spaces(&chars, split) else {
                    continue;
                };
                if !starts_ci(&chars, at, "Subscription") {
                    continue;
                }
                at += "Subscription".len();
                if let Some((other, orb)) = parse_subscription_tail(&chars, at) {
                    parsed = Some((capture(chars.get(plan_start..split)?), other, orb));
                    break;
                }
            }
        }
    }
    if parsed.is_none() && starts_ci(&chars, pos, "Subscription") {
        if let Some(plan_start) = require_spaces(&chars, pos + "Subscription".len()) {
            for split in (plan_start + 1)..chars.len() {
                if chars.get(split) != Some(&':') {
                    continue;
                }
                if let Some((other, orb)) = parse_subscription_tail(&chars, split) {
                    parsed = Some((capture(chars.get(plan_start..split)?), other, orb));
                    break;
                }
            }
        }
    }
    let (plan, other, orb) = parsed?;
    let mut windows = vec![];
    for (id, scope, text) in [("amp.agent", None, other), ("amp.orb", Some("Orb"), orb)] {
        if let Some(remaining) = amount(&text) {
            if remaining >= 0.0 {
                let used = (100.0 - remaining.min(100.0)).max(0.0) / 100.0;
                windows.push(monthly(id, scope, used, None));
            }
        }
    }
    Some((plan, windows))
}

fn individual_credits(line: &str) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let pos = skip_spaces(&chars, 0);
    if !starts_ci(&chars, pos, "Individual credits:") {
        return None;
    }
    let mut at = skip_spaces(&chars, pos + "Individual credits:".len());
    if chars.get(at) == Some(&'$') {
        at += 1;
    }
    let (text, next) = scan_number(&chars, at)?;
    at = require_spaces(&chars, next)?;
    if !starts_ci(&chars, at, "remaining") {
        return None;
    }
    Some(text)
}

fn clean(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while let Some(current) = chars.get(i).copied() {
        if current == '\u{1B}' && chars.get(i + 1) == Some(&'[') {
            let mut j = i + 2;
            while chars
                .get(j)
                .copied()
                .is_some_and(|c| c.is_ascii_digit() || c == ';')
            {
                j += 1;
            }
            if chars
                .get(j)
                .copied()
                .is_some_and(|c| c.is_ascii_alphabetic())
            {
                i = j + 1;
                continue;
            }
        }
        out.push(current);
        i += 1;
    }
    out.replace("**", "")
}

fn is_newline(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

fn lines(text: &str) -> Vec<String> {
    let mut lines = vec![];
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
        } else if is_newline(c) {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn looks_signed_out(text: &str) -> bool {
    let lower = text.to_lowercase();
    !lower.contains("signed in as")
        && (lower.contains("sign in") || lower.contains("log in") || lower.contains("login"))
}

fn reading_text(text: &str, account: AccountKey, now: Instant) -> ProviderUsage {
    let lines = lines(&clean(text));
    let mut windows: Vec<UsageWindow> = vec![];
    let mut plan: Option<String> = None;
    let mut credits: Option<f64> = None;

    let free = lines
        .iter()
        .find_map(|line| free_dollars(line))
        .or_else(|| lines.iter().find_map(|line| free_percent(line)));
    if let Some(window) = free {
        windows.push(window);
    }
    for line in &lines {
        if let Some((tier_plan, tier_windows)) = tier(line) {
            if plan.is_none() {
                plan = Some(tier_plan);
            }
            windows.extend(tier_windows);
        } else if let Some((legacy_plan, legacy_windows)) = subscription(line) {
            if plan.is_none() {
                plan = Some(legacy_plan);
            }
            windows.extend(legacy_windows);
        } else if credits.is_none() {
            if let Some(text) = individual_credits(line) {
                credits = amount(trim_whitespace(&text)).filter(|value| *value >= 0.0);
            }
        }
    }

    if windows.is_empty() && credits.is_none() {
        let reason = if looks_signed_out(text) {
            Unavailability::ApiKeyRefused
        } else {
            Unavailability::UnreadableReply
        };
        return unavailable(account, reason);
    }
    let mut seen: HashSet<String> = HashSet::new();
    windows.retain(|window| seen.insert(window.id.clone()));
    windows.sort_by_key(|window| window.window_seconds);
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    if let Some(amount) = credits {
        usage.credit_remaining = Some(CreditAmount {
            amount,
            currency: "USD".into(),
        });
        usage.has_balance = true;
    }
    usage
}

#[derive(Deserialize)]
struct Reply {
    ok: Option<bool>,
    result: Option<ResultBody>,
    error: Option<Failure>,
}

#[derive(Deserialize)]
struct ResultBody {
    #[serde(rename = "displayText")]
    display_text: Option<String>,
}

#[derive(Deserialize)]
struct Failure {
    code: Option<String>,
}

fn reading(body: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    let Ok(reply) = serde_json::from_slice::<Reply>(body) else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    if reply.ok == Some(false) {
        let reason = if reply.error.as_ref().and_then(|error| error.code.as_deref())
            == Some("auth-required")
        {
            Unavailability::ApiKeyRefused
        } else {
            Unavailability::ServerError
        };
        return unavailable(account, reason);
    }
    if reply.ok != Some(true) {
        return unavailable(account, Unavailability::UnreadableReply);
    }
    let Some(text) = reply
        .result
        .and_then(|result| result.display_text)
        .filter(|text| !text.is_empty())
    else {
        return unavailable(account, Unavailability::UnreadableReply);
    };
    reading_text(&text, account, now)
}

#[async_trait]
impl UsageProvider for Amp {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(token) = ctx.trimmed_credential() else {
            return unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let mut request = profile_http::bearer(ENDPOINT, token);
        request.method = "POST".into();
        request
            .headers
            .insert("Content-Type".into(), "application/json".into());
        request.body = Some(REQUEST_BODY.to_vec());
        let result = ctx
            .env
            .http
            .send(request)
            .await
            .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused));
        match result {
            Ok(body) => reading(&body, ctx.account, ctx.env.clock.now()),
            Err(reason) => unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fixed_now() -> Instant {
        DateTime::from_timestamp(1_779_264_000, 0).unwrap_or_default()
    }

    fn usage_from_text(text: &str) -> ProviderUsage {
        reading(
            json!({"ok": true, "result": {"displayText": text}})
                .to_string()
                .as_bytes(),
            AccountKey::primary(ProviderId::Amp),
            fixed_now(),
        )
    }

    // AmpTests.tier
    #[test]
    fn tier_reading() {
        let usage = usage_from_text(
            "Signed in as user@example.com\n**Amp Free:** 61% remaining today (resets daily) - https://ampcode.com/settings#amp-free\nAmp Megawatt Tier: agent usage $18.57 of $20 remaining (93%), orb usage 732.8h of 750h a1.small orb hours remaining (98%) - period 2026-09-13 to 2026-10-13, resets upon renewal in 27 days\nIndividual credits: $1,020.50 remaining (replenishes automatically) - https://ampcode.com/settings",
        );
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Megawatt"));
        let free = &usage.windows[0];
        assert_eq!(free.id, "amp.free");
        assert_eq!(free.kind, Kind::Daily);
        assert_eq!(free.scope.as_deref(), Some("Amp Free"));
        assert!((free.used_fraction - 0.39).abs() < 1e-12);
        assert!(free.reports_length);
        assert_eq!(free.resets_at, None);
        let agent = usage
            .windows
            .iter()
            .find(|w| w.id == "amp.agent")
            .expect("agent window");
        assert_eq!(agent.kind, Kind::Monthly);
        assert_eq!(agent.scope, None);
        assert!((agent.used_fraction - 1.43 / 20.0).abs() < 1e-9);
        assert!(!agent.reports_length);
        assert_eq!(
            agent.resets_at,
            DateTime::parse_from_rfc3339("2026-10-13T00:00:00Z")
                .ok()
                .map(|d| d.with_timezone(&Utc))
        );
        let orb = usage
            .windows
            .iter()
            .find(|w| w.id == "amp.orb")
            .expect("orb window");
        assert_eq!(orb.scope.as_deref(), Some("Orb"));
        assert!((orb.used_fraction - 17.2 / 750.0).abs() < 1e-9);
        assert_eq!(orb.resets_at, agent.resets_at);
        let credits = usage.credit_remaining.as_ref().expect("credits");
        assert_eq!(credits.amount, 1_020.5);
        assert_eq!(credits.currency, "USD");
        assert!(usage.has_balance);
    }

    // AmpTests.legacy
    #[test]
    fn legacy_reading() {
        let usage = usage_from_text(
            "\u{1b}[1mSigned in as cli@example.com (team)\u{1b}[0m\nAmp Free: $6/$10 remaining (replenishes +$0.5/hour)\nAmp Free: 61% remaining today (resets daily)\nSubscription Megawatt: 97% other usage and 100% orb usage remaining - resets upon renewal in 29 days - https://ampcode.com/settings#subscription\nWorkspace Test Team: $7.25 remaining",
        );
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.plan.as_deref(), Some("Megawatt"));
        let free = usage
            .windows
            .iter()
            .find(|w| w.id == "amp.free")
            .expect("free window");
        assert_eq!(free.kind, Kind::Credits);
        assert!((free.used_fraction - 0.4).abs() < 1e-12);
        assert!(!free.reports_length);
        assert_eq!(free.resets_at, None);
        let agent = usage
            .windows
            .iter()
            .find(|w| w.id == "amp.agent")
            .expect("agent window");
        assert!((agent.used_fraction - 0.03).abs() < 1e-12);
        let orb = usage
            .windows
            .iter()
            .find(|w| w.id == "amp.orb")
            .expect("orb window");
        assert_eq!(orb.used_fraction, 0.0);
        assert!(usage.windows.iter().all(|w| w.resets_at.is_none()));
        assert!(!usage.has_balance);
        assert!(usage.credit_remaining.is_none());
    }

    // AmpTests.noLimit
    #[test]
    fn no_limit() {
        let usage = usage_from_text(
            "Amp Megawatt Tier: agent usage $0 of $0 remaining - resets upon renewal in 27 days\nIndividual credits: $12 remaining",
        );
        assert_eq!(usage.state, State::Live);
        assert!(usage.windows.is_empty());
        let credits = usage.credit_remaining.as_ref().expect("credits");
        assert_eq!(credits.amount, 12.0);
        assert_eq!(credits.currency, "USD");
    }

    // AmpTests.overfull
    #[test]
    fn overfull() {
        let usage = usage_from_text(
            "Amp Example Tier: agent usage $1,100 of $1,000 remaining - resets upon renewal in 1 month",
        );
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.used_fraction)
                .collect::<Vec<_>>(),
            vec![0.0]
        );
    }

    // AmpTests.otherOrb
    #[test]
    fn other_orb() {
        let usage = usage_from_text(
            "Amp Example Tier: agent usage $3 of $20 remaining (15%), orb usage 12h of 50h a1.large orb hours remaining - resets upon renewal in 2 days",
        );
        assert_eq!(
            usage
                .windows
                .iter()
                .map(|w| w.id.as_str())
                .collect::<Vec<_>>(),
            vec!["amp.agent"]
        );
        assert!((usage.windows[0].used_fraction - 0.85).abs() < 1e-12);
    }

    // AmpTests.refused
    #[test]
    fn refused() {
        let envelope =
            json!({"ok": false, "error": {"code": "auth-required", "message": "Sign in"}});
        let usage = reading(
            envelope.to_string().as_bytes(),
            AccountKey::primary(ProviderId::Amp),
            fixed_now(),
        );
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::ApiKeyRefused
            }
        );
        let text = usage_from_text("Please log in to use Amp.");
        assert_eq!(
            text.state,
            State::Unavailable {
                reason: Unavailability::ApiKeyRefused
            }
        );
    }

    // AmpTests.failed
    #[test]
    fn failed() {
        let envelope = json!({"ok": false, "error": {"code": "internal", "message": "oops"}});
        let usage = reading(
            envelope.to_string().as_bytes(),
            AccountKey::primary(ProviderId::Amp),
            fixed_now(),
        );
        assert_eq!(
            usage.state,
            State::Unavailable {
                reason: Unavailability::ServerError
            }
        );
    }

    // AmpTests.unreadable
    #[test]
    fn unreadable() {
        for text in [
            "not json",
            r#"{"ok":true}"#,
            r#"{"ok":true,"result":{"displayText":""}}"#,
            r#"{"ok":true,"result":{"displayText":"Signed in as a@b.c\nSomething new"}}"#,
            r#"{"result":{"displayText":"Amp Free: 61% remaining today"}}"#,
        ] {
            let usage = reading(
                text.as_bytes(),
                AccountKey::primary(ProviderId::Amp),
                fixed_now(),
            );
            assert_eq!(
                usage.state,
                State::Unavailable {
                    reason: Unavailability::UnreadableReply
                }
            );
        }
    }
}
