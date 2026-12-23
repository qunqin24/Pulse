//! Reading the JSON an extension prints on stdout.
//!
//! The program owns its login and Pulse only reads one JSON object from its
//! output. This module is the offline half of `PulseExtension.swift`: it never
//! starts a program and never touches the filesystem.

use crate::{
    AccountKey, Attempt, CreditAmount, Instant, Kind, Point, ProviderUsage, State, UsageMetric,
    UsageRoute, UsageWindow,
};
use chrono::{NaiveDate, TimeDelta};
use pulse_model::Unavailability;
use serde_json::{Map, Value};
use std::collections::HashSet;
use unicode_segmentation::UnicodeSegmentation;

pub const SCHEMA_VERSION: i64 = 1;
pub const METRIC_LIMIT: usize = 4;
pub const HISTORY_LIMIT: usize = 120;

pub struct ExtensionReport;

struct ReportRaw {
    schema_version: i64,
    status: Option<String>,
    plan: Option<String>,
    limits: Option<Vec<Option<LimitRaw>>>,
    balance: Option<Option<BalanceRaw>>,
    metrics: Vec<MetricRaw>,
}

struct BalanceRaw {
    amount: Option<f64>,
    currency: Option<String>,
}

struct LimitRaw {
    id: Option<String>,
    label: String,
    used_percent: Option<f64>,
    used: Option<f64>,
    limit: Option<f64>,
    resets_at: Option<String>,
    window_seconds: Option<i64>,
}

struct MetricRaw {
    id: Option<String>,
    label: Option<String>,
    value: Option<f64>,
    unit: Option<String>,
    history: Vec<PointRaw>,
}

struct PointRaw {
    t: String,
    v: f64,
}

impl ExtensionReport {
    pub fn reading(from: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
        let Some(report) = parse_report(from) else {
            return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
        };
        if report.schema_version != SCHEMA_VERSION {
            return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
        }
        match report.status.as_deref().unwrap_or("ok") {
            "ok" => {}
            "signedOut" => {
                return ProviderUsage::unavailable(account, Unavailability::ExtensionSignedOut);
            }
            "unreachable" => {
                return ProviderUsage::unavailable(account, Unavailability::Unreachable);
            }
            "rateLimited" => {
                return ProviderUsage::unavailable(account, Unavailability::RateLimited);
            }
            "serverError" => {
                return ProviderUsage::unavailable(account, Unavailability::ServerError);
            }
            "noLimits" => {
                return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
            }
            _ => return ProviderUsage::unavailable(account, Unavailability::UnreadableReply),
        }

        let mut seen = HashSet::new();
        let mut windows = Vec::new();
        if let Some(limits) = report.limits.as_ref() {
            for (index, entry) in limits.iter().enumerate() {
                let Some(limit) = entry else { continue };
                let Some(fraction) = used_fraction(limit) else {
                    continue;
                };
                let label = trim_ws_newlines(&limit.label);
                if label.is_empty() {
                    continue;
                }
                let id = format!(
                    "extension.{}",
                    limit
                        .id
                        .as_deref()
                        .map(|s| prefix_chars(s, 64))
                        .unwrap_or_else(|| index.to_string())
                );
                if !seen.insert(id.clone()) {
                    continue;
                }
                let seconds = limit.window_seconds.filter(|s| *s > 0);
                let length = seconds.unwrap_or(0);
                let mut window = UsageWindow::new(
                    id,
                    Kind::Other { seconds: length },
                    fraction,
                    length,
                    limit.resets_at.as_deref().and_then(parse_date),
                );
                window.reports_length = seconds.is_some();
                window.is_exhausted = fraction >= 1.0;
                window.label = Some(prefix_chars(label, 60));
                windows.push(window);
            }
        }

        let money = report
            .balance
            .as_ref()
            .and_then(|balance| balance.as_ref())
            .and_then(credit);
        if windows.is_empty() && money.is_none() {
            return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
        }

        let plan = report
            .plan
            .as_deref()
            .map(|s| prefix_chars(trim_ws_newlines(s), 60))
            .filter(|s| !s.is_empty());
        let metrics = build_metrics(&report.metrics);

        let mut usage = ProviderUsage::new(account, State::Live, Some(now));
        usage.windows = windows;
        usage.plan = plan;
        usage.has_balance = money.is_some();
        usage.credit_remaining = money;
        usage.metrics = metrics;
        // `.recording(.extensionProgram)` on a reading with something to show.
        usage.origin = Some(UsageRoute::ExtensionProgram);
        usage.attempts.push(Attempt {
            route: UsageRoute::ExtensionProgram,
            state: State::Live,
            discarded_for_account_mismatch: false,
        });
        usage
    }
}

