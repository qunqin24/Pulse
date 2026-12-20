use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde::{Deserialize, Deserializer};
use std::collections::BTreeSet;

pub struct IbmBob;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::IbmBob,
    display_name: "IBM Bob",
    billing: Billing::Subscription,
    icon_resource: "ibm",
    credential: Credential::ApiKey { optional: false },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "ibm-bob",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const HOME: &str = "https://api.us-east.bob.ibm.com";

#[derive(Debug)]
struct Team {
    used: f64,
    budget: Option<f64>,
    plan: Option<String>,
    resets_at: Option<Instant>,
}

#[derive(Deserialize)]
struct ProfileReply {
    instances: Vec<Instance>,
}

#[derive(Deserialize)]
struct Instance {
    #[serde(rename = "instance_id")]
    instance_id: String,
    #[serde(rename = "user_id")]
    user_id: Option<String>,
    #[serde(rename = "plan_name")]
    plan_name: Option<String>,
    #[serde(rename = "refresh_at")]
    refresh_at: Option<Moment>,
    #[serde(rename = "region_domain")]
    region_domain: Option<String>,
    teams: Vec<TeamRef>,
}

#[derive(Deserialize)]
struct TeamRef {
    id: String,
    #[serde(rename = "budget_limit")]
    budget_limit: Option<f64>,
}

struct Moment {
    date: Option<Instant>,
}

impl<'de> Deserialize<'de> for Moment {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let date = match value {
            serde_json::Value::Number(number) => number
                .as_f64()
                .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
                .and_then(from_seconds),
            serde_json::Value::String(text) => parse_date(Some(&text)),
            _ => None,
        };
        Ok(Self { date })
    }
}

#[derive(Deserialize)]
struct Budget {
    usage: f64,
    #[serde(rename = "budget_limit")]
    budget_limit: Option<f64>,
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text.filter(|s| !s.is_empty())?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.to_utc())
}

fn from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() || seconds <= 0.0 {
        return None;
    }
    let whole = seconds.floor();
    if whole > i64::MAX as f64 || whole < i64::MIN as f64 {
        return None;
    }
    let mut secs = whole as i64;
    let nanos = ((seconds - whole) * 1_000_000_000.0).round();
    if !(0.0..=1_000_000_000.0).contains(&nanos) {
        return None;
    }
    let mut nanos = nanos as i64;
    if nanos >= 1_000_000_000 {
        secs = secs.checked_add(1)?;
        nanos -= 1_000_000_000;
    }
    chrono::DateTime::from_timestamp(secs, nanos as u32)
}

fn trim_spaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c == ' '
            || c == '\t'
            || c == '\u{00A0}'
            || c == '\u{1680}'
            || ('\u{2000}'..='\u{200A}').contains(&c)
            || c == '\u{202F}'
            || c == '\u{205F}'
            || c == '\u{3000}'
    })
}

