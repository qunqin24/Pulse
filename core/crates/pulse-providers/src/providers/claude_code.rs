use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use pulse_model::{
    AccountKey, Attempt, Instant, Kind, ProductRow, ProductShare, ProviderId, ProviderUsage, State,
    Unavailability, UsageRoute, UsageSource, UsageWindow,
};
use pulse_platform::{Command, Headers, Request, Storage};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

pub struct ClaudeCode;

static META: ProviderMeta = ProviderMeta {
    id: ProviderId::ClaudeCode,
    display_name: "Claude Code",
    billing: Billing::Subscription,
    icon_resource: "claude",
    credential: Credential::LocalLogin,
    brand_colour: Some(0xD97757),
    routes: &[
        UsageSource::Automatic,
        UsageSource::Endpoint,
        UsageSource::Tooling,
        UsageSource::DesktopApp,
    ],
    sites: &[],
    setup_slug: "claude-code",
    discovery_paths: &[
        ".claude",
        "Library/Application Support/Claude",
        "/Applications/Claude.app",
        "Applications/Claude.app",
    ],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[async_trait]
impl UsageProvider for ClaudeCode {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        if !ctx.account.is_primary() {
            return added_account(&ctx).await;
        }
        match ctx.source {
            UsageSource::Tooling => tooling_source(&ctx),
            UsageSource::DesktopApp => desktop_source(&ctx).await,
            UsageSource::Endpoint => endpoint_source(&ctx).await,
            _ => automatic(&ctx).await,
        }
    }
}

fn now(ctx: &FetchContext<'_>) -> Instant {
    ctx.env.clock.now()
}

fn timestamp(at: Instant) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn parse_memo_time(text: &str) -> Option<Instant> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

fn parse_iso8601(text: &str) -> Option<Instant> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

fn instant_from_seconds(seconds: f64) -> Option<Instant> {
    if !seconds.is_finite() {
        return None;
    }
    let whole = seconds.floor();
    let mut secs = whole as i64;
    let mut nanos = ((seconds - whole) * 1_000_000_000.0).round() as i64;
    if nanos >= 1_000_000_000 {
        secs = secs.checked_add(1)?;
        nanos -= 1_000_000_000;
    }
    if nanos < 0 {
        secs = secs.checked_sub(1)?;
        nanos += 1_000_000_000;
    }
    Instant::from_timestamp(secs, nanos as u32)
}

fn number(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64)
}

fn json_object(bytes: &[u8]) -> Option<Map<String, Value>> {
    match serde_json::from_slice::<Value>(bytes).ok()? {
        Value::Object(root) => Some(root),
        _ => None,
    }
}

/// `as? [[String: Any]]` fails as a whole when any element is not an object.
fn objects(value: Option<&Value>) -> Option<Vec<&Map<String, Value>>> {
    value?.as_array()?.iter().map(Value::as_object).collect()
}

fn is_spent(node: &Map<String, Value>) -> bool {
    if node
        .get("locked_reason")
        .is_some_and(|value| !value.is_null())
    {
        return true;
    }
    let Some(severity) = node.get("severity").and_then(Value::as_str) else {
        return false;
    };
    let severity = severity.to_lowercase();
    !matches!(
        severity.as_str(),
        "normal" | "ok" | "none" | "healthy" | "warning" | "warn"
    )
}

