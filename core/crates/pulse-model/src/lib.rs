//! Value types shared by Pulse providers and the usage engine.
mod ids;
mod window;
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
pub use ids::*;
use serde::{Deserialize, Serialize, Serializer};
pub use window::*;

pub type Instant = DateTime<Utc>;

fn date<S: Serializer>(at: &Instant, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&at.to_rfc3339_opts(SecondsFormat::Millis, true))
}
fn optional_date<S: Serializer>(at: &Option<Instant>, serializer: S) -> Result<S::Ok, S::Error> {
    match at {
        Some(t) => date(t, serializer),
        None => serializer.serialize_none(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "case", rename_all = "camelCase")]
pub enum State {
    Live,
    Stale,
    Unavailable { reason: Unavailability },
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageScope {
    pub route: UsageRoute,
    pub organization: Option<String>,
    pub identity: Option<String>,
}
impl UsageScope {
    pub fn matches(a: Option<&Self>, b: Option<&Self>) -> bool {
        a.is_some_and(|a| {
            Some(a) == b
                && a.identity.as_ref().is_some_and(|s| !s.trim().is_empty())
                && (a.route != UsageRoute::Endpoint
                    || a.organization.as_ref().is_some_and(|s| !s.is_empty()))
        })
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CreditAmount {
    pub amount: f64,
    pub currency: String,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct UnitBalance {
    pub amount: f64,
    pub unit: String,
    pub reserved: Option<f64>,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Point {
    #[serde(serialize_with = "date")]
    pub at: Instant,
    pub value: f64,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageMetric {
    pub id: String,
    pub label: String,
    pub value: f64,
    pub unit: Option<String>,
    pub history: Vec<Point>,
}
impl UsageMetric {
    pub fn has_trend(&self) -> bool {
        self.history
            .first()
            .zip(self.history.last())
            .is_some_and(|(a, b)| b.at > a.at)
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ProductRow {
    pub name: String,
    pub percent: f64,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductShare {
    pub rows: Vec<ProductRow>,
    #[serde(serialize_with = "optional_date")]
    pub as_of: Option<Instant>,
}
impl ProductShare {
    pub fn new(mut rows: Vec<ProductRow>, as_of: Option<Instant>) -> Option<Self> {
        rows.retain_mut(|row| {
            row.name = row.name.trim_matches([' ', '\t']).to_owned();
            !row.name.is_empty() && row.percent > 0. && row.percent <= 100.
        });
        rows.sort_by(|a, b| b.percent.total_cmp(&a.percent));
        rows.truncate(4);
        (!rows.is_empty()).then_some(Self { rows, as_of })
    }
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResponseEntry {
    #[serde(serialize_with = "date")]
    pub at: Instant,
    pub method: String,
    pub address: String,
    pub status: Option<i64>,
    pub content_type: Option<String>,
    pub body: String,
    pub byte_count: i64,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub route: UsageRoute,
    pub state: State,
    pub discarded_for_account_mismatch: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUsage {
    pub account: AccountKey,
    pub windows: Vec<UsageWindow>,
    #[serde(serialize_with = "optional_date")]
    pub observed_at: Option<Instant>,
    pub state: State,
    pub plan: Option<String>,
    pub unit_balance: Option<UnitBalance>,
    pub has_balance: bool,
    /// Opaque legacy cache value, retained for round trips and JSON reports.
    /// The wire comparison only exposes hasBalance and the numeric fields.
    #[serde(skip)]
    pub cached_balance_text: Option<String>,
    /// Unrounded service credits for the host's number formatter. Not money
    /// and never a new field in the persisted cache.
    #[serde(skip)]
    pub codex_credits: Option<f64>,
    pub credit_remaining: Option<CreditAmount>,
    pub balance_exhausted: bool,
    pub metrics: Vec<UsageMetric>,
    pub product_share: Option<ProductShare>,
    pub responses: Vec<ResponseEntry>,
    pub origin: Option<UsageRoute>,
    pub source_scope: Option<UsageScope>,
    pub is_cached: bool,
    pub attempts: Vec<Attempt>,
}
impl ProviderUsage {
    pub fn new(account: AccountKey, state: State, observed_at: Option<Instant>) -> Self {
        Self {
            account,
            state,
            observed_at,
            windows: vec![],
            plan: None,
            unit_balance: None,
            has_balance: false,
            cached_balance_text: None,
            codex_credits: None,
            credit_remaining: None,
            balance_exhausted: false,
            metrics: vec![],
            product_share: None,
            responses: vec![],
            origin: None,
            source_scope: None,
            is_cached: false,
            attempts: vec![],
        }
    }
    pub fn unavailable(account: AccountKey, reason: Unavailability) -> Self {
        Self::new(account, State::Unavailable { reason }, None)
    }
    pub fn id(&self) -> String {
        self.account.id()
    }
    pub fn provider(&self) -> ProviderId {
        self.account.provider
    }
    pub fn requires_scope_match(&self) -> bool {
        use ProviderId::*;
        matches!(
            self.provider(),
            Devin | Sub2api | NewAPI | Qoder | StepFun | Minimax | LlmProxy | LiteLLM | Bifrost
        )
    }
    pub fn reports_something(&self) -> bool {
        !self.windows.is_empty()
            || self.has_balance
            || (self.unit_balance.is_some()
                && matches!(
                    self.provider(),
                    ProviderId::Hyper | ProviderId::Meshy | ProviderId::Poe | ProviderId::Tripo
                ))
    }
    pub fn current(&self, now: Instant) -> Option<Self> {
        if self
            .observed_at
            .is_some_and(|at| now - at > TimeDelta::hours(24))
        {
            return None;
        }
        let mut copy = self.clone();
        let week = |w: &UsageWindow| w.kind == Kind::Weekly && w.scope.is_none();
        let whole = self.provider() == ProviderId::DimAgent;
        copy.windows.retain(|w| {
            w.resets_at.is_none_or(|at| at > now)
                && !(whole
                    && w.next_expiry.as_ref().is_some_and(|e| {
                        e.covers_remainder == Some(true) && e.lots.is_none() && e.at <= now
                    }))
        });
        if self.windows.iter().any(week) && !copy.windows.iter().any(week) {
            copy.product_share = None
        }
        copy.reports_something().then_some(copy)
    }
    pub fn headline_window(&self, pin: Option<&str>) -> Option<&UsageWindow> {
        self.windows
            .iter()
            .find(|w| Some(w.id.as_str()) == pin)
            .or_else(|| fullest(self.windows.iter()))
    }
    pub fn second_window(&self, pin: Option<&str>) -> Option<&UsageWindow> {
        let first = self.headline_window(pin)?;
        let rest = self.windows.iter().filter(|w| w.id != first.id);
        fullest(rest.clone().filter(|w| w.scope == first.scope)).or_else(|| fullest(rest))
    }
}
fn fullest<'a>(windows: impl Iterator<Item = &'a UsageWindow>) -> Option<&'a UsageWindow> {
    windows.reduce(|a, b| {
        if a.used_fraction < b.used_fraction {
            b
        } else {
            a
        }
    })
}
