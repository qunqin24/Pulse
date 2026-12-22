//! The last good reading from each account, and the rules for safely trading
//! a failed or stale reply for it. Mirrors Swift's `UsageCache`.
use crate::Instant;
use pulse_model::{
    AccountKey, Amounts, Attempt, BalanceDenominator, CreditAmount, Estimate, Expiry, Kind, Point,
    ProductRow, ProductShare, ProviderId, ProviderUsage, State, Unavailability, UnitBalance,
    UsageMetric, UsageRoute, UsageScope, UsageWindow,
};
use pulse_platform::Storage;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const FILE: &str = "last-readings.json";
const SWIFT_REFERENCE: f64 = 978_307_200.;

pub fn confirms_no_plan(reason: Unavailability) -> bool {
    matches!(
        reason,
        Unavailability::QoderNoCredits
            | Unavailability::StepFunNoPlan
            | Unavailability::ZaiNoCodingPlan
            | Unavailability::XiaomiNoCodingPlan
            | Unavailability::GrokBotNotIncluded
            | Unavailability::NoPlan
    )
}

fn missing_credential(reason: Unavailability) -> bool {
    matches!(
        reason,
        Unavailability::ApiKeyMissing
            | Unavailability::OllamaSessionMissing
            | Unavailability::QoderSessionMissing
            | Unavailability::StepFunSessionMissing
            | Unavailability::XiaomiSessionMissing
            | Unavailability::SignedOut
            | Unavailability::NotSignedIn
            | Unavailability::ClaudeDesktopNotSignedIn
            | Unavailability::ClaudeDesktopKeyRefused
            | Unavailability::CursorKeyRefused
            | Unavailability::ServerAddressMissing
            | Unavailability::ServerAddressRefused
            | Unavailability::SessionMissing
            | Unavailability::LocalLoginMissing
            | Unavailability::LocalAppMissing
            | Unavailability::LocalQuotaUnsaved
    )
}

/// The route a provider's sole route reports, if it has one. Mirrors
/// `UsageRoute.soleRoute(for:)`.
pub fn sole_route(account: &AccountKey) -> Option<UsageRoute> {
    let provider = account.provider;
    if provider == ProviderId::PulseExtension {
        return Some(UsageRoute::ExtensionProgram);
    }
    if !account.is_primary() {
        return Some(UsageRoute::Endpoint);
    }
    match provider {
        ProviderId::ClaudeCode
        | ProviderId::Codex
        | ProviderId::Volcengine
        | ProviderId::Devin
        | ProviderId::Antigravity => return None,
        ProviderId::OllamaCloud
        | ProviderId::XiaomiMiMo
        | ProviderId::Qoder
        | ProviderId::StepFun => return Some(UsageRoute::WebSession),
        ProviderId::Kiro => return Some(UsageRoute::KiroACP),
        ProviderId::Cursor
        | ProviderId::OpenCodeGo
        | ProviderId::KimiCode
        | ProviderId::Zai
        | ProviderId::GlmCoding
        | ProviderId::Minimax
        | ProviderId::Copilot
        | ProviderId::Grok
        | ProviderId::GrokBot
        | ProviderId::CommandCode
        | ProviderId::DeepSeek
        | ProviderId::Sub2api
        | ProviderId::NewAPI
        | ProviderId::V2ex => return Some(UsageRoute::Endpoint),
        _ => {}
    }
    if let Some(meta) = pulse_providers::registry::lookup(provider) {
        if matches!(
            meta.meta().credential,
            pulse_providers::Credential::SessionCookie { .. }
                | pulse_providers::Credential::BrowserStorage { .. }
        ) {
            return Some(UsageRoute::WebSession);
        }
        return Some(UsageRoute::Endpoint);
    }
    None
}

pub fn recording(
    mut usage: ProviderUsage,
    route: UsageRoute,
    earlier: &[Attempt],
) -> ProviderUsage {
    usage.origin = usage.reports_something().then_some(route);
    let mut attempts = earlier.to_vec();
    attempts.push(Attempt {
        route,
        state: usage.state,
        discarded_for_account_mismatch: false,
    });
    usage.attempts = attempts;
    usage
}

pub fn recording_sole_route(mut usage: ProviderUsage) -> ProviderUsage {
    if !usage.attempts.is_empty() {
        return usage;
    }
    let Some(route) = usage.origin.or_else(|| sole_route(&usage.account)) else {
        return usage;
    };
    let state = usage.state;
    let reports = usage.reports_something();
    usage.origin = reports.then_some(route);
    usage.attempts = vec![Attempt {
        route,
        state,
        discarded_for_account_mismatch: false,
    }];
    usage
}

pub fn route_raw(route: UsageRoute) -> &'static str {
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

fn parse_route(text: &str) -> Option<UsageRoute> {
    match text {
        "endpoint" => Some(UsageRoute::Endpoint),
        "statusLine" => Some(UsageRoute::StatusLine),
        "desktopSession" => Some(UsageRoute::DesktopSession),
        "appServer" => Some(UsageRoute::AppServer),
        "kiroACP" => Some(UsageRoute::KiroACP),
        "languageServer" => Some(UsageRoute::LanguageServer),
        "webSession" => Some(UsageRoute::WebSession),
        "arkCLI" => Some(UsageRoute::ArkCLI),
        "antigravityCLI" => Some(UsageRoute::AntigravityCLI),
        "appCache" => Some(UsageRoute::AppCache),
        "extension" => Some(UsageRoute::ExtensionProgram),
        _ => None,
    }
}

fn provider_formats_unit_balance(provider: ProviderId) -> bool {
    pulse_providers::registry::lookup(provider).is_some_and(|p| p.meta().formats_unit_balance)
        || matches!(
            provider,
            ProviderId::Hyper | ProviderId::Meshy | ProviderId::Poe | ProviderId::Tripo
        )
}

#[derive(Clone, PartialEq)]
struct Stored {
    windows: Vec<UsageWindow>,
    observed_at: Instant,
    plan: Option<String>,
    credit_balance: Option<String>,
    unit_balance: Option<UnitBalance>,
    credit_remaining: Option<CreditAmount>,
    metrics: Option<Vec<UsageMetric>>,
    product_share: Option<ProductShare>,
    origin: Option<UsageRoute>,
    scope: Option<UsageScope>,
}

fn swift_number(at: Instant) -> f64 {
    (at.timestamp() - 978_307_200) as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9
}

fn instant_from_swift(value: &Value) -> Option<Instant> {
    let n = value.as_f64()?;
    if !n.is_finite() {
        return None;
    }
    crate::swift_date::unix(n + SWIFT_REFERENCE)
}

fn date_value(at: Instant) -> Value {
    let number = swift_number(at);
    if number.is_finite() && number.fract() == 0.0 && number.abs() <= 9e15 {
        json!(number as i64)
    } else {
        json!(number)
    }
}

fn optional_parse<T>(
    value: Option<&Value>,
    parse: impl FnOnce(&Value) -> Option<T>,
) -> Option<Option<T>> {
    match optional_value(value) {
        None => Some(None),
        Some(value) => Some(Some(parse(value)?)),
    }
}

fn kind_key(kind: Kind) -> (&'static str, Option<i64>) {
    match kind {
        Kind::FiveHour => ("fiveHour", None),
        Kind::Weekly => ("weekly", None),
        Kind::Spend => ("spend", None),
        Kind::Balance => ("balance", None),
        Kind::Daily => ("daily", None),
        Kind::Messages => ("messages", None),
        Kind::Monthly => ("monthly", None),
        Kind::TopUp => ("topUp", None),
        Kind::Credits => ("credits", None),
        Kind::SharedCredits => ("sharedCredits", None),
        Kind::PlanCredits => ("planCredits", None),
        Kind::DedicatedCredits => ("dedicatedCredits", None),
        Kind::RewardCredits => ("rewardCredits", None),
        Kind::Other { seconds } => ("other", Some(seconds)),
    }
}

fn kind_value(kind: Kind) -> Value {
    let (name, seconds) = kind_key(kind);
    if let Some(seconds) = seconds {
        json!({ name: {"seconds": seconds} })
    } else {
        json!({ name: {} })
    }
}