fn window_from_limit(limit: &Map<String, Value>) -> Option<UsageWindow> {
    let kind_name = limit.get("kind")?.as_str()?;
    let percent = number(limit.get("percent"))?;
    let (kind, seconds) = match kind_name {
        "session" => (Kind::FiveHour, 5 * 3600),
        "weekly_all" | "weekly_scoped" => (Kind::Weekly, 7 * 86_400),
        _ => return None,
    };
    let scope = limit
        .get("scope")
        .and_then(Value::as_object)
        .and_then(|scope| scope.get("model"))
        .and_then(Value::as_object)
        .and_then(|model| model.get("display_name"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    let id = format!(
        "claudeCode.{}.{}",
        kind_name,
        scope.as_deref().unwrap_or("all")
    );
    let resets_at = limit
        .get("resets_at")
        .and_then(Value::as_str)
        .and_then(parse_iso8601);
    let mut window = UsageWindow::new(id, kind, percent / 100.0, seconds, resets_at);
    window.scope = scope;
    window.is_exhausted = is_spent(limit);
    Some(window)
}

fn legacy_window(
    root: &Map<String, Value>,
    key: &str,
    kind: Kind,
    seconds: i64,
) -> Option<UsageWindow> {
    let node = root.get(key)?.as_object()?;
    let percent = number(node.get("utilization"))?;
    let resets_at = node
        .get("resets_at")
        .and_then(Value::as_str)
        .and_then(parse_iso8601);
    let mut window = UsageWindow::new(
        format!("claudeCode.{key}"),
        kind,
        percent / 100.0,
        seconds,
        resets_at,
    );
    window.is_exhausted = is_spent(node);
    Some(window)
}

fn product_share(root: &Map<String, Value>) -> Option<ProductShare> {
    let breakdown = root.get("seven_day_breakdown")?.as_object()?;
    let rows = objects(breakdown.get("rows"))?;
    let rows = rows
        .into_iter()
        .filter_map(|row| {
            let name = row.get("display_name").and_then(Value::as_str)?;
            let percent = number(row.get("percent"))?;
            Some(ProductRow {
                name: name.to_owned(),
                percent,
            })
        })
        .collect();
    let as_of = breakdown
        .get("as_of")
        .and_then(Value::as_str)
        .and_then(parse_iso8601);
    ProductShare::new(rows, as_of)
}

fn parse_reply(
    root: &Map<String, Value>,
    account: &AccountKey,
    plan: Option<String>,
    observed_at: Instant,
) -> ProviderUsage {
    let mut windows: Vec<UsageWindow> = objects(root.get("limits"))
        .unwrap_or_default()
        .into_iter()
        .filter_map(window_from_limit)
        .collect();
    if windows.is_empty() {
        windows = [
            ("five_hour", Kind::FiveHour, 5 * 3600),
            ("seven_day", Kind::Weekly, 7 * 86_400),
        ]
        .into_iter()
        .filter_map(|(key, kind, seconds)| legacy_window(root, key, kind, seconds))
        .collect();
    }
    let state = if windows.is_empty() {
        State::Unavailable {
            reason: Unavailability::NoLimitsReported,
        }
    } else {
        State::Live
    };
    let mut usage = ProviderUsage::new(account.clone(), state, Some(observed_at));
    usage.windows = windows;
    usage.plan = plan;
    usage.product_share = product_share(root);
    usage
}

fn tidy(raw: &str) -> String {
    raw.split(['_', '-'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            let Some(first) = chars.next() else {
                return String::new();
            };
            let mut word: String = first.to_uppercase().collect();
            word.push_str(chars.as_str());
            word
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn plan_name(root: &Map<String, Value>) -> Option<String> {
    let organization = root.get("organization").and_then(Value::as_object);
    let tier = organization
        .and_then(|org| org.get("rate_limit_tier"))
        .and_then(Value::as_str)
        .map(str::to_lowercase);
    let multiplier = match tier.as_deref() {
        Some(tier) if tier.ends_with("_20x") => Some("20x"),
        Some(tier) if tier.ends_with("_5x") => Some("5x"),
        _ => None,
    };
    let stated = organization
        .and_then(|org| org.get("subscription_type"))
        .and_then(Value::as_str)
        .or_else(|| root.get("subscription_type").and_then(Value::as_str));
    if let Some(stated) = stated {
        let name = tidy(stated);
        return Some(match multiplier {
            Some(multiplier) => format!("{name} {multiplier}"),
            None => name,
        });
    }
    let Some(tier) = tier.as_deref() else {
        return organization
            .and_then(|org| org.get("organization_type"))
            .and_then(Value::as_str)
            .map(tidy);
    };
    let base = if tier.contains("max") {
        "Max".to_owned()
    } else if tier.contains("team") {
        "Team".to_owned()
    } else if tier.contains("enterprise") {
        "Enterprise".to_owned()
    } else if tier.contains("pro") {
        "Pro".to_owned()
    } else if tier.contains("free") {
        "Free".to_owned()
    } else {
        tidy(tier)
    };
    Some(match multiplier {
        Some(multiplier) => format!("{base} {multiplier}"),
        None => base,
    })
}

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fingerprint {
    accounts: BTreeSet<String>,
    organizations: BTreeSet<String>,
    emails: BTreeSet<String>,
}

impl Fingerprint {
    fn is_empty(&self) -> bool {
        self.accounts.is_empty() && self.organizations.is_empty() && self.emails.is_empty()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Same,
    Different,
    Unknown,
}

fn id_set<'a>(values: impl IntoIterator<Item = Option<&'a Value>>) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for value in values {
        if let Some(text) = value.and_then(Value::as_str) {
            let lowered = text.to_lowercase();
            if !lowered.is_empty() {
                set.insert(lowered);
            }
        }
    }
    set
}

fn fingerprint_from_profile(root: &Map<String, Value>) -> Fingerprint {
    let account = root
        .get("account")
        .and_then(Value::as_object)
        .unwrap_or(root);
    let organization = root.get("organization").and_then(Value::as_object);
    Fingerprint {
        accounts: id_set([account.get("uuid"), account.get("id")]),
        organizations: id_set([
            organization.and_then(|org| org.get("uuid")),
            organization.and_then(|org| org.get("id")),
        ]),
        emails: id_set([account.get("email_address"), account.get("email")]),
    }
}

fn fingerprint_from_bootstrap(root: &Map<String, Value>) -> Fingerprint {
    let empty = Map::new();
    let account = root
        .get("account")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let mut organizations = BTreeSet::new();
    if let Some(memberships) = account.get("memberships").and_then(Value::as_array) {
        for membership in memberships {
            if let Some(organization) = membership
                .as_object()
                .and_then(|membership| membership.get("organization"))
                .and_then(Value::as_object)
            {
                organizations.extend(id_set([organization.get("uuid"), organization.get("id")]));
            }
        }
    }
    Fingerprint {
        accounts: id_set([account.get("uuid"), account.get("id")]),
        organizations,
        emails: id_set([account.get("email_address"), account.get("email")]),
    }
}

fn compare_identity(one: &Fingerprint, other: &Fingerprint) -> Verdict {
    for (left, right) in [
        (&one.accounts, &other.accounts),
        (&one.emails, &other.emails),
        (&one.organizations, &other.organizations),
    ] {
        if !left.is_empty() && !right.is_empty() {
            return if left.is_disjoint(right) {
                Verdict::Different
            } else {
                Verdict::Same
            };
        }
    }
    Verdict::Unknown
}

fn remember_identity(store: &dyn Storage, account: &AccountKey, fingerprint: &Fingerprint) {
    if account.provider != ProviderId::ClaudeCode || !account.is_primary() || fingerprint.is_empty()
    {
        return;
    }
    let Ok(data) = serde_json::to_vec(fingerprint) else {
        return;
    };
    store.save("claudeCode.primaryAccountFingerprint", Some(data));
    store.save("claudeCode.accountFingerprint", None);
}

#[cfg_attr(not(test), allow(dead_code))]
fn remembered_identity(store: &dyn Storage) -> Option<Fingerprint> {
    serde_json::from_slice(&store.load("claudeCode.primaryAccountFingerprint")?).ok()
}

#[cfg_attr(not(test), allow(dead_code))]
fn may_substitute(desktop: &Fingerprint, store: &dyn Storage) -> bool {
    match remembered_identity(store) {
        Some(known) => compare_identity(&known, desktop) != Verdict::Different,
        None => true,
    }
}

struct PlanEntry {
    id: u64,
    token: String,
    name: Option<String>,
    checked: Option<Instant>,
    asking: bool,
}

#[derive(PartialEq, Eq, Debug)]
enum PlanStep {
    Use(Option<String>),
    Fetch(Option<String>),
}

struct ClaudePlan {
    entries: HashMap<AccountKey, PlanEntry>,
    next_id: u64,
}

impl ClaudePlan {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            next_id: 1,
        }
    }

    fn login(&mut self, account: &AccountKey, token: &str) -> u64 {
        if let Some(entry) = self.entries.get(account) {
            if entry.token == token {
                return entry.id;
            }
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.entries.insert(
            account.clone(),
            PlanEntry {
                id,
                token: token.to_owned(),
                name: None,
                checked: None,
                asking: false,
            },
        );
        id
    }

    fn restore(
        &mut self,
        account: &AccountKey,
        login: u64,
        name: Option<String>,
        checked: Option<Instant>,
    ) {
        let Some(checked) = checked else {
            return;
        };
        if let Some(entry) = self.entries.get_mut(account) {
            if entry.id == login {
                entry.name = name;
                entry.checked = Some(checked);
            }
        }
    }

    fn step(&mut self, account: &AccountKey, login: u64, token: &str, now: Instant) -> PlanStep {
        let Some(entry) = self.entries.get_mut(account) else {
            return PlanStep::Use(None);
        };
        if entry.id != login || entry.token != token {
            return PlanStep::Use(None);
        }
        if entry.asking
            || entry
                .checked
                .is_some_and(|checked| now - checked < TimeDelta::seconds(6 * 3600))
        {
            return PlanStep::Use(entry.name.clone());
        }
        entry.asking = true;
        PlanStep::Fetch(entry.name.clone())
    }

    fn finish(
        &mut self,
        account: &AccountKey,
        login: u64,
        token: &str,
        name: Option<String>,
        now: Instant,
    ) -> bool {
        let Some(entry) = self.entries.get_mut(account) else {
            return false;
        };
        if entry.id != login || entry.token != token {
            return false;
        }
        entry.name = name;
        entry.checked = Some(now);
        entry.asking = false;
        true
    }

    fn snapshot(&self, account: &AccountKey) -> Option<(Option<String>, Instant)> {
        let entry = self.entries.get(account)?;
        Some((entry.name.clone(), entry.checked?))
    }
}

struct Profile {
    plan: Option<String>,
    identity: Fingerprint,
}

fn endpoint_headers(token: &str) -> Headers {
    let mut headers = Headers::new();
    headers.insert("Authorization".into(), format!("Bearer {token}"));
    headers.insert("anthropic-beta".into(), "oauth-2025-04-20".into());
    headers.insert("User-Agent".into(), "claude-cli (external, cli)".into());
    headers.insert("Accept".into(), "application/json".into());
    headers
}

async fn fetch_profile(ctx: &FetchContext<'_>, token: &str) -> Option<Profile> {
    let mut request = Request::get("https://api.anthropic.com/api/oauth/profile");
    request.headers = endpoint_headers(token);
    request.timeout = Duration::from_secs(15);
    let reply = ctx.env.http.send(request).await.ok()?;
    if reply.status != 200 {
        return None;
    }
    let root = json_object(&reply.body)?;
    Some(Profile {
        plan: plan_name(&root),
        identity: fingerprint_from_profile(&root),
    })
}

async fn plan_for(
    ctx: &FetchContext<'_>,
    account: &AccountKey,
    token: &str,
    plans: &mut ClaudePlan,
    login: u64,
) -> Option<String> {
    let now = ctx.env.clock.now();
    match plans.step(account, login, token, now) {
        PlanStep::Use(name) => name,
        PlanStep::Fetch(previous) => {
            let profile = fetch_profile(ctx, token).await;
            let name = profile.as_ref().and_then(|profile| profile.plan.clone());
            let finished_at = ctx.env.clock.now();
            if plans.finish(account, login, token, name, finished_at) {
                if let Some((name, checked)) = plans.snapshot(account) {
                    let plan_key = format!("claudeCode.{}.plan", account.id());
                    let checked_key = format!("claudeCode.{}.checked", account.id());
                    ctx.env.memo.set(&plan_key, name);
                    ctx.env.memo.set(&checked_key, Some(timestamp(checked)));
                }
                if let Some(profile) = profile {
                    remember_identity(ctx.env.storage.as_ref(), account, &profile.identity);
                }
            }
            previous
        }
    }
}

enum HttpOutcome {
    Success(Box<ProviderUsage>),
    NeedsFresh,
    Failed(Unavailability),
}

async fn endpoint_http(ctx: &FetchContext<'_>, account: &AccountKey, token: &str) -> HttpOutcome {
    let mut plans = ClaudePlan::new();
    let login = plans.login(account, token);
    let plan_key = format!("claudeCode.{}.plan", account.id());
    let checked_key = format!("claudeCode.{}.checked", account.id());
    let checked = ctx
        .env
        .memo
        .get(&checked_key)
        .and_then(|text| parse_memo_time(&text));
    if checked.is_some() {
        plans.restore(account, login, ctx.env.memo.get(&plan_key), checked);
    }
    for attempt in 0..=2u64 {
        let mut request = Request::get("https://api.anthropic.com/api/oauth/usage");
        request.headers = endpoint_headers(token);
        request.timeout = Duration::from_secs(20);
        match ctx.env.http.send(request).await {
            Ok(reply) => match reply.status {
                200 => {
                    let Some(root) = json_object(&reply.body) else {
                        return HttpOutcome::Failed(Unavailability::UnreadableReply);
                    };
                    let plan = plan_for(ctx, account, token, &mut plans, login).await;
                    let usage = parse_reply(&root, account, plan, ctx.env.clock.now());
                    return HttpOutcome::Success(Box::new(usage));
                }
                401 | 403 => return HttpOutcome::NeedsFresh,
                429 => return HttpOutcome::Failed(Unavailability::RateLimited),
                _ => return HttpOutcome::Failed(Unavailability::ServerError),
            },
            Err(error) => {
                if attempt >= 2 || !matches!(error, Unavailability::Unreachable) {
                    return HttpOutcome::Failed(Unavailability::Unreachable);
                }
                ctx.env
                    .clock
                    .sleep(Duration::from_millis(600 * (attempt + 1)))
                    .await;
            }
        }
    }
    HttpOutcome::Failed(Unavailability::Unreachable)
}

async fn read_keychain_credentials(ctx: &FetchContext<'_>) -> Option<Map<String, Value>> {
    ctx.env.processes.find("security")?;
    let command = Command {
        command: "security".into(),
        arguments: vec![
            "find-generic-password".into(),
            "-s".into(),
            "Claude Code-credentials".into(),
            "-w".into(),
        ],
        stdin: None,
    };
    let may_start = || true;
    let output = ctx
        .env
        .processes
        .run_bounded(command, Duration::from_secs(60), 1 << 20, &may_start)
        .await
        .ok()?;
    if output.exit_code != 0 {
        return None;
    }
    json_object(&output.stdout)
}

fn read_credentials_file(ctx: &FetchContext<'_>) -> Option<Map<String, Value>> {
    let path = ctx.env.paths.home().join(".claude/.credentials.json");
    json_object(&ctx.env.files.read(&path)?)
}

async fn stored_credentials(ctx: &FetchContext<'_>) -> Option<Map<String, Value>> {
    if let Some(kept) = read_keychain_credentials(ctx).await {
        return Some(kept);
    }
    read_credentials_file(ctx)
}

fn unexpired_access_token(credentials: &Map<String, Value>, now: Instant) -> Option<String> {
    let oauth = credentials.get("claudeAiOauth")?.as_object()?;
    let token = oauth.get("accessToken")?.as_str()?.to_owned();
    if let Some(expires_at) = number(oauth.get("expiresAt")) {
        if instant_from_seconds(expires_at / 1000.0).is_some_and(|at| at <= now) {
            return None;
        }
    }
    Some(token)
}

fn statusline_installed(ctx: &FetchContext<'_>) -> bool {
    let path = ctx.env.paths.home().join(".claude/settings.json");
    let Some(data) = ctx.env.files.read(&path) else {
        return false;
    };
    let Some(root) = json_object(&data) else {
        return false;
    };
    root.get("statusLine")
        .and_then(Value::as_object)
        .and_then(|line| line.get("command"))
        .and_then(Value::as_str)
        .is_some_and(|command| command.contains("--statusline"))
}

fn statusline_percent(value: Option<&Value>) -> Option<f64> {
    let percent = number(value)?;
    (percent.is_finite() && (0.0..=101.0).contains(&percent)).then_some(percent)
}

fn captured_windows(limits: &Map<String, Value>, now: Instant) -> Vec<UsageWindow> {
    let known = [
        ("five_hour", Kind::FiveHour, 5 * 3600),
        ("seven_day", Kind::Weekly, 7 * 86_400),
        ("spend_limit", Kind::Spend, 0),
    ];
    let mut windows = Vec::new();
    for (key, kind, seconds) in known {
        let Some(node) = limits.get(key).and_then(Value::as_object) else {
            continue;
        };
        let Some(percent) = statusline_percent(node.get("used_percentage")) else {
            continue;
        };
        let resets_at = number(node.get("resets_at")).and_then(instant_from_seconds);
        if let Some(reset) = resets_at {
            if reset <= now {
                continue;
            }
        }
        windows.push(UsageWindow::new(
            format!("claudeCode.{key}"),
            kind,
            percent / 100.0,
            seconds,
            resets_at,
        ));
    }
    windows
}

fn read_captured_usage(ctx: &FetchContext<'_>) -> Option<ProviderUsage> {
    let path = ctx.env.paths.home().join(".claude/pulse-usage.json");
    let root = json_object(&ctx.env.files.read(&path)?)?;
    let limits = root.get("rate_limits")?.as_object()?;
    let now = ctx.env.clock.now();
    let windows = captured_windows(limits, now);
    if windows.is_empty() {
        return None;
    }
    let captured = number(root.get("capturedAt")).and_then(instant_from_seconds);
    let state = match captured {
        Some(at) if now - at <= TimeDelta::seconds(600) => State::Live,
        _ => State::Stale,
    };
    let mut usage =
        ProviderUsage::new(AccountKey::primary(ProviderId::ClaudeCode), state, captured);
    usage.windows = windows;
    Some(usage)
}

fn statusline_unavailable(ctx: &FetchContext<'_>) -> Unavailability {
    if statusline_installed(ctx) {
        Unavailability::AwaitingResponse
    } else {
        Unavailability::NotConnected
    }
}

fn captured_usage_problem(ctx: &FetchContext<'_>, had_credentials: bool) -> Unavailability {
    if statusline_installed(ctx) {
        Unavailability::AwaitingResponse
    } else if had_credentials {
        Unavailability::ClaudeLoginExpired
    } else {
        Unavailability::ClaudeSignInRequired
    }
}

fn attempt(route: UsageRoute, state: State) -> Attempt {
    Attempt {
        route,
        state,
        discarded_for_account_mismatch: false,
    }
}

fn recording(mut usage: ProviderUsage, route: UsageRoute, after: Vec<Attempt>) -> ProviderUsage {
    usage.origin = usage.reports_something().then_some(route);
    let state = usage.state;
    usage.attempts = after;
    usage.attempts.push(attempt(route, state));
    usage
}

async fn automatic(ctx: &FetchContext<'_>) -> ProviderUsage {
    let account = ctx.account.clone();
    let credentials = stored_credentials(ctx).await;
    let had_credentials = credentials.is_some();
    let token = credentials
        .as_ref()
        .and_then(|credentials| unexpired_access_token(credentials, now(ctx)));
    let mut attempts = Vec::new();
    if let Some(token) = token {
        match endpoint_http(ctx, &account, &token).await {
            HttpOutcome::Success(usage) => {
                return recording(*usage, UsageRoute::Endpoint, Vec::new());
            }
            HttpOutcome::NeedsFresh => {
                attempts.push(attempt(
                    UsageRoute::Endpoint,
                    State::Unavailable {
                        reason: Unavailability::ClaudeLoginExpired,
                    },
                ));
            }
            HttpOutcome::Failed(reason) => {
                let failure = recording(
                    ProviderUsage::unavailable(account.clone(), reason),
                    UsageRoute::Endpoint,
                    Vec::new(),
                );
                if let Some(capture) = read_captured_usage(ctx) {
                    return recording(capture, UsageRoute::StatusLine, failure.attempts);
                }
                let mut failure = failure;
                failure.attempts.push(attempt(
                    UsageRoute::StatusLine,
                    State::Unavailable {
                        reason: statusline_unavailable(ctx),
                    },
                ));
                return failure;
            }
        }
    } else {
        let reason = if had_credentials {
            Unavailability::ClaudeLoginExpired
        } else {
            Unavailability::ClaudeSignInRequired
        };
        attempts.push(attempt(UsageRoute::Endpoint, State::Unavailable { reason }));
    }
    if let Some(capture) = read_captured_usage(ctx) {
        return recording(capture, UsageRoute::StatusLine, attempts);
    }
    let reason = captured_usage_problem(ctx, had_credentials);
    let mut failure = ProviderUsage::unavailable(account, reason);
    failure.attempts = attempts;
    failure.attempts.push(attempt(
        UsageRoute::StatusLine,
        State::Unavailable {
            reason: statusline_unavailable(ctx),
        },
    ));
    failure
}

fn tooling_source(ctx: &FetchContext<'_>) -> ProviderUsage {
    let usage = match read_captured_usage(ctx) {
        Some(usage) => usage,
        None => ProviderUsage::unavailable(ctx.account.clone(), statusline_unavailable(ctx)),
    };
    recording(usage, UsageRoute::StatusLine, Vec::new())
}

async fn endpoint_source(ctx: &FetchContext<'_>) -> ProviderUsage {
    let account = ctx.account.clone();
    let token = stored_credentials(ctx)
        .await
        .and_then(|credentials| unexpired_access_token(&credentials, now(ctx)));
    let Some(token) = token else {
        return recording(
            ProviderUsage::unavailable(account, Unavailability::ClaudeSignInRequired),
            UsageRoute::Endpoint,
            Vec::new(),
        );
    };
    match endpoint_http(ctx, &account, &token).await {
        HttpOutcome::Success(usage) => recording(*usage, UsageRoute::Endpoint, Vec::new()),
        HttpOutcome::NeedsFresh => recording(
            ProviderUsage::unavailable(account, Unavailability::ClaudeLoginExpired),
            UsageRoute::Endpoint,
            Vec::new(),
        ),
        HttpOutcome::Failed(reason) => recording(
            ProviderUsage::unavailable(account, reason),
            UsageRoute::Endpoint,
            Vec::new(),
        ),
    }
}

async fn added_account(ctx: &FetchContext<'_>) -> ProviderUsage {
    let account = ctx.account.clone();
    let token = ctx.credential.clone().unwrap_or_default();
    match endpoint_http(ctx, &account, &token).await {
        HttpOutcome::Success(usage) => recording(*usage, UsageRoute::Endpoint, Vec::new()),
        HttpOutcome::NeedsFresh => recording(
            ProviderUsage::unavailable(account, Unavailability::ClaudeLoginExpired),
            UsageRoute::Endpoint,
            Vec::new(),
        ),
        HttpOutcome::Failed(reason) => recording(
            ProviderUsage::unavailable(account, reason),
            UsageRoute::Endpoint,
            Vec::new(),
        ),
    }
}

const DESKTOP_ORG_KEY: &str = "claudeCode.desktop.organization";
const DESKTOP_PLAN_KEY: &str = "claudeCode.desktop.plan";
const DESKTOP_AT_KEY: &str = "claudeCode.desktop.at";

struct DesktopIdentity {
    organization: String,
    plan: Option<String>,
}

enum DesktopRead {
    Success(Map<String, Value>),
    OrganizationGone,
    Failure(Unavailability),
}

fn desktop_headers(cookie: &str) -> Headers {
    let mut headers = Headers::new();
    headers.insert("Cookie".into(), cookie.to_owned());
    headers.insert("Accept".into(), "application/json".into());
    headers.insert("anthropic-client-platform".into(), "web_claude_ai".into());
    headers.insert(
        "User-Agent".into(),
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 \
         (KHTML, like Gecko) Claude/1.0 Chrome/130.0.0.0 Electron/33.0.0 Safari/537.36"
            .into(),
    );
    headers
}

async fn desktop_get(ctx: &FetchContext<'_>, url: &str, cookie: &str) -> DesktopRead {
    for attempt in 0..=2u64 {
        let mut request = Request::get(url);
        request.headers = desktop_headers(cookie);
        request.timeout = Duration::from_secs(20);
        match ctx.env.http.send(request).await {
            Ok(reply) => match reply.status {
                200 => match json_object(&reply.body) {
                    Some(root) => return DesktopRead::Success(root),
                    None => return DesktopRead::Failure(Unavailability::UnreadableReply),
                },
                401 | 403 => {
                    return DesktopRead::Failure(Unavailability::ClaudeDesktopSessionExpired);
                }
                404 => return DesktopRead::OrganizationGone,
                429 => return DesktopRead::Failure(Unavailability::RateLimited),
                _ => return DesktopRead::Failure(Unavailability::ServerError),
            },
            Err(error) => {
                if attempt >= 2 || !matches!(error, Unavailability::Unreachable) {
                    return DesktopRead::Failure(Unavailability::Unreachable);
                }
                ctx.env
                    .clock
                    .sleep(Duration::from_millis(600 * (attempt + 1)))
                    .await;
            }
        }
    }
    DesktopRead::Failure(Unavailability::Unreachable)
}

fn desktop_cached(ctx: &FetchContext<'_>) -> Option<DesktopIdentity> {
    let organization = ctx.env.memo.get(DESKTOP_ORG_KEY)?;
    let checked = parse_memo_time(&ctx.env.memo.get(DESKTOP_AT_KEY)?)?;
    let now = ctx.env.clock.now();
    if now - checked < TimeDelta::seconds(6 * 3600) {
        Some(DesktopIdentity {
            organization,
            plan: ctx.env.memo.get(DESKTOP_PLAN_KEY),
        })
    } else {
        None
    }
}

fn desktop_forget(ctx: &FetchContext<'_>) {
    ctx.env.memo.set(DESKTOP_ORG_KEY, None);
    ctx.env.memo.set(DESKTOP_PLAN_KEY, None);
    ctx.env.memo.set(DESKTOP_AT_KEY, None);
}

fn desktop_remember(ctx: &FetchContext<'_>, identity: &DesktopIdentity) {
    ctx.env
        .memo
        .set(DESKTOP_ORG_KEY, Some(identity.organization.clone()));
    ctx.env.memo.set(DESKTOP_PLAN_KEY, identity.plan.clone());
    ctx.env
        .memo
        .set(DESKTOP_AT_KEY, Some(timestamp(ctx.env.clock.now())));
}

async fn desktop_identity(
    ctx: &FetchContext<'_>,
    cookie: &str,
) -> Result<DesktopIdentity, Unavailability> {
    let root = match desktop_get(ctx, "https://claude.ai/api/bootstrap", cookie).await {
        DesktopRead::Success(root) => root,
        DesktopRead::OrganizationGone => return Err(Unavailability::UnreadableReply),
        DesktopRead::Failure(reason) => return Err(reason),
    };
    let account = root
        .get("account")
        .and_then(Value::as_object)
        .ok_or(Unavailability::UnreadableReply)?;
    let memberships = objects(account.get("memberships")).ok_or(Unavailability::UnreadableReply)?;
    let organizations: Vec<&Map<String, Value>> = memberships
        .iter()
        .filter_map(|membership| membership.get("organization"))
        .filter_map(Value::as_object)
        .collect();
    let active: Option<&str> = None;
    let organization = organizations
        .iter()
        .copied()
        .find(|organization| organization.get("uuid").and_then(Value::as_str) == active)
        .or_else(|| organizations.first().copied())
        .ok_or(Unavailability::UnreadableReply)?;
    let id = organization
        .get("uuid")
        .and_then(Value::as_str)
        .ok_or(Unavailability::UnreadableReply)?;
    let mut plan_root = Map::new();
    plan_root.insert("organization".into(), Value::Object(organization.clone()));
    let plan = plan_name(&plan_root);
    let _fingerprint = fingerprint_from_bootstrap(&root);
    Ok(DesktopIdentity {
        organization: id.to_owned(),
        plan,
    })
}

async fn desktop_usage(
    ctx: &FetchContext<'_>,
    account: &AccountKey,
    cookie: &str,
) -> ProviderUsage {
    let mut ignoring_cache = false;
    for attempt in 0..=1 {
        let cached = if ignoring_cache {
            None
        } else {
            desktop_cached(ctx)
        };
        let identity = match cached {
            Some(identity) => identity,
            None => {
                desktop_forget(ctx);
                match desktop_identity(ctx, cookie).await {
                    Ok(identity) => {
                        desktop_remember(ctx, &identity);
                        identity
                    }
                    Err(reason) => return ProviderUsage::unavailable(account.clone(), reason),
                }
            }
        };
        let url = format!(
            "https://claude.ai/api/organizations/{}/usage",
            identity.organization
        );
        match desktop_get(ctx, &url, cookie).await {
            DesktopRead::Success(root) => {
                return parse_reply(&root, account, identity.plan, ctx.env.clock.now());
            }
            DesktopRead::OrganizationGone if attempt == 0 => {
                ignoring_cache = true;
            }
            DesktopRead::OrganizationGone => {
                return ProviderUsage::unavailable(
                    account.clone(),
                    Unavailability::NoLimitsReported,
                );
            }
            DesktopRead::Failure(reason) => {
                return ProviderUsage::unavailable(account.clone(), reason);
            }
        }
    }
    ProviderUsage::unavailable(account.clone(), Unavailability::Unreachable)
}

async fn desktop_source(ctx: &FetchContext<'_>) -> ProviderUsage {
    let usage = match ctx
        .credential
        .as_deref()
        .filter(|cookie| !cookie.is_empty())
    {
        Some(cookie) => desktop_usage(ctx, &ctx.account, cookie).await,
        None => ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::ClaudeDesktopNotSignedIn,
        ),
    };
    recording(usage, UsageRoute::DesktopSession, Vec::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::MemoryStorage;
    use serde_json::json;

    fn primary() -> AccountKey {
        AccountKey::primary(ProviderId::ClaudeCode)
    }

    fn fixed_now() -> Instant {
        DateTime::parse_from_rfc3339("2026-12-20T08:00:00.000Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn parse_value(value: Value) -> ProviderUsage {
        let root = value.as_object().unwrap();
        parse_reply(root, &primary(), None, fixed_now())
    }

    // ClaudeCodeSeverityTests.warningIsNotSpent
    #[test]
    fn warning_is_not_spent() {
        let warning = parse_value(json!({
            "limits": [{"kind": "weekly_scoped", "percent": 76, "severity": "warning"}]
        }));
        assert!(!warning.windows.first().unwrap().is_exhausted);
        let warn = parse_value(json!({
            "limits": [{"kind": "weekly_scoped", "percent": 76, "severity": "warn"}]
        }));
        assert!(!warn.windows.first().unwrap().is_exhausted);
    }

    // ClaudeCodeSeverityTests.normalIsNotSpent
    #[test]
    fn normal_is_not_spent() {
        let normal = parse_value(json!({
            "limits": [{"kind": "weekly_scoped", "percent": 76, "severity": "normal"}]
        }));
        assert!(!normal.windows.first().unwrap().is_exhausted);
        let absent = parse_value(json!({
            "limits": [{"kind": "weekly_scoped", "percent": 76}]
        }));
        assert!(!absent.windows.first().unwrap().is_exhausted);
    }

    // ClaudeCodeSeverityTests.unknownIsSpent
    #[test]
    fn unknown_is_spent() {
        let exceeded = parse_value(json!({
            "limits": [{"kind": "weekly_scoped", "percent": 76, "severity": "exceeded"}]
        }));
        assert!(exceeded.windows.first().unwrap().is_exhausted);
        let something_new = parse_value(json!({
            "limits": [{"kind": "weekly_scoped", "percent": 76, "severity": "something_new"}]
        }));
        assert!(something_new.windows.first().unwrap().is_exhausted);
    }

    // ClaudeCodeSeverityTests.lockedIsSpent
    #[test]
    fn locked_is_spent() {
        let locked = parse_value(json!({
            "limits": [{"kind": "weekly_scoped", "percent": 76,
                        "severity": "normal", "locked_reason": "weekly_limit"}]
        }));
        assert!(locked.windows.first().unwrap().is_exhausted);
        let null_reason = parse_value(json!({
            "limits": [{"kind": "weekly_scoped", "percent": 76,
                        "severity": "normal", "locked_reason": null}]
        }));
        assert!(!null_reason.windows.first().unwrap().is_exhausted);
    }

    // ProductShareTests.readsTheSplit
    #[test]
    fn reads_the_split() {
        let data = include_str!(
            "../../../../../Tests/PulseTests/Fixtures/claude-usage-product-share.json"
        );
        let root = json_object(data.as_bytes()).unwrap();
        let usage = parse_reply(&root, &primary(), None, fixed_now());
        let share = usage.product_share.unwrap();
        assert_eq!(share.rows.len(), 2);
        assert_eq!(share.rows[0].name, "Claude Code");
        assert_eq!(share.rows[0].percent, 94.0);
        assert_eq!(share.rows[1].name, "Claude Duet");
        assert_eq!(share.rows[1].percent, 6.0);
        assert_eq!(
            share.as_of,
            Some(
                DateTime::parse_from_rfc3339("2026-11-17T03:04:38Z")
                    .unwrap()
                    .with_timezone(&Utc)
            )
        );
        assert_eq!(usage.windows.len(), 2);
    }

    // ProductShareTests.edges
    #[test]
    fn share_edges() {
        assert!(product_share(&Map::new()).is_none());
        let zero = json!({
            "seven_day_breakdown": {
                "rows": [{"display_name": "Chats", "percent": 0}]
            }
        });
        assert!(product_share(zero.as_object().unwrap()).is_none());
        let rows = json!({
            "seven_day_breakdown": {
                "rows": [
                    {"display_name": "A", "percent": 10},
                    {"percent": 30},
                    {"display_name": "B", "percent": "40"},
                    {"display_name": "C", "percent": 140},
                    {"display_name": "D", "percent": 20},
                    {"display_name": "E", "percent": 20},
                    {"display_name": "F", "percent": 45},
                    {"display_name": "G", "percent": 5}
                ]
            }
        });
        let share = product_share(rows.as_object().unwrap()).unwrap();
        let names: Vec<_> = share.rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["F", "D", "E", "A"]);
    }

    // ProductShareTests.splitGoesWithItsWeek
    #[test]
    fn split_goes_with_its_week() {
        let now = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
        let session = UsageWindow::new(
            "session",
            Kind::FiveHour,
            0.1,
            5 * 3600,
            Some(now + TimeDelta::seconds(3600)),
        );
        let mut weekly = UsageWindow::new(
            "weekly",
            Kind::Weekly,
            0.4,
            7 * 86_400,
            Some(now - TimeDelta::seconds(60)),
        );
        let mut usage =
            ProviderUsage::new(primary(), State::Live, Some(now - TimeDelta::seconds(120)));
        usage.windows = vec![session.clone(), weekly.clone()];
        usage.product_share = ProductShare::new(
            vec![ProductRow {
                name: "Claude Code".into(),
                percent: 100.0,
            }],
            Some(now),
        );
        let current = usage.current(now).unwrap();
        assert_eq!(
            current
                .windows
                .iter()
                .map(|w| w.id.as_str())
                .collect::<Vec<_>>(),
            ["session"]
        );
        assert!(current.product_share.is_none());

        weekly.resets_at = Some(now + TimeDelta::seconds(86_400));
        usage.windows = vec![
            UsageWindow::new(
                "session",
                Kind::FiveHour,
                0.1,
                5 * 3600,
                Some(now - TimeDelta::seconds(60)),
            ),
            weekly,
        ];
        assert!(usage.current(now).unwrap().product_share.is_some());
    }

    // ProductShareTests.hiddenAfterReset
    #[test]
    fn hidden_after_reset() {
        let data = include_str!(
            "../../../../../Tests/PulseTests/Fixtures/claude-usage-product-share.json"
        );
        let root = json_object(data.as_bytes()).unwrap();
        let usage = parse_reply(&root, &primary(), None, fixed_now());
        let reset = usage
            .windows
            .iter()
            .find(|window| window.kind == Kind::Weekly)
            .and_then(|window| window.resets_at)
            .unwrap();
        assert!(
            usage
                .current(reset - TimeDelta::seconds(60))
                .and_then(|reading| reading.product_share)
                .is_some()
        );
        assert!(
            usage
                .current(reset)
                .and_then(|reading| reading.product_share)
                .is_none()
        );
    }

    fn profile_root(
        account: &str,
        email: Option<&str>,
        organization: Option<&str>,
    ) -> Map<String, Value> {
        let mut account_node = Map::new();
        account_node.insert("uuid".into(), Value::String(account.into()));
        if let Some(email) = email {
            account_node.insert("email_address".into(), Value::String(email.into()));
        }
        let mut root = Map::new();
        root.insert("account".into(), Value::Object(account_node));
        if let Some(organization) = organization {
            let mut org = Map::new();
            org.insert("uuid".into(), Value::String(organization.into()));
            root.insert("organization".into(), Value::Object(org));
        }
        root
    }

    fn fp(accounts: &[&str], organizations: &[&str], emails: &[&str]) -> Fingerprint {
        Fingerprint {
            accounts: accounts.iter().map(|s| (*s).to_owned()).collect(),
            organizations: organizations.iter().map(|s| (*s).to_owned()).collect(),
            emails: emails.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    // ClaudeAccountIdentityTests.addedAccountDoesNotOverwritePrimary
    #[test]
    fn added_account_does_not_overwrite_primary() {
        let store = MemoryStorage::default();
        let added = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "work".into(),
        };
        let cli = fingerprint_from_profile(&profile_root("cli", Some("cli@example.com"), None));
        let other =
            fingerprint_from_profile(&profile_root("other", Some("other@example.com"), None));
        remember_identity(&store, &primary(), &cli);
        remember_identity(&store, &added, &other);
        assert_eq!(remembered_identity(&store), Some(cli.clone()));
        assert!(may_substitute(&cli, &store));
        assert!(!may_substitute(&other, &store));
    }

    // ClaudeAccountIdentityTests.addedAccountDoesNotSeed
    #[test]
    fn added_account_does_not_seed() {
        let store = MemoryStorage::default();
        let added = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "work".into(),
        };
        let other = fingerprint_from_profile(&profile_root("other", None, None));
        remember_identity(&store, &added, &other);
        assert_eq!(remembered_identity(&store), None);
        assert!(may_substitute(&other, &store));
    }

    // ClaudeAccountIdentityTests.primaryIsRemembered
    #[test]
    fn primary_is_remembered() {
        let store = MemoryStorage::default();
        let actual = fingerprint_from_profile(&profile_root(
            "CLI-1",
            Some("CLI@Example.com"),
            Some("ORG-1"),
        ));
        remember_identity(&store, &primary(), &actual);
        assert_eq!(remembered_identity(&store), Some(actual.clone()));
        assert_eq!(actual.accounts, BTreeSet::from(["cli-1".to_owned()]));
        assert_eq!(
            actual.emails,
            BTreeSet::from(["cli@example.com".to_owned()])
        );
        assert_eq!(actual.organizations, BTreeSet::from(["org-1".to_owned()]));
    }

    // ClaudeAccountIdentityTests.upgrade
    #[test]
    fn upgrade() {
        let store = MemoryStorage::default();
        let old_key = "claudeCode.accountFingerprint";
        let other = fp(&["other"], &[], &[]);
        let primary_fp = fp(&["cli"], &[], &[]);
        store.save(old_key, Some(serde_json::to_vec(&other).unwrap()));
        assert_eq!(remembered_identity(&store), None);
        assert!(may_substitute(&other, &store));
        assert!(may_substitute(&primary_fp, &store));
        remember_identity(&store, &primary(), &primary_fp);
        assert_eq!(store.load(old_key), None);
        assert!(may_substitute(&primary_fp, &store));
        assert!(!may_substitute(&other, &store));
    }

    // ClaudeAccountIdentityTests.latePlan
    #[test]
    fn late_plan() {
        let mut plans = ClaudePlan::new();
        let added = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "work".into(),
        };
        let first = plans.login(&primary(), "a");
        let _ = plans.login(&added, "c");
        assert_eq!(plans.login(&primary(), "a"), first);
        let second = plans.login(&primary(), "b");
        assert_ne!(first, second);
        let latest = plans.login(&primary(), "a");
        assert_ne!(first, latest);
        assert_eq!(
            plans.step(&primary(), first, "a", fixed_now()),
            PlanStep::Use(None)
        );
    }

    // ClaudeAccountIdentityTests.compare
    #[test]
    fn compare() {
        let one = fp(&["a"], &["org-a"], &["one@example.com"]);
        let same_person = fp(&[], &["org-b"], &["one@example.com"]);
        let same_organization = fp(&["b"], &["org-a"], &["two@example.com"]);
        let different_person = fp(&["b"], &["org-b"], &["two@example.com"]);
        assert_eq!(compare_identity(&one, &same_person), Verdict::Same);
        assert_eq!(
            compare_identity(&one, &same_organization),
            Verdict::Different
        );
        assert_eq!(
            compare_identity(&one, &different_person),
            Verdict::Different
        );
        assert_eq!(
            compare_identity(&one, &fp(&[], &["org-a"], &[])),
            Verdict::Same
        );
        assert_eq!(
            compare_identity(&fp(&["a"], &[], &[]), &fp(&[], &[], &["other@example.com"])),
            Verdict::Unknown
        );
    }
}
