use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use pulse_model::{
    AccountKey, Attempt, Instant, Kind, ProductRow, ProductShare, ProviderId, ProviderUsage, State,
    Unavailability, UsageRoute, UsageScope, UsageSource, UsageWindow,
};
use pulse_platform::{Command, Headers, ProcessError, Request, Storage};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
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

pub(crate) fn parse_reply(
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

fn remembered_identity(store: &dyn Storage) -> Option<Fingerprint> {
    serde_json::from_slice(&store.load("claudeCode.primaryAccountFingerprint")?).ok()
}

fn may_substitute(desktop: &Fingerprint, store: &dyn Storage) -> bool {
    match remembered_identity(store) {
        Some(known) => compare_identity(&known, desktop) != Verdict::Different,
        None => true,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

const KEYCHAIN_PAUSE_SECONDS: i64 = 30 * 60;

/// Runtime-only state for Claude Code's login generations, concurrency gate
/// and keychain pause. No raw token ever enters this structure.
#[derive(Default)]
struct ClaudeRuntime {
    next_login: AtomicU64,
    accounts: Mutex<HashMap<AccountKey, Arc<Mutex<AccountControl>>>>,
    keychain_paused_until: Mutex<Option<Instant>>,
}

#[derive(Clone, Copy)]
struct LoginGeneration {
    id: u64,
    token_tag: u64,
}

#[derive(Default)]
struct AccountControl {
    login: Option<LoginGeneration>,
    asking: bool,
}

impl ClaudeRuntime {
    fn account(&self, account: &AccountKey) -> Arc<Mutex<AccountControl>> {
        let mut accounts = lock(&self.accounts);
        accounts
            .entry(account.clone())
            .or_insert_with(|| Arc::new(Mutex::new(AccountControl::default())))
            .clone()
    }

    fn keychain_paused(&self, now: Instant) -> bool {
        lock(&self.keychain_paused_until).is_some_and(|until| now < until)
    }

    fn pause_keychain(&self, now: Instant) {
        if let Some(until) = now.checked_add_signed(TimeDelta::seconds(KEYCHAIN_PAUSE_SECONDS)) {
            *lock(&self.keychain_paused_until) = Some(until);
        }
    }
}

fn token_tag(token: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    token.hash(&mut hasher);
    hasher.finish()
}

fn plan_memo_key(account: &AccountKey) -> String {
    format!("claudeCode.{}.plan", account.id())
}

fn checked_memo_key(account: &AccountKey) -> String {
    format!("claudeCode.{}.checked", account.id())
}

#[derive(PartialEq, Eq, Debug)]
enum PlanStep {
    Use(Option<String>),
    Fetch(Option<String>),
}

fn login_account(ctx: &FetchContext<'_>, account: &AccountKey, token: &str) -> u64 {
    let runtime = ctx.env.runtime.shared::<ClaudeRuntime>();
    let tag = token_tag(token);
    let slot = runtime.account(account);
    let mut control = lock(&slot);
    if let Some(login) = control.login {
        if login.token_tag == tag {
            return login.id;
        }
    }
    let id = runtime
        .next_login
        .fetch_add(1, Ordering::Relaxed)
        .wrapping_add(1);
    control.login = Some(LoginGeneration { id, token_tag: tag });
    control.asking = false;
    ctx.env.memo.set(&plan_memo_key(account), None);
    ctx.env.memo.set(&checked_memo_key(account), None);
    id
}

fn plan_step(
    ctx: &FetchContext<'_>,
    account: &AccountKey,
    login: u64,
    tag: u64,
    now: Instant,
) -> PlanStep {
    let runtime = ctx.env.runtime.shared::<ClaudeRuntime>();
    let slot = runtime.account(account);
    let mut control = lock(&slot);
    let Some(current) = control.login else {
        return PlanStep::Use(None);
    };
    if current.id != login || current.token_tag != tag {
        return PlanStep::Use(None);
    }
    if control.asking {
        return PlanStep::Use(ctx.env.memo.get(&plan_memo_key(account)));
    }
    let checked = ctx
        .env
        .memo
        .get(&checked_memo_key(account))
        .and_then(|text| parse_memo_time(&text));
    if checked.is_some_and(|checked| now - checked < TimeDelta::seconds(6 * 3600)) {
        return PlanStep::Use(ctx.env.memo.get(&plan_memo_key(account)));
    }
    control.asking = true;
    PlanStep::Fetch(ctx.env.memo.get(&plan_memo_key(account)))
}

fn finish_plan(
    ctx: &FetchContext<'_>,
    account: &AccountKey,
    login: u64,
    tag: u64,
    name: Option<String>,
    now: Instant,
) -> bool {
    let runtime = ctx.env.runtime.shared::<ClaudeRuntime>();
    let slot = runtime.account(account);
    let mut control = lock(&slot);
    let Some(current) = control.login else {
        return false;
    };
    if current.id != login || current.token_tag != tag {
        return false;
    }
    control.asking = false;
    ctx.env.memo.set(&plan_memo_key(account), name);
    ctx.env
        .memo
        .set(&checked_memo_key(account), Some(timestamp(now)));
    true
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
    login: u64,
) -> Option<String> {
    let tag = token_tag(token);
    let now = ctx.env.clock.now();
    match plan_step(ctx, account, login, tag, now) {
        PlanStep::Use(name) => name,
        PlanStep::Fetch(previous) => {
            let profile = fetch_profile(ctx, token).await;
            let name = profile.as_ref().and_then(|profile| profile.plan.clone());
            let finished_at = ctx.env.clock.now();
            if finish_plan(ctx, account, login, tag, name, finished_at) {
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
    let login = login_account(ctx, account, token);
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
                    let plan = plan_for(ctx, account, token, login).await;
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
    let runtime = ctx.env.runtime.shared::<ClaudeRuntime>();
    let may_prompt = ctx.env.processes.may_prompt();
    if may_prompt && runtime.keychain_paused(ctx.env.clock.now()) {
        return None;
    }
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
    match ctx
        .env
        .processes
        .run_bounded(command, Duration::from_secs(60), 1 << 20, &may_start)
        .await
    {
        Ok(output) if output.exit_code == 0 => json_object(&output.stdout),
        Ok(_) => None,
        Err(ProcessError::TimedOut) => {
            if may_prompt {
                runtime.pause_keychain(ctx.env.clock.now());
            }
            None
        }
        Err(_) => None,
    }
}

/// Claude Code's own folder, which `CLAUDE_CONFIG_DIR` moves.
fn folder(ctx: &FetchContext<'_>) -> std::path::PathBuf {
    ctx.env.paths.tool_folder("claude", ".claude")
}

fn read_credentials_file(ctx: &FetchContext<'_>) -> Option<Map<String, Value>> {
    let path = folder(ctx).join(".credentials.json");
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
    let path = folder(ctx).join("settings.json");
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
    let path = folder(ctx).join("pulse-usage.json");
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
    // Before the status line, which only moves while a session runs in a
    // terminal: whoever works in the desktop app would be shown old figures.
    if let Some(usage) = desktop_stand_in(ctx).await {
        if matches!(usage.state, State::Live) {
            return recording(usage, UsageRoute::DesktopSession, attempts);
        }
        attempts.push(attempt(UsageRoute::DesktopSession, usage.state));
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
/// The host's word that the credential is the desktop app's session, read
/// without a prompt, and may stand in for the CLI's login.
pub const DESKTOP_STANDS_IN: &str = "desktopStandsIn";
const DESKTOP_AT_KEY: &str = "claudeCode.desktop.at";

struct DesktopIdentity {
    organization: String,
    plan: Option<String>,
    fingerprint: Fingerprint,
}

/// What the remembered organization was found with, and whose it is.
#[derive(Default)]
struct DesktopScope(Mutex<Option<(Scope, Fingerprint)>>);

/// The session, as a fingerprint of it, and the organization in front.
type Scope = (String, Option<String>);

// Mac discovery supplies the session and active organization separately:
// lastActiveOrg is a local selection and never part of the Cookie header.
fn desktop_scope(ctx: &FetchContext<'_>) -> Scope {
    (
        crate::profile_http::fingerprint(ctx.credential.as_deref().unwrap_or_default()),
        ctx.settings
            .get("lastActiveOrg")
            .and_then(Value::as_str)
            .map(str::to_owned),
    )
}

enum DesktopRead {
    Success(Map<String, Value>),
    OrganizationGone,
    Failure(Unavailability),
}

fn desktop_headers(cookie: &str, os_name: &str) -> Headers {
    let mut headers = Headers::new();
    headers.insert("Cookie".into(), cookie.to_owned());
    headers.insert("Accept".into(), "application/json".into());
    headers.insert("anthropic-client-platform".into(), "web_claude_ai".into());
    headers.insert(
        "User-Agent".into(),
        format!(
            "Mozilla/5.0 ({}) AppleWebKit/537.36 \
             (KHTML, like Gecko) Claude/1.0 Chrome/130.0.0.0 Electron/33.0.0 Safari/537.36",
            if os_name == "Windows" {
                "Windows NT 10.0; Win64; x64"
            } else {
                "Macintosh; Intel Mac OS X 10_15_7"
            }
        ),
    );
    headers
}

async fn desktop_get(ctx: &FetchContext<'_>, url: &str, cookie: &str) -> DesktopRead {
    for attempt in 0..=2u64 {
        let mut request = Request::get(url);
        request.headers = desktop_headers(cookie, ctx.env.os_name);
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
    let scope = ctx.env.runtime.shared::<DesktopScope>();
    let stored = lock(&scope.0);
    let (scope, fingerprint) = stored.as_ref()?;
    if *scope != desktop_scope(ctx) {
        return None;
    }
    let organization = ctx.env.memo.get(DESKTOP_ORG_KEY)?;
    let checked = parse_memo_time(&ctx.env.memo.get(DESKTOP_AT_KEY)?)?;
    let now = ctx.env.clock.now();
    if now - checked < TimeDelta::seconds(6 * 3600) {
        Some(DesktopIdentity {
            organization,
            plan: ctx.env.memo.get(DESKTOP_PLAN_KEY),
            fingerprint: fingerprint.clone(),
        })
    } else {
        None
    }
}

fn desktop_forget(ctx: &FetchContext<'_>) {
    let scope = ctx.env.runtime.shared::<DesktopScope>();
    let mut stored = lock(&scope.0);
    *stored = None;
    ctx.env.memo.set(DESKTOP_ORG_KEY, None);
    ctx.env.memo.set(DESKTOP_PLAN_KEY, None);
    ctx.env.memo.set(DESKTOP_AT_KEY, None);
}

fn desktop_remember(ctx: &FetchContext<'_>, identity: &DesktopIdentity) {
    let scope = ctx.env.runtime.shared::<DesktopScope>();
    let mut stored = lock(&scope.0);
    *stored = Some((desktop_scope(ctx), identity.fingerprint.clone()));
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
    desktop_membership(
        &root,
        ctx.settings.get("lastActiveOrg").and_then(Value::as_str),
    )
}

fn desktop_membership(
    root: &Map<String, Value>,
    active: Option<&str>,
) -> Result<DesktopIdentity, Unavailability> {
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
    Ok(DesktopIdentity {
        organization: id.to_owned(),
        plan,
        fingerprint: fingerprint_from_bootstrap(root),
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

/// The desktop app's own session, where the host may read it without asking
/// anybody (`DESKTOP_STANDS_IN`). The two apps can be signed in as different
/// people. It is shown all the same, and marked, so that nothing compares it
/// with the readings of the CLI's account or with this computer's records.
async fn desktop_stand_in(ctx: &FetchContext<'_>) -> Option<ProviderUsage> {
    let cookie = ctx.credential.as_deref().filter(|c| !c.is_empty())?;
    if ctx.settings.get(DESKTOP_STANDS_IN) != Some(&Value::Bool(true)) {
        return None;
    }
    let mut usage = desktop_usage(ctx, &ctx.account, cookie).await;
    if matches!(usage.state, State::Live) {
        usage.source_scope = lock(&ctx.env.runtime.shared::<DesktopScope>().0)
            .as_ref()
            .filter(|(_, seen)| !may_substitute(seen, ctx.env.storage.as_ref()))
            .and_then(|(_, seen)| serde_json::to_string(seen).ok())
            .map(|seen| UsageScope {
                route: UsageRoute::DesktopSession,
                organization: None,
                identity: Some(crate::profile_http::fingerprint(&seen)),
            });
    }
    Some(usage)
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
    use pulse_platform::replay::{FixedClock, MemoryFiles, MemoryStorage};
    use pulse_platform::{Env, Output, Processes, Response};
    use serde_json::json;
    use std::collections::VecDeque;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicUsize;
    use tokio::sync::Notify;

    fn primary() -> AccountKey {
        AccountKey::primary(ProviderId::ClaudeCode)
    }

    fn fixed_now() -> Instant {
        DateTime::parse_from_rfc3339("2026-12-20T08:00:00.000Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    fn test_env(now: Instant) -> (Env, Arc<FixedClock>) {
        let clock = Arc::new(FixedClock::new(now));
        let mut env = pulse_platform::replay::offline(PathBuf::from("/home/user"), now);
        env.clock = clock.clone();
        (env, clock)
    }

    fn context<'a>(
        env: &'a Env,
        settings: &'a Map<String, Value>,
        account: &AccountKey,
    ) -> FetchContext<'a> {
        FetchContext {
            account: account.clone(),
            credential: None,
            server_address: None,
            site: None,
            source: UsageSource::Automatic,
            settings,
            env,
        }
    }

    fn parse_value(value: Value) -> ProviderUsage {
        let root = value.as_object().unwrap();
        parse_reply(root, &primary(), None, fixed_now())
    }

    #[test]
    fn desktop_uses_active_membership_and_invalidates_on_session_change() {
        let root = json!({"account":{"memberships":[
            {"organization":{"uuid":"first"}},{"organization":{"uuid":"second"}}
        ]}});
        let selected = desktop_membership(root.as_object().unwrap(), Some("second")).unwrap();
        assert_eq!(selected.organization, "second");
        let (env, _) = test_env(fixed_now());
        let mut settings = Map::new();
        settings.insert("lastActiveOrg".into(), json!("second"));
        let mut ctx = context(&env, &settings, &primary());
        ctx.credential = Some("fixture-A".into());
        desktop_remember(&ctx, &selected);
        assert_eq!(desktop_cached(&ctx).unwrap().organization, "second");
        ctx.credential = Some("fixture-B".into());
        assert!(desktop_cached(&ctx).is_none());
        settings.insert("lastActiveOrg".into(), json!("first"));
        let mut ctx = context(&env, &settings, &primary());
        ctx.credential = Some("fixture-A".into());
        assert!(desktop_cached(&ctx).is_none());
    }

    /// Without a login of the command line's, or when it has run out.
    #[tokio::test]
    async fn the_desktop_app_stands_in_and_says_when_it_is_somebody_else_s() {
        let now = fixed_now();
        let ask = |url: &str| {
            let mut request = Request::get(url);
            request.headers = desktop_headers("made-up", "");
            request.timeout = Duration::from_secs(20);
            request
        };
        let reply = |body: Value| {
            Ok(Response {
                status: 200,
                headers: Default::default(),
                body: body.to_string().into_bytes(),
            })
        };
        let replies = || {
            Arc::new(pulse_platform::replay::ReplayHttp::new(vec![
                (
                    ask("https://claude.ai/api/bootstrap"),
                    reply(json!({"account": {"uuid": "me", "memberships": [
                        {"organization": {"uuid": "org"}}
                    ]}})),
                ),
                (
                    ask("https://claude.ai/api/organizations/org/usage"),
                    reply(json!({"limits": [{"kind": "session", "percent": 40}]})),
                ),
            ]))
        };
        let read = async |permitted: bool, known: Option<&str>| {
            let (mut env, _) = test_env(now);
            env.http = replies();
            if let Some(id) = known {
                let known = json!({"account": {"uuid": id}});
                let known = fingerprint_from_profile(known.as_object().unwrap());
                remember_identity(env.storage.as_ref(), &primary(), &known);
            }
            let mut settings = Map::new();
            settings.insert(DESKTOP_STANDS_IN.into(), json!(permitted));
            let mut ctx = context(&env, &settings, &primary());
            ctx.credential = Some("made-up".into());
            automatic(&ctx).await
        };
        for (known, another) in [(None, false), (Some("me"), false), (Some("else"), true)] {
            let usage = read(true, known).await;
            assert_eq!(usage.origin, Some(UsageRoute::DesktopSession));
            assert_eq!(usage.windows[0].used_fraction, 0.4);
            assert_eq!(usage.source_scope.is_some(), another);
        }
        // Not a word of it where the user has to be asked first.
        let unasked = read(false, None).await;
        assert!(unasked.windows.is_empty());
        let mut tried = unasked.attempts.iter();
        assert!(tried.all(|attempt| attempt.route != UsageRoute::DesktopSession));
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
        let (env, _clock) = test_env(fixed_now());
        let settings = Map::new();
        let account = primary();
        let ctx = context(&env, &settings, &account);
        let added = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "work".into(),
        };
        let first = login_account(&ctx, &account, "a");
        let _ = login_account(&ctx, &added, "c");
        assert_eq!(login_account(&ctx, &account, "a"), first);
        let second = login_account(&ctx, &account, "b");
        assert_ne!(first, second);
        let latest = login_account(&ctx, &account, "a");
        assert_ne!(first, latest);
        assert_eq!(
            plan_step(&ctx, &account, first, token_tag("a"), fixed_now()),
            PlanStep::Use(None)
        );
    }

    #[test]
    fn token_switch_clears_memo_and_rejects_old_generation() {
        let (env, _clock) = test_env(fixed_now());
        let settings = Map::new();
        let account = primary();
        let ctx = context(&env, &settings, &account);
        let first = login_account(&ctx, &account, "token-a");
        assert!(finish_plan(
            &ctx,
            &account,
            first,
            token_tag("token-a"),
            Some("Old Plan".into()),
            fixed_now()
        ));
        assert_eq!(
            env.memo.get(&plan_memo_key(&account)),
            Some("Old Plan".into())
        );
        assert_eq!(login_account(&ctx, &account, "token-a"), first);
        assert_eq!(
            env.memo.get(&plan_memo_key(&account)),
            Some("Old Plan".into())
        );

        let second = login_account(&ctx, &account, "token-b");
        assert_ne!(first, second);
        assert_eq!(env.memo.get(&plan_memo_key(&account)), None);
        assert_eq!(env.memo.get(&checked_memo_key(&account)), None);
        assert_eq!(
            plan_step(&ctx, &account, first, token_tag("token-a"), fixed_now()),
            PlanStep::Use(None)
        );
        assert!(!finish_plan(
            &ctx,
            &account,
            first,
            token_tag("token-a"),
            Some("Late".into()),
            fixed_now()
        ));
        assert_eq!(env.memo.get(&plan_memo_key(&account)), None);
        assert_eq!(
            plan_step(&ctx, &account, second, token_tag("token-b"), fixed_now()),
            PlanStep::Fetch(None)
        );
        assert!(finish_plan(
            &ctx,
            &account,
            second,
            token_tag("token-b"),
            Some("New Plan".into()),
            fixed_now()
        ));
        assert_eq!(
            env.memo.get(&plan_memo_key(&account)),
            Some("New Plan".into())
        );
        let runtime = env.runtime.shared::<ClaudeRuntime>();
        let slot = runtime.account(&account);
        let control = lock(&slot);
        assert_eq!(control.login.unwrap().token_tag, token_tag("token-b"));
    }

    #[test]
    fn asking_plan_returns_cached_and_isolates_accounts() {
        let (env, _clock) = test_env(fixed_now());
        let settings = Map::new();
        let account = primary();
        let added = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "work".into(),
        };
        let ctx = context(&env, &settings, &account);
        let login = login_account(&ctx, &account, "same");
        env.memo
            .set(&plan_memo_key(&account), Some("Cached".into()));
        env.memo
            .set(&checked_memo_key(&account), Some(timestamp(fixed_now())));
        assert_eq!(login_account(&ctx, &account, "same"), login);
        assert_eq!(
            plan_step(&ctx, &account, login, token_tag("same"), fixed_now()),
            PlanStep::Use(Some("Cached".into()))
        );
        env.memo.set(
            &checked_memo_key(&account),
            Some(timestamp(fixed_now() - TimeDelta::seconds(6 * 3600))),
        );
        assert_eq!(
            plan_step(&ctx, &account, login, token_tag("same"), fixed_now()),
            PlanStep::Fetch(Some("Cached".into()))
        );
        assert_eq!(
            plan_step(&ctx, &account, login, token_tag("same"), fixed_now()),
            PlanStep::Use(Some("Cached".into()))
        );
        let added_login = login_account(&ctx, &added, "same");
        assert_eq!(
            plan_step(&ctx, &added, added_login, token_tag("same"), fixed_now()),
            PlanStep::Fetch(None)
        );
        assert!(finish_plan(
            &ctx,
            &account,
            login,
            token_tag("same"),
            Some("Fresh".into()),
            fixed_now()
        ));
        assert_eq!(
            plan_step(&ctx, &account, login, token_tag("same"), fixed_now()),
            PlanStep::Use(Some("Fresh".into()))
        );
    }

    struct DelayedProfileHttp {
        calls: AtomicUsize,
        arrived: Arc<Notify>,
        release: Arc<Notify>,
    }

    fn profile_reply(tier: &str) -> Response {
        Response {
            status: 200,
            headers: Headers::new(),
            body: format!(r#"{{"organization":{{"rate_limit_tier":"{tier}"}}}}"#).into_bytes(),
        }
    }

    #[async_trait::async_trait]
    impl pulse_platform::Http for DelayedProfileHttp {
        async fn send(&self, _request: Request) -> Result<Response, Unavailability> {
            let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            if call == 1 {
                self.arrived.notify_one();
                self.release.notified().await;
                Ok(profile_reply("plan_old"))
            } else {
                Ok(profile_reply("plan_new"))
            }
        }
    }

    #[tokio::test]
    async fn late_profile_reply_is_dropped() {
        let now = fixed_now();
        let (mut env, _clock) = test_env(now);
        let arrived = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        env.http = Arc::new(DelayedProfileHttp {
            calls: AtomicUsize::new(0),
            arrived: arrived.clone(),
            release: release.clone(),
        });
        let settings = Map::new();
        let account = primary();
        let ctx = context(&env, &settings, &account);
        let old_login = login_account(&ctx, &account, "old-token");
        let old_env = env.clone();
        let old_account = account.clone();
        let old_task = tokio::spawn(async move {
            let settings = Map::new();
            let ctx = context(&old_env, &settings, &old_account);
            plan_for(&ctx, &old_account, "old-token", old_login).await
        });
        arrived.notified().await;
        let new_login = login_account(&ctx, &account, "new-token");
        assert_ne!(old_login, new_login);
        assert_eq!(plan_for(&ctx, &account, "new-token", new_login).await, None);
        assert_eq!(
            env.memo.get(&plan_memo_key(&account)),
            Some("Plan New".into())
        );
        release.notify_one();
        assert_eq!(old_task.await.unwrap(), None);
        assert_eq!(
            env.memo.get(&plan_memo_key(&account)),
            Some("Plan New".into())
        );
        assert_eq!(
            env.memo.get(&checked_memo_key(&account)),
            Some(timestamp(now))
        );
        assert_eq!(
            plan_step(&ctx, &account, new_login, token_tag("new-token"), now),
            PlanStep::Use(Some("Plan New".into()))
        );
    }

    struct PromptProcesses {
        prompt: bool,
        runs: AtomicUsize,
        results: Mutex<VecDeque<Result<Output, ProcessError>>>,
    }

    impl PromptProcesses {
        fn new(prompt: bool, results: Vec<Result<Output, ProcessError>>) -> Self {
            Self {
                prompt,
                runs: AtomicUsize::new(0),
                results: Mutex::new(results.into()),
            }
        }
    }

    #[async_trait::async_trait]
    impl Processes for PromptProcesses {
        fn may_prompt(&self) -> bool {
            self.prompt
        }

        fn find(&self, command: &str) -> Option<PathBuf> {
            (command == "security").then(|| PathBuf::from("/virtual/bin/security"))
        }

        async fn run(&self, _command: Command, _timeout: Duration) -> Result<Output, ProcessError> {
            self.runs.fetch_add(1, Ordering::SeqCst);
            lock(&self.results)
                .pop_front()
                .unwrap_or(Err(ProcessError::Missing))
        }
    }

    fn security_output(token: &str) -> Output {
        Output {
            exit_code: 0,
            stdout: format!(r#"{{"claudeAiOauth":{{"accessToken":"{token}"}}}}"#).into_bytes(),
            stderr: Vec::new(),
        }
    }

    fn files_with_credentials(now: Instant) -> MemoryFiles {
        let mut files = MemoryFiles::default();
        files.0.insert(
            PathBuf::from("/home/user/.claude/.credentials.json"),
            (
                br#"{"claudeAiOauth":{"accessToken":"file-token"}}"#.to_vec(),
                now,
            ),
        );
        files
    }

    #[tokio::test]
    async fn prompting_keychain_timeout_pauses_thirty_minutes() {
        let now = fixed_now();
        let (mut env, clock) = test_env(now);
        let processes = Arc::new(PromptProcesses::new(
            true,
            vec![
                Err(ProcessError::TimedOut),
                Ok(security_output("keychain-token")),
            ],
        ));
        env.processes = processes.clone();
        env.files = Arc::new(files_with_credentials(now));
        let settings = Map::new();
        let ctx = context(&env, &settings, &primary());
        assert!(read_keychain_credentials(&ctx).await.is_none());
        assert_eq!(processes.runs.load(Ordering::SeqCst), 1);
        assert!(env.runtime.shared::<ClaudeRuntime>().keychain_paused(now));

        clock.advance(TimeDelta::seconds(KEYCHAIN_PAUSE_SECONDS - 1));
        let fallback = stored_credentials(&ctx).await;
        assert!(
            fallback
                .as_ref()
                .and_then(|credentials| credentials.get("claudeAiOauth"))
                .is_some()
        );
        assert_eq!(processes.runs.load(Ordering::SeqCst), 1);

        clock.advance(TimeDelta::seconds(1));
        assert!(read_keychain_credentials(&ctx).await.is_some());
        assert_eq!(processes.runs.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn replay_timeout_does_not_pause_keychain() {
        let now = fixed_now();
        let (mut env, _clock) = test_env(now);
        let processes = Arc::new(PromptProcesses::new(
            false,
            vec![
                Err(ProcessError::TimedOut),
                Ok(security_output("keychain-token")),
            ],
        ));
        env.processes = processes.clone();
        let settings = Map::new();
        let ctx = context(&env, &settings, &primary());
        assert!(read_keychain_credentials(&ctx).await.is_none());
        assert_eq!(processes.runs.load(Ordering::SeqCst), 1);
        assert!(!env.runtime.shared::<ClaudeRuntime>().keychain_paused(now));
        assert!(read_keychain_credentials(&ctx).await.is_some());
        assert_eq!(processes.runs.load(Ordering::SeqCst), 2);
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
