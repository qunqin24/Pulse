use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate};
use pulse_model::{
    AccountKey, Attempt, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageRoute, UsageSource, UsageWindow,
};
use pulse_platform::{Command, Env, ProcessError, ProcessSession, Request};
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

pub struct Codex;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Codex,
    display_name: "Codex",
    billing: Billing::Subscription,
    icon_resource: "openai",
    credential: Credential::LocalLogin,
    brand_colour: None,
    routes: &[
        UsageSource::Automatic,
        UsageSource::Endpoint,
        UsageSource::Tooling,
    ],
    sites: &[],
    setup_slug: "codex",
    discovery_paths: &[".codex"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str = "https://chatgpt.com/backend-api/wham/usage";
const APP_SERVER: &str = "codex";
const APP_SERVER_ARGUMENTS: &[&str] = &["-c", "features.plugins=false", "app-server"];
const PLAIN_ARGUMENTS: &[&str] = &["app-server"];
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// JSONSerialization bridges booleans and 0/1 numbers alike when cast to Bool.
fn swift_bool(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => match number.as_f64()? {
            1.0 => Some(true),
            0.0 => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// NSNumber bridges booleans as 0/1 as well.
fn swift_number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn swift_string(value: Option<&Value>) -> Option<&str> {
    match value? {
        Value::String(text) => Some(text),
        _ => None,
    }
}

fn int_from_number(number: f64) -> Option<i64> {
    if !number.is_finite() {
        return None;
    }
    let truncated = number.trunc();
    if truncated >= i64::MIN as f64 && truncated < 9_223_372_036_854_775_808.0 {
        Some(truncated as i64)
    } else {
        None
    }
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

fn swift_whitespace(c: char) -> bool {
    c == '\t'
        || matches!(
            c as u32,
            0x20 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000
        )
}

fn format_credit_number(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    let text = format!("{rounded:.2}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    let (sign, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", trimmed),
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    let mut grouped = String::new();
    let len = whole.len();
    for (index, ch) in whole.chars().enumerate() {
        if index > 0 && (len - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    if let Some(fraction) = fraction {
        grouped.push('.');
        grouped.push_str(fraction);
    }
    format!("{sign}{grouped}")
}

fn credit_number(node: &Map<String, Value>) -> Option<f64> {
    let raw = node.get("balance");
    swift_number(raw)
        .or_else(|| {
            swift_string(raw)
                .and_then(|text| text.trim_matches(swift_whitespace).parse::<f64>().ok())
        })
        .filter(|v| v.is_finite())
}

fn credit_balance(node: Option<&Map<String, Value>>) -> Option<String> {
    let node = node?;
    if swift_bool(node.get("unlimited")) == Some(true) {
        return None;
    }
    credit_number(node)
        .map(format_credit_number)
        .or_else(|| swift_string(node.get("balance")).map(str::to_owned))
}

fn plan_name(raw: &str) -> String {
    match raw.to_lowercase().as_str() {
        "free" => "Free".into(),
        "go" => "Go".into(),
        "plus" => "Plus".into(),
        "pro" => "Pro".into(),
        "prolite" => "Pro 5x".into(),
        "team" => "Team".into(),
        "business" => "Business".into(),
        "enterprise" => "Enterprise".into(),
        "edu" => "Edu".into(),
        _ => raw.to_owned(),
    }
}

fn window_kind(seconds: i64) -> Kind {
    match seconds {
        18_000 => Kind::FiveHour,
        604_800 => Kind::Weekly,
        _ => Kind::Other { seconds },
    }
}

fn is_group_spent(limit: &Map<String, Value>) -> bool {
    swift_bool(limit.get("limit_reached")) == Some(true)
        || swift_bool(limit.get("allowed")) == Some(false)
}

fn http_windows(
    limit: &Map<String, Value>,
    id_prefix: &str,
    scope: Option<&str>,
) -> Vec<UsageWindow> {
    let mut windows = vec![];
    for slot in ["primary_window", "secondary_window"] {
        let Some(Value::Object(node)) = limit.get(slot) else {
            continue;
        };
        let Some(percent) = swift_number(node.get("used_percent")) else {
            continue;
        };
        let seconds = swift_number(node.get("limit_window_seconds")).and_then(int_from_number);
        let resets = swift_number(node.get("reset_at")).and_then(instant_from_epoch_seconds);
        let kind = seconds
            .map(window_kind)
            .unwrap_or(Kind::Other { seconds: 0 });
        let mut window = UsageWindow::new(
            format!("{id_prefix}.{slot}"),
            kind,
            percent / 100.0,
            seconds.unwrap_or(0),
            resets,
        );
        window.scope = scope.map(str::to_owned);
        windows.push(window);
    }
    windows
}

/// "Limit reached" is per group, pinned to the fullest window. Swift's
/// `max(by:)` keeps the first on a tie.
fn marking_spent(windows: &mut [UsageWindow], spent: bool) {
    if !spent {
        return;
    }
    let mut fullest: Option<usize> = None;
    for (index, window) in windows.iter().enumerate() {
        match fullest {
            None => fullest = Some(index),
            Some(best) => {
                if windows
                    .get(best)
                    .is_some_and(|current| current.used_fraction < window.used_fraction)
                {
                    fullest = Some(index);
                }
            }
        }
    }
    let Some(fullest) = fullest else {
        return;
    };
    let Some(id) = windows.get(fullest).map(|window| window.id.clone()) else {
        return;
    };
    for window in windows {
        if window.id == id {
            window.is_exhausted = true;
        }
    }
}

fn parse_http_usage(root: &Map<String, Value>, account: AccountKey, now: Instant) -> ProviderUsage {
    let mut windows = vec![];
    let spend_reached = root
        .get("spend_control")
        .and_then(Value::as_object)
        .and_then(|control| swift_bool(control.get("reached")))
        .unwrap_or(false);
    if let Some(limit) = root.get("rate_limit").and_then(Value::as_object) {
        let mut group = http_windows(limit, "codex", None);
        let reached_type = root
            .get("rate_limit_reached_type")
            .is_some_and(|value| !value.is_null());
        marking_spent(
            &mut group,
            is_group_spent(limit) || reached_type || spend_reached,
        );
        windows.extend(group);
    }
    if let Some(extras) = root
        .get("additional_rate_limits")
        .and_then(|value| match value {
            Value::Array(items) if items.iter().all(Value::is_object) => Some(items),
            _ => None,
        })
    {
        for extra in extras {
            let Some(extra) = extra.as_object() else {
                continue;
            };
            let Some(limit) = extra.get("rate_limit").and_then(Value::as_object) else {
                continue;
            };
            let label = swift_string(extra.get("limit_name"));
            let key = swift_string(extra.get("metered_feature"))
                .or(label)
                .unwrap_or("extra");
            let mut group = http_windows(limit, key, label);
            marking_spent(&mut group, is_group_spent(limit));
            windows.extend(group);
        }
    }
    let plan = swift_string(root.get("plan_type")).map(plan_name);
    let node = root.get("credits").and_then(Value::as_object);
    let balance = credit_balance(node);
    let state = if windows.is_empty() {
        State::Unavailable {
            reason: Unavailability::NoLimitsReported,
        }
    } else {
        State::Live
    };
    let mut usage = ProviderUsage::new(account, state, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    usage.has_balance = balance.is_some();
    if usage.has_balance {
        usage.codex_credits = node.and_then(credit_number);
    }
    usage.cached_balance_text = balance;
    usage
}

fn parse_app_server_usage(result: &Map<String, Value>, now: Instant) -> ProviderUsage {
    let by_id = result
        .get("rateLimitsByLimitId")
        .and_then(|value| match value {
            Value::Object(map) if map.values().all(Value::is_object) => Some(map),
            _ => None,
        });
    let legacy = result.get("rateLimits").and_then(Value::as_object);
    let mut groups: Vec<(String, Map<String, Value>)> = if let Some(map) = by_id {
        map.iter()
            .filter_map(|(key, value)| match value {
                Value::Object(group) => Some((key.clone(), group.clone())),
                _ => None,
            })
            .collect()
    } else if let Some(map) = legacy {
        vec![("codex".into(), map.clone())]
    } else {
        vec![]
    };
    groups.sort_by(|(left_key, left), (right_key, right)| {
        let left_named = swift_string(left.get("limitName")).is_some();
        let right_named = swift_string(right.get("limitName")).is_some();
        if left_named != right_named {
            return if left_named {
                Ordering::Greater
            } else {
                Ordering::Less
            };
        }
        left_key.cmp(right_key)
    });

    let ordinary_refused = swift_bool(result.get("ordinaryUsageAllowed")) == Some(false);
    let mut windows = vec![];
    let mut plan: Option<String> = None;
    let mut credits: Option<String> = None;
    let mut amount = None;
    for (key, group) in groups {
        let scope = swift_string(group.get("limitName"));
        let mut of_group = vec![];
        for slot in ["primary", "secondary"] {
            let Some(Value::Object(node)) = group.get(slot) else {
                continue;
            };
            let Some(percent) = swift_number(node.get("usedPercent")) else {
                continue;
            };
            let minutes = swift_number(node.get("windowDurationMins")).and_then(int_from_number);
            let resets = swift_number(node.get("resetsAt")).and_then(instant_from_epoch_seconds);
            let seconds = minutes.and_then(|value| value.checked_mul(60));
            let kind = seconds
                .map(window_kind)
                .unwrap_or(Kind::Other { seconds: 0 });
            let mut window = UsageWindow::new(
                format!("{key}.{slot}_window"),
                kind,
                percent / 100.0,
                seconds.unwrap_or(0),
                resets,
            );
            window.scope = scope.map(str::to_owned);
            of_group.push(window);
        }
        let spent = swift_bool(group.get("spendControlReached")) == Some(true)
            || group
                .get("rateLimitReachedType")
                .is_some_and(|value| !value.is_null())
            || ordinary_refused;
        marking_spent(&mut of_group, spent);
        windows.extend(of_group);
        if plan.is_none() {
            plan = swift_string(group.get("planType")).map(str::to_owned);
        }
        if credits.is_none() {
            let node = group.get("credits").and_then(Value::as_object);
            credits = credit_balance(node);
            if credits.is_some() {
                amount = node.and_then(credit_number);
            }
        }
    }
    let state = if windows.is_empty() {
        State::Unavailable {
            reason: Unavailability::NoLimitsReported,
        }
    } else {
        State::Live
    };
    let mut usage = ProviderUsage::new(AccountKey::primary(ProviderId::Codex), state, Some(now));
    usage.windows = windows;
    usage.plan = plan.as_deref().map(plan_name);
    usage.has_balance = credits.is_some();
    usage.codex_credits = amount;
    usage.cached_balance_text = credits;
    usage
}

fn load_credentials(ctx: &FetchContext<'_>) -> Option<(String, String)> {
    let path = ctx
        .env
        .paths
        .tool_folder("codex", ".codex")
        .join("auth.json");
    let data = ctx.env.files.read(&path)?;
    let root: Value = serde_json::from_slice(&data).ok()?;
    let root = root.as_object()?;
    let tokens = root.get("tokens")?.as_object()?;
    let token = swift_string(tokens.get("access_token"))?.to_owned();
    let account = swift_string(tokens.get("account_id"))?.to_owned();
    Some((token, account))
}

fn usage_request(token: &str, account_id: &str) -> Request {
    let mut request = Request::get(ENDPOINT);
    request
        .headers
        .insert("Authorization".into(), format!("Bearer {token}"));
    if !account_id.is_empty() {
        request
            .headers
            .insert("ChatGPT-Account-Id".into(), account_id.to_owned());
    }
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    request.timeout = REQUEST_TIMEOUT;
    request
}

enum HttpOutcome {
    Success(Box<ProviderUsage>),
    NeedsFreshCredentials,
    Failed(Unavailability),
}

async fn fetch_over_http(
    ctx: &FetchContext<'_>,
    credentials: Option<(String, String)>,
    account: AccountKey,
) -> HttpOutcome {
    let Some((token, account_id)) = credentials else {
        return HttpOutcome::NeedsFreshCredentials;
    };
    let request = usage_request(&token, &account_id);
    for attempt in 0..=2u32 {
        match ctx.env.http.send(request.clone()).await {
            Ok(reply) => match reply.status {
                200 => {
                    let Ok(Value::Object(root)) = serde_json::from_slice::<Value>(&reply.body)
                    else {
                        return HttpOutcome::Failed(Unavailability::UnreadableReply);
                    };
                    return HttpOutcome::Success(Box::new(parse_http_usage(
                        &root,
                        account,
                        ctx.env.clock.now(),
                    )));
                }
                401 | 403 => return HttpOutcome::NeedsFreshCredentials,
                429 => return HttpOutcome::Failed(Unavailability::RateLimited),
                _ => return HttpOutcome::Failed(Unavailability::ServerError),
            },
            Err(reason) => {
                if attempt < 2 && matches!(reason, Unavailability::Unreachable) {
                    ctx.env
                        .clock
                        .sleep(Duration::from_millis(600 * u64::from(attempt + 1)))
                        .await;
                } else {
                    return HttpOutcome::Failed(Unavailability::Unreachable);
                }
            }
        }
    }
    HttpOutcome::Failed(Unavailability::Unreachable)
}

fn recording(mut usage: ProviderUsage, route: UsageRoute, earlier: Vec<Attempt>) -> ProviderUsage {
    usage.origin = usage.reports_something().then_some(route);
    let state = usage.state;
    let mut attempts = earlier;
    attempts.push(Attempt {
        route,
        state,
        discarded_for_account_mismatch: false,
    });
    usage.attempts = attempts;
    usage
}

#[derive(Debug, PartialEq, Eq)]
enum AppFailure {
    ExecutableNotFound,
    StartFailed,
    TimedOut,
    Exited,
    Server(String),
}

fn app_failure_reason(failure: AppFailure) -> Unavailability {
    match failure {
        AppFailure::ExecutableNotFound => Unavailability::SignInRequired,
        AppFailure::StartFailed => Unavailability::CodexServerFailed,
        AppFailure::TimedOut => Unavailability::Unreachable,
        AppFailure::Exited => Unavailability::ServerError,
        AppFailure::Server(message) => {
            let text = message.to_lowercase();
            let auth = ["auth", "login", "sign in", "unauthor", "credential"]
                .iter()
                .any(|needle| text.contains(needle));
            if auth {
                Unavailability::SignInRequired
            } else {
                Unavailability::ServerError
            }
        }
    }
}

enum SendOutcome {
    Result(Map<String, Value>),
    Error(String),
    StartFailed,
    TimedOut,
    Exited,
}

enum InitError {
    LaunchFailed,
    ReplyFailed,
    Server(String),
    TimedOut,
    Exited,
}

fn json_line(message: &Value) -> Option<Vec<u8>> {
    let mut line = serde_json::to_string(message).ok()?.into_bytes();
    line.push(b'\n');
    Some(line)
}

fn reply_id_matches(message: &Map<String, Value>, id: u64) -> bool {
    match message.get("id") {
        Some(Value::Number(number)) => {
            number.as_u64() == Some(id)
                || number.as_i64() == Some(id as i64)
                || number
                    .as_f64()
                    .is_some_and(|n| n.is_finite() && n.trunc() == id as f64)
        }
        Some(Value::Bool(flag)) => (*flag && id == 1) || (!*flag && id == 0),
        _ => false,
    }
}

#[derive(Default)]
struct SharedAppServer {
    server: tokio::sync::Mutex<CodexAppServer>,
}

struct CodexAppServer {
    plain_only: bool,
    next_id: u64,
    session: Option<Box<dyn ProcessSession>>,
}

impl Default for CodexAppServer {
    fn default() -> Self {
        Self {
            plain_only: false,
            next_id: 1,
            session: None,
        }
    }
}

fn shared_server(env: &Env) -> Arc<SharedAppServer> {
    env.runtime.shared::<SharedAppServer>()
}

impl CodexAppServer {
    async fn rate_limits(&mut self, env: &Env) -> Result<Map<String, Value>, AppFailure> {
        self.request(env, "account/rateLimits/read").await
    }

    async fn models(&mut self, env: &Env) -> Result<Map<String, Value>, AppFailure> {
        self.request(env, "model/list").await
    }

    #[allow(dead_code)]
    async fn account_usage(&mut self, env: &Env) -> Result<Map<String, Value>, AppFailure> {
        self.request(env, "account/usage/read").await
    }

    fn shut_down(&mut self) {
        self.session = None;
    }

    async fn notify(&mut self, method: &str) {
        let message = serde_json::json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": {}
        });
        let Some(line) = json_line(&message) else {
            return;
        };
        if let Some(session) = self.session.as_mut() {
            let _ = session.write(&line).await;
        }
    }

    async fn send_with_id(&mut self, id: u64, method: &str, params: Value) -> SendOutcome {
        let message = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        let Some(line) = json_line(&message) else {
            return SendOutcome::StartFailed;
        };
        let Some(session) = self.session.as_mut() else {
            return SendOutcome::StartFailed;
        };
        match session.write(&line).await {
            Ok(()) => {}
            Err(ProcessError::TimedOut) => return SendOutcome::TimedOut,
            Err(_) => return SendOutcome::StartFailed,
        }
        loop {
            match session.read_line(REQUEST_TIMEOUT).await {
                Ok(Some(line)) => {
                    let Ok(Value::Object(message)) = serde_json::from_slice::<Value>(&line) else {
                        continue;
                    };
                    if !reply_id_matches(&message, id) {
                        continue;
                    }
                    if let Some(Value::Object(error)) = message.get("error") {
                        let text = match error.get("message") {
                            Some(Value::String(text)) => text.clone(),
                            _ => "unknown".into(),
                        };
                        return SendOutcome::Error(text);
                    }
                    let result = match message.get("result") {
                        Some(Value::Object(result)) => result.clone(),
                        _ => Map::new(),
                    };
                    return SendOutcome::Result(result);
                }
                Ok(None) => {
                    return match session.exit_code() {
                        Some(0) | None => SendOutcome::StartFailed,
                        Some(_) => SendOutcome::Exited,
                    };
                }
                Err(ProcessError::TimedOut) => return SendOutcome::TimedOut,
                Err(_) => return SendOutcome::StartFailed,
            }
        }
    }

    async fn initialize(&mut self) -> Result<(), InitError> {
        let id = self.next_id;
        self.next_id += 1;
        let params = serde_json::json!({
            "clientInfo": {"name": "Pulse", "title": "Pulse", "version": "0.1"}
        });
        match self.send_with_id(id, "initialize", params).await {
            SendOutcome::Result(_) => {
                self.notify("initialized").await;
                Ok(())
            }
            SendOutcome::Error(message) => Err(InitError::Server(message)),
            SendOutcome::StartFailed => Err(InitError::ReplyFailed),
            SendOutcome::TimedOut => Err(InitError::TimedOut),
            SendOutcome::Exited => Err(InitError::Exited),
        }
    }

    async fn start_session(&mut self, env: &Env, arguments: &[&str]) -> Result<(), InitError> {
        let command = Command {
            command: APP_SERVER.into(),
            arguments: arguments.iter().map(|arg| (*arg).to_owned()).collect(),
            stdin: None,
        };
        match env.processes.start(command).await {
            Ok(session) => {
                self.session = Some(session);
                self.initialize().await
            }
            Err(ProcessError::TimedOut) => Err(InitError::TimedOut),
            Err(_) => Err(InitError::LaunchFailed),
        }
    }

    async fn ensure_running(&mut self, env: &Env) -> Result<(), AppFailure> {
        if self
            .session
            .as_ref()
            .is_some_and(|session| session.exit_code().is_none())
        {
            return Ok(());
        }
        self.shut_down();
        if env.processes.find(APP_SERVER).is_none() {
            return Err(AppFailure::ExecutableNotFound);
        }
        if self.plain_only {
            return match self.start_session(env, PLAIN_ARGUMENTS).await {
                Ok(()) => Ok(()),
                Err(InitError::LaunchFailed | InitError::ReplyFailed) => {
                    Err(AppFailure::StartFailed)
                }
                Err(InitError::Server(message)) => Err(AppFailure::Server(message)),
                Err(InitError::TimedOut) => Err(AppFailure::TimedOut),
                Err(InitError::Exited) => Err(AppFailure::Exited),
            };
        }
        match self.start_session(env, APP_SERVER_ARGUMENTS).await {
            Ok(()) => Ok(()),
            Err(InitError::Exited) => {
                self.shut_down();
                match self.start_session(env, PLAIN_ARGUMENTS).await {
                    Ok(()) => {
                        self.plain_only = true;
                        Ok(())
                    }
                    Err(InitError::ReplyFailed) => Err(AppFailure::StartFailed),
                    Err(InitError::LaunchFailed) => Err(AppFailure::Exited),
                    Err(InitError::Server(message)) => Err(AppFailure::Server(message)),
                    Err(InitError::TimedOut) => Err(AppFailure::TimedOut),
                    Err(InitError::Exited) => Err(AppFailure::Exited),
                }
            }
            Err(InitError::LaunchFailed | InitError::ReplyFailed) => Err(AppFailure::StartFailed),
            Err(InitError::Server(message)) => Err(AppFailure::Server(message)),
            Err(InitError::TimedOut) => Err(AppFailure::TimedOut),
        }
    }

    async fn request(&mut self, env: &Env, method: &str) -> Result<Map<String, Value>, AppFailure> {
        self.ensure_running(env).await?;
        let id = self.next_id;
        self.next_id += 1;
        match self.send_with_id(id, method, serde_json::json!({})).await {
            SendOutcome::Result(result) => Ok(result),
            SendOutcome::Error(message) => Err(AppFailure::Server(message)),
            SendOutcome::StartFailed => Err(AppFailure::StartFailed),
            SendOutcome::TimedOut => Err(AppFailure::TimedOut),
            SendOutcome::Exited => Err(AppFailure::Exited),
        }
    }
}

async fn fetch_via_app_server(ctx: &FetchContext<'_>) -> ProviderUsage {
    let shared = shared_server(ctx.env);
    let mut server = shared.server.lock().await;
    match server.rate_limits(ctx.env).await {
        Ok(result) => parse_app_server_usage(&result, ctx.env.clock.now()),
        Err(failure) => {
            ProviderUsage::unavailable(ctx.account.clone(), app_failure_reason(failure))
        }
    }
}

#[async_trait]
impl UsageProvider for Codex {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }

    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        if !ctx.account.is_primary() {
            let token = ctx.credential.clone().unwrap_or_default();
            let id = ctx
                .settings
                .get("accountID")
                .and_then(Value::as_str)
                .unwrap_or_default();
            return match fetch_over_http(&ctx, Some((token, id.to_owned())), ctx.account.clone())
                .await
            {
                HttpOutcome::Success(usage) => *usage,
                HttpOutcome::NeedsFreshCredentials => {
                    ProviderUsage::unavailable(ctx.account.clone(), Unavailability::SignInRequired)
                }
                HttpOutcome::Failed(reason) => {
                    ProviderUsage::unavailable(ctx.account.clone(), reason)
                }
            };
        }
        if ctx.source == UsageSource::Tooling {
            let usage = fetch_via_app_server(&ctx).await;
            return recording(usage, UsageRoute::AppServer, vec![]);
        }
        let credentials = load_credentials(&ctx);
        match fetch_over_http(&ctx, credentials, ctx.account.clone()).await {
            HttpOutcome::Success(usage) => recording(*usage, UsageRoute::Endpoint, vec![]),
            HttpOutcome::NeedsFreshCredentials => {
                let failure = recording(
                    ProviderUsage::unavailable(ctx.account.clone(), Unavailability::SignInRequired),
                    UsageRoute::Endpoint,
                    vec![],
                );
                if ctx.source == UsageSource::Endpoint {
                    failure
                } else {
                    let earlier = failure.attempts.clone();
                    let usage = fetch_via_app_server(&ctx).await;
                    recording(usage, UsageRoute::AppServer, earlier)
                }
            }
            HttpOutcome::Failed(reason) => recording(
                ProviderUsage::unavailable(ctx.account.clone(), reason),
                UsageRoute::Endpoint,
                vec![],
            ),
        }
    }
}

/// Account-level Codex reads and the shared app-server lifecycle.
pub mod account {
    use super::*;

    /// The reply to `model/list`, for the window starter, which picks the
    /// cheapest. The server is shut down afterwards. None when it couldn't say.
    pub async fn models_reply(env: &Env) -> Option<Map<String, Value>> {
        let shared = shared_server(env);
        let mut server = shared.server.lock().await;
        let reply = server.models(env).await.ok();
        server.shut_down();
        reply
    }

    // CodexAccountUsage.swift: the account history and reset-credit reading.
    #[derive(Clone, Debug, PartialEq)]
    pub struct CodexAccountUsageDay {
        pub date: Instant,
        pub tokens: i64,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct CodexResetCredit {
        pub id: String,
        pub expires_at: Instant,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct CodexAccountUsageResetCredit {
        pub title: String,
        pub expires_at: Option<Instant>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct CodexAccountUsage {
        pub days: Vec<CodexAccountUsageDay>,
        pub lifetime_tokens: i64,
        pub peak_daily_tokens: i64,
        pub current_streak_days: i64,
        pub longest_streak_days: i64,
        pub available_reset_credits: i64,
        pub next_expiring_credit: Option<CodexAccountUsageResetCredit>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub enum CodexResetCredits {
        Available {
            count: i64,
            next_expiry: Option<Instant>,
        },
        Unreported,
        CodexMissing,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub struct CodexResetCreditsReading {
        pub summary: CodexResetCredits,
        pub expiring: Option<Vec<CodexResetCredit>>,
    }

    impl Default for CodexResetCreditsReading {
        fn default() -> Self {
            Self {
                summary: CodexResetCredits::Unreported,
                expiring: None,
            }
        }
    }

    fn object_array(value: Option<&Value>) -> Vec<&Map<String, Value>> {
        match value {
            Some(Value::Array(items)) if items.iter().all(Value::is_object) => {
                items.iter().filter_map(Value::as_object).collect()
            }
            _ => vec![],
        }
    }

    fn reset_credits_block(limits: &Map<String, Value>) -> Option<&Map<String, Value>> {
        limits
            .get("rateLimitResetCredits")
            .and_then(Value::as_object)
    }

    fn available_credits(limits: &Map<String, Value>) -> Vec<&Map<String, Value>> {
        reset_credits_block(limits)
            .and_then(|block| match block.get("credits") {
                Some(Value::Array(items)) if items.iter().all(Value::is_object) => Some(
                    items
                        .iter()
                        .filter_map(Value::as_object)
                        .filter(|credit| swift_string(credit.get("status")) == Some("available"))
                        .collect(),
                ),
                _ => None,
            })
            .unwrap_or_default()
    }

    pub fn reset_credits(limits: &Map<String, Value>) -> CodexResetCredits {
        let Some(credits) = reset_credits_block(limits) else {
            return CodexResetCredits::Unreported;
        };
        let available = available_credits(limits);
        let stated = swift_number(credits.get("availableCount")).and_then(|value| {
            if value.is_finite() && (0.0..1_000_000.0).contains(&value) {
                int_from_number(value)
            } else {
                None
            }
        });
        let counted = stated.or_else(|| {
            credits
                .get("credits")
                .is_some()
                .then_some(available.len() as i64)
        });
        let Some(count) = counted else {
            return CodexResetCredits::Unreported;
        };
        let next_expiry = available
            .iter()
            .filter_map(|credit| {
                swift_number(credit.get("expiresAt")).and_then(instant_from_epoch_seconds)
            })
            .min();
        CodexResetCredits::Available { count, next_expiry }
    }

    fn numeric_string(value: &Value) -> Option<String> {
        match value {
            Value::String(text) => Some(text.clone()),
            Value::Number(number) => Some(number.to_string()),
            Value::Bool(flag) => Some(if *flag { "1".into() } else { "0".into() }),
            _ => None,
        }
    }

    pub fn expiring_credits(limits: &Map<String, Value>) -> Option<Vec<CodexResetCredit>> {
        reset_credits_block(limits)?;
        let credits = available_credits(limits);
        Some(
            credits
                .into_iter()
                .filter_map(|credit| {
                    let seconds = swift_number(credit.get("expiresAt"))?;
                    if !seconds.is_finite() {
                        return None;
                    }
                    let stated = credit.get("id").and_then(numeric_string);
                    let id = stated.filter(|id| !id.is_empty()).unwrap_or_else(|| {
                        let title = swift_string(credit.get("title")).unwrap_or("");
                        let rounded = int_from_number(seconds.round()).unwrap_or(0);
                        format!("{title}@{rounded}")
                    });
                    Some(CodexResetCredit {
                        id,
                        expires_at: instant_from_epoch_seconds(seconds)?,
                    })
                })
                .collect(),
        )
    }

    pub fn parse_account_usage(
        env: &Env,
        usage: &Map<String, Value>,
        limits: &Map<String, Value>,
    ) -> CodexAccountUsage {
        let empty = Map::new();
        let summary = usage
            .get("summary")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let days = object_array(usage.get("dailyUsageBuckets"))
            .into_iter()
            .filter_map(|bucket| {
                let text = swift_string(bucket.get("startDate"))?;
                let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
                let date = env.clock.start_of_day(date)?;
                let tokens = swift_number(bucket.get("tokens"))?;
                Some(CodexAccountUsageDay {
                    date,
                    tokens: int_from_number(tokens)?,
                })
            })
            .collect();
        let count = match reset_credits(limits) {
            CodexResetCredits::Available { count, .. } => count,
            CodexResetCredits::Unreported | CodexResetCredits::CodexMissing => 0,
        };
        let mut soonest: Option<CodexAccountUsageResetCredit> = None;
        for credit in available_credits(limits) {
            let Some(title) = swift_string(credit.get("title")) else {
                continue;
            };
            let candidate = CodexAccountUsageResetCredit {
                title: title.to_owned(),
                expires_at: swift_number(credit.get("expiresAt"))
                    .and_then(instant_from_epoch_seconds),
            };
            let replace = match &soonest {
                None => true,
                Some(current) => match (current.expires_at, candidate.expires_at) {
                    (None, Some(_)) => true,
                    (Some(_), None) => false,
                    (Some(current), Some(candidate)) => candidate < current,
                    (None, None) => false,
                },
            };
            if replace {
                soonest = Some(candidate);
            }
        }
        let field =
            |key: &str| int_from_number(swift_number(summary.get(key)).unwrap_or(0.0)).unwrap_or(0);
        CodexAccountUsage {
            days,
            lifetime_tokens: field("lifetimeTokens"),
            peak_daily_tokens: field("peakDailyTokens"),
            current_streak_days: field("currentStreakDays"),
            longest_streak_days: field("longestStreakDays"),
            available_reset_credits: count,
            next_expiring_credit: soonest,
        }
    }

    pub async fn fetch_account_usage(env: &Env) -> Option<CodexAccountUsage> {
        let shared = shared_server(env);
        let mut server = shared.server.lock().await;
        let usage = server.account_usage(env).await.ok()?;
        let limits = server.rate_limits(env).await.unwrap_or_default();
        Some(parse_account_usage(env, &usage, &limits))
    }

    pub async fn read_reset_credits(env: &Env) -> CodexResetCreditsReading {
        let shared = shared_server(env);
        let mut server = shared.server.lock().await;
        match server.rate_limits(env).await {
            Err(AppFailure::ExecutableNotFound) => CodexResetCreditsReading {
                summary: CodexResetCredits::CodexMissing,
                expiring: None,
            },
            Ok(root) => CodexResetCreditsReading {
                summary: reset_credits(&root),
                expiring: expiring_credits(&root),
            },
            Err(_) => CodexResetCreditsReading {
                summary: CodexResetCredits::Unreported,
                expiring: None,
            },
        }
    }

    pub async fn shutdown(env: &Env) {
        let shared = shared_server(env);
        let mut server = shared.server.lock().await;
        server.shut_down();
    }

    pub async fn fetch_reset_credits(env: &Env) -> CodexResetCreditsReading {
        read_reset_credits(env).await
    }
}

// BoundedProcess.swift helpers shared by the Codex helper.
#[allow(dead_code)]
fn helper_environment(
    leading: &str,
    inherited: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut environment = inherited.clone();
    let folder = Path::new(leading)
        .parent()
        .and_then(Path::to_str)
        .unwrap_or("");
    let path = inherited
        .get("PATH")
        .map(String::as_str)
        .unwrap_or("/usr/bin:/bin:/usr/sbin:/sbin");
    let mut parts = vec![folder.to_owned()];
    parts.extend(
        path.split(':')
            .filter(|part| !part.is_empty() && *part != folder)
            .map(str::to_owned),
    );
    environment.insert("PATH".into(), parts.join(":"));
    environment
}

const BUNDLED_CODEX: [&str; 2] = [
    "Contents/Resources/codex-cli/bin/codex",
    "Contents/Resources/codex",
];

fn command_directories(home: &str) -> Vec<String> {
    vec![
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
        format!("{home}/.local/bin"),
        format!("{home}/.bun/bin"),
        format!("{home}/.volta/bin"),
        format!("{home}/.npm-global/bin"),
        format!("{home}/Library/pnpm"),
    ]
}

fn managed_commands(home: &str, versions: impl Fn(&str) -> Vec<String>) -> Vec<String> {
    let managers = [
        (format!("{home}/.nvm/versions/node"), "bin"),
        (
            format!("{home}/Library/Application Support/fnm/node-versions"),
            "installation/bin",
        ),
        (
            format!("{home}/.local/share/fnm/node-versions"),
            "installation/bin",
        ),
        (format!("{home}/.local/share/mise/installs/node"), "bin"),
    ];
    let mut out = vec![];
    for (root, bin) in managers {
        for version in versions(&root).into_iter().rev() {
            out.push(format!("{root}/{version}/{bin}/codex"));
        }
    }
    out
}

#[allow(dead_code)]
fn codex_candidates(
    home: &str,
    path: Option<&str>,
    app: Option<&str>,
    versions: impl Fn(&str) -> Vec<String>,
) -> Vec<String> {
    let mut candidates: Vec<String> = path
        .unwrap_or("")
        .split(':')
        .filter(|part| !part.is_empty())
        .map(|part| format!("{part}/codex"))
        .collect();
    if let Some(app) = app {
        candidates.extend(
            BUNDLED_CODEX
                .iter()
                .map(|relative| format!("{app}/{relative}")),
        );
    }
    candidates.extend(
        command_directories(home)
            .into_iter()
            .map(|directory| format!("{directory}/codex")),
    );
    for app in [
        "/Applications/Codex.app".to_owned(),
        format!("{home}/Applications/Codex.app"),
        "/Applications/ChatGPT.app".to_owned(),
        format!("{home}/Applications/ChatGPT.app"),
    ] {
        candidates.extend(
            BUNDLED_CODEX
                .iter()
                .map(|relative| format!("{app}/{relative}")),
        );
    }
    candidates.extend(managed_commands(home, versions));
    candidates
}

#[allow(dead_code)]
fn append_with_ceiling(target: &mut Vec<u8>, chunk: &[u8], ceiling: usize) {
    let room = ceiling.saturating_sub(target.len());
    let take = chunk.len().min(room);
    if let Some(part) = chunk.get(..take) {
        target.extend_from_slice(part);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::{Processes, replay};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    fn object(text: &str) -> Map<String, Value> {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        }
    }

    fn at(seconds: i64) -> Instant {
        DateTime::from_timestamp(seconds, 0).unwrap_or_default()
    }

    // CodexCreditBalanceTests.trailingZeros, twoPlaces, numericBalance, unlimitedAndProse
    #[test]
    fn credits_reach_the_host_before_rounding_on_both_routes() {
        let http = object(r#"{"credits":{"balance":"2500.125"}}"#);
        let app = object(r#"{"rateLimits":{"credits":{"balance":2500.125}}}"#);
        let account = AccountKey::primary(ProviderId::Codex);
        assert_eq!(
            parse_http_usage(&http, account, at(0)).codex_credits,
            Some(2500.125)
        );
        assert_eq!(
            parse_app_server_usage(&app, at(0)).codex_credits,
            Some(2500.125)
        );
        let unlimited = object(r#"{"rateLimits":{"credits":{"balance":1,"unlimited":true}}}"#);
        assert_eq!(
            parse_app_server_usage(&unlimited, at(0)).codex_credits,
            None
        );
    }

    #[test]
    fn credit_balance_formatting() {
        let shown = credit_balance(Some(&object(r#"{"balance":"2500.0000000000"}"#)));
        assert!(shown.is_some());
        let text = shown.unwrap_or_default();
        assert!(!text.contains("0000"));
        assert_eq!(
            text.chars()
                .filter(char::is_ascii_digit)
                .collect::<String>(),
            "2500"
        );
        assert_eq!(
            credit_balance(Some(&object(r#"{"balance":"0.0000000000"}"#))),
            Some("0".into())
        );
        let shown = credit_balance(Some(&object(r#"{"balance":"12.3456000000"}"#)));
        assert!(shown.is_some());
        assert_eq!(
            shown
                .unwrap_or_default()
                .chars()
                .filter(char::is_ascii_digit)
                .collect::<String>(),
            "1235"
        );
        assert_eq!(
            credit_balance(Some(&object(r#"{"balance":7}"#))),
            Some("7".into())
        );
        assert_eq!(
            credit_balance(Some(&object(r#"{"unlimited":true,"balance":"0"}"#))),
            None
        );
        assert_eq!(
            credit_balance(Some(&object(r#"{"balance":"n/a"}"#))),
            Some("n/a".into())
        );
        assert_eq!(credit_balance(None), None);
        assert_eq!(credit_balance(Some(&object("{}"))), None);
    }

    // CodexWindowIdTests.sameIds, pinHolds
    #[test]
    fn same_window_ids_and_pin() {
        let http = object(
            r#"{"plan_type":"plus","rate_limit":{"primary_window":{"used_percent":12,"limit_window_seconds":18000,"reset_at":1900000000},"secondary_window":{"used_percent":40,"limit_window_seconds":604800,"reset_at":1900500000}},"additional_rate_limits":[{"limit_name":"GPT-5-Codex-Spark","metered_feature":"codex_bengalfox","rate_limit":{"primary_window":{"used_percent":5,"limit_window_seconds":18000}}}]}"#,
        );
        let app_server = object(
            r#"{"rateLimitsByLimitId":{"codex":{"planType":"plus","primary":{"usedPercent":12,"windowDurationMins":300,"resetsAt":1900000000},"secondary":{"usedPercent":40,"windowDurationMins":10080,"resetsAt":1900500000}},"codex_bengalfox":{"limitName":"GPT-5-Codex-Spark","primary":{"usedPercent":5,"windowDurationMins":300}}}}"#,
        );
        let now = at(1_900_000_000);
        let over_http = parse_http_usage(&http, AccountKey::primary(ProviderId::Codex), now);
        let over_server = parse_app_server_usage(&app_server, now);
        let ids: std::collections::BTreeSet<_> =
            over_http.windows.iter().map(|w| w.id.clone()).collect();
        let server_ids: std::collections::BTreeSet<_> =
            over_server.windows.iter().map(|w| w.id.clone()).collect();
        assert_eq!(ids, server_ids);
        assert!(ids.contains("codex.primary_window"));
        for usage in [&over_http, &over_server] {
            assert_eq!(
                usage
                    .headline_window(Some("codex.primary_window"))
                    .map(|window| window.kind),
                Some(Kind::FiveHour)
            );
        }
        assert_eq!(over_http.plan.as_deref(), Some("Plus"));
        assert_eq!(over_server.plan.as_deref(), Some("Plus"));
    }

    // CodexWindowIdTests.oldPinsRenamed belongs to AppSettings, not the provider.
    #[test]
    fn plan_names() {
        for (raw, expected) in [
            ("free", "Free"),
            ("GO", "Go"),
            ("plus", "Plus"),
            ("pro", "Pro"),
            ("prolite", "Pro 5x"),
            ("team", "Team"),
            ("business", "Business"),
            ("enterprise", "Enterprise"),
            ("edu", "Edu"),
            ("custom", "custom"),
        ] {
            assert_eq!(plan_name(raw), expected);
        }
    }

    // BillingTests.CodexResetCreditsTests.count, counted, unreported
    #[test]
    fn reset_credits_reading() {
        let limits = object(
            r#"{"rateLimitResetCredits":{"availableCount":2,"credits":[{"title":"a","status":"available","expiresAt":1900000000},{"title":"b","status":"available","expiresAt":1800000000},{"title":"c","status":"used","expiresAt":1700000000}]}}"#,
        );
        assert_eq!(
            account::reset_credits(&limits),
            account::CodexResetCredits::Available {
                count: 2,
                next_expiry: Some(at(1_800_000_000))
            }
        );
        let counted = object(
            r#"{"rateLimitResetCredits":{"credits":[{"status":"available"},{"status":"used"}]}}"#,
        );
        assert_eq!(
            account::reset_credits(&counted),
            account::CodexResetCredits::Available {
                count: 1,
                next_expiry: None
            }
        );
        let none = object(r#"{"rateLimitResetCredits":{"credits":[]}}"#);
        assert_eq!(
            account::reset_credits(&none),
            account::CodexResetCredits::Available {
                count: 0,
                next_expiry: None
            }
        );
        assert_eq!(
            account::reset_credits(&object("{}")),
            account::CodexResetCredits::Unreported
        );
        assert_eq!(
            account::reset_credits(&object(r#"{"rateLimitResetCredits":{}}"#)),
            account::CodexResetCredits::Unreported
        );
    }

    // ResetReminderTests.parsesCredits
    #[test]
    fn expiring_credit_ids_and_dates() {
        let limits = object(
            r#"{"rateLimitResetCredits":{"availableCount":2,"credits":[{"id":"a","status":"available","expiresAt":1800003600},{"id":"b","status":"used","expiresAt":1800003600},{"id":"c","status":"available"},{"status":"available","title":"Bonus","expiresAt":1800090000}]}}"#,
        );
        assert_eq!(
            account::expiring_credits(&limits),
            Some(vec![
                account::CodexResetCredit {
                    id: "a".into(),
                    expires_at: at(1_800_003_600),
                },
                account::CodexResetCredit {
                    id: "Bonus@1800090000".into(),
                    expires_at: at(1_800_090_000),
                },
            ])
        );
        assert_eq!(account::expiring_credits(&object("{}")), None);
        assert_eq!(
            account::expiring_credits(&object(r#"{"rateLimitResetCredits":{"credits":[]}}"#)),
            Some(vec![])
        );
    }

    // WindowPrimerTests.codexZeroReset
    #[test]
    fn zero_reset_survives() {
        let root = object(
            r#"{"rate_limit":{"primary_window":{"used_percent":0,"limit_window_seconds":18000,"reset_at":0}}}"#,
        );
        let usage = parse_http_usage(
            &root,
            AccountKey::primary(ProviderId::Codex),
            at(1_900_000_000),
        );
        let window = usage.windows.first();
        assert!(window.is_some());
        assert_eq!(window.map(|w| w.resets_at), Some(Some(at(0))));
        assert_eq!(window.map(|w| w.kind), Some(Kind::FiveHour));
    }

    // BillingTests.CodexHelperEnvironmentTests.pathLeadsWithCodexFolder, noInheritedPath
    #[test]
    fn helper_environment_path() {
        let inherited = BTreeMap::from([
            (
                "PATH".to_owned(),
                "/usr/bin:/Users/me/.nvm/versions/node/v24/bin:/bin".to_owned(),
            ),
            ("HTTPS_PROXY".to_owned(), "http://proxy:8080".to_owned()),
        ]);
        let environment =
            helper_environment("/Users/me/.nvm/versions/node/v24/bin/codex", &inherited);
        assert_eq!(
            environment.get("PATH").map(String::as_str),
            Some("/Users/me/.nvm/versions/node/v24/bin:/usr/bin:/bin")
        );
        assert_eq!(
            environment.get("HTTPS_PROXY").map(String::as_str),
            Some("http://proxy:8080")
        );
        let environment = helper_environment("/opt/homebrew/bin/codex", &BTreeMap::new());
        assert_eq!(
            environment.get("PATH").map(String::as_str),
            Some("/opt/homebrew/bin:/usr/bin:/bin:/usr/sbin:/sbin")
        );
    }

    // BillingTests.CodexLocatorTests.candidates, CodexLocatorAppTests.appFirst, newerLayoutFirst
    #[test]
    fn codex_candidate_order() {
        let listed = codex_candidates("/Users/me", Some("/usr/bin:/bin"), None, |root| {
            if root.ends_with(".nvm/versions/node") {
                vec!["v20.1.0".into(), "v24.11.1".into()]
            } else {
                vec![]
            }
        });
        assert_eq!(listed.first().map(String::as_str), Some("/usr/bin/codex"));
        assert!(listed.contains(&"/Applications/Codex.app/Contents/Resources/codex".into()));
        assert!(listed.contains(&"/Applications/ChatGPT.app/Contents/Resources/codex".into()));
        assert!(
            listed.contains(&"/Users/me/Applications/ChatGPT.app/Contents/Resources/codex".into())
        );
        let nvm: Vec<_> = listed.iter().filter(|path| path.contains(".nvm")).collect();
        assert_eq!(
            nvm,
            [
                &"/Users/me/.nvm/versions/node/v24.11.1/bin/codex".to_owned(),
                &"/Users/me/.nvm/versions/node/v20.1.0/bin/codex".to_owned()
            ]
        );
        let listed = codex_candidates(
            "/Users/me",
            None,
            Some("/Volumes/Apps/ChatGPT.app"),
            |_| vec![],
        );
        assert_eq!(
            listed.first().map(String::as_str),
            Some("/Volumes/Apps/ChatGPT.app/Contents/Resources/codex-cli/bin/codex")
        );
        assert_eq!(
            listed.get(1).map(String::as_str),
            Some("/Volumes/Apps/ChatGPT.app/Contents/Resources/codex")
        );
        let listed = codex_candidates("/Users/me", None, None, |_| vec![]);
        let new = listed
            .iter()
            .position(|p| p == "/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex");
        let old = listed
            .iter()
            .position(|p| p == "/Applications/ChatGPT.app/Contents/Resources/codex");
        assert!(new.is_some() && old.is_some());
        if let (Some(new), Some(old)) = (new, old) {
            assert!(new < old);
        }
        assert!(listed.contains(
            &"/Users/me/Applications/Codex.app/Contents/Resources/codex-cli/bin/codex".into()
        ));
    }

    // BoundedProcessCeilingTests.ceilingIsExact, underCeilingIsWhole
    #[test]
    fn output_ceiling_is_exact() {
        let chunks = [vec![0u8; 65_536], vec![0u8; 65_536], vec![0u8; 65_536]];
        let mut output = vec![];
        for chunk in &chunks {
            append_with_ceiling(&mut output, chunk, 100_003);
        }
        assert_eq!(output.len(), 100_003);
        let mut output = vec![];
        append_with_ceiling(&mut output, &vec![0u8; 5_000], 100_003);
        assert_eq!(output.len(), 5_000);
    }

    #[test]
    fn account_usage_parses_days_and_summary() {
        let usage = object(
            r#"{"summary":{"lifetimeTokens":1000.9,"peakDailyTokens":600,"currentStreakDays":2,"longestStreakDays":4},"dailyUsageBuckets":[{"startDate":"2026-12-19","tokens":400.5},{"startDate":"bad","tokens":9},{"startDate":"2026-12-20","tokens":600}]}"#,
        );
        let limits = object(
            r#"{"rateLimitResetCredits":{"credits":[{"status":"available","title":"Later","expiresAt":1800003600},{"status":"available","title":"Soon","expiresAt":1800000000}]}}"#,
        );
        let env = replay::offline("/home/user".into(), at(1_900_000_000));
        let parsed = account::parse_account_usage(&env, &usage, &limits);
        assert_eq!(parsed.days.len(), 2);
        assert_eq!(parsed.days.first().map(|day| day.tokens), Some(400));
        assert_eq!(parsed.lifetime_tokens, 1000);
        assert_eq!(parsed.available_reset_credits, 2);
        assert_eq!(
            parsed.next_expiring_credit,
            Some(account::CodexAccountUsageResetCredit {
                title: "Soon".into(),
                expires_at: Some(at(1_800_000_000)),
            })
        );
    }

    enum ScriptResult {
        Output { exit_code: i32, stdout: Vec<u8> },
        Failed,
        TimedOut,
    }

    struct Script {
        args: Vec<String>,
        result: ScriptResult,
    }

    struct MockSession {
        invocation: Arc<Mutex<Command>>,
        lines: VecDeque<Vec<u8>>,
        status: Option<i32>,
        eof: bool,
    }

    #[async_trait]
    impl ProcessSession for MockSession {
        async fn write(&mut self, bytes: &[u8]) -> Result<(), ProcessError> {
            match self.invocation.lock() {
                Ok(mut command) => {
                    command
                        .stdin
                        .get_or_insert_with(Vec::new)
                        .extend_from_slice(bytes);
                    Ok(())
                }
                Err(_) => Err(ProcessError::Failed),
            }
        }
        async fn read_line(&mut self, _timeout: Duration) -> Result<Option<Vec<u8>>, ProcessError> {
            if self.status.is_none() {
                return Err(ProcessError::TimedOut);
            }
            let line = self.lines.pop_front();
            self.eof = line.is_none();
            Ok(line)
        }
        fn exit_code(&self) -> Option<i32> {
            self.status.filter(|_| self.eof)
        }
    }

    struct ScriptedProcesses {
        scripts: Mutex<VecDeque<Script>>,
        invocations: Mutex<Vec<Arc<Mutex<Command>>>>,
    }

    impl ScriptedProcesses {
        fn new(scripts: Vec<Script>) -> Self {
            Self {
                scripts: Mutex::new(scripts.into()),
                invocations: Mutex::new(vec![]),
            }
        }
        fn invocations(&self) -> Vec<(Vec<String>, String)> {
            match self.invocations.lock() {
                Ok(list) => list
                    .iter()
                    .filter_map(|command| command.lock().ok())
                    .map(|command| {
                        (
                            command.arguments.clone(),
                            command
                                .stdin
                                .as_ref()
                                .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
                                .unwrap_or_default(),
                        )
                    })
                    .collect(),
                Err(_) => vec![],
            }
        }
    }

    #[async_trait]
    impl Processes for ScriptedProcesses {
        fn find(&self, command: &str) -> Option<std::path::PathBuf> {
            let found = self.scripts.lock().ok().is_some_and(|scripts| {
                scripts.iter().any(|script| {
                    script.args == APP_SERVER_ARGUMENTS || script.args == PLAIN_ARGUMENTS
                })
            });
            (found && command == APP_SERVER).then(|| std::path::PathBuf::from(command))
        }
        async fn run(
            &self,
            _command: Command,
            _timeout: Duration,
        ) -> Result<pulse_platform::Output, ProcessError> {
            Err(ProcessError::Failed)
        }
        async fn start(&self, command: Command) -> Result<Box<dyn ProcessSession>, ProcessError> {
            let mut scripts = match self.scripts.lock() {
                Ok(scripts) => scripts,
                Err(_) => return Err(ProcessError::Failed),
            };
            let Some(script) = scripts.pop_front() else {
                return Err(ProcessError::Missing);
            };
            if script.args != command.arguments || command.stdin.is_some() {
                return Err(ProcessError::Failed);
            }
            let recorded = Arc::new(Mutex::new(command));
            if let Ok(mut list) = self.invocations.lock() {
                list.push(recorded.clone());
            }
            match script.result {
                ScriptResult::Failed => Err(ProcessError::Failed),
                ScriptResult::TimedOut => Ok(Box::new(MockSession {
                    invocation: recorded,
                    lines: VecDeque::new(),
                    status: None,
                    eof: false,
                })),
                ScriptResult::Output { exit_code, stdout } => {
                    let mut lines = VecDeque::new();
                    let mut rest = stdout.as_slice();
                    while let Some(position) = rest.iter().position(|&byte| byte == b'\n') {
                        if let Some(line) = rest.get(..position) {
                            lines.push_back(line.to_vec());
                        }
                        rest = rest.get(position + 1..).unwrap_or(&[]);
                    }
                    Ok(Box::new(MockSession {
                        invocation: recorded,
                        lines,
                        status: Some(exit_code),
                        eof: false,
                    }))
                }
            }
        }
    }

    fn stdout_for(ids: &[u64], result_json: &str) -> Vec<u8> {
        let mut text = String::new();
        if let Some(first) = ids.first() {
            text.push_str(&format!("{{\"id\":{first},\"result\":{{}}}}\n"));
        }
        if let Some(second) = ids.get(1) {
            text.push_str(&format!("{{\"id\":{second},\"result\":{result_json}}}\n"));
        }
        text.into_bytes()
    }

    fn args_of(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    // CodexAppServerLaunchTests.pluginsOff
    #[tokio::test]
    async fn app_server_uses_plugins_off_arguments() {
        let mut stdout = stdout_for(&[1, 2], r#"{"rateLimitsByLimitId":{}}"#);
        stdout.extend_from_slice(b"{\"id\":3,\"result\":{\"models\":[]}}\n");
        let processes = Arc::new(ScriptedProcesses::new(vec![Script {
            args: args_of(APP_SERVER_ARGUMENTS),
            result: ScriptResult::Output {
                exit_code: 0,
                stdout,
            },
        }]));
        let env = Box::leak(Box::new(pulse_platform::Env {
            processes: processes.clone(),
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        }));
        let mut server = CodexAppServer::default();
        assert!(server.rate_limits(env).await.is_ok());
        assert!(server.models(env).await.is_ok());
        let invocations = processes.invocations();
        assert_eq!(invocations.len(), 1);
        assert_eq!(
            invocations.first().map(|i| i.0.clone()),
            Some(args_of(APP_SERVER_ARGUMENTS))
        );
        assert_eq!(
            invocations.first().map(|i| i.1.clone()),
            Some("{\"id\":1,\"jsonrpc\":\"2.0\",\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"Pulse\",\"title\":\"Pulse\",\"version\":\"0.1\"}}}\n{\"jsonrpc\":\"2.0\",\"method\":\"initialized\",\"params\":{}}\n{\"id\":2,\"jsonrpc\":\"2.0\",\"method\":\"account/rateLimits/read\",\"params\":{}}\n{\"id\":3,\"jsonrpc\":\"2.0\",\"method\":\"model/list\",\"params\":{}}\n".to_owned())
        );
    }

    // CodexAppServerLaunchTests.olderCLI
    #[tokio::test]
    async fn app_server_falls_back_to_plain_and_keeps_it() {
        let override_args = args_of(APP_SERVER_ARGUMENTS);
        let plain_args = args_of(PLAIN_ARGUMENTS);
        let processes = Arc::new(ScriptedProcesses::new(vec![
            Script {
                args: override_args.clone(),
                result: ScriptResult::Output {
                    exit_code: 2,
                    stdout: vec![],
                },
            },
            Script {
                args: plain_args.clone(),
                result: ScriptResult::Output {
                    exit_code: 0,
                    stdout: stdout_for(&[2, 3], r#"{"rateLimitsByLimitId":{}}"#),
                },
            },
            Script {
                args: plain_args.clone(),
                result: ScriptResult::Output {
                    exit_code: 0,
                    stdout: stdout_for(&[4, 5], r#"{"rateLimitsByLimitId":{}}"#),
                },
            },
        ]));
        let env = Box::leak(Box::new(pulse_platform::Env {
            processes: processes.clone(),
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        }));
        let mut server = CodexAppServer::default();
        assert!(server.rate_limits(env).await.is_ok());
        server.shut_down();
        assert!(server.rate_limits(env).await.is_ok());
        let invocations = processes.invocations();
        let arguments: Vec<Vec<String>> = invocations.iter().map(|i| i.0.clone()).collect();
        assert_eq!(
            arguments,
            vec![override_args, plain_args.clone(), plain_args]
        );
        assert_eq!(
            invocations.first().map(|i| i.1.as_str()),
            Some(
                "{\"id\":1,\"jsonrpc\":\"2.0\",\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"Pulse\",\"title\":\"Pulse\",\"version\":\"0.1\"}}}\n"
            )
        );
        assert_eq!(
            invocations.get(1).map(|i| i.1.as_str()),
            Some(
                "{\"id\":2,\"jsonrpc\":\"2.0\",\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"Pulse\",\"title\":\"Pulse\",\"version\":\"0.1\"}}}\n{\"jsonrpc\":\"2.0\",\"method\":\"initialized\",\"params\":{}}\n{\"id\":3,\"jsonrpc\":\"2.0\",\"method\":\"account/rateLimits/read\",\"params\":{}}\n"
            )
        );
    }

    // CodexAppServerLaunchTests.diesEitherWay
    #[tokio::test]
    async fn app_server_dies_either_way_keeps_override() {
        let override_args = args_of(APP_SERVER_ARGUMENTS);
        let plain_args = args_of(PLAIN_ARGUMENTS);
        let failed = |args: Vec<String>| Script {
            args,
            result: ScriptResult::Output {
                exit_code: 3,
                stdout: vec![],
            },
        };
        let processes = Arc::new(ScriptedProcesses::new(vec![
            failed(override_args.clone()),
            failed(plain_args.clone()),
            failed(override_args.clone()),
            failed(plain_args.clone()),
        ]));
        let env = Box::leak(Box::new(pulse_platform::Env {
            processes: processes.clone(),
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        }));
        let mut server = CodexAppServer::default();
        assert_eq!(server.rate_limits(env).await, Err(AppFailure::Exited));
        assert_eq!(server.rate_limits(env).await, Err(AppFailure::Exited));
        let invocations = processes.invocations();
        let arguments: Vec<Vec<String>> = invocations.iter().map(|i| i.0.clone()).collect();
        assert_eq!(
            arguments,
            vec![
                override_args.clone(),
                plain_args.clone(),
                override_args,
                plain_args
            ]
        );
    }

    #[tokio::test]
    async fn app_server_timeout_then_fresh_connection_continues_ids() {
        let override_args = args_of(APP_SERVER_ARGUMENTS);
        let processes = Arc::new(ScriptedProcesses::new(vec![
            Script {
                args: override_args.clone(),
                result: ScriptResult::TimedOut,
            },
            Script {
                args: override_args,
                result: ScriptResult::Output {
                    exit_code: 0,
                    stdout: stdout_for(&[2, 3], r#"{"rateLimitsByLimitId":{}}"#),
                },
            },
        ]));
        let env = Box::leak(Box::new(pulse_platform::Env {
            processes: processes.clone(),
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        }));
        let mut server = CodexAppServer::default();
        assert_eq!(server.rate_limits(env).await, Err(AppFailure::TimedOut));
        server.shut_down();
        assert!(server.rate_limits(env).await.is_ok());
        let invocations = processes.invocations();
        assert_eq!(invocations.len(), 2);
        assert_eq!(
            invocations.first().map(|i| i.1.as_str()),
            Some(
                "{\"id\":1,\"jsonrpc\":\"2.0\",\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"Pulse\",\"title\":\"Pulse\",\"version\":\"0.1\"}}}\n"
            )
        );
        assert_eq!(
            invocations.get(1).map(|i| i.1.as_str()),
            Some(
                "{\"id\":2,\"jsonrpc\":\"2.0\",\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"Pulse\",\"title\":\"Pulse\",\"version\":\"0.1\"}}}\n{\"jsonrpc\":\"2.0\",\"method\":\"initialized\",\"params\":{}}\n{\"id\":3,\"jsonrpc\":\"2.0\",\"method\":\"account/rateLimits/read\",\"params\":{}}\n"
            )
        );
    }

    #[tokio::test]
    async fn app_server_failure_mapping() {
        let empty = Arc::new(ScriptedProcesses::new(vec![]));
        let empty_env = Box::leak(Box::new(pulse_platform::Env {
            processes: empty,
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        }));
        let mut missing = CodexAppServer::default();
        assert_eq!(
            missing.rate_limits(empty_env).await,
            Err(AppFailure::ExecutableNotFound)
        );
        assert_eq!(
            app_failure_reason(AppFailure::ExecutableNotFound),
            Unavailability::SignInRequired
        );
        assert_eq!(
            app_failure_reason(AppFailure::StartFailed),
            Unavailability::CodexServerFailed
        );
        assert_eq!(
            app_failure_reason(AppFailure::TimedOut),
            Unavailability::Unreachable
        );
        assert_eq!(
            app_failure_reason(AppFailure::Exited),
            Unavailability::ServerError
        );
        assert_eq!(
            app_failure_reason(AppFailure::Server("Please sign in first".into())),
            Unavailability::SignInRequired
        );
        assert_eq!(
            app_failure_reason(AppFailure::Server("fixture refusal".into())),
            Unavailability::ServerError
        );

        let timeout_processes = Arc::new(ScriptedProcesses::new(vec![Script {
            args: args_of(APP_SERVER_ARGUMENTS),
            result: ScriptResult::TimedOut,
        }]));
        let timeout_env = Box::leak(Box::new(pulse_platform::Env {
            processes: timeout_processes,
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        }));
        let mut server = CodexAppServer::default();
        assert_eq!(
            server.rate_limits(timeout_env).await,
            Err(AppFailure::TimedOut)
        );

        let failed_processes = Arc::new(ScriptedProcesses::new(vec![Script {
            args: args_of(APP_SERVER_ARGUMENTS),
            result: ScriptResult::Failed,
        }]));
        let failed_env = Box::leak(Box::new(pulse_platform::Env {
            processes: failed_processes,
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        }));
        let mut server = CodexAppServer::default();
        assert_eq!(
            server.rate_limits(failed_env).await,
            Err(AppFailure::StartFailed)
        );

        let error_processes = Arc::new(ScriptedProcesses::new(vec![Script {
            args: args_of(APP_SERVER_ARGUMENTS),
            result: ScriptResult::Output {
                exit_code: 0,
                stdout: b"{\"id\":1,\"result\":{}}\n{\"id\":2,\"error\":{\"message\":\"fixture refusal\"}}\n".to_vec(),
            },
        }]));
        let error_env = Box::leak(Box::new(pulse_platform::Env {
            processes: error_processes,
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        }));
        let mut server = CodexAppServer::default();
        assert_eq!(
            server.rate_limits(error_env).await,
            Err(AppFailure::Server("fixture refusal".into()))
        );

        let no_reply_processes = Arc::new(ScriptedProcesses::new(vec![Script {
            args: args_of(APP_SERVER_ARGUMENTS),
            result: ScriptResult::Output {
                exit_code: 0,
                stdout: b"{\"id\":1,\"result\":{}}\n".to_vec(),
            },
        }]));
        let no_reply_env = Box::leak(Box::new(pulse_platform::Env {
            processes: no_reply_processes,
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        }));
        let mut server = CodexAppServer::default();
        assert_eq!(
            server.rate_limits(no_reply_env).await,
            Err(AppFailure::StartFailed)
        );
    }

    struct LocalClock;

    #[async_trait]
    impl pulse_platform::Clock for LocalClock {
        fn now(&self) -> Instant {
            at(0)
        }
        fn local_day(&self, day: Instant) -> NaiveDate {
            day.date_naive()
        }
        fn start_of_day(&self, day: NaiveDate) -> Option<Instant> {
            let eight = day.and_hms_opt(8, 0, 0)?;
            Some(DateTime::from_naive_utc_and_offset(eight, chrono::Utc))
        }
        async fn sleep(&self, _delay: Duration) {}
    }

    #[test]
    fn account_usage_days_use_clock_start_of_day() {
        let env = pulse_platform::Env {
            clock: Arc::new(LocalClock),
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        };
        let usage = object(r#"{"dailyUsageBuckets":[{"startDate":"2026-12-20","tokens":600}]}"#);
        let parsed = account::parse_account_usage(&env, &usage, &Map::new());
        let expected = NaiveDate::from_ymd_opt(2026, 12, 20)
            .and_then(|day| day.and_hms_opt(8, 0, 0))
            .map(|naive| DateTime::from_naive_utc_and_offset(naive, chrono::Utc));
        assert_eq!(parsed.days.first().map(|day| day.date), expected);
    }

    #[tokio::test]
    async fn shared_account_usage_and_reset_credits_reuse_connection_and_reconnect() {
        let rate_limits_result = r#"{"rateLimitsByLimitId":{"codex":{"planType":"plus","primary":{"usedPercent":10,"windowDurationMins":300}}}}"#;
        let usage_result = r#"{"summary":{"lifetimeTokens":100},"dailyUsageBuckets":[{"startDate":"2026-12-20","tokens":50}]}"#;
        let limits_result = r#"{"rateLimitResetCredits":{"availableCount":1,"credits":[{"id":"c","status":"available","expiresAt":1800000000}]}}"#;
        let mut first_stdout = stdout_for(&[1, 2], rate_limits_result);
        first_stdout
            .extend_from_slice(format!("{{\"id\":3,\"result\":{usage_result}}}\n").as_bytes());
        first_stdout
            .extend_from_slice(format!("{{\"id\":4,\"result\":{limits_result}}}\n").as_bytes());
        first_stdout
            .extend_from_slice(format!("{{\"id\":5,\"result\":{limits_result}}}\n").as_bytes());
        let mut second_stdout = stdout_for(&[6, 7], limits_result);
        second_stdout
            .extend_from_slice(format!("{{\"id\":8,\"result\":{limits_result}}}\n").as_bytes());
        let processes = Arc::new(ScriptedProcesses::new(vec![
            Script {
                args: args_of(APP_SERVER_ARGUMENTS),
                result: ScriptResult::Output {
                    exit_code: 0,
                    stdout: first_stdout,
                },
            },
            Script {
                args: args_of(APP_SERVER_ARGUMENTS),
                result: ScriptResult::Output {
                    exit_code: 0,
                    stdout: second_stdout,
                },
            },
        ]));
        let env = pulse_platform::Env {
            processes: processes.clone(),
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        };
        let settings = Map::new();
        let ctx = crate::FetchContext {
            account: AccountKey::primary(ProviderId::Codex),
            credential: None,
            server_address: None,
            site: None,
            source: UsageSource::Tooling,
            settings: &settings,
            env: &env,
        };
        let usage = UsageProvider::fetch(&Codex, ctx).await;
        assert_eq!(usage.state, State::Live);
        assert_eq!(usage.windows.len(), 1);

        let account = account::fetch_account_usage(&env)
            .await
            .expect("account usage");
        assert_eq!(account.lifetime_tokens, 100);
        assert_eq!(account.days.len(), 1);
        assert_eq!(account.available_reset_credits, 1);

        let reading = account::read_reset_credits(&env).await;
        assert_eq!(
            reading.summary,
            account::CodexResetCredits::Available {
                count: 1,
                next_expiry: Some(at(1_800_000_000)),
            }
        );
        assert_eq!(reading.expiring.as_ref().map(Vec::len), Some(1));
        let invocations = processes.invocations();
        assert_eq!(invocations.len(), 1);
        let first_stdin = invocations.first().map(|i| i.1.clone()).unwrap_or_default();
        for id in [1, 2, 3, 4, 5] {
            assert!(first_stdin.contains(&format!("\"id\":{id}")));
        }

        account::shutdown(&env).await;
        let again = account::fetch_reset_credits(&env).await;
        assert_eq!(again.summary, reading.summary);
        let invocations = processes.invocations();
        assert_eq!(invocations.len(), 2);
        let second_stdin = invocations.get(1).map(|i| i.1.clone()).unwrap_or_default();
        assert!(second_stdin.contains("\"id\":6"));
        assert!(second_stdin.contains("\"id\":7"));
        assert_eq!(
            invocations.get(1).map(|i| i.0.clone()),
            Some(args_of(APP_SERVER_ARGUMENTS))
        );
    }

    #[tokio::test]
    async fn shared_reset_credits_keeps_plain_cli_after_shutdown() {
        let override_args = args_of(APP_SERVER_ARGUMENTS);
        let plain_args = args_of(PLAIN_ARGUMENTS);
        let limits_result = r#"{"rateLimitResetCredits":{"availableCount":1}}"#;
        let processes = Arc::new(ScriptedProcesses::new(vec![
            Script {
                args: override_args.clone(),
                result: ScriptResult::Output {
                    exit_code: 2,
                    stdout: vec![],
                },
            },
            Script {
                args: plain_args.clone(),
                result: ScriptResult::Output {
                    exit_code: 0,
                    stdout: stdout_for(&[2, 3], limits_result),
                },
            },
            Script {
                args: plain_args.clone(),
                result: ScriptResult::Output {
                    exit_code: 0,
                    stdout: stdout_for(&[4, 5], limits_result),
                },
            },
        ]));
        let env = pulse_platform::Env {
            processes: processes.clone(),
            ..replay::offline("/home/user".into(), at(1_900_000_000))
        };
        let first = account::read_reset_credits(&env).await;
        assert_eq!(
            first.summary,
            account::CodexResetCredits::Available {
                count: 1,
                next_expiry: None,
            }
        );
        account::shutdown(&env).await;
        let second = account::read_reset_credits(&env).await;
        assert_eq!(second.summary, first.summary);
        let invocations = processes.invocations();
        let arguments: Vec<Vec<String>> = invocations.iter().map(|i| i.0.clone()).collect();
        assert_eq!(
            arguments,
            vec![override_args, plain_args.clone(), plain_args]
        );
        let second_stdin = invocations.get(1).map(|i| i.1.clone()).unwrap_or_default();
        assert!(second_stdin.contains("\"id\":2"));
        assert!(second_stdin.contains("\"id\":3"));
        let third_stdin = invocations.get(2).map(|i| i.1.clone()).unwrap_or_default();
        assert!(third_stdin.contains("\"id\":4"));
        assert!(third_stdin.contains("\"id\":5"));
    }
}
