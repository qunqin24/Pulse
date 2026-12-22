use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::DateTime;
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use serde::Deserialize;

pub struct Zai;

static ZAI_META: ProviderMeta = ProviderMeta {
    id: ProviderId::Zai,
    display_name: "z.ai",
    billing: Billing::Subscription,
    icon_resource: "zai",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "zai",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
#[derive(Deserialize)]
struct Reply {
    success: Option<bool>,
    code: Option<i64>,
    msg: Option<String>,
    data: Option<Payload>,
}
#[derive(Deserialize)]
struct Payload {
    limits: Option<Vec<Limit>>,
    #[serde(rename = "planName")]
    plan_name: Option<String>,
    plan: Option<String>,
    #[serde(rename = "planType")]
    plan_type: Option<String>,
    #[serde(rename = "packageName")]
    package_name: Option<String>,
    level: Option<String>,
}
impl Payload {
    fn plan_label(&self) -> Option<String> {
        [
            self.plan_name.as_deref(),
            self.plan.as_deref(),
            self.plan_type.as_deref(),
            self.package_name.as_deref(),
            self.level.as_deref(),
        ]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|text| !text.is_empty())
        .map(str::to_owned)
    }
}
#[derive(Deserialize)]
struct Limit {
    #[serde(rename = "type")]
    kind: Option<String>,
    unit: Option<i64>,
    number: Option<i64>,
    percentage: Option<f64>,
    usage: Option<f64>,
    #[serde(rename = "currentValue")]
    current_value: Option<f64>,
    remaining: Option<f64>,
    #[serde(rename = "nextResetTime")]
    next_reset_time: Option<f64>,
}

fn problem(reply: &Reply) -> Unavailability {
    use Unavailability::*;
    let said = reply.msg.as_deref().unwrap_or("").to_lowercase();
    if said.contains("coding plan") {
        return ZaiNoCodingPlan;
    }
    const AUTH_WORDS: [&str; 13] = [
        "token",
        "auth",
        "key",
        "unauthor",
        "forbidden",
        "credential",
        "身份验证",
        "鉴权",
        "认证",
        "令牌",
        "未授权",
        "无权限",
        "密钥",
    ];
    if AUTH_WORDS.iter().any(|word| said.contains(word)) {
        return ApiKeyRefused;
    }
    match reply.code.unwrap_or(0) {
        401 | 403 => ApiKeyRefused,
        429 => RateLimited,
        1000..=1099 => ApiKeyRefused,
        _ => ServerError,
    }
}

fn minutes(unit: i64, number: i64, kind: &str) -> Option<i64> {
    if kind == "TIME_LIMIT" && unit == 5 && number == 1 {
        return Some(30 * 24 * 60);
    }
    let multiplier = match unit {
        1 => 1440,
        3 => 60,
        5 => 1,
        6 => 10080,
        _ => return None,
    };
    if number <= 0 {
        return None;
    }
    UsageWindow::length(number, multiplier * 60).map(|seconds| seconds / 60)
}

fn kind_for(minutes: i64) -> Kind {
    match minutes {
        300 => Kind::FiveHour,
        10_080 => Kind::Weekly,
        43_200 => Kind::Monthly,
        _ => Kind::Other {
            seconds: minutes * 60,
        },
    }
}

fn used_fraction(limit: &Limit) -> Option<f64> {
    if let Some(usage) = limit.usage {
        if usage > 0.0 {
            let used = if let Some(remaining) = limit.remaining {
                let difference = usage - remaining;
                Some(match limit.current_value {
                    Some(current) => difference.max(current),
                    None => difference,
                })
            } else {
                limit.current_value
            };
            if let Some(used) = used {
                return Some((used.min(usage) / usage * 100.0).clamp(0.0, 100.0));
            }
        }
    }
    let percentage = limit.percentage?;
    Some(percentage.clamp(0.0, 100.0))
}

fn instant_from_epoch_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let millis = (seconds * 1000.0).round();
    if !millis.is_finite() || millis < i64::MIN as f64 || millis > i64::MAX as f64 {
        return None;
    }
    DateTime::from_timestamp_millis(millis as i64)
}

