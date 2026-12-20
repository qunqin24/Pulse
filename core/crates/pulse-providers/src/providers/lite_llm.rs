use crate::{
    Billing, Credential, FetchContext, ProviderMeta, UsageProvider, gateway, profile_http,
};
use async_trait::async_trait;
use pulse_model::{
    Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use serde::{Deserialize, de::DeserializeOwned};
use url::Url;

pub struct LiteLLM;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::LiteLLM,
    display_name: "LiteLLM",
    billing: Billing::Api,
    icon_resource: "extension",
    credential: Credential::KeyAndAddress,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "litellm",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};
#[async_trait]
impl UsageProvider for LiteLLM {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let scope = gateway::scope(ctx.server_address.as_deref(), ctx.trimmed_credential());
        let mut usage = match read(&ctx).await {
            Ok(windows) => {
                let mut usage =
                    ProviderUsage::new(ctx.account, State::Live, Some(ctx.env.clock.now()));
                usage.windows = windows;
                usage
            }
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        };
        usage.source_scope = scope;
        usage
    }
}
#[derive(Deserialize)]
struct KeyInfo {
    info: Identity,
}
#[derive(Deserialize)]
struct Identity {
    #[serde(alias = "userId")]
    user_id: Option<String>,
    #[serde(alias = "teamId")]
    team_id: Option<String>,
}
#[derive(Deserialize)]
struct Budget {
    #[serde(alias = "userId")]
    user_id: Option<String>,
    #[serde(alias = "teamId")]
    team_id: Option<String>,
    spend: Option<f64>,
    #[serde(alias = "maxBudget")]
    max_budget: Option<f64>,
    #[serde(alias = "budgetDuration")]
    budget_duration: Option<String>,
    #[serde(alias = "budgetResetAt")]
    budget_reset_at: Option<String>,
}
#[derive(Deserialize)]
struct UserInfo {
    #[serde(alias = "userId")]
    user_id: Option<String>,
    #[serde(alias = "userInfo")]
    user_info: Budget,
    teams: Option<Vec<Budget>>,
}
#[derive(Deserialize)]
struct TeamInfo {
    #[serde(alias = "teamId")]
    team_id: Option<String>,
    #[serde(alias = "teamInfo")]
    team_info: Budget,
}
fn decode<T: DeserializeOwned>(data: &[u8]) -> Result<T, Unavailability> {
    serde_json::from_slice(data).map_err(|_| Unavailability::UnreadableReply)
}
fn named(id: Option<&str>) -> Option<&str> {
    id.map(|s| s.trim_matches([' ', '\t']))
        .filter(|s| !s.is_empty())
}
async fn read(ctx: &FetchContext<'_>) -> Result<Vec<UsageWindow>, Unavailability> {
    use Unavailability::*;
    let key = ctx.trimmed_credential().ok_or(ApiKeyMissing)?;
    let typed = ctx
        .server_address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(ServerAddressMissing)?;
    let root = gateway::root(typed, &["/v1"]).ok_or(ServerAddressRefused)?;
    let reply = ctx
        .env
        .http
        .send(profile_http::bearer(format!("{root}/key/info"), key))
        .await?;
    if matches!(reply.status, 403 | 404) {
        return Err(NoLimitsReported);
    }
    let KeyInfo { info } = decode(&profile_http::classify(reply, ApiKeyRefused)?)?;
    let user = named(info.user_id.as_deref());
    let team = named(info.team_id.as_deref());
    let (route, param, id) = if let Some(id) = user {
        ("user", "user_id", id)
    } else if let Some(id) = team {
        ("team", "team_id", id)
    } else {
        return Err(NoLimitsReported);
    };
    let mut url = Url::parse(&format!("{root}/{route}/info")).map_err(|_| ServerAddressRefused)?;
    url.query_pairs_mut().append_pair(param, id);
    let reply = ctx.env.http.send(profile_http::bearer(url, key)).await?;
    let body = profile_http::classify(reply, ApiKeyRefused)?;
    let mut windows = vec![];
    if user.is_some() {
        let reply: UserInfo = decode(&body)?;
        let budget = reply.user_info;
        if budget
            .user_id
            .as_ref()
            .or(reply.user_id.as_ref())
            .is_some_and(|s| s != id)
        {
            return Err(UnreadableReply);
        }
        if let Some(team) = team {
            let matching = reply
                .teams
                .iter()
                .flatten()
                .find(|b| b.team_id.as_deref() == Some(team));
            windows.extend(matching.and_then(|b| window(b, true)));
        }
        windows.extend(window(&budget, false));
    } else {
        let reply: TeamInfo = decode(&body)?;
        let budget = reply.team_info;
        if budget
            .team_id
            .as_ref()
            .or(reply.team_id.as_ref())
            .is_some_and(|s| s != id)
        {
            return Err(UnreadableReply);
        }
        windows.extend(window(&budget, true));
    }
    if windows.is_empty() {
        Err(NoLimitsReported)
    } else {
        Ok(windows)
    }
}
fn window(b: &Budget, team: bool) -> Option<UsageWindow> {
    let spent = b.spend.filter(|v| v.is_finite() && *v >= 0.)?;
    let limit = b.max_budget.filter(|v| v.is_finite() && *v > 0.)?;
    let fraction = spent / limit;
    let (kind, seconds, stated) =
        period(b.budget_duration.as_deref()).unwrap_or((Kind::Spend, 30 * 86400, false));
    let reset = b
        .budget_reset_at
        .as_ref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.to_utc());
    let (id, kind) = if team {
        ("litellm.team", Kind::SharedCredits)
    } else {
        ("litellm.user", kind)
    };
    let mut w = UsageWindow::new(id, kind, fraction, seconds, reset);
    w.reports_length = stated;
    // This is LiteLLMUsageService.window's explicit verdict, not a balance rule.
    w.is_exhausted = fraction >= 1.;
    Some(w)
}
fn period(text: Option<&str>) -> Option<(Kind, i64, bool)> {
    let text = text?.trim_matches([' ', '\t']).to_ascii_lowercase();
    let (digits, suffix) = text.split_at(text.find(|c: char| !c.is_ascii_digit())?);
    let count = digits.parse::<i64>().ok()?;
    let unit = match suffix {
        "mo" => {
            return Some((
                if count == 1 {
                    Kind::Monthly
                } else {
                    Kind::Spend
                },
                UsageWindow::length(count, 30 * 86400)?,
                false,
            ));
        }
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86400,
        "w" => 604800,
        _ => return None,
    };
    let seconds = UsageWindow::length(count, unit)?;
    let kind = match seconds {
        18000 => Kind::FiveHour,
        86400 => Kind::Daily,
        604800 => Kind::Weekly,
        _ => Kind::Other { seconds },
    };
    Some((kind, seconds, true))
}