pub fn reading(from: &[u8], account: AccountKey, now: Instant) -> ProviderUsage {
    ExtensionReport::reading(from, account, now)
}

/// Whether this report reads the same here as in Foundation: it is JSON, and
/// every date in it is plain ISO 8601. `ISO8601DateFormatter` also takes many
/// loose spellings that are not copied here.
pub fn reads_like_foundation(bytes: &[u8]) -> bool {
    let Some(report) = parse_report(bytes) else {
        return false;
    };
    report
        .limits
        .iter()
        .flatten()
        .flatten()
        .filter_map(|limit| limit.resets_at.as_deref())
        .chain(
            report
                .metrics
                .iter()
                .flat_map(|metric| metric.history.iter().map(|point| point.t.as_str())),
        )
        .all(|date| date.is_empty() || parse_date(date).is_some())
}

fn parse_report(bytes: &[u8]) -> Option<ReportRaw> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let map = value.as_object()?;
    let schema_version = map.get("schemaVersion").and_then(integer)?;
    let status = optional_string(map, "status").ok()?;
    let plan = optional_string(map, "plan").ok()?;
    let limits = match map.get("limits") {
        None | Some(Value::Null) => None,
        Some(Value::Array(entries)) => Some(entries.iter().map(parse_limit).collect()),
        Some(_) => return None,
    };
    let balance = match map.get("balance") {
        None | Some(Value::Null) => None,
        Some(Value::Object(fields)) => Some(Some(parse_balance(fields)?)),
        Some(_) => return None,
    };
    let metrics = match map.get("metrics") {
        Some(Value::Array(entries)) => entries.iter().filter_map(parse_metric).collect(),
        _ => Vec::new(),
    };
    Some(ReportRaw {
        schema_version,
        status,
        plan,
        limits,
        balance,
        metrics,
    })
}

fn parse_balance(map: &Map<String, Value>) -> Option<BalanceRaw> {
    Some(BalanceRaw {
        amount: optional_double(map, "amount").ok()?,
        currency: optional_string(map, "currency").ok()?,
    })
}

fn parse_limit(value: &Value) -> Option<LimitRaw> {
    let map = value.as_object()?;
    let label = match map.get("label") {
        Some(Value::String(s)) => s.clone(),
        _ => return None,
    };
    Some(LimitRaw {
        id: optional_string(map, "id").ok()?,
        label,
        used_percent: optional_double(map, "usedPercent").ok()?,
        used: optional_double(map, "used").ok()?,
        limit: optional_double(map, "limit").ok()?,
        resets_at: optional_string(map, "resetsAt").ok()?,
        window_seconds: optional_integer(map, "windowSeconds").ok()?,
    })
}

fn parse_metric(value: &Value) -> Option<MetricRaw> {
    let map = value.as_object()?;
    Some(MetricRaw {
        id: lenient_string(map, "id"),
        label: lenient_string(map, "label"),
        value: lenient_double(map, "value"),
        unit: lenient_string(map, "unit"),
        history: match map.get("history") {
            Some(Value::Array(points)) => points.iter().filter_map(parse_point).collect(),
            _ => Vec::new(),
        },
    })
}