fn base64_value(byte: u8) -> Option<u32> {
    match byte {
        b'A'..=b'Z' => Some(u32::from(byte - b'A')),
        b'a'..=b'z' => Some(u32::from(byte - b'a') + 26),
        b'0'..=b'9' => Some(u32::from(byte - b'0') + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    if bytes.len() % 4 != 0 {
        return None;
    }
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    let chunk_count = bytes.len() / 4;
    let mut out = Vec::with_capacity(chunk_count * 3);
    for (index, chunk) in bytes.chunks(4).enumerate() {
        let [first, second, third, fourth] = chunk else {
            return None;
        };
        let a = base64_value(*first)?;
        let b = base64_value(*second)?;
        let last = index + 1 == chunk_count;
        if last && *fourth == b'=' {
            if *third == b'=' {
                out.push(((a << 2) | (b >> 4)) as u8);
            } else {
                let c = base64_value(*third)?;
                out.push(((a << 2) | (b >> 4)) as u8);
                out.push(((b << 4) | (c >> 2)) as u8);
            }
        } else {
            let c = base64_value(*third)?;
            let d = base64_value(*fourth)?;
            out.push(((a << 2) | (b >> 4)) as u8);
            out.push(((b << 4) | (c >> 2)) as u8);
            out.push(((c << 6) | d) as u8);
        }
    }
    Some(out)
}

fn is_jwt(token: &str) -> bool {
    let parts: Vec<&str> = token.split('.').collect();
    let [_, payload, _] = parts.as_slice() else {
        return false;
    };
    let replaced = payload.replace('-', "+").replace('_', "/");
    let padding = (4 - replaced.chars().count() % 4) % 4;
    let padded = format!("{replaced}{}", "=".repeat(padding));
    let Some(bytes) = decode_base64(&padded) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .map(|value| value.is_object())
        .unwrap_or(false)
}

fn authorization(key: &str) -> String {
    if is_jwt(key) {
        format!("Bearer {key}")
    } else {
        format!("Apikey {key}")
    }
}

fn regional_host(domain: Option<&str>) -> Option<String> {
    let Some(domain) = domain.map(str::trim).filter(|domain| !domain.is_empty()) else {
        return Some(HOME.into());
    };
    let lower = domain.to_lowercase();
    let host = if lower.starts_with("api.") {
        lower
    } else {
        format!("api.{lower}")
    };
    if !host
        .chars()
        .all(|c| c.is_alphabetic() || c.is_numeric() || c == '.' || c == '-')
    {
        return None;
    }
    if host != "bob.ibm.com" && !host.ends_with(".bob.ibm.com") {
        return None;
    }
    let url = url::Url::parse(&format!("https://{host}")).ok()?;
    if url.host_str() != Some(host.as_str()) {
        return None;
    }
    Some(format!("https://{host}"))
}

async fn ask(
    ctx: &FetchContext<'_>,
    url: &str,
    key: &str,
    extra: &[(&str, &str)],
) -> Result<Vec<u8>, Unavailability> {
    let mut request = Request::get(url);
    request
        .headers
        .insert("Authorization".into(), authorization(key));
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    for (name, value) in extra {
        request.headers.insert((*name).into(), (*value).into());
    }
    let reply = ctx.env.http.send(request).await?;
    profile_http::classify(reply, Unavailability::ApiKeyRefused)
}

fn reading(teams: Vec<Team>, account: AccountKey, now: Instant) -> ProviderUsage {
    if teams.is_empty() {
        return ProviderUsage::unavailable(account, Unavailability::NoPlan);
    }
    let plans: BTreeSet<String> = teams
        .iter()
        .filter_map(|team| team.plan.as_deref())
        .map(trim_spaces)
        .filter(|plan| !plan.is_empty())
        .map(str::to_owned)
        .collect();
    let plan = if plans.is_empty() {
        None
    } else {
        Some(plans.into_iter().collect::<Vec<_>>().join(", "))
    };
    let budgets: Vec<f64> = teams.iter().filter_map(|team| team.budget).collect();
    if budgets.len() != teams.len()
        || !teams
            .iter()
            .all(|team| team.used.is_finite() && team.used >= 0.0)
        || !budgets
            .iter()
            .all(|budget| budget.is_finite() && *budget >= 0.0)
    {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let used = teams.iter().fold(0.0, |sum, team| sum + team.used);
    let budget = budgets.iter().fold(0.0, |sum, budget| sum + budget);
    if budget <= 0.0 || budget.is_nan() {
        return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
    }
    let resets_at = teams.iter().filter_map(|team| team.resets_at).min();
    let mut window = UsageWindow::new(
        "ibmbob.bobcoins",
        Kind::Monthly,
        used / budget,
        30 * 86_400,
        resets_at,
    );
    window.reports_length = false;
    window.is_exhausted = used >= budget;
    let mut usage = ProviderUsage::new(account, State::Live, Some(now));
    usage.windows = vec![window];
    usage.plan = plan;
    usage
}

#[async_trait]
impl UsageProvider for IbmBob {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(key) = ctx.trimmed_credential() else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::ApiKeyMissing);
        };
        let profile_url = format!("{HOME}/admin/v1/profile");
        let body = match ask(&ctx, &profile_url, key, &[]).await {
            Ok(body) => body,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let Ok(profile) = serde_json::from_slice::<ProfileReply>(&body) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::UnreadableReply);
        };
        let mut teams = Vec::new();
        for instance in profile.instances {
            let Some(user) = instance.user_id.as_deref().filter(|user| !user.is_empty()) else {
                continue;
            };
            let Some(base) = regional_host(instance.region_domain.as_deref()) else {
                return ProviderUsage::unavailable(ctx.account, Unavailability::UnreadableReply);
            };
            let resets_at = instance.refresh_at.as_ref().and_then(|moment| moment.date);
            for team in &instance.teams {
                if team.id.is_empty() {
                    continue;
                }
                let url = format!("{base}/admin/v1/teams/{}/users/{user}", team.id);
                let extra = [
                    ("x-instance-id", instance.instance_id.as_str()),
                    ("x-team-id", team.id.as_str()),
                ];
                let body = match ask(&ctx, &url, key, &extra).await {
                    Ok(body) => body,
                    Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
                };
                let Ok(budget) = serde_json::from_slice::<Budget>(&body) else {
                    return ProviderUsage::unavailable(
                        ctx.account,
                        Unavailability::UnreadableReply,
                    );
                };
                teams.push(Team {
                    used: budget.usage,
                    budget: budget.budget_limit.or(team.budget_limit),
                    plan: instance.plan_name.clone(),
                    resets_at,
                });
            }
        }
        reading(teams, ctx.account, ctx.env.clock.now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> AccountKey {
        AccountKey::primary(ProviderId::IbmBob)
    }

    fn at() -> Instant {
        chrono::DateTime::from_timestamp(1_800_000_000, 0).unwrap_or_default()
    }

    fn reset(seconds: i64, nanos: u32) -> Option<Instant> {
        chrono::DateTime::from_timestamp(seconds, nanos)
    }

    // IBMBobTests.teams
    #[test]
    fn teams() {
        let teams = vec![
            Team {
                used: 10.0,
                budget: Some(40.0),
                plan: Some("Pro+".into()),
                resets_at: reset(1_790_812_800, 0),
            },
            Team {
                used: 25.0,
                budget: Some(160.0),
                plan: Some("Enterprise".into()),
                resets_at: reset(1_791_158_400, 0),
            },
        ];
        let usage = reading(teams, key(), at());
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.windows.len(), 1);
        let window = &usage.windows[0];
        assert_eq!(window.kind, Kind::Monthly);
        assert_eq!(window.used_fraction, 35.0 / 200.0);
        assert!(!window.reports_length);
        assert_eq!(window.resets_at, reset(1_790_812_800, 0));
        assert_eq!(usage.plan.as_deref(), Some("Enterprise, Pro+"));
    }

    // IBMBobTests.unlimitedTeam
    #[test]
    fn unlimited_team() {
        let teams = vec![
            Team {
                used: 10.0,
                budget: Some(40.0),
                plan: Some("Pro+".into()),
                resets_at: None,
            },
            Team {
                used: 25.0,
                budget: None,
                plan: Some("Enterprise".into()),
                resets_at: None,
            },
        ];
        assert_eq!(
            reading(teams, key(), at()).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
    }

    // IBMBobTests.noFigures
    #[test]
    fn no_figures() {
        for team in [
            Team {
                used: -1.0,
                budget: Some(40.0),
                plan: None,
                resets_at: None,
            },
            Team {
                used: 5.0,
                budget: Some(0.0),
                plan: None,
                resets_at: None,
            },
            Team {
                used: 5.0,
                budget: Some(-40.0),
                plan: None,
                resets_at: None,
            },
        ] {
            assert_eq!(
                reading(vec![team], key(), at()).state,
                State::Unavailable {
                    reason: Unavailability::NoLimitsReported
                }
            );
        }
    }

    // IBMBobTests.regions
    #[test]
    fn regions() {
        for (domain, expected) in [
            ("us-east.bob.ibm.com", "https://api.us-east.bob.ibm.com"),
            ("api.eu-de.bob.ibm.com", "https://api.eu-de.bob.ibm.com"),
            ("", "https://api.us-east.bob.ibm.com"),
        ] {
            let domain = if domain.is_empty() {
                None
            } else {
                Some(domain)
            };
            assert_eq!(regional_host(domain).as_deref(), Some(expected));
        }
        assert_eq!(
            regional_host(None).as_deref(),
            Some("https://api.us-east.bob.ibm.com")
        );
    }

    // IBMBobTests.impostors
    #[test]
    fn impostors() {
        for domain in [
            "evil.example/x.bob.ibm.com",
            "bob.ibm.com.evil.example",
            "x@evil.example",
            "evil.example?next=.bob.ibm.com",
            "evil.example#.bob.ibm.com",
            "evil.example@us-east.bob.ibm.com",
            "us-east.bob.ibm.com:443",
        ] {
            assert_eq!(regional_host(Some(domain)), None);
        }
    }

    // IBMBobTests.authorization
    #[test]
    fn authorization_forms() {
        assert_eq!(authorization("plain-key"), "Apikey plain-key");
        let jwt = "header.eyJzdWIiOiJ1c2VyIn0.signature";
        assert_eq!(
            authorization(jwt),
            "Bearer header.eyJzdWIiOiJ1c2VyIn0.signature"
        );
        assert!(!is_jwt("header.eyJzdWIiOiJ1c2VyIn0"));
        assert!(!is_jwt("header.bm90IGpzb24.signature"));
        assert!(!is_jwt("a.b.c"));
    }

    #[test]
    fn no_teams_is_no_plan() {
        assert_eq!(
            reading(Vec::new(), key(), at()).state,
            State::Unavailable {
                reason: Unavailability::NoPlan
            }
        );
    }
}
