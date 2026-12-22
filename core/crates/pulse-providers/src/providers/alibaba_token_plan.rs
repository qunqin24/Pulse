use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::DateTime;
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use pulse_platform::{Command, ProcessError};
use serde_json::{Map, Value};
use std::{path::Path, time::Duration};

pub struct AlibabaTokenPlan;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::AlibabaTokenPlan,
    display_name: "Alibaba Token Plan",
    billing: Billing::Subscription,
    icon_resource: "alibabacloud",
    credential: Credential::LocalLogin,
    brand_colour: Some(0xFF6A00),
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "alibaba-token-plan",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const SITES: [(&str, &str); 2] = [
    ("international", "ap-southeast-1"),
    ("domestic", "cn-beijing"),
];

fn arguments(site: &str, region: &str) -> Vec<String> {
    vec![
        "usage".into(),
        "token-plan".into(),
        "--console-region".into(),
        region.into(),
        "--console-site".into(),
        site.into(),
        "--output".into(),
        "json".into(),
    ]
}

fn reason_for_exit(stderr: &str) -> Unavailability {
    const PHRASES: [&str; 11] = [
        "not signed in",
        "not logged in",
        "unauthorized",
        "unauthenticated",
        "login required",
        "please login",
        "please log in",
        "bl login",
        "token expired",
        "session expired",
        "credentials expired",
    ];
    let text = stderr.to_lowercase();
    if PHRASES.iter().any(|phrase| text.contains(phrase)) || text.contains("needlogin") {
        Unavailability::LocalLoginExpired
    } else {
        Unavailability::UnreadableReply
    }
}

fn trim_whitespaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c == '\t'
            || matches!(
                c,
                ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'
                    ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
            )
    })
}

fn trim_whitespaces_and_newlines(text: &str) -> &str {
    text.trim_matches(char::is_whitespace)
}

fn expanded(value: Value) -> Value {
    match value {
        Value::String(text) => {
            let trimmed = trim_whitespaces_and_newlines(&text);
            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                if let Ok(inner) = serde_json::from_str::<Value>(trimmed) {
                    return expanded(inner);
                }
            }
            Value::String(text)
        }
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, expanded(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(expanded).collect()),
        other => other,
    }
}

fn first_object<'a>(
    value: &'a Value,
    matches: &dyn Fn(&Map<String, Value>) -> bool,
) -> Option<&'a Value> {
    if let Value::Object(map) = value {
        if matches(map) {
            return Some(value);
        }
        for child in map.values() {
            if let Some(found) = first_object(child, matches) {
                return Some(found);
            }
        }
    } else if let Value::Array(items) = value {
        for child in items {
            if let Some(found) = first_object(child, matches) {
                return Some(found);
            }
        }
    }
    None
}

fn string(value: Option<&Value>) -> Option<String> {
    let text = value?.as_str()?;
    let trimmed = trim_whitespaces_and_newlines(text);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64().filter(|number| number.is_finite()),
        Value::String(text) => trim_whitespaces(text)
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite()),
        _ => None,
    }
}

fn first_string(keys: &[&str], value: &Value) -> Option<String> {
    let frame = first_object(value, &|map| {
        keys.iter().any(|key| string(map.get(*key)).is_some())
    })?;
    let map = frame.as_object()?;
    keys.iter().find_map(|key| string(map.get(*key)))
}

fn integer(value: Option<&Value>) -> Option<i64> {
    let number = number(value)?;
    if number.fract() != 0.0 || number < i64::MIN as f64 || number >= i64::MAX as f64 {
        return None;
    }
    Some(number as i64)
}

fn first_int(keys: &[&str], value: &Value) -> Option<i64> {
    let frame = first_object(value, &|map| {
        keys.iter().any(|key| integer(map.get(*key)).is_some())
    })?;
    let map = frame.as_object()?;
    keys.iter().find_map(|key| integer(map.get(*key)))
}

enum Failure {
    SignedOut,
    Failed,
}