fn parse_point(value: &Value) -> Option<PointRaw> {
    let map = value.as_object()?;
    let t = map.get("t")?.as_str()?.to_owned();
    let v = map.get("v").and_then(number)?;
    Some(PointRaw { t, v })
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64().filter(|v| v.is_finite()),
        _ => None,
    }
}

/// `JSONDecoder` reads `2.0` as the integer 2.
fn integer(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| {
            n.as_f64()
                .filter(|v| v.fract() == 0.0 && v.abs() < 9.0e15)
                .map(|v| v as i64)
        }),
        _ => None,
    }
}

fn optional_string(map: &Map<String, Value>, key: &str) -> Result<Option<String>, ()> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(()),
    }
}

fn optional_double(map: &Map<String, Value>, key: &str) -> Result<Option<f64>, ()> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n.as_f64().filter(|v| v.is_finite()).map(Some).ok_or(()),
        Some(_) => Err(()),
    }
}

fn optional_integer(map: &Map<String, Value>, key: &str) -> Result<Option<i64>, ()> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => integer(value).map(Some).ok_or(()),
    }
}

fn lenient_string(map: &Map<String, Value>, key: &str) -> Option<String> {
    match map.get(key) {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    }
}

fn lenient_double(map: &Map<String, Value>, key: &str) -> Option<f64> {
    map.get(key).and_then(number)
}

fn used_fraction(limit: &LimitRaw) -> Option<f64> {
    if let Some(percent) = limit.used_percent {
        return (percent.is_finite() && percent >= 0.0).then_some(percent / 100.0);
    }
    let used = limit.used?;
    let total = limit.limit?;
    (used.is_finite() && total.is_finite() && used >= 0.0 && total > 0.0).then_some(used / total)
}

fn credit(balance: &BalanceRaw) -> Option<CreditAmount> {
    let amount = balance.amount.filter(|v| v.is_finite())?;
    let currency = trim_ws(balance.currency.as_deref()?).to_uppercase();
    let valid = currency.chars().count() == 3 && currency.chars().all(|c| c.is_ascii_uppercase());
    valid.then_some(CreditAmount { amount, currency })
}

fn build_metrics(reported: &[MetricRaw]) -> Vec<UsageMetric> {
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    for (index, metric) in reported.iter().enumerate() {
        if kept.len() >= METRIC_LIMIT {
            break;
        }
        let Some(value) = metric.value.filter(|v| v.is_finite()) else {
            continue;
        };
        let Some(raw_label) = metric.label.as_deref() else {
            continue;
        };
        let label = trim_ws_newlines(raw_label);
        if label.is_empty() {
            continue;
        }
        let id = metric
            .id
            .as_deref()
            .map(|s| prefix_chars(s, 64))
            .unwrap_or_else(|| index.to_string());
        if !seen.insert(id.clone()) {
            continue;
        }
        let unit = metric
            .unit
            .as_deref()
            .map(|s| prefix_chars(trim_ws_newlines(s), 16))
            .filter(|s| !s.is_empty());
        kept.push(UsageMetric {
            id,
            label: prefix_chars(label, 60),
            value,
            unit,
            history: build_history(&metric.history),
        });
    }
    kept
}

fn build_history(points: &[PointRaw]) -> Vec<Point> {
    let mut seen = HashSet::new();
    let mut dated = Vec::new();
    for point in points {
        if !point.v.is_finite() {
            continue;
        }
        let Some(at) = parse_date(&point.t) else {
            continue;
        };
        if !seen.insert(at) {
            continue;
        }
        dated.push(Point { at, value: point.v });
    }
    dated.sort_by_key(|point| point.at);
    if dated.len() > HISTORY_LIMIT {
        dated.drain(..dated.len() - HISTORY_LIMIT);
    }
    dated
}