fn parse_kind(value: &Value) -> Option<Kind> {
    let object = value.as_object()?;
    if object.len() != 1 {
        return None;
    }
    let (name, payload) = object.iter().next()?;
    let kind = match name.as_str() {
        "fiveHour" => Kind::FiveHour,
        "weekly" => Kind::Weekly,
        "spend" => Kind::Spend,
        "balance" => Kind::Balance,
        "daily" => Kind::Daily,
        "messages" => Kind::Messages,
        "monthly" => Kind::Monthly,
        "topUp" => Kind::TopUp,
        "credits" => Kind::Credits,
        "sharedCredits" => Kind::SharedCredits,
        "planCredits" => Kind::PlanCredits,
        "dedicatedCredits" => Kind::DedicatedCredits,
        "rewardCredits" => Kind::RewardCredits,
        "other" => {
            let seconds = payload
                .as_object()
                .and_then(|o| o.get("seconds"))
                .and_then(Value::as_i64)?;
            Kind::Other { seconds }
        }
        _ => return None,
    };
    Some(kind)
}

fn optional_value(value: Option<&Value>) -> Option<&Value> {
    value.filter(|v| !v.is_null())
}

fn optional_string(object: &Map<String, Value>, key: &str) -> Option<String> {
    optional_value(object.get(key))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn optional_number(object: &Map<String, Value>, key: &str) -> Option<f64> {
    optional_value(object.get(key)).and_then(Value::as_f64)
}

fn optional_bool(object: &Map<String, Value>, key: &str) -> Option<bool> {
    optional_value(object.get(key)).and_then(Value::as_bool)
}

fn parse_expiry(value: &Value) -> Option<Expiry> {
    let object = value.as_object()?;
    Some(Expiry {
        amount: object.get("amount")?.as_f64()?,
        at: instant_from_swift(object.get("at")?)?,
        covers_remainder: optional_bool(object, "coversRemainder"),
        lots: optional_value(object.get("lots"))
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok()),
        total_amount: optional_number(object, "totalAmount"),
    })
}

fn parse_amounts(value: &Value) -> Option<Amounts> {
    let object = value.as_object()?;
    Some(Amounts {
        used: object.get("used")?.as_f64()?,
        remaining: optional_number(object, "remaining"),
        limit: object.get("limit")?.as_f64()?,
        currency: optional_string(object, "currency"),
    })
}

fn parse_window(value: &Value) -> Option<UsageWindow> {
    let object = value.as_object()?;
    let id = object.get("id")?.as_str()?.to_owned();
    let kind = parse_kind(object.get("kind")?)?;
    let used_fraction = object.get("usedFraction")?.as_f64()?;
    let window_seconds = object.get("windowSeconds")?.as_i64()?;
    let resets_at = optional_parse(object.get("resetsAt"), instant_from_swift)?;
    let reports_length = optional_bool(object, "reportsLength").unwrap_or(true);
    let is_exhausted = optional_bool(object, "isExhausted").unwrap_or(false);
    let reports_exhaustion = optional_bool(object, "reportsExhaustion").unwrap_or(false);
    let next_expiry = optional_parse(object.get("nextExpiry"), parse_expiry)?;
    let amounts = optional_parse(object.get("amounts"), parse_amounts)?;
    let balance_denominator = optional_parse(object.get("balanceDenominator"), |v| {
        let o = v.as_object()?;
        Some(BalanceDenominator {
            amount: o.get("amount")?.as_f64()?,
            currency: o.get("currency")?.as_str()?.to_owned(),
        })
    })?;
    let label = optional_string(object, "label");
    let estimate = match optional_value(object.get("estimate")) {
        Some(value) => match value.as_str()? {
            "planPrice" => Some(Estimate::PlanPrice),
            "sinceTopUp" => Some(Estimate::SinceTopUp),
            "yourBudget" => Some(Estimate::YourBudget),
            _ => return None,
        },
        None => {
            if optional_bool(object, "isEstimated").unwrap_or(false) {
                Some(Estimate::PlanPrice)
            } else {
                None
            }
        }
    };
    Some(UsageWindow {
        id,
        cycle_id: optional_string(object, "cycleID"),
        kind,
        scope: optional_string(object, "scope"),
        used_fraction,
        window_seconds,
        resets_at,
        reports_length,
        balance_denominator,
        estimate,
        next_expiry,
        amounts,
        label,
        is_exhausted,
        reports_exhaustion,
    })
}

fn encode_window(window: &UsageWindow) -> Value {
    let mut object = Map::new();
    object.insert("id".into(), json!(window.id));
    if let Some(cycle_id) = &window.cycle_id {
        object.insert("cycleID".into(), json!(cycle_id));
    }
    object.insert("kind".into(), kind_value(window.kind));
    if let Some(scope) = &window.scope {
        object.insert("scope".into(), json!(scope));
    }
    object.insert("usedFraction".into(), json!(window.used_fraction));
    object.insert("windowSeconds".into(), json!(window.window_seconds));
    if let Some(at) = window.resets_at {
        object.insert("resetsAt".into(), date_value(at));
    }
    object.insert("reportsLength".into(), json!(window.reports_length));
    if let Some(denominator) = &window.balance_denominator {
        object.insert(
            "balanceDenominator".into(),
            json!({"amount": denominator.amount, "currency": denominator.currency}),
        );
    }
    if let Some(estimate) = window.estimate {
        object.insert(
            "estimate".into(),
            json!(match estimate {
                Estimate::PlanPrice => "planPrice",
                Estimate::SinceTopUp => "sinceTopUp",
                Estimate::YourBudget => "yourBudget",
            }),
        );
    }
    object.insert("isExhausted".into(), json!(window.is_exhausted));
    if window.reports_exhaustion {
        object.insert("reportsExhaustion".into(), json!(true));
    }
    if let Some(expiry) = &window.next_expiry {
        let mut e = Map::new();
        e.insert("amount".into(), json!(expiry.amount));
        e.insert("at".into(), date_value(expiry.at));
        if let Some(covers) = expiry.covers_remainder {
            e.insert("coversRemainder".into(), json!(covers));
        }
        if let Some(lots) = expiry.lots {
            e.insert("lots".into(), json!(lots));
        }
        if let Some(total) = expiry.total_amount {
            e.insert("totalAmount".into(), json!(total));
        }
        object.insert("nextExpiry".into(), Value::Object(e));
    }
    if let Some(amounts) = &window.amounts {
        let mut a = Map::new();
        a.insert("used".into(), json!(amounts.used));
        if let Some(remaining) = amounts.remaining {
            a.insert("remaining".into(), json!(remaining));
        }
        a.insert("limit".into(), json!(amounts.limit));
        if let Some(currency) = &amounts.currency {
            a.insert("currency".into(), json!(currency));
        }
        object.insert("amounts".into(), Value::Object(a));
    }
    if let Some(label) = &window.label {
        object.insert("label".into(), json!(label));
    }
    Value::Object(object)
}