fn failure(tree: &Value) -> Option<Failure> {
    let flag_keys = ["successResponse", "success", "Success"];
    let frame = first_object(tree, &|map| {
        flag_keys
            .iter()
            .any(|key| matches!(map.get(*key), Some(Value::Bool(false))))
    });
    let code_keys = ["errorCode", "code", "Code", "status", "statusCode"];
    let message_keys = ["errorMsg", "message", "Message", "msg", "statusMessage"];
    let code = frame.and_then(|frame| first_string(&code_keys, frame));
    let code = code.or_else(|| first_string(&code_keys, tree));
    let message = frame.and_then(|frame| first_string(&message_keys, frame));
    let message = message.or_else(|| first_string(&message_keys, tree));
    let said = [code, message]
        .into_iter()
        .flatten()
        .map(|text| text.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let sign_in = [
        "needlogin",
        "login",
        "tokenerror",
        "request has expired",
        "refresh page",
        "请求已经过期",
    ];
    let refused = [
        "notauthorised",
        "notauthorized",
        "not authorised",
        "not authorized",
        "unauthorised",
        "unauthorized",
        "access denied",
        "forbidden",
    ];
    if sign_in.iter().any(|phrase| said.contains(phrase)) {
        return Some(Failure::SignedOut);
    }
    if !said.contains("workspace.notauthori") && refused.iter().any(|phrase| said.contains(phrase))
    {
        return Some(Failure::SignedOut);
    }
    if frame.is_some() {
        return Some(Failure::Failed);
    }
    if let Some(status) = first_int(
        &["statusCode", "status_code", "code", "httpStatusCode"],
        tree,
    ) {
        if status != 0 && status != 200 {
            return Some(if status == 401 || status == 403 {
                Failure::SignedOut
            } else {
                Failure::Failed
            });
        }
    }
    None
}

struct Rolling {
    key: &'static str,
    reset: &'static str,
    id: &'static str,
    kind: Kind,
    seconds: i64,
    reports_length: bool,
}

const ROLLING: [Rolling; 3] = [
    Rolling {
        key: "per5HourPercentage",
        reset: "per5HourResetTime",
        id: "fiveHour",
        kind: Kind::FiveHour,
        seconds: 5 * 3_600,
        reports_length: true,
    },
    Rolling {
        key: "per1WeekPercentage",
        reset: "per1WeekResetTime",
        id: "weekly",
        kind: Kind::Weekly,
        seconds: 7 * 86_400,
        reports_length: true,
    },
    Rolling {
        key: "per1MonthPercentage",
        reset: "per1MonthResetTime",
        id: "monthly",
        kind: Kind::Monthly,
        seconds: 30 * 86_400,
        reports_length: false,
    },
];

fn instant_from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let millis = (seconds * 1000.0).round();
    if !millis.is_finite() || millis < i64::MIN as f64 || millis > i64::MAX as f64 {
        return None;
    }
    DateTime::from_timestamp_millis(millis as i64)
}

fn rolling_windows(tree: &Value, prefix: &str, now: Instant) -> Vec<UsageWindow> {
    let usage = first_object(tree, &|map| {
        ROLLING.iter().any(|window| map.contains_key(window.key))
    });
    let Some(usage) = usage.and_then(Value::as_object) else {
        return vec![];
    };
    let mut windows = vec![];
    for window in &ROLLING {
        let Some(ratio) = number(usage.get(window.key)) else {
            continue;
        };
        if !(0.0..=1.0).contains(&ratio) {
            continue;
        }
        let reset = number(usage.get(window.reset))
            .map(|millis| millis / 1_000.0)
            .and_then(instant_from_seconds)
            .filter(|date| *date > now);
        let mut entry = UsageWindow::new(
            format!("{prefix}.{}", window.id),
            window.kind,
            ratio,
            window.seconds,
            reset,
        );
        entry.reports_length = window.reports_length;
        entry.is_exhausted = ratio >= 1.0;
        windows.push(entry);
    }
    windows
}