/// `yyyy-MM-ddTHH:mm:ss[.fraction](Z|±HH[[:]mm])`. Like Foundation, a
/// fraction is kept to the millisecond.
fn parse_date(text: &str) -> Option<Instant> {
    let bytes = text.as_bytes();
    let number = |from: usize, len: usize| -> Option<u32> {
        let digits = bytes.get(from..from + len)?;
        digits.iter().try_fold(0u32, |n, b| {
            b.is_ascii_digit().then(|| n * 10 + u32::from(b - b'0'))
        })
    };
    for (at, mark) in [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')] {
        if bytes.get(at) != Some(&mark) {
            return None;
        }
    }
    let year = i32::try_from(number(0, 4)?).ok()?;
    let date = NaiveDate::from_ymd_opt(year, number(5, 2)?, number(8, 2)?)?;
    let mut end = 19;
    let mut millis = 0;
    if bytes.get(end) == Some(&b'.') {
        end += 1;
        let start = end;
        while bytes.get(end).is_some_and(u8::is_ascii_digit) {
            if end - start < 3 {
                millis += number(end, 1)? * [100, 10, 1].get(end - start)?;
            }
            end += 1;
        }
        if end == start {
            return None;
        }
    }
    let time = date.and_hms_milli_opt(number(11, 2)?, number(14, 2)?, number(17, 2)?, millis)?;
    let zone = bytes.get(end..)?;
    let offset = match zone {
        b"Z" => 0,
        [sign @ (b'+' | b'-'), rest @ ..] => {
            let minutes_at = match rest.len() {
                2 => None,
                4 => Some(end + 3),
                5 if rest.get(2) == Some(&b':') => Some(end + 4),
                _ => return None,
            };
            let hours = number(end + 1, 2)?;
            let minutes = match minutes_at {
                Some(at) => number(at, 2)?,
                None => 0,
            };
            if hours > 18 || minutes > 59 {
                return None;
            }
            let seconds = i64::from(hours * 3600 + minutes * 60);
            if *sign == b'-' { -seconds } else { seconds }
        }
        _ => return None,
    };
    time.and_utc()
        .checked_sub_signed(TimeDelta::seconds(offset))
}

/// Swift's `String.prefix` counts grapheme clusters.
fn prefix_chars(text: &str, count: usize) -> String {
    text.graphemes(true).take(count).collect()
}

/// Foundation's `CharacterSet.whitespaces`: tab, the space separators, and
/// the zero-width space.
fn is_space(c: char) -> bool {
    c == '\u{200B}'
        || (c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{000B}' | '\u{000C}' | '\u{0085}' | '\u{2028}' | '\u{2029}'
            ))
}

fn trim_ws_newlines(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_whitespace() || c == '\u{200B}')
}