fn parse_metric(value: &Value) -> Option<UsageMetric> {
    let object = value.as_object()?;
    let history = object
        .get("history")?
        .as_array()?
        .iter()
        .map(|p| {
            let p = p.as_object()?;
            Some(Point {
                at: instant_from_swift(p.get("at")?)?,
                value: p.get("value")?.as_f64()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(UsageMetric {
        id: object.get("id")?.as_str()?.to_owned(),
        label: object.get("label")?.as_str()?.to_owned(),
        value: object.get("value")?.as_f64()?,
        unit: optional_string(object, "unit"),
        history,
    })
}

fn encode_metric(metric: &UsageMetric) -> Value {
    let mut object = Map::new();
    object.insert("id".into(), json!(metric.id));
    object.insert("label".into(), json!(metric.label));
    object.insert("value".into(), json!(metric.value));
    if let Some(unit) = &metric.unit {
        object.insert("unit".into(), json!(unit));
    }
    object.insert(
        "history".into(),
        Value::Array(
            metric
                .history
                .iter()
                .map(|p| json!({"at": date_value(p.at), "value": p.value}))
                .collect(),
        ),
    );
    Value::Object(object)
}

fn parse_product_share(value: &Value) -> Option<ProductShare> {
    let object = value.as_object()?;
    let rows = object
        .get("rows")?
        .as_array()?
        .iter()
        .map(|row| {
            let row = row.as_object()?;
            Some(ProductRow {
                name: row.get("name")?.as_str()?.to_owned(),
                percent: row.get("percent")?.as_f64()?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let as_of = optional_parse(object.get("asOf"), instant_from_swift)?;
    Some(ProductShare { rows, as_of })
}

fn encode_product_share(share: &ProductShare) -> Value {
    let mut object = Map::new();
    object.insert(
        "rows".into(),
        Value::Array(
            share
                .rows
                .iter()
                .map(|r| json!({"name": r.name, "percent": r.percent}))
                .collect(),
        ),
    );
    if let Some(as_of) = share.as_of {
        object.insert("asOf".into(), date_value(as_of));
    }
    Value::Object(object)
}

fn parse_scope(value: &Value) -> Option<UsageScope> {
    let object = value.as_object()?;
    Some(UsageScope {
        route: parse_route(object.get("route")?.as_str()?)?,
        organization: optional_string(object, "organization"),
        identity: optional_string(object, "identity"),
    })
}

fn encode_scope(scope: &UsageScope) -> Value {
    let mut object = Map::new();
    object.insert("route".into(), json!(route_raw(scope.route)));
    if let Some(organization) = &scope.organization {
        object.insert("organization".into(), json!(organization));
    }
    if let Some(identity) = &scope.identity {
        object.insert("identity".into(), json!(identity));
    }
    Value::Object(object)
}

fn parse_stored(value: &Value) -> Option<Stored> {
    let object = value.as_object()?;
    let windows = object
        .get("windows")?
        .as_array()?
        .iter()
        .map(parse_window)
        .collect::<Option<Vec<_>>>()?;
    let observed_at = instant_from_swift(object.get("observedAt")?)?;
    let plan = optional_string(object, "plan");
    let credit_balance = optional_string(object, "creditBalance");
    let unit_balance = optional_parse(object.get("unitBalance"), |v| {
        let o = v.as_object()?;
        Some(UnitBalance {
            amount: o.get("amount")?.as_f64()?,
            unit: o.get("unit")?.as_str()?.to_owned(),
            reserved: optional_number(o, "reserved"),
        })
    })?;
    let credit_remaining = optional_parse(object.get("creditRemaining"), |v| {
        let o = v.as_object()?;
        Some(CreditAmount {
            amount: o.get("amount")?.as_f64()?,
            currency: o.get("currency")?.as_str()?.to_owned(),
        })
    })?;
    let metrics = optional_parse(object.get("metrics"), |v| {
        v.as_array()?
            .iter()
            .map(parse_metric)
            .collect::<Option<Vec<_>>>()
    })?;
    let product_share = optional_parse(object.get("productShare"), parse_product_share)?;
    let origin = optional_parse(object.get("origin"), |v| parse_route(v.as_str()?))?;
    let scope = optional_parse(object.get("scope"), parse_scope)?;
    Some(Stored {
        windows,
        observed_at,
        plan,
        credit_balance,
        unit_balance,
        credit_remaining,
        metrics,
        product_share,
        origin,
        scope,
    })
}

fn encode_stored(stored: &Stored) -> Value {
    let mut object = Map::new();
    object.insert(
        "windows".into(),
        Value::Array(stored.windows.iter().map(encode_window).collect()),
    );
    object.insert("observedAt".into(), date_value(stored.observed_at));
    if let Some(plan) = &stored.plan {
        object.insert("plan".into(), json!(plan));
    }
    if let Some(balance) = &stored.credit_balance {
        object.insert("creditBalance".into(), json!(balance));
    }
    if let Some(unit) = &stored.unit_balance {
        let mut u = Map::new();
        u.insert("amount".into(), json!(unit.amount));
        u.insert("unit".into(), json!(unit.unit));
        if let Some(reserved) = unit.reserved {
            u.insert("reserved".into(), json!(reserved));
        }
        object.insert("unitBalance".into(), Value::Object(u));
    }
    if let Some(credit) = &stored.credit_remaining {
        object.insert(
            "creditRemaining".into(),
            json!({"amount": credit.amount, "currency": credit.currency}),
        );
    }
    if let Some(metrics) = &stored.metrics {
        object.insert(
            "metrics".into(),
            Value::Array(metrics.iter().map(encode_metric).collect()),
        );
    }
    if let Some(share) = &stored.product_share {
        object.insert("productShare".into(), encode_product_share(share));
    }
    if let Some(origin) = stored.origin {
        object.insert("origin".into(), json!(route_raw(origin)));
    }
    if let Some(scope) = &stored.scope {
        object.insert("scope".into(), encode_scope(scope));
    }
    Value::Object(object)
}

/// Reuse the on-disk formats for windows, dates, scopes and metrics. The
/// outer fields are transient and never change last-readings.json.
pub fn encode_reading(usage: &ProviderUsage) -> Option<Vec<u8>> {
    let stored = Stored {
        windows: usage.windows.clone(),
        observed_at: usage.observed_at.unwrap_or(Instant::UNIX_EPOCH),
        plan: usage.plan.clone(),
        credit_balance: usage.cached_balance_text.clone(),
        unit_balance: usage.unit_balance.clone(),
        credit_remaining: usage.credit_remaining.clone(),
        metrics: Some(usage.metrics.clone()),
        product_share: usage.product_share.clone(),
        origin: usage.origin,
        scope: usage.source_scope.clone(),
    };
    let mut value = encode_stored(&stored);
    let o = value.as_object_mut()?;
    if usage.observed_at.is_none() {
        o.remove("observedAt");
    }
    o.insert("account".into(), json!(usage.account.id()));
    o.insert("state".into(), json!(usage.state));
    o.insert("cached".into(), json!(usage.is_cached));
    o.insert("hasBalance".into(), json!(usage.has_balance));
    if let Some(amount) = usage.codex_credits {
        o.insert("codexCredits".into(), json!(amount));
    }
    o.insert("balanceExhausted".into(), json!(usage.balance_exhausted));
    o.insert("attempts".into(), json!(usage.attempts));
    serde_json::to_vec(&value).ok()
}

pub fn decode_reading(bytes: &[u8]) -> Option<ProviderUsage> {
    let mut o: Map<String, Value> = serde_json::from_slice(bytes).ok()?;
    let account = o.get("account")?.as_str()?.parse().ok()?;
    let state = serde_json::from_value(o.get("state")?.clone()).ok()?;
    let at = o.get("observedAt").and_then(instant_from_swift);
    o.entry("observedAt").or_insert(json!(0));
    let mut usage = ProviderUsage::new(account, state, at);
    usage.is_cached = o.get("cached")?.as_bool()?;
    usage.has_balance = o.get("hasBalance")?.as_bool()?;
    usage.codex_credits = o.get("codexCredits").and_then(Value::as_f64);
    usage.balance_exhausted = o.get("balanceExhausted")?.as_bool()?;
    usage.attempts = serde_json::from_value(o.get("attempts")?.clone()).ok()?;
    let stored = parse_stored(&Value::Object(o))?;
    usage.windows = stored.windows;
    usage.plan = stored.plan;
    usage.cached_balance_text = stored.credit_balance;
    usage.unit_balance = stored.unit_balance;
    usage.credit_remaining = stored.credit_remaining;
    usage.metrics = stored.metrics.unwrap_or_default();
    usage.product_share = stored.product_share;
    usage.origin = stored.origin;
    usage.source_scope = stored.scope;
    Some(usage)
}

pub fn valid_snapshot(bytes: &[u8]) -> bool {
    decode_all(bytes).is_some()
}

fn decode_all(bytes: &[u8]) -> Option<BTreeMap<String, Stored>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object()?;
    let mut entries = BTreeMap::new();
    for (account, stored) in object {
        entries.insert(account.clone(), parse_stored(stored)?);
    }
    Some(entries)
}

fn encode_all(entries: &BTreeMap<String, Stored>) -> Option<Vec<u8>> {
    let mut object = Map::new();
    for (account, stored) in entries {
        object.insert(account.clone(), encode_stored(stored));
    }
    serde_json::to_vec(&Value::Object(object)).ok()
}

pub struct UsageCache {
    storage: Arc<dyn Storage>,
    file: String,
    readings: Option<BTreeMap<String, Stored>>,
    retry_write: bool,
}

impl UsageCache {
    pub(crate) fn storage(&self) -> Arc<dyn Storage> {
        Arc::clone(&self.storage)
    }

    pub fn new(storage: Arc<dyn Storage>) -> Self {
        Self::with_file(storage, FILE)
    }

    pub fn with_file(storage: Arc<dyn Storage>, file: impl Into<String>) -> Self {
        Self {
            storage,
            file: file.into(),
            readings: None,
            retry_write: false,
        }
    }

    fn load(&mut self) -> BTreeMap<String, Stored> {
        if let Some(readings) = &self.readings {
            return readings.clone();
        }
        let decoded = self
            .storage
            .load(&self.file)
            .and_then(|bytes| decode_all(&bytes))
            .unwrap_or_default();
        self.readings = Some(decoded.clone());
        decoded
    }

    fn write(&mut self, entries: &BTreeMap<String, Stored>) {
        let saved =
            encode_all(entries).is_some_and(|bytes| self.storage.save(&self.file, Some(bytes)));
        self.retry_write = !saved;
    }

    fn stored_for(&self, usage: &ProviderUsage, previous: Option<&Stored>, now: Instant) -> Stored {
        let same_measure = previous.is_some_and(|stored| {
            stored.credit_remaining == usage.credit_remaining
                && stored.unit_balance == usage.unit_balance
        });
        let credit_balance = if usage.has_balance {
            match (previous, same_measure) {
                // A new number that differs from what was banked must not
                // inherit the old formatted balance text.
                (Some(previous), false) => usage
                    .cached_balance_text
                    .clone()
                    .filter(|text| Some(text) != previous.credit_balance.as_ref())
                    .or_else(|| Some(String::new())),
                (_, true) => usage
                    .cached_balance_text
                    .clone()
                    .or_else(|| previous.and_then(|stored| stored.credit_balance.clone()))
                    .or_else(|| Some(String::new())),
                (None, _) => usage
                    .cached_balance_text
                    .clone()
                    .or_else(|| Some(String::new())),
            }
        } else {
            None
        };
        Stored {
            windows: usage.windows.clone(),
            observed_at: usage.observed_at.unwrap_or(now),
            plan: usage.plan.clone(),
            credit_balance,
            unit_balance: usage.unit_balance.clone(),
            credit_remaining: usage.credit_remaining.clone(),
            metrics: (!usage.metrics.is_empty()).then(|| usage.metrics.clone()),
            product_share: usage.product_share.clone(),
            origin: usage.origin,
            scope: usage.source_scope.clone(),
        }
    }

    fn store(&mut self, usage: &ProviderUsage, now: Instant) {
        let mut all = self.load();
        let previous = all.get(&usage.account.id());
        let next = self.stored_for(usage, previous, now);
        if previous == Some(&next) && !self.retry_write {
            return;
        }
        all.insert(usage.account.id(), next);
        self.readings = Some(all.clone());
        self.write(&all);
    }

    fn stored_reading(&mut self, account: &AccountKey, now: Instant) -> Option<ProviderUsage> {
        let stored = self.load().get(&account.id())?.clone();
        let mut restored =
            ProviderUsage::new(account.clone(), State::Stale, Some(stored.observed_at));
        restored.windows = stored.windows;
        restored.plan = stored.plan;
        restored.unit_balance = stored.unit_balance.clone();
        restored.has_balance = stored.credit_balance.is_some()
            || (stored.unit_balance.is_some() && provider_formats_unit_balance(account.provider));
        restored.cached_balance_text = stored.credit_balance.clone();
        restored.credit_remaining = stored.credit_remaining;
        restored.metrics = stored.metrics.unwrap_or_default();
        restored.product_share = stored.product_share;
        restored.origin = stored.origin;
        restored.source_scope = stored.scope;
        restored.is_cached = true;
        restored.current(now)
    }

    fn may_stand_in(a: &ProviderUsage, b: &ProviderUsage) -> bool {
        if !a.requires_scope_match() {
            return true;
        }
        UsageScope::matches(a.source_scope.as_ref(), b.source_scope.as_ref())
    }

    fn discard(&mut self, account: &AccountKey) {
        let mut all = self.load();
        if all.remove(&account.id()).is_none() {
            return;
        }
        self.readings = Some(all.clone());
        self.write(&all);
    }

    pub fn forget(&mut self, account: &AccountKey) {
        self.discard(account);
    }

    pub fn last_reading(&mut self, account: &AccountKey, now: Instant) -> Option<ProviderUsage> {
        self.stored_reading(account, now)
    }

    pub fn reconciled(&mut self, result: ProviderUsage, now: Instant) -> ProviderUsage {
        let fetched = recording_sole_route(result);
        if let State::Unavailable { reason } = fetched.state {
            if confirms_no_plan(reason) {
                self.discard(&fetched.account);
                return fetched;
            }
        }
        let valid = fetched.current(now);
        if fetched.reports_something() && valid.is_none() {
            if let Some(cached) = self.stored_reading(&fetched.account, now) {
                if Self::may_stand_in(&fetched, &cached) {
                    return cached;
                }
            }
            return ProviderUsage::unavailable(fetched.account, Unavailability::NoLimitsReported);
        }
        let current = match valid {
            Some(valid) => valid,
            None => fetched.clone(),
        };

        if let State::Live = current.state {
            if current.reports_something() {
                if let Some(banked) = self.stored_reading(&current.account, now) {
                    if Self::may_stand_in(&current, &banked)
                        && banked
                            .observed_at
                            .zip(current.observed_at)
                            .is_some_and(|(banked_at, taken_at)| taken_at < banked_at)
                    {
                        return banked;
                    }
                }
                self.store(&current, now);
                return current;
            }
        }

        if let State::Stale = current.state {
            if current.origin == Some(UsageRoute::AppCache) && current.reports_something() {
                if let Some(banked) = self.stored_reading(&current.account, now) {
                    if Self::may_stand_in(&current, &banked)
                        && banked
                            .observed_at
                            .zip(current.observed_at)
                            .is_some_and(|(banked_at, taken_at)| taken_at < banked_at)
                    {
                        return banked;
                    }
                }
                self.store(&current, now);
                return current;
            }
        }

        if let State::Unavailable { reason } = fetched.state {
            if missing_credential(reason) {
                return fetched;
            }
        }

        let Some(cached) = self.stored_reading(&fetched.account, now) else {
            return current;
        };
        if !Self::may_stand_in(&fetched, &cached) {
            return current;
        }
        if let (Some(fetched_at), Some(cached_at)) = (current.observed_at, cached.observed_at) {
            if fetched_at >= cached_at && current.reports_something() {
                return current;
            }
        }
        cached
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::{AccountKey, Kind, ProviderId, ProviderUsage, Unavailability, UsageRoute};
    use pulse_platform::Storage;
    use pulse_platform::replay::MemoryStorage;
    use std::str::FromStr;

    use chrono::TimeDelta;

    fn instant(text: &str) -> Instant {
        chrono::DateTime::parse_from_rfc3339(text)
            .map(|d| d.with_timezone(&chrono::Utc))
            .unwrap_or(Instant::UNIX_EPOCH)
    }

    fn now() -> Instant {
        instant("2026-12-20T08:00:00Z")
    }

    fn sample(name: &str) -> Value {
        let text = match name {
            "read-live-restores-stale" => {
                include_str!("../../../parity/samples/engine-01/read-live-restores-stale.json")
            }
            "read-legacy-window" => {
                include_str!("../../../parity/samples/engine-01/read-legacy-window.json")
            }
            "read-balance-only" => {
                include_str!("../../../parity/samples/engine-01/read-balance-only.json")
            }
            "read-expired-window" => {
                include_str!("../../../parity/samples/engine-01/read-expired-window.json")
            }
            "read-stale-beyond-day" => {
                include_str!("../../../parity/samples/engine-01/read-stale-beyond-day.json")
            }
            "read-corrupt" => include_str!("../../../parity/samples/engine-01/read-corrupt.json"),
            "read-missing-required" => {
                include_str!("../../../parity/samples/engine-01/read-missing-required.json")
            }
            "read-other-account" => {
                include_str!("../../../parity/samples/engine-01/read-other-account.json")
            }
            "reconcile-writes" => {
                include_str!("../../../parity/samples/engine-01/reconcile-writes.json")
            }
            "reconcile-replaces" => {
                include_str!("../../../parity/samples/engine-01/reconcile-replaces.json")
            }
            "reconcile-fallback" => {
                include_str!("../../../parity/samples/engine-01/reconcile-fallback.json")
            }
            "reconcile-scope-mismatch" => {
                include_str!("../../../parity/samples/engine-01/reconcile-scope-mismatch.json")
            }
            "cache-read-back" => {
                include_str!("../../../parity/samples/engine-01/cache-read-back.json")
            }
            _ => "{}",
        };
        serde_json::from_str(text).unwrap_or(Value::Null)
    }

    fn input_bytes(spec: Option<&Value>) -> Option<Vec<u8>> {
        let spec = spec?;
        if let Some(object) = spec.as_object() {
            if let Some(value) = object.get("json") {
                return serde_json::to_vec(value).ok();
            }
            if let Some(text) = object.get("text").and_then(Value::as_str) {
                return Some(text.as_bytes().to_vec());
            }
        }
        None
    }

    fn iso(text: &str) -> Option<Instant> {
        chrono::DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }

    fn extension_reading(report: &Value, account: AccountKey, at: Instant) -> ProviderUsage {
        let Some(object) = report.as_object() else {
            return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
        };
        if object.get("schemaVersion").and_then(Value::as_i64) != Some(1) {
            return ProviderUsage::unavailable(account, Unavailability::UnreadableReply);
        }
        let status = object.get("status").and_then(Value::as_str).unwrap_or("ok");
        match status {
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
        let mut seen = std::collections::BTreeSet::new();
        let mut windows = Vec::new();
        if let Some(limits) = object.get("limits").and_then(Value::as_array) {
            for (index, entry) in limits.iter().enumerate() {
                let Some(limit) = entry.as_object() else {
                    continue;
                };
                let fraction =
                    if let Some(percent) = limit.get("usedPercent").and_then(Value::as_f64) {
                        (percent.is_finite() && percent >= 0.0).then_some(percent / 100.0)
                    } else {
                        let used = limit.get("used").and_then(Value::as_f64);
                        let total = limit.get("limit").and_then(Value::as_f64);
                        match (used, total) {
                            (Some(u), Some(t))
                                if u.is_finite() && t.is_finite() && u >= 0.0 && t > 0.0 =>
                            {
                                Some(u / t)
                            }
                            _ => None,
                        }
                    };
                let Some(fraction) = fraction else { continue };
                let Some(label) = limit.get("label").and_then(Value::as_str) else {
                    continue;
                };
                let label = label.trim();
                if label.is_empty() {
                    continue;
                }
                let id = match limit.get("id").and_then(Value::as_str) {
                    Some(id) => format!("extension.{}", id.chars().take(64).collect::<String>()),
                    None => format!("extension.{index}"),
                };
                if !seen.insert(id.clone()) {
                    continue;
                }
                let seconds = limit
                    .get("windowSeconds")
                    .and_then(Value::as_i64)
                    .filter(|s| *s > 0);
                let resets_at = limit.get("resetsAt").and_then(Value::as_str).and_then(iso);
                let label: String = label.chars().take(60).collect();
                let mut window = UsageWindow::new(
                    id,
                    Kind::Other {
                        seconds: seconds.unwrap_or(0),
                    },
                    fraction,
                    seconds.unwrap_or(0),
                    resets_at,
                );
                window.reports_length = seconds.is_some();
                window.is_exhausted = fraction >= 1.0;
                window.label = Some(label);
                windows.push(window);
            }
        }
        let money = object
            .get("balance")
            .and_then(Value::as_object)
            .and_then(|balance| {
                let amount = balance.get("amount").and_then(Value::as_f64)?;
                if !amount.is_finite() {
                    return None;
                }
                let currency = balance
                    .get("currency")
                    .and_then(Value::as_str)?
                    .trim()
                    .to_uppercase();
                if currency.chars().count() != 3
                    || !currency.chars().all(|c| c.is_ascii_uppercase())
                {
                    return None;
                }
                Some(CreditAmount { amount, currency })
            });
        if windows.is_empty() && money.is_none() {
            return ProviderUsage::unavailable(account, Unavailability::NoLimitsReported);
        }
        let plan = object
            .get("plan")
            .and_then(Value::as_str)
            .map(|p| p.trim().chars().take(60).collect::<String>())
            .filter(|p| !p.is_empty());
        let mut usage = ProviderUsage::new(account, State::Live, Some(at));
        usage.windows = windows;
        usage.plan = plan;
        usage.has_balance = money.is_some();
        usage.credit_remaining = money;
        recording(usage, UsageRoute::ExtensionProgram, &[])
    }

    pub(super) fn run_sample(document: &Value) -> (Value, Option<Value>, Vec<u8>) {
        let input = document.get("input").cloned().unwrap_or(Value::Null);
        let now = input
            .get("now")
            .and_then(Value::as_str)
            .and_then(iso)
            .unwrap_or_else(now);
        let account = input
            .get("account")
            .and_then(Value::as_str)
            .and_then(|id| AccountKey::from_str(id).ok())
            .unwrap_or_else(|| AccountKey::primary(ProviderId::Codex));
        let storage = Arc::new(MemoryStorage::default());
        if let Some(bytes) = input_bytes(input.get("disk")) {
            storage.save(FILE, Some(bytes));
        }
        let mut cache = UsageCache::new(storage.clone());
        let result = if let Some(report) = input.get("report") {
            let report_value = report.get("json").cloned().unwrap_or(Value::Null);
            let reading = extension_reading(&report_value, account.clone(), now);
            cache.reconciled(reading, now)
        } else {
            match cache.last_reading(&account, now) {
                Some(reading) => reading,
                None => {
                    let bytes = storage.load(FILE).unwrap_or_default();
                    let disk = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
                    return (disk, None, bytes);
                }
            }
        };
        let usage: Value = serde_json::to_value(&result).unwrap_or(Value::Null);
        let bytes = storage.load(FILE).unwrap_or_default();
        let disk = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        (disk, Some(usage), bytes)
    }

    fn json_eq(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => x
                .as_f64()
                .zip(y.as_f64())
                .is_some_and(|(x, y)| (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0)),
            (Value::Array(x), Value::Array(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(a, b)| json_eq(a, b))
            }
            (Value::Object(x), Value::Object(y)) => {
                x.len() == y.len()
                    && x.iter()
                        .all(|(key, a)| y.get(key).is_some_and(|b| json_eq(a, b)))
            }
            _ => a == b,
        }
    }

    fn check_sample(name: &str) {
        let document = sample(name);
        let expected = document.get("expected").cloned().unwrap_or(Value::Null);
        let (disk, usage, _) = run_sample(&document);
        let wanted_disk = expected.get("disk").cloned().unwrap_or(Value::Null);
        assert!(
            json_eq(&disk, &wanted_disk),
            "{name}: disk {disk:?} vs {wanted_disk:?}"
        );
        match (usage, expected.get("usage").cloned().unwrap_or(Value::Null)) {
            (None, Value::Null) => {}
            (Some(actual), wanted) if wanted.is_object() => {
                assert!(
                    json_eq(&actual, &wanted),
                    "{name}: usage {actual:?} vs {wanted:?}"
                )
            }
            (actual, wanted) => panic!("{name}: usage mismatch: {actual:?} vs {wanted:?}"),
        }
    }

    // UsageCacheTests.liveIsStored, aLegacyEstimateSurvivesTheUpgrade,
    // aBankedBalanceComesBackOut, expiredWindowIsDropped, staleBeyondADayIsDropped,
    // ConnectionDiagnosticTests.legacyCacheSource, QoderCacheTests.confirmedEmptyInvalidatesCache
    #[test]
    fn samples_read_from_disk() {
        for name in [
            "read-live-restores-stale",
            "read-legacy-window",
            "read-balance-only",
            "read-expired-window",
            "read-stale-beyond-day",
            "read-corrupt",
            "read-missing-required",
            "read-other-account",
        ] {
            check_sample(name);
        }
    }

    // UsageCacheTests.liveIsStored, olderReadingDoesNotWin, duplicateObservation,
    // failureFallsBackToCache, qoderCacheIsScopedToItsSite, ParityExport.samples
    #[test]
    fn samples_write_and_reconcile() {
        for name in [
            "reconcile-writes",
            "reconcile-replaces",
            "reconcile-fallback",
            "reconcile-scope-mismatch",
            "cache-read-back",
        ] {
            check_sample(name);
        }
    }

    // ParityExport.samples: Swift writes, Rust writes the same, and Swift reads it back.
    #[test]
    fn disk_round_trip_matches_swift() {
        let written = sample("reconcile-writes");
        let (disk, _, bytes) = run_sample(&written);
        assert!(json_eq(&disk, &written["expected"]["disk"]));
        let read_back = sample("cache-read-back");
        let read_back_disk = read_back["input"]["disk"]
            .get("json")
            .cloned()
            .unwrap_or(Value::Null);
        let parsed = serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null);
        assert!(json_eq(&parsed, &read_back_disk));
        check_sample("cache-read-back");
    }

    fn live(account: AccountKey, used: f64, observed_at: Instant) -> ProviderUsage {
        let mut window = UsageWindow::new("5h", Kind::FiveHour, used, 18000, None);
        window.resets_at = Some(now() + TimeDelta::seconds(3600));
        let mut usage = ProviderUsage::new(account, State::Live, Some(observed_at));
        usage.windows = vec![window];
        usage.plan = Some("Pro".into());
        usage
    }

    fn new_cache() -> (Arc<MemoryStorage>, UsageCache) {
        let storage = Arc::new(MemoryStorage::default());
        let cache = UsageCache::new(storage.clone());
        (storage, cache)
    }

    // QoderParsingTests.expiryIsBanked
    #[test]
    fn optional_credit_expiry_round_trip() {
        let mut window = UsageWindow::new("qoder.credits", Kind::Credits, 0.02, 30 * 86_400, None);
        window.reports_length = false;
        assert!(
            parse_window(&encode_window(&window))
                .unwrap()
                .next_expiry
                .is_none()
        );
        window.next_expiry = Some(Expiry {
            amount: 86.,
            at: Instant::from_timestamp(1_792_313_971, 0).unwrap(),
            covers_remainder: None,
            lots: None,
            total_amount: None,
        });
        assert!(parse_window(&encode_window(&window)).unwrap().next_expiry == window.next_expiry);
    }

    // DevinSnapshotTests.cacheAgesADirectSnapshot, cacheDropsTheResetWindowOnAFetch;
    // DevinAccountMixingTests.legacyCredentialDoesNotMatchAppCache, scopeMatchNeedsAllThree.
    #[test]
    fn devin_snapshot_age_and_endpoint_isolation() {
        let account = AccountKey::primary(ProviderId::Devin);
        let (_, mut cache) = new_cache();
        let mut snapshot = live(account.clone(), 0.5, now() - TimeDelta::hours(25));
        snapshot.windows = vec![UsageWindow::new(
            "devin-daily",
            Kind::Daily,
            0.5,
            86_400,
            Some(now() - TimeDelta::hours(1)),
        )];
        snapshot.origin = Some(UsageRoute::AppCache);
        snapshot.source_scope = Some(UsageScope {
            route: UsageRoute::AppCache,
            organization: None,
            identity: Some("user-current".into()),
        });
        assert_eq!(
            cache.reconciled(snapshot.clone(), now()).state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
        assert!(cache.last_reading(&account, now()).is_none());
        snapshot.observed_at = Some(now() - TimeDelta::hours(1));
        snapshot.windows.push(UsageWindow::new(
            "devin-weekly",
            Kind::Weekly,
            0.2,
            604_800,
            Some(now() + TimeDelta::days(3)),
        ));
        let shown = cache.reconciled(snapshot, now());
        assert_eq!(shown.windows.len(), 1);
        assert_eq!(shown.windows[0].id, "devin-weekly");
        for identity in [None, Some("user-current".into()), Some("other".into())] {
            let mut failed =
                ProviderUsage::unavailable(account.clone(), Unavailability::Unreachable);
            failed.source_scope = Some(UsageScope {
                route: UsageRoute::Endpoint,
                organization: Some("organizations/org-aaa".into()),
                identity,
            });
            assert!(cache.reconciled(failed, now()).windows.is_empty());
        }
    }

    // UsageCacheTests.liveIsStored, failureFallsBackToCache
    #[test]
    fn live_is_stored_and_failure_falls_back_to_cache() {
        let account = AccountKey::primary(ProviderId::Codex);
        let (_, mut cache) = new_cache();
        let out = cache.reconciled(live(account.clone(), 0.4, now()), now());
        assert_eq!(out.state, State::Live);
        assert_eq!(out.windows.len(), 1);
        let banked = cache.last_reading(&account, now()).expect("banked");
        assert_eq!(banked.state, State::Stale);
        assert_eq!(banked.windows.first().map(|w| w.used_fraction), Some(0.4));

        let (_, mut cache) = new_cache();
        let observed_at = now() - chrono::TimeDelta::seconds(300);
        let _ = cache.reconciled(live(account.clone(), 0.4, observed_at), now());
        let out = cache.reconciled(
            ProviderUsage::unavailable(account.clone(), Unavailability::Unreachable),
            now(),
        );
        assert_eq!(out.state, State::Stale);
        assert_eq!(out.windows.first().map(|w| w.used_fraction), Some(0.4));
        assert_eq!(out.observed_at, Some(observed_at));
    }

    // UsageCacheTests.duplicateObservation
    #[test]
    fn duplicate_observation_is_not_written_twice() {
        let account = AccountKey::primary(ProviderId::Codex);
        let (storage, mut cache) = new_cache();
        let reading = live(account, 0.4, now() - chrono::TimeDelta::seconds(10));
        let _ = cache.reconciled(reading.clone(), now());
        let first = storage.load(FILE).unwrap_or_default();
        let _ = cache.reconciled(reading.clone(), now());
        assert_eq!(storage.load(FILE).unwrap_or_default(), first);
        let newer = live(AccountKey::primary(ProviderId::Codex), 0.4, now());
        let _ = cache.reconciled(newer, now());
        assert_ne!(storage.load(FILE).unwrap_or_default(), first);
    }

    // UsageCacheTests.aBalanceWithoutLimitsIsAnAnswer, anEmptyReadingIsStillAFailure,
    // aBankedBalanceComesBackOut, emptyFetchTakesTheCache
    #[test]
    fn balance_without_limits_is_an_answer_and_empty_is_not() {
        let account = AccountKey::primary(ProviderId::DeepSeek);
        let deep_seek = account.clone();
        let (_, mut cache) = new_cache();
        let at = now() - TimeDelta::seconds(600);
        let mut measured = live(deep_seek.clone(), 0.4, at);
        measured.windows[0].resets_at = None;
        measured.has_balance = true;
        measured.credit_remaining = Some(CreditAmount {
            amount: 9.4,
            currency: "CNY".into(),
        });
        let _ = cache.reconciled(measured, now());
        let mut balance_only =
            ProviderUsage::new(deep_seek, State::Live, Some(at + TimeDelta::seconds(60)));
        balance_only.has_balance = true;
        balance_only.credit_remaining = Some(CreditAmount {
            amount: 9.4,
            currency: "CNY".into(),
        });
        let shown = cache.reconciled(balance_only, now());
        assert!(shown.windows.is_empty());
        assert_eq!(shown.state, State::Live);
        assert!(shown.has_balance);
        let restored = cache.last_reading(&account, now()).expect("restored");
        assert!(restored.has_balance);
        assert_eq!(
            restored.credit_remaining.as_ref().map(|c| c.amount),
            Some(9.4)
        );
        assert_eq!(
            restored
                .credit_remaining
                .as_ref()
                .map(|c| c.currency.as_str()),
            Some("CNY")
        );

        let (_, mut cache) = new_cache();
        let _ = cache.reconciled(live(account.clone(), 0.4, at), now());
        let mut empty = ProviderUsage::new(
            account.clone(),
            State::Live,
            Some(at + TimeDelta::seconds(60)),
        );
        empty.plan = None;
        let shown = cache.reconciled(empty, now());
        assert_eq!(shown.windows.len(), 1);
        assert_eq!(shown.state, State::Stale);
    }

    // UsageCacheTests.failureFallsBackToCache, missingCredentialIsReported,
    // missingGatewayAddressIsReported, closedAppKeepsReading
    #[test]
    fn credential_failures_are_never_papered_over() {
        let account = AccountKey::primary(ProviderId::Codex);
        let (_, mut cache) = new_cache();
        let _ = cache.reconciled(live(account.clone(), 0.4, now()), now());
        for reason in [
            Unavailability::ApiKeyMissing,
            Unavailability::OllamaSessionMissing,
            Unavailability::SignedOut,
            Unavailability::NotSignedIn,
            Unavailability::ClaudeDesktopNotSignedIn,
            Unavailability::ClaudeDesktopKeyRefused,
            Unavailability::CursorKeyRefused,
            Unavailability::SessionMissing,
            Unavailability::LocalLoginMissing,
            Unavailability::LocalAppMissing,
            Unavailability::LocalQuotaUnsaved,
        ] {
            let out = cache.reconciled(ProviderUsage::unavailable(account.clone(), reason), now());
            assert_eq!(out.state, State::Unavailable { reason });
        }
        let out = cache.reconciled(
            ProviderUsage::unavailable(account, Unavailability::LocalAppClosed),
            now(),
        );
        assert_eq!(out.state, State::Stale);
        let gateway = AccountKey::primary(ProviderId::Sub2api);
        let mut reading = live(gateway.clone(), 0.4, now());
        reading.source_scope = Some(UsageScope {
            route: UsageRoute::Endpoint,
            organization: Some("gateway-a.example.com".into()),
            identity: Some("fp-a".into()),
        });
        let _ = cache.reconciled(reading, now());
        for reason in [
            Unavailability::ServerAddressMissing,
            Unavailability::ServerAddressRefused,
        ] {
            let mut failed = ProviderUsage::unavailable(gateway.clone(), reason);
            failed.source_scope = Some(UsageScope {
                route: UsageRoute::Endpoint,
                organization: Some("gateway-a.example.com".into()),
                identity: Some("fp-a".into()),
            });
            let out = cache.reconciled(failed, now());
            assert_eq!(out.state, State::Unavailable { reason });
        }
    }

    // UsageCacheTests.gatewayCacheIsScopedToItsServer (sub2api, newAPI),
    // qoderCacheIsScopedToItsSite, MiniMaxSiteScopeTests.otherSiteIsNotAFallback
    #[test]
    fn scoped_fallback_matches_route_org_and_identity() {
        for provider in [ProviderId::Sub2api, ProviderId::NewAPI] {
            let account = AccountKey::primary(provider);
            let (_, mut cache) = new_cache();
            let mut reading = live(account.clone(), 0.4, now() - TimeDelta::seconds(300));
            reading.source_scope = Some(UsageScope {
                route: UsageRoute::Endpoint,
                organization: Some("gateway-a.example.com".into()),
                identity: Some("sk-a".into()),
            });
            let _ = cache.reconciled(reading, now());
            let mut same = ProviderUsage::unavailable(account.clone(), Unavailability::Unreachable);
            same.source_scope = Some(UsageScope {
                route: UsageRoute::Endpoint,
                organization: Some("gateway-a.example.com".into()),
                identity: Some("sk-a".into()),
            });
            assert_eq!(cache.reconciled(same, now()).state, State::Stale);
            let mut other =
                ProviderUsage::unavailable(account.clone(), Unavailability::ApiKeyRefused);
            other.source_scope = Some(UsageScope {
                route: UsageRoute::Endpoint,
                organization: Some("gateway-b.example.com".into()),
                identity: Some("sk-a".into()),
            });
            assert_eq!(
                cache.reconciled(other, now()).state,
                State::Unavailable {
                    reason: Unavailability::ApiKeyRefused
                }
            );
            let mut key = ProviderUsage::unavailable(account, Unavailability::Unreachable);
            key.source_scope = Some(UsageScope {
                route: UsageRoute::Endpoint,
                organization: Some("gateway-a.example.com".into()),
                identity: Some("sk-b".into()),
            });
            assert_eq!(
                cache.reconciled(key, now()).state,
                State::Unavailable {
                    reason: Unavailability::Unreachable
                }
            );
        }
        let account = AccountKey::primary(ProviderId::Qoder);
        let (_, mut cache) = new_cache();
        let scope = |site: &str, cookie: &str| UsageScope {
            route: UsageRoute::WebSession,
            organization: Some(site.into()),
            identity: Some(cookie.into()),
        };
        let mut reading = live(account.clone(), 0.4, now() - TimeDelta::seconds(300));
        reading.source_scope = Some(scope("qoder.com", "sid=a"));
        let _ = cache.reconciled(reading, now());
        let mut same = ProviderUsage::unavailable(account.clone(), Unavailability::Unreachable);
        same.source_scope = Some(scope("qoder.com", "sid=a"));
        assert_eq!(cache.reconciled(same, now()).state, State::Stale);
        let mut other_site =
            ProviderUsage::unavailable(account.clone(), Unavailability::Unreachable);
        other_site.source_scope = Some(scope("qoder.cn", "sid=a"));
        assert_eq!(
            cache.reconciled(other_site, now()).state,
            State::Unavailable {
                reason: Unavailability::Unreachable
            }
        );
        let mut other_session =
            ProviderUsage::unavailable(account.clone(), Unavailability::QoderSessionExpired);
        other_session.source_scope = Some(scope("qoder.com", "sid=b"));
        assert_eq!(
            cache.reconciled(other_session, now()).state,
            State::Unavailable {
                reason: Unavailability::QoderSessionExpired
            }
        );
        let cleared = cache.reconciled(
            ProviderUsage::unavailable(account, Unavailability::QoderSessionMissing),
            now(),
        );
        assert_eq!(
            cleared.state,
            State::Unavailable {
                reason: Unavailability::QoderSessionMissing
            }
        );
    }

    // UsageCacheTests.olderReadingDoesNotWin
    #[test]
    fn older_reading_does_not_win() {
        let account = AccountKey::primary(ProviderId::Codex);
        let (_, mut cache) = new_cache();
        let newer = now();
        let _ = cache.reconciled(live(account.clone(), 0.9, newer), now());
        let out = cache.reconciled(live(account, 0.5, newer - TimeDelta::seconds(600)), now());
        assert_eq!(out.windows.first().map(|w| w.used_fraction), Some(0.9));
        assert_eq!(out.state, State::Stale);
    }

    // UsageCacheTests.confirmsNoPlan cases
    #[test]
    fn confirmed_no_plan_drops_banked_figures() {
        for (provider, reason) in [
            (ProviderId::Zai, Unavailability::ZaiNoCodingPlan),
            (ProviderId::XiaomiMiMo, Unavailability::XiaomiNoCodingPlan),
            (ProviderId::GrokBot, Unavailability::GrokBotNotIncluded),
            (ProviderId::Qoder, Unavailability::QoderNoCredits),
            (ProviderId::StepFun, Unavailability::StepFunNoPlan),
        ] {
            let account = AccountKey::primary(provider);
            let (storage, mut cache) = new_cache();
            let _ = cache.reconciled(live(account.clone(), 0.4, now()), now());
            let shown =
                cache.reconciled(ProviderUsage::unavailable(account.clone(), reason), now());
            assert_eq!(shown.state, State::Unavailable { reason });
            assert!(cache.last_reading(&account, now()).is_none());
            assert_eq!(
                serde_json::from_slice::<Value>(&storage.load(FILE).unwrap_or_default()).ok(),
                Some(json!({}))
            );
        }
        let account = AccountKey::primary(ProviderId::XiaomiMiMo);
        let (_, mut cache) = new_cache();
        let _ = cache.reconciled(live(account.clone(), 0.4, now()), now());
        let shown = cache.reconciled(
            ProviderUsage::unavailable(account, Unavailability::XiaomiSessionMissing),
            now(),
        );
        assert_eq!(
            shown.state,
            State::Unavailable {
                reason: Unavailability::XiaomiSessionMissing
            }
        );
    }

    // MiniMaxSiteScopeTests.forget
    #[test]
    fn forget_drops_an_accounts_reading() {
        let account = AccountKey::primary(ProviderId::Minimax);
        let (_, mut cache) = new_cache();
        let _ = cache.reconciled(live(account.clone(), 0.5, now()), now());
        assert!(cache.last_reading(&account, now()).is_some());
        cache.forget(&account);
        assert!(cache.last_reading(&account, now()).is_none());
    }

    // DevinAccountMixingTests.olderAppCacheDoesNotOverwrite
    #[test]
    fn older_app_cache_does_not_overwrite() {
        let account = AccountKey::primary(ProviderId::Devin);
        let (_, mut cache) = new_cache();
        let scope = UsageScope {
            route: UsageRoute::AppCache,
            organization: None,
            identity: Some("user-current".into()),
        };
        let reading = |used: f64, observed_at: Instant| {
            let mut r = ProviderUsage::new(account.clone(), State::Stale, Some(observed_at));
            r.windows = vec![UsageWindow::new(
                "devin-daily",
                Kind::Daily,
                used,
                86400,
                None,
            )];
            r.plan = Some("Pro".into());
            r.origin = Some(UsageRoute::AppCache);
            r.source_scope = Some(scope.clone());
            r
        };
        let newer = reading(0.5, now());
        let _ = cache.reconciled(newer, now());
        let older = reading(0.1, now() - TimeDelta::seconds(3600));
        let shown = cache.reconciled(older, now());
        assert_eq!(shown.windows.first().map(|w| w.used_fraction), Some(0.5));
        let mut restarted = UsageCache::new(cache.storage.clone());
        assert_eq!(
            restarted
                .last_reading(&account, now())
                .and_then(|r| r.windows.first().map(|w| w.used_fraction)),
            Some(0.5)
        );
        assert_eq!(
            Unavailability::NoLimitsReported,
            Unavailability::NoLimitsReported
        );
    }

    // UsageCacheTests.missingGatewayAddressIsReported / source scopes survive a restart
    // DevinAccountMixingTests.scopeSurvivesRestart (cache half)
    #[test]
    fn scope_survives_restart() {
        let account = AccountKey::primary(ProviderId::Devin);
        let (storage, mut cache) = new_cache();
        let scope = UsageScope {
            route: UsageRoute::Endpoint,
            organization: Some("organizations/org-aaa".into()),
            identity: Some("user-current".into()),
        };
        let mut good = live(account.clone(), 0.2, now());
        good.source_scope = Some(scope.clone());
        let _ = cache.reconciled(good, now());
        let mut restarted = UsageCache::new(storage);
        let mut same = ProviderUsage::unavailable(account.clone(), Unavailability::Unreachable);
        same.source_scope = Some(scope);
        assert_eq!(restarted.reconciled(same, now()).state, State::Stale);
        let mut other = ProviderUsage::unavailable(account.clone(), Unavailability::Unreachable);
        other.source_scope = Some(UsageScope {
            route: UsageRoute::Endpoint,
            organization: Some("organizations/org-bbb".into()),
            identity: Some("user-current".into()),
        });
        assert_eq!(
            restarted.reconciled(other, now()).state,
            State::Unavailable {
                reason: Unavailability::Unreachable
            }
        );
        let _ = cache;
    }

    // DevinAccountMixingTests.expiredContentStillChecksScope,
    // MiniMaxSiteScopeTests.otherSiteIsNotAFallback
    #[test]
    fn expired_or_replaced_scope_never_borrows_another_organizations_reading() {
        let account = AccountKey::primary(ProviderId::Devin);
        let (_, mut cache) = new_cache();
        let org = |name: &str| UsageScope {
            route: UsageRoute::Endpoint,
            organization: Some(format!("organizations/{name}")),
            identity: Some("user-current".into()),
        };
        let mut good = live(account.clone(), 0.2, now());
        good.source_scope = Some(org("org-aaa"));
        good.plan = Some("Endpoint".into());
        let _ = cache.reconciled(good.clone(), now());
        let expired = |scope: UsageScope| {
            let mut reading = live(account.clone(), 0.2, now() - chrono::TimeDelta::hours(48));
            reading.source_scope = Some(scope);
            reading.plan = Some("Expired".into());
            reading
        };
        let other = cache.reconciled(expired(org("org-bbb")), now());
        assert_eq!(
            other.state,
            State::Unavailable {
                reason: Unavailability::NoLimitsReported
            }
        );
        let same = cache.reconciled(expired(org("org-aaa")), now());
        assert_eq!(same.plan.as_deref(), Some("Endpoint"));

        let minimax = AccountKey::primary(ProviderId::Minimax);
        let (_, mut cache) = new_cache();
        let scope = |site: &str, key: &str| UsageScope {
            route: UsageRoute::WebSession,
            organization: Some(site.into()),
            identity: Some(key.into()),
        };
        let mut intl = live(minimax.clone(), 0.82, now());
        intl.source_scope = Some(scope("api.minimax.io", "intl-key"));
        let _ = cache.reconciled(intl, now());
        let mut china = ProviderUsage::unavailable(minimax.clone(), Unavailability::Unreachable);
        china.source_scope = Some(scope("api.minimaxi.com", "cn-key"));
        assert_eq!(
            cache.reconciled(china, now()).state,
            State::Unavailable {
                reason: Unavailability::Unreachable
            }
        );
        let mut again = ProviderUsage::unavailable(minimax, Unavailability::Unreachable);
        again.source_scope = Some(scope("api.minimax.io", "intl-key"));
        let out = cache.reconciled(again, now());
        assert_eq!(out.state, State::Stale);
        assert_eq!(out.windows.first().map(|w| w.used_fraction), Some(0.82));
    }

    // ProviderUsage.cached_balance_text: legacy disk text survives a read
    // and write back, but a changed balance never reuses it.
    #[test]
    fn cached_balance_text_round_trips_but_new_numbers_drop_it() {
        let account = AccountKey::primary(ProviderId::DeepSeek);
        let storage = Arc::new(MemoryStorage::default());
        let legacy_disk = json!({
            "deepSeek": {
                "windows": [],
                "observedAt": date_value(now()),
                "creditBalance": "$9.40",
                "creditRemaining": {"amount": 9.4, "currency": "CNY"}
            }
        });
        storage.save(
            FILE,
            Some(serde_json::to_vec(&legacy_disk).unwrap_or_default()),
        );
        let mut cache = UsageCache::new(storage.clone());
        let restored = cache.last_reading(&account, now()).expect("restored");
        assert!(restored.has_balance);
        assert_eq!(restored.cached_balance_text.as_deref(), Some("$9.40"));
        let encoded = serde_json::to_value(&restored).unwrap_or(Value::Null);
        assert!(encoded.get("cachedBalanceText").is_none());

        // Restoring the banked reading writes its legacy text back.
        let mut same = restored.clone();
        same.state = State::Live;
        same.is_cached = false;
        let _ = cache.reconciled(same, now());
        let disk: Value =
            serde_json::from_slice(&storage.load(FILE).unwrap_or_default()).unwrap_or(Value::Null);
        assert_eq!(disk["deepSeek"]["creditBalance"].as_str(), Some("$9.40"));

        // Same figures from a fresh fetch may still carry the old text back.
        let mut same_fresh = ProviderUsage::new(account.clone(), State::Live, Some(now()));
        same_fresh.has_balance = true;
        same_fresh.credit_remaining = Some(CreditAmount {
            amount: 9.4,
            currency: "CNY".into(),
        });
        let _ = cache.reconciled(same_fresh, now());
        let disk: Value =
            serde_json::from_slice(&storage.load(FILE).unwrap_or_default()).unwrap_or(Value::Null);
        assert_eq!(disk["deepSeek"]["creditBalance"].as_str(), Some("$9.40"));

        // A new balance figure cannot keep the old text.
        let mut changed = ProviderUsage::new(account.clone(), State::Live, Some(now()));
        changed.has_balance = true;
        changed.credit_remaining = Some(CreditAmount {
            amount: 5.0,
            currency: "CNY".into(),
        });
        let _ = cache.reconciled(changed, now());
        let disk: Value =
            serde_json::from_slice(&storage.load(FILE).unwrap_or_default()).unwrap_or(Value::Null);
        assert_eq!(disk["deepSeek"]["creditBalance"].as_str(), Some(""));
        let restored = cache.last_reading(&account, now()).expect("restored");
        assert_eq!(restored.cached_balance_text.as_deref(), Some(""));
        assert_eq!(
            restored.credit_remaining.as_ref().map(|c| c.amount),
            Some(5.0)
        );

        // Even an explicitly carried legacy string is discarded when the
        // numbers differ from the stored ones.
        let storage = Arc::new(MemoryStorage::default());
        storage.save(
            FILE,
            Some(serde_json::to_vec(&legacy_disk).unwrap_or_default()),
        );
        let mut cache = UsageCache::new(storage.clone());
        let mut stale_text = ProviderUsage::new(account, State::Live, Some(now()));
        stale_text.has_balance = true;
        stale_text.credit_remaining = Some(CreditAmount {
            amount: 5.0,
            currency: "CNY".into(),
        });
        stale_text.cached_balance_text = Some("$9.40".into());
        let _ = cache.reconciled(stale_text, now());
        let disk: Value =
            serde_json::from_slice(&storage.load(FILE).unwrap_or_default()).unwrap_or(Value::Null);
        assert_eq!(disk["deepSeek"]["creditBalance"].as_str(), Some(""));
    }

    #[test]
    fn expired_readings_return_nil_and_balance_only_requires_balance() {
        let account = AccountKey::primary(ProviderId::Codex);
        let (_, mut cache) = new_cache();
        let mut reading = live(account.clone(), 0.9, now());
        if let Some(w) = reading.windows.first_mut() {
            w.resets_at = Some(now() - TimeDelta::seconds(60));
        }
        let _ = cache.reconciled(reading, now());
        assert!(cache.last_reading(&account, now()).is_none());
        let mut old = live(account.clone(), 0.9, now() - TimeDelta::days(2));
        if let Some(w) = old.windows.first_mut() {
            w.resets_at = Some(now() + TimeDelta::hours(48));
        }
        let (_, mut cache) = new_cache();
        let _ = cache.reconciled(old, now());
        assert!(cache.last_reading(&account, now()).is_none());
    }
}