fn window(limit: &Limit, index: usize, provider: ProviderId) -> Option<UsageWindow> {
    let kind = limit.kind.as_deref()?;
    if !matches!(kind, "TOKENS_LIMIT" | "CREDIT_LIMIT" | "TIME_LIMIT") {
        return None;
    }
    let unit = limit.unit?;
    let number = limit.number?;
    let minutes = minutes(unit, number, kind)?;
    let used = used_fraction(limit)?;
    let mut w = UsageWindow::new(
        format!("{}.{}.{}-{}.{}", provider.raw(), kind, unit, number, index),
        kind_for(minutes),
        used / 100.0,
        minutes * 60,
        limit
            .next_reset_time
            .and_then(|ms| instant_from_epoch_seconds(ms / 1000.0)),
    );
    if kind == "TIME_LIMIT" {
        w.scope = Some("MCP".into());
    }
    Some(w)
}

fn windows(limits: &[Limit], provider: ProviderId) -> Vec<UsageWindow> {
    let mut result: Vec<UsageWindow> = limits
        .iter()
        .enumerate()
        .filter_map(|(index, limit)| window(limit, index, provider))
        .collect();
    result.sort_by_key(|w| w.window_seconds);
    result
}

fn first_nonempty_line(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8(bytes.to_vec()).ok()?;
    let mut current = String::new();
    let mut first: Option<String> = None;
    for c in text.chars() {
        if matches!(c, '\n' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}') {
            if !current.is_empty() {
                first = Some(std::mem::take(&mut current));
                break;
            }
            continue;
        }
        current.push(c);
    }
    let line = first.or_else(|| (!current.is_empty()).then_some(current))?;
    let key = line.trim_matches(char::is_whitespace);
    (!key.is_empty()).then(|| key.to_owned())
}

fn stored_key(ctx: &FetchContext<'_>, provider: ProviderId) -> Option<String> {
    if provider != ProviderId::GlmCoding {
        return None;
    }
    let home = ctx.env.paths.home();
    let candidates = [
        ".coding-relay/glm-api-key",
        ".config/bigmodel/api_key",
        ".config/zhipu/api_key",
    ];
    for candidate in candidates {
        let Some(data) = ctx.env.files.read(&home.join(candidate)) else {
            continue;
        };
        if let Some(key) = first_nonempty_line(&data) {
            return Some(key);
        }
    }
    None
}

fn select_key(
    source: UsageSource,
    entered: Option<&str>,
    saved: impl FnOnce() -> Option<String>,
) -> Option<String> {
    let entered = entered.filter(|key| !key.is_empty()).map(str::to_owned);
    match source {
        UsageSource::ApiKey => entered,
        UsageSource::SavedLogin => saved(),
        _ => entered.or_else(saved),
    }
}

pub(crate) async fn fetch(ctx: FetchContext<'_>, provider: ProviderId) -> ProviderUsage {
    use Unavailability::*;
    let key = select_key(ctx.source, ctx.credential.as_deref(), || {
        stored_key(&ctx, provider)
    });
    let Some(key) = key else {
        let reason = if ctx.source == UsageSource::SavedLogin {
            LocalLoginMissing
        } else {
            ApiKeyMissing
        };
        return ProviderUsage::unavailable(ctx.account, reason);
    };
    let host = if provider == ProviderId::GlmCoding {
        "https://open.bigmodel.cn"
    } else {
        "https://api.z.ai"
    };
    let url = format!("{host}/api/monitor/usage/quota/limit");
    let reply = match ctx.env.http.send(profile_http::bearer(url, &key)).await {
        Ok(reply) => reply,
        Err(_) => return ProviderUsage::unavailable(ctx.account, Unreachable),
    };
    match reply.status {
        200 => (),
        401 | 403 => return ProviderUsage::unavailable(ctx.account, ApiKeyRefused),
        429 => return ProviderUsage::unavailable(ctx.account, RateLimited),
        _ => return ProviderUsage::unavailable(ctx.account, ServerError),
    }
    let reply: Reply = match serde_json::from_slice(&reply.body) {
        Ok(reply) => reply,
        Err(_) => return ProviderUsage::unavailable(ctx.account, UnreadableReply),
    };
    if reply.success != Some(true) || reply.code != Some(200) {
        return ProviderUsage::unavailable(ctx.account, problem(&reply));
    }
    let empty = [];
    let limits = reply
        .data
        .as_ref()
        .and_then(|data| data.limits.as_deref())
        .unwrap_or(&empty);
    let windows = windows(limits, provider);
    if windows.is_empty() {
        return ProviderUsage::unavailable(ctx.account, NoLimitsReported);
    }
    let plan = reply.data.as_ref().and_then(Payload::plan_label);
    let mut usage = ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
    usage.windows = windows;
    usage.plan = plan;
    usage
}