fn reading(ctx: &FetchContext<'_>, data: &[u8], now: Instant) -> ProviderUsage {
    use Unavailability::*;
    let Ok(value) = serde_json::from_slice::<Value>(data) else {
        return ProviderUsage::unavailable(ctx.account.clone(), UnreadableReply);
    };
    let tree = expanded(value);
    if tree.as_object().is_none() {
        return ProviderUsage::unavailable(ctx.account.clone(), UnreadableReply);
    }
    let windows = rolling_windows(&tree, "alibabaTokenPlan", now);
    if !windows.is_empty() {
        let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(now));
        usage.windows = windows;
        return usage;
    }
    match failure(&tree) {
        Some(Failure::SignedOut) => {
            ProviderUsage::unavailable(ctx.account.clone(), LocalLoginExpired)
        }
        Some(Failure::Failed) => ProviderUsage::unavailable(ctx.account.clone(), ServerError),
        None => ProviderUsage::unavailable(ctx.account.clone(), NoLimitsReported),
    }
}

async fn run_site(
    ctx: &FetchContext<'_>,
    command: &str,
    arguments: Vec<String>,
) -> Result<Vec<u8>, Unavailability> {
    let command = Command {
        command: command.to_owned(),
        arguments,
        stdin: None,
    };
    match ctx
        .env
        .processes
        .run_bounded(command, Duration::from_secs(15), 256 * 1024, &|| true)
        .await
    {
        Ok(output) => {
            if output.exit_code == 0 {
                Ok(output.stdout)
            } else {
                Err(reason_for_exit(&String::from_utf8_lossy(&output.stderr)))
            }
        }
        Err(ProcessError::TimedOut) => Err(Unavailability::Unreachable),
        Err(_) => Err(Unavailability::LocalLoginMissing),
    }
}

fn command_name(binary: &Path) -> String {
    binary
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("bl")
        .to_owned()
}

#[async_trait]
impl UsageProvider for AlibabaTokenPlan {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        use Unavailability::*;
        let Some(binary) = ctx.env.processes.find("bl") else {
            return ProviderUsage::unavailable(ctx.account, LocalLoginMissing);
        };
        let command = command_name(&binary);
        let now = ctx.env.clock.now();
        let mut first_reason: Option<Unavailability> = None;
        for (site, region) in SITES {
            let outcome = run_site(&ctx, &command, arguments(site, region)).await;
            let usage = match outcome {
                Ok(data) => reading(&ctx, &data, now),
                Err(reason) => ProviderUsage::unavailable(ctx.account.clone(), reason),
            };
            match usage.state {
                State::Unavailable { reason } => {
                    if reason == LocalLoginMissing {
                        return usage;
                    }
                    match first_reason {
                        None => first_reason = Some(reason),
                        Some(first) => {
                            let reason = if reason == LocalLoginExpired {
                                first
                            } else {
                                reason
                            };
                            return ProviderUsage::unavailable(ctx.account, reason);
                        }
                    }
                }
                _ => return usage,
            }
        }
        ProviderUsage::unavailable(ctx.account, first_reason.unwrap_or(UnreadableReply))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // AlibabaTokenPlanTests.exits
    #[test]
    fn exits_are_signed_out_only_when_said() {
        assert_eq!(
            reason_for_exit("Error: not logged in. Run `bl login` first."),
            Unavailability::LocalLoginExpired
        );
        assert_eq!(
            reason_for_exit("Token expired, please login again"),
            Unavailability::LocalLoginExpired
        );
        assert_eq!(
            reason_for_exit("unknown command \"token-plan\" for \"bl usage\""),
            Unavailability::UnreadableReply
        );
    }

    // AlibabaTokenPlanTests.arguments
    #[test]
    fn site_arguments() {
        let sites: Vec<&str> = SITES.iter().map(|(site, _)| *site).collect();
        assert_eq!(sites, ["international", "domestic"]);
        assert_eq!(
            arguments("domestic", "cn-beijing"),
            [
                "usage",
                "token-plan",
                "--console-region",
                "cn-beijing",
                "--console-site",
                "domestic",
                "--output",
                "json",
            ]
        );
    }
}
