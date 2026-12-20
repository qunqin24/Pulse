use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use serde_json::Value;

pub struct HuggingFace;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::HuggingFace,
    display_name: "Hugging Face",
    billing: Billing::Subscription,
    icon_resource: "huggingface",
    credential: Credential::ApiKey { optional: true },
    brand_colour: Some(0xFFD21E),
    routes: &[
        UsageSource::Automatic,
        UsageSource::ApiKey,
        UsageSource::SavedLogin,
    ],
    sites: &[],
    setup_slug: "hugging-face",
    discovery_paths: &[".cache/huggingface/token"],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
const ENDPOINT: &str = "https://huggingface.co/api/spaces/zero-gpu/quota";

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

fn parse_iso(text: &str) -> Option<Instant> {
    if text.is_empty() {
        return None;
    }
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&Utc))
}

fn seconds(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number
            .as_f64()
            .filter(|figure| figure.is_finite() && *figure >= 0.0),
        _ => None,
    }
}

fn date(value: Option<&Value>) -> Option<Instant> {
    match value? {
        Value::String(text) => parse_iso(text),
        Value::Number(number) => {
            let seconds = number.as_f64()?;
            if !seconds.is_finite() || seconds <= 0.0 || seconds >= 64_092_211_200.0 {
                return None;
            }
            instant_from_epoch_seconds(seconds)
        }
        _ => None,
    }
}

fn reading(body: &[u8], now: Instant) -> Result<ProviderUsage, Unavailability> {
    use Unavailability::*;
    let root = match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(map)) => map,
        _ => return Err(UnreadableReply),
    };
    let base = seconds(root.get("base"))
        .filter(|figure| *figure > 0.0)
        .ok_or(NoLimitsReported)?;
    let current = seconds(root.get("current")).ok_or(NoLimitsReported)?;
    let mut window = UsageWindow::new(
        "huggingface.zeroGPU",
        Kind::Daily,
        (base - current).max(0.0) / base,
        86_400,
        date(root.get("resetsAt")),
    );
    window.scope = Some("ZeroGPU".into());
    window.reports_length = false;
    window.is_exhausted = current <= 0.0;
    let mut usage = ProviderUsage::new(
        pulse_model::AccountKey::primary(ProviderId::HuggingFace),
        State::Live,
        Some(now),
    );
    usage.windows = vec![window];
    Ok(usage)
}

#[async_trait]
impl UsageProvider for HuggingFace {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        use Unavailability::*;
        let token = if ctx.source == UsageSource::SavedLogin {
            None
        } else {
            ctx.trimmed_credential()
        };
        let Some(token) = token else {
            let reason = if ctx.source == UsageSource::SavedLogin {
                LocalLoginMissing
            } else {
                ApiKeyMissing
            };
            return ProviderUsage::unavailable(ctx.account, reason);
        };
        let reply = match ctx
            .env
            .http
            .send(profile_http::bearer(ENDPOINT, token))
            .await
        {
            Ok(reply) => reply,
            Err(_) => return ProviderUsage::unavailable(ctx.account, Unreachable),
        };
        let body = match profile_http::classify(reply, ApiKeyRefused) {
            Ok(body) => body,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        match reading(&body, ctx.env.clock.now()) {
            Ok(mut usage) => {
                usage.account = ctx.account;
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> Instant {
        DateTime::parse_from_rfc3339("2026-12-20T08:00:00.000Z")
            .unwrap()
            .to_utc()
    }

    // HuggingFaceTests.quota
    #[test]
    fn quota_fixture() {
        let body = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../Tests/PulseTests/Fixtures/hugging-face-zero-gpu-quota.json"
        ));
        let usage = reading(body.as_bytes(), now()).unwrap();
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.account.provider, ProviderId::HuggingFace);
        assert!(usage.account.slot.is_empty());
        assert_eq!(usage.windows.len(), 1);
        let window = &usage.windows[0];
        assert_eq!(window.kind, Kind::Daily);
        assert_eq!(window.scope.as_deref(), Some("ZeroGPU"));
        assert!((window.used_fraction - 0.4).abs() < 1e-12);
        assert_eq!(
            window.resets_at.map(|at| at.timestamp()),
            Some(1_756_663_200)
        );
        assert!(!window.reports_length);
        assert!(!window.is_exhausted);
        assert!(!usage.has_balance);
        assert!(usage.credit_remaining.is_none());
    }

    // HuggingFaceTests.unixReset
    #[test]
    fn unix_reset() {
        let usage = reading(br#"{"base":600,"current":0,"resetsAt":1756663200}"#, now()).unwrap();
        let window = &usage.windows[0];
        assert_eq!(
            window.resets_at.map(|at| at.timestamp()),
            Some(1_756_663_200)
        );
        assert_eq!(window.used_fraction, 1.0);
        assert!(window.is_exhausted);
    }

    // HuggingFaceTests.noQuota
    #[test]
    fn no_quota() {
        for json in [
            r#"{"base":0,"current":0}"#,
            r#"{"base":1500}"#,
            r#"{"base":-1,"current":3}"#,
            r#"{"base":1500,"current":-5}"#,
            r#"{"base":true,"current":1}"#,
            "{}",
        ] {
            assert_eq!(
                reading(json.as_bytes(), now()).map(|_| ()),
                Err(Unavailability::NoLimitsReported),
                "{json}"
            );
        }
    }

    // HuggingFaceTests.unreadable
    #[test]
    fn unreadable() {
        for json in ["not json", "[]", "<html></html>"] {
            assert_eq!(
                reading(json.as_bytes(), now()).map(|_| ()),
                Err(Unavailability::UnreadableReply),
                "{json}"
            );
        }
    }
}