#[async_trait]
impl UsageProvider for Zai {
    fn meta(&self) -> &'static ProviderMeta {
        &ZAI_META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        fetch(ctx, ProviderId::Zai).await
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    // AccountHistoryModelTests.pinnedKey
    #[test]
    fn pinned_key_source() {
        assert_eq!(
            select_key(UsageSource::SavedLogin, Some("a"), || Some("b".into())).as_deref(),
            Some("b")
        );
        assert_eq!(
            select_key(UsageSource::SavedLogin, Some("a"), || None),
            None
        );
        assert_eq!(
            select_key(UsageSource::ApiKey, None, || Some("b".into())),
            None
        );
        assert_eq!(
            select_key(UsageSource::Automatic, Some("a"), || Some("b".into())).as_deref(),
            Some("a")
        );
        assert_eq!(
            select_key(UsageSource::Automatic, Some(""), || Some("b".into())).as_deref(),
            Some("b")
        );
    }

    // Supplementary: the saved key is the first line from any of the three files.
    #[test]
    fn first_line_saved_key() {
        assert_eq!(
            first_nonempty_line(b"  key-1  \r\nsecond").as_deref(),
            Some("key-1")
        );
        assert_eq!(first_nonempty_line(b"\nkey-2").as_deref(), Some("key-2"));
        assert_eq!(first_nonempty_line(b"  \nkey-3"), None);
        assert_eq!(first_nonempty_line(b""), None);
    }

    fn reply(code: Option<i64>, msg: Option<&str>) -> Reply {
        Reply {
            success: Some(false),
            code,
            msg: msg.map(str::to_owned),
            data: None,
        }
    }

    // ZaiErrorTests.malformedKey, wrongRegionKey, missingHeader
    #[test]
    fn refusal_messages() {
        assert_eq!(
            problem(&reply(Some(401), Some("令牌已过期或验证不正确"))),
            Unavailability::ApiKeyRefused
        );
        assert_eq!(
            problem(&reply(Some(1000), Some("身份验证失败。"))),
            Unavailability::ApiKeyRefused
        );
        assert_eq!(
            problem(&reply(
                Some(1001),
                Some("Header中未收到Authorization参数，无法进行身份验证。")
            )),
            Unavailability::ApiKeyRefused
        );
    }

    // ZaiErrorTests.englishMessages, chineseKeywordsWithoutACode
    #[test]
    fn keyword_refusals() {
        assert_eq!(
            problem(&reply(Some(401), Some("token expired or incorrect"))),
            Unavailability::ApiKeyRefused
        );
        assert_eq!(
            problem(&reply(Some(999), Some("invalid api key"))),
            Unavailability::ApiKeyRefused
        );
        for said in [
            "鉴权失败",
            "认证信息有误",
            "未授权的请求",
            "密钥无效",
            "无权限访问该接口",
        ] {
            assert_eq!(
                problem(&reply(Some(12_345), Some(said))),
                Unavailability::ApiKeyRefused,
                "missed: {said}"
            );
        }
    }

