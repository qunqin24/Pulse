use crate::{
    Billing, Credential, FetchContext, ProviderMeta, UsageProvider, gateway, profile_http,
};
use async_trait::async_trait;
use chrono::TimeDelta;
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use pulse_platform::Request;
use serde::Deserialize;

pub struct Bifrost;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Bifrost,
    display_name: "Bifrost",
    billing: Billing::Api,
    icon_resource: "extension",
    credential: Credential::KeyAndAddress,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "bifrost",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[async_trait]
impl UsageProvider for Bifrost {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let scope = gateway::scope(ctx.server_address.as_deref(), ctx.trimmed_credential());
        let mut usage = read(&ctx).await;
        usage.source_scope = scope;
        usage
    }
}

async fn read(ctx: &FetchContext<'_>) -> ProviderUsage {
    let Some(key) = ctx.trimmed_credential() else {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyMissing);
    };
    let Some(typed) = ctx
        .server_address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::ServerAddressMissing,
        );
    };
    let Some(root) = gateway::root(typed, &["/v1"]) else {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::ServerAddressRefused,
        );
    };
    let mut request = Request::get(format!("{root}/api/governance/virtual-keys/quota"));
    request.headers.insert("x-bf-vk".into(), key.into());
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    let body = match ctx
        .env
        .http
        .send(request)
        .await
        .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused))
    {
        Ok(body) => body,
        Err(reason) => return ProviderUsage::unavailable(ctx.account.clone(), reason),
    };
    let now = ctx.env.clock.now();
    match read_reply(&body, now) {
        Ok(windows) => {
            let mut usage = ProviderUsage::new(ctx.account.clone(), State::Live, Some(now));
            usage.windows = windows;
            usage
        }
        Err(reason) => ProviderUsage::unavailable(ctx.account.clone(), reason),
    }
}

#[derive(Deserialize)]
struct Budget {
    id: Option<String>,
    max_limit: Option<f64>,
    current_usage: Option<f64>,
    reset_duration: Option<String>,
    last_reset: Option<String>,
    override_amount: Option<f64>,
    override_mode: Option<String>,
    override_cycles_remaining: Option<f64>,
}

#[derive(Deserialize)]
struct Scoped {
    provider: Option<String>,
    model_name: Option<String>,
    budgets: Option<Vec<Budget>>,
}

#[derive(Deserialize)]
struct Reply {
    is_active: Option<bool>,
    budgets: Option<Vec<Budget>>,
    provider_configs: Option<Vec<Scoped>>,
    model_configs: Option<Vec<Scoped>>,
}

fn read_reply(body: &[u8], now: Instant) -> Result<Vec<UsageWindow>, Unavailability> {
    let reply: Reply = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    let is_active = reply.is_active;
    let mut scoped: Vec<(Option<String>, String, Budget)> = vec![];
    for budget in reply.budgets.unwrap_or_default() {
        scoped.push((None, String::new(), budget));
    }
    for (index, config) in reply
        .provider_configs
        .unwrap_or_default()
        .into_iter()
        .enumerate()
    {
        let name = clean(config.provider.as_deref());
        for budget in config.budgets.unwrap_or_default() {
            scoped.push((name.clone(), format!("provider{index}."), budget));
        }
    }
    for (index, config) in reply
        .model_configs
        .unwrap_or_default()
        .into_iter()
        .enumerate()
    {
        let name =
            clean(config.model_name.as_deref()).or_else(|| clean(config.provider.as_deref()));
        for budget in config.budgets.unwrap_or_default() {
            scoped.push((name.clone(), format!("model{index}."), budget));
        }
    }
    let mut windows: Vec<UsageWindow> = scoped
        .into_iter()
        .filter_map(|(scope, prefix, budget)| window(&budget, scope, &prefix, now))
        .collect();
    windows.sort_by_key(|w| w.window_seconds);
    if windows.is_empty() {
        return Err(if is_active == Some(false) {
            Unavailability::ApiKeyRefused
        } else {
            Unavailability::NoLimitsReported
        });
    }
    Ok(windows)
}

fn window(
    budget: &Budget,
    scope: Option<String>,
    id_prefix: &str,
    now: Instant,
) -> Option<UsageWindow> {
    let id = clean(budget.id.as_deref())?;
    let used = budget
        .current_usage
        .filter(|value| value.is_finite() && *value >= 0.0)?;
    let base = budget.max_limit.filter(|value| value.is_finite())?;
    let mut limit = base;
    if let Some(extra) = budget
        .override_amount
        .filter(|value| value.is_finite() && *value > 0.0)
    {
        let cycles = budget.override_cycles_remaining.unwrap_or(0.0);
        let mode = budget.override_mode.as_deref();
        if mode == Some("forever") || (mode == Some("cycles") && cycles > 0.0) {
            limit += extra;
        }
    }
    if limit.is_nan() || limit <= 0.0 {
        return None;
    }
    let period = Period::parse(budget.reset_duration.as_deref());
    let resets_at = if period.is_fixed {
        next_reset(
            parse_date(budget.last_reset.as_deref()),
            period.seconds,
            now,
        )
    } else {
        None
    };
    let mut window = UsageWindow::new(
        format!("bifrost.{id_prefix}{id}"),
        period.kind,
        used / limit,
        period.seconds,
        resets_at,
    );
    window.scope = scope;
    window.reports_length = period.reports_length;
    window.is_exhausted = used >= limit;
    Some(window)
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text?;
    if text.is_empty() {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&chrono::Utc))
}