fn trim_ws(text: &str) -> &str {
    text.trim_matches(is_space)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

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

    fn check_sample(text: &str) {
        let sample: Value = serde_json::from_str(text).unwrap();
        let input = &sample["input"];
        let now = input["now"].as_str().unwrap().parse().unwrap();
        let account: AccountKey = input["account"].as_str().unwrap().parse().unwrap();
        let bytes = match &input["report"] {
            Value::Object(spec) => match spec.get("text") {
                Some(Value::String(text)) => text.as_bytes().to_vec(),
                _ => serde_json::to_vec(&spec["json"]).unwrap(),
            },
            _ => return,
        };
        let usage = ExtensionReport::reading(&bytes, account, now);
        let actual = serde_json::to_value(&usage).unwrap();
        assert_matches(&sample["expected"], &actual, "expected");
    }

    // PulseExtensionTests.ExtensionReportTests.limits
    #[test]
    fn limits() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-limits.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.noInventedFigures
    #[test]
    fn no_invented_figures() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-no-invented-figures.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.emptyReport
    #[test]
    fn empty_report() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-empty-limits.json"
        ));
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-empty-missing-limits.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.balanceOnly
    #[test]
    fn balance_only() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-balance-only.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.balanceAndLimits
    #[test]
    fn balance_and_limits() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-balance-and-limits.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.unusableBalance
    #[test]
    fn unusable_balance() {
        for text in [
            include_str!(
                "../../../parity/samples/engine-04/extension-unusable-balance-dollars.json"
            ),
            include_str!("../../../parity/samples/engine-04/extension-unusable-balance-empty.json"),
            include_str!("../../../parity/samples/engine-04/extension-unusable-balance-code.json"),
            include_str!(
                "../../../parity/samples/engine-04/extension-unusable-balance-missing-currency.json"
            ),
            include_str!(
                "../../../parity/samples/engine-04/extension-unusable-balance-missing-amount.json"
            ),
            include_str!(
                "../../../parity/samples/engine-04/extension-unusable-balance-beside-limits.json"
            ),
        ] {
            check_sample(text);
        }
    }

    // PulseExtensionTests.ExtensionReportTests.textAmount
    #[test]
    fn text_amount() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-text-amount.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.statuses
    #[test]
    fn statuses() {
        for text in [
            include_str!("../../../parity/samples/engine-04/extension-status-signed-out.json"),
            include_str!("../../../parity/samples/engine-04/extension-status-unreachable.json"),
            include_str!("../../../parity/samples/engine-04/extension-status-rate-limited.json"),
            include_str!("../../../parity/samples/engine-04/extension-status-server-error.json"),
            include_str!("../../../parity/samples/engine-04/extension-status-no-limits.json"),
            include_str!("../../../parity/samples/engine-04/extension-status-unknown.json"),
        ] {
            check_sample(text);
        }
    }

    // PulseExtensionTests.ExtensionReportTests.unreadable
    #[test]
    fn unreadable() {
        for text in [
            include_str!("../../../parity/samples/engine-04/extension-unreadable-empty.json"),
            include_str!("../../../parity/samples/engine-04/extension-unreadable-text.json"),
            include_str!("../../../parity/samples/engine-04/extension-unreadable-array.json"),
            include_str!(
                "../../../parity/samples/engine-04/extension-unreadable-missing-version.json"
            ),
            include_str!(
                "../../../parity/samples/engine-04/extension-unreadable-wrong-version.json"
            ),
        ] {
            check_sample(text);
        }
    }

    // PulseExtensionTests.ExtensionReportTests.duplicateLimitIDs
    #[test]
    fn duplicate_limit_ids() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-duplicate-ids.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.unusableLimits
    #[test]
    fn unusable_limits() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-unusable-limits.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.allUnusableLimits
    #[test]
    fn all_unusable_limits() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-all-unusable-with-balance.json"
        ));
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-all-unusable-no-balance.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.strictTopLevel
    #[test]
    fn strict_top_level() {
        for text in [
            include_str!("../../../parity/samples/engine-04/extension-strict-version.json"),
            include_str!("../../../parity/samples/engine-04/extension-strict-status.json"),
            include_str!("../../../parity/samples/engine-04/extension-strict-limits.json"),
            include_str!("../../../parity/samples/engine-04/extension-strict-null-entry.json"),
        ] {
            check_sample(text);
        }
    }

    // PulseExtensionTests.ExtensionReportTests.metrics
    #[test]
    fn metrics() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-metrics.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.unusableMetrics
    #[test]
    fn unusable_metrics() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-unusable-metrics.json"
        ));
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-metrics-not-a-list.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.metricsAlone
    #[test]
    fn metrics_alone() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-metrics-alone.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.metricBounds
    #[test]
    fn metric_bounds() {
        check_sample(include_str!(
            "../../../parity/samples/engine-04/extension-metric-bounds.json"
        ));
    }

    // PulseExtensionTests.ExtensionReportTests.labelRoundTrip
    #[test]
    fn label_round_trip() {
        let mut window = UsageWindow::new("extension.0", Kind::Other { seconds: 0 }, 0.5, 0, None);
        window.reports_length = false;
        window.label = Some("Seats".into());
        let encoded = serde_json::to_vec(&window).unwrap();
        let decoded: UsageWindow = serde_json::from_slice(&encoded).unwrap();
        assert!(decoded == window);
        assert_eq!(decoded.label.as_deref(), Some("Seats"));
    }
}