    // ZaiErrorTests.noCodingPlan, notEverythingIsTheKey
    #[test]
    fn envelope_problems() {
        assert_eq!(
            problem(&reply(Some(500), Some("当前用户不存在coding plan"))),
            Unavailability::ZaiNoCodingPlan
        );
        assert_eq!(
            problem(&reply(Some(500), Some("user has no coding plan"))),
            Unavailability::ZaiNoCodingPlan
        );
        assert_eq!(
            problem(&reply(Some(429), Some("too many requests"))),
            Unavailability::RateLimited
        );
        assert_eq!(
            problem(&reply(Some(500), Some("内部错误"))),
            Unavailability::ServerError
        );
        assert_eq!(problem(&reply(None, None)), Unavailability::ServerError);
    }

    // ZaiQuotaTests.twoWindows, durations, freshPlanIsZero, resetTimes, planName, idsAreUnique
    #[test]
    fn quota_fixture() {
        let text = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../Tests/PulseTests/Fixtures/glm-coding-plan-quota.json"
        ));
        let reply: Reply = serde_json::from_str(text).unwrap();
        let payload = reply.data.unwrap();
        let windows = windows(payload.limits.as_deref().unwrap(), ProviderId::GlmCoding);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].kind, Kind::FiveHour);
        assert_eq!(windows[1].kind, Kind::Weekly);
        assert_eq!(windows[0].window_seconds, 18_000);
        assert_eq!(windows[1].window_seconds, 604_800);
        assert!(windows.iter().all(|w| w.reports_length));
        assert!(windows.iter().all(|w| w.used_fraction == 0.0));
        assert!(windows.iter().all(|w| !w.is_exhausted));
        assert_eq!(windows[0].resets_at, None);
        assert_eq!(
            windows[1].resets_at.map(|at| at.timestamp_millis()),
            Some(1_789_373_585_999)
        );
        assert_eq!(payload.plan_label().as_deref(), Some("lite"));
        assert_ne!(windows[0].id, windows[1].id);
    }

    // DurationOverflowTests.zai
    #[test]
    fn duration_overflow_drops_window() {
        let text = r#"{"code":200,"data":{"limits":[{"type":"TOKENS_LIMIT","unit":1,"number":9223372036854775807,"percentage":10},{"type":"TOKENS_LIMIT","unit":3,"number":5,"percentage":10}]},"success":true}"#;
        let reply: Reply = serde_json::from_str(text).unwrap();
        let windows = windows(
            reply.data.unwrap().limits.as_deref().unwrap(),
            ProviderId::GlmCoding,
        );
        assert_eq!(
            windows.iter().map(|w| w.window_seconds).collect::<Vec<_>>(),
            vec![18_000]
        );
    }

    // Supplementary: counts outrank percentage, MCP marker, unknown unit dropped.
    #[test]
    fn window_mapping_branches() {
        let mapped = |json: &str| -> Vec<UsageWindow> {
            let limits: Vec<Limit> = serde_json::from_str(json).unwrap();
            windows(&limits, ProviderId::Zai)
        };
        let counted = mapped(
            r#"[{"type":"CREDIT_LIMIT","unit":3,"number":5,"usage":1000,"remaining":247,"percentage":7}]"#,
        );
        assert_eq!(counted.len(), 1);
        assert!((counted[0].used_fraction - 0.753).abs() < 1e-12);
        let marker = mapped(r#"[{"type":"TIME_LIMIT","unit":5,"number":1,"percentage":10}]"#);
        assert_eq!(marker.len(), 1);
        assert_eq!(marker[0].window_seconds, 2_592_000);
        assert_eq!(marker[0].kind, Kind::Monthly);
        assert_eq!(marker[0].scope.as_deref(), Some("MCP"));
        let dropped = mapped(
            r#"[{"type":"TOKENS_LIMIT","unit":9,"number":5,"percentage":10},{"type":"TOKENS_LIMIT","unit":3,"number":5,"percentage":20}]"#,
        );
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].id, "zai.TOKENS_LIMIT.3-5.1");
    }

    // ZaiErrorTests.namesDisambiguate
    #[test]
    fn metadata() {
        assert_eq!(ZAI_META.display_name, "z.ai");
        assert_eq!(Zai.meta().id, ProviderId::Zai);
        assert_eq!(ZAI_META.id, ProviderId::Zai);
    }
}