fn next_reset(last: Option<Instant>, period: i64, now: Instant) -> Option<Instant> {
    let last = last?;
    if period <= 0 {
        return None;
    }
    let next = last.checked_add_signed(TimeDelta::seconds(period))?;
    (next > now).then_some(next)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Period {
    kind: Kind,
    seconds: i64,
    reports_length: bool,
    is_fixed: bool,
}

impl Period {
    fn unstated(sort_key: i64) -> Self {
        Self {
            kind: Kind::Spend,
            seconds: sort_key,
            reports_length: false,
            is_fixed: false,
        }
    }
    fn parse(raw: Option<&str>) -> Self {
        let text = raw.map(|s| s.trim_matches([' ', '\t'])).unwrap_or("");
        if let Some(seconds) = fixed_seconds(text) {
            if seconds % 3_600 != 0 {
                return Self {
                    kind: Kind::Spend,
                    seconds,
                    reports_length: false,
                    is_fixed: true,
                };
            }
            let kind = if seconds == 5 * 3_600 {
                Kind::FiveHour
            } else if seconds == 86_400 {
                Kind::Daily
            } else {
                Kind::Other { seconds }
            };
            return Self {
                kind,
                seconds,
                reports_length: true,
                is_fixed: true,
            };
        }
        let Some(last) = text.chars().next_back() else {
            return Self::unstated(30 * 86_400);
        };
        let Some(head) = text.strip_suffix(last) else {
            return Self::unstated(30 * 86_400);
        };
        let count = match head.parse::<i64>() {
            Ok(count) if count > 0 && count < 1_000 => count,
            _ => return Self::unstated(30 * 86_400),
        };
        match (last, count) {
            ('d', 1) => Self {
                kind: Kind::Daily,
                seconds: 86_400,
                reports_length: true,
                is_fixed: false,
            },
            ('d', 7) | ('w', 1) => Self {
                kind: Kind::Weekly,
                seconds: 7 * 86_400,
                reports_length: true,
                is_fixed: false,
            },
            ('d', _) => {
                let seconds = count * 86_400;
                Self {
                    kind: Kind::Other { seconds },
                    seconds,
                    reports_length: true,
                    is_fixed: false,
                }
            }
            ('w', _) => {
                let seconds = count * 7 * 86_400;
                Self {
                    kind: Kind::Other { seconds },
                    seconds,
                    reports_length: true,
                    is_fixed: false,
                }
            }
            ('M', 1) => Self {
                kind: Kind::Monthly,
                seconds: 30 * 86_400,
                reports_length: false,
                is_fixed: false,
            },
            ('M', _) => Self::unstated(count * 30 * 86_400),
            ('Q', _) => Self::unstated(count * 90 * 86_400),
            ('Y', _) => Self::unstated(count * 365 * 86_400),
            _ => Self::unstated(30 * 86_400),
        }
    }
}

fn fixed_seconds(text: &str) -> Option<i64> {
    let mut rest = text;
    let mut total = 0.0_f64;
    let mut matched = false;
    while !rest.is_empty() {
        let digits_end = rest
            .char_indices()
            .find(|(_, c)| !(*c == '.' || c.is_numeric()))
            .map(|(index, _)| index)
            .unwrap_or(rest.len());
        if digits_end == 0 {
            return None;
        }
        let digits = rest.get(..digits_end)?;
        let value = digits.parse::<f64>().ok()?;
        rest = rest.get(digits_end..)?;
        if rest.starts_with("ms") {
            return None;
        }
        let multiplier = if let Some(tail) = rest.strip_prefix('h') {
            rest = tail;
            3_600.0
        } else if let Some(tail) = rest.strip_prefix('m') {
            rest = tail;
            60.0
        } else if let Some(tail) = rest.strip_prefix('s') {
            rest = tail;
            1.0
        } else {
            return None;
        };
        total += value * multiplier;
        matched = true;
    }
    if !matched || !total.is_finite() || total < 1.0 || total >= f64::from(i32::MAX) {
        return None;
    }
    Some(total.round() as i64)
}

fn clean(text: Option<&str>) -> Option<String> {
    let text = text?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    // BifrostTests.budgets, BifrostTests.resets, BifrostTests.leftOff
    #[test]
    fn fixture_windows() {
        let body = include_bytes!("../../../../../Tests/PulseTests/Fixtures/bifrost-quota.json");
        let now = parse_date(Some("2026-06-10T12:30:00Z")).unwrap();
        let windows = read_reply(body, now).unwrap();
        assert_eq!(
            windows.iter().map(|w| w.kind).collect::<Vec<_>>(),
            vec![Kind::Other { seconds: 3_600 }, Kind::Weekly, Kind::Monthly]
        );
        let fractions: Vec<f64> = windows.iter().map(|w| w.used_fraction).collect();
        for (actual, expected) in fractions.iter().zip([0.1, 0.5, 0.25]) {
            assert!((actual - expected).abs() < 1e-12);
        }
        assert_eq!(
            windows.iter().map(|w| w.scope.clone()).collect::<Vec<_>>(),
            vec![None, Some("gpt-4o".into()), None]
        );
        assert!(!windows[2].reports_length);
        assert_eq!(
            windows[0].resets_at,
            parse_date(Some("2026-06-10T13:00:00Z"))
        );
        assert_eq!(windows[1].resets_at, None);
        assert_eq!(windows[2].resets_at, None);
        assert!(windows.iter().all(|w| !w.id.contains("b-empty")));
        assert_eq!(windows.len(), 3);
        assert!(next_reset(parse_date(Some("2026-06-10T10:00:00Z")), 3_600, now).is_none());
    }

    // BifrostTests.durations
    #[test]
    fn durations() {
        let cases = [
            ("5h", Kind::FiveHour, true),
            ("24h", Kind::Daily, true),
            ("1d", Kind::Daily, true),
            ("7d", Kind::Weekly, true),
            (
                "2w",
                Kind::Other {
                    seconds: 14 * 86_400,
                },
                true,
            ),
            ("30m", Kind::Spend, false),
            ("1Q", Kind::Spend, false),
            ("nonsense", Kind::Spend, false),
        ];
        for (raw, kind, reports_length) in cases {
            let period = Period::parse(Some(raw));
            assert_eq!(period.kind, kind, "{raw}");
            assert_eq!(period.reports_length, reports_length, "{raw}");
        }
        assert_eq!(fixed_seconds("1h30m"), Some(5_400));
        assert_eq!(fixed_seconds("90m"), Some(5_400));
        assert_eq!(fixed_seconds("0s"), None);
        assert_eq!(fixed_seconds("1ms"), None);
    }

    // BifrostTests.inactive
    #[test]
    fn inactive_key() {
        assert!(matches!(
            read_reply(
                br#"{"is_active":false}"#,
                parse_date(Some("2026-06-10T12:30:00Z")).unwrap()
            ),
            Err(Unavailability::ApiKeyRefused)
        ));
    }

    // BifrostTests.unreadable
    #[test]
    fn unreadable_replies() {
        let now = parse_date(Some("2026-06-10T12:30:00Z")).unwrap();
        for json in ["not json", "[]", r#"{"budgets":{}}"#] {
            assert!(
                matches!(
                    read_reply(json.as_bytes(), now),
                    Err(Unavailability::UnreadableReply)
                ),
                "{json}"
            );
        }
    }

    // BifrostTests.noFigures
    #[test]
    fn no_figures() {
        let now = parse_date(Some("2026-06-10T12:30:00Z")).unwrap();
        let json = r#"{"budgets":[{"id":"a","max_limit":10,"current_usage":-1},{"id":"b","current_usage":1},{"max_limit":5,"current_usage":1}]}"#;
        assert!(matches!(
            read_reply(json.as_bytes(), now),
            Err(Unavailability::NoLimitsReported)
        ));
    }

    #[test]
    fn scoped_and_overridden_budgets() {
        let now = parse_date(Some("2026-06-10T12:30:00Z")).unwrap();
        let json = r#"{"is_active":false,"provider_configs":[{"provider":" openai ","budgets":[{"id":" p ","max_limit":10,"current_usage":5,"reset_duration":"30m","last_reset":"2026-06-10T12:20:00Z"}]}],"model_configs":[{"provider":"anthropic","budgets":[{"id":"m","max_limit":10,"current_usage":2,"reset_duration":"2h","override_amount":10,"override_mode":"forever"}]},{"model_name":"gemini","provider":"ignored","budgets":[{"id":"g","max_limit":10,"current_usage":4,"reset_duration":"1h","override_amount":10,"override_mode":"cycles","override_cycles_remaining":0}]}]}"#;
        let windows = read_reply(json.as_bytes(), now).unwrap();
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0].id, "bifrost.provider0.p");
        assert_eq!(windows[0].scope, Some("openai".into()));
        assert_eq!(windows[0].kind, Kind::Spend);
        assert_eq!(windows[0].window_seconds, 1_800);
        assert_eq!(
            windows[0].resets_at,
            parse_date(Some("2026-06-10T12:50:00Z"))
        );
        assert_eq!(windows[1].id, "bifrost.model1.g");
        assert_eq!(windows[1].scope, Some("gemini".into()));
        assert_eq!(windows[1].used_fraction, 0.4);
        assert_eq!(windows[2].id, "bifrost.model0.m");
        assert_eq!(windows[2].scope, Some("anthropic".into()));
        assert_eq!(windows[2].used_fraction, 2.0 / 20.0);
    }
}
