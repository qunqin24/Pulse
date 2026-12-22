//! The Mac owns HTTP, login material and notification delivery. Each
//! invocation gets its own callbacks, scoped to one selected account.
use async_trait::async_trait;
use pulse_engine::{AccountKey, ProviderId, Unavailability, UsageSource, usage_cache};
use pulse_platform::{
    Clock, Env, Http, Request, Response,
    system::{SystemClock, SystemFiles},
};
use pulse_providers::{FetchContext, ProviderSettings, registry};
use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Duration};

#[derive(uniffi::Record)]
pub struct MacRequest {
    pub url: String,
    pub method: String,
    pub headers: HashMap<String, String>,
    pub body: Option<Vec<u8>>,
    pub seconds: f64,
}

#[derive(uniffi::Record)]
pub struct MacReply {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

#[uniffi::export(with_foreign)]
#[async_trait]
pub trait MacHost: Send + Sync {
    async fn exchange(&self, request: MacRequest) -> Option<MacReply>;
    async fn tool(&self, name: String, arguments: Vec<String>) -> Option<ToolReply>;
    fn login(&self) -> Option<MacLogin>;
    fn renew(&self, login: MacLogin) -> bool;
    fn credential(&self) -> Option<String>;
    fn notify(&self, event: String, window: Option<String>, detail: Option<String>);
}

#[derive(uniffi::Record)]
pub struct ToolReply {
    pub status: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

#[derive(uniffi::Record)]
pub struct MacLogin {
    pub access: String,
    pub refresh: String,
    pub id_token: Option<String>,
    pub expires: f64,
    pub sign_in: String,
    pub id: Option<String>,
    pub name: Option<String>,
}

impl pulse_platform::SecretStore for Transport {
    fn get(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn set(&self, _: &str, _: Option<Vec<u8>>) {}
    fn login(&self, account: &AccountKey) -> pulse_platform::StoredLogin {
        use pulse_platform::{AccountCredentials, StoredLogin};
        if account.provider != ProviderId::JetBrainsAI {
            return StoredLogin::Absent;
        }
        let Some(data) = self.0.login() else {
            return StoredLogin::Absent;
        };
        let Some(expires_at) = pulse_engine::swift_date::unix(data.expires) else {
            return StoredLogin::Unreadable;
        };
        StoredLogin::Login(AccountCredentials {
            access_token: data.access,
            refresh_token: data.refresh,
            id_token: data.id_token,
            expires_at,
            sign_in: data.sign_in,
            account_id: data.id,
            account_name: data.name,
        })
    }
    fn renew(&self, account: &AccountKey, next: pulse_platform::AccountCredentials) -> bool {
        account.provider == ProviderId::JetBrainsAI
            && self.0.renew(MacLogin {
                access: next.access_token,
                refresh: next.refresh_token,
                id_token: next.id_token,
                expires: next.expires_at.timestamp_millis() as f64 / 1000.,
                sign_in: next.sign_in,
                id: next.account_id,
                name: next.account_name,
            })
    }
}

#[async_trait]
impl pulse_platform::Processes for Transport {
    fn find(&self, command: &str) -> Option<PathBuf> {
        matches!(command, "dim" | "bl" | "arkcli").then(|| command.into())
    }
    async fn run(
        &self,
        cmd: pulse_platform::Command,
        _: Duration,
    ) -> Result<pulse_platform::Output, pulse_platform::ProcessError> {
        use pulse_platform::ProcessError;
        let reply = self
            .0
            .tool(cmd.command, cmd.arguments)
            .await
            .ok_or(ProcessError::Missing)?;
        if reply.status == -1 {
            return Err(ProcessError::TimedOut);
        }
        Ok(pulse_platform::Output {
            exit_code: reply.status,
            stdout: reply.stdout,
            stderr: reply.stderr,
        })
    }
}

#[derive(uniffi::Record)]
pub struct AlertInput {
    pub reading: Vec<u8>,
    pub raw: Vec<u8>,
    pub memory: Vec<u8>,
    pub threshold: i32,
    pub reset: bool,
    pub failure: bool,
    pub low: Option<f64>,
    pub stale: bool,
    pub now: f64,
}

struct Transport(Arc<dyn MacHost>);

#[async_trait]
impl Http for Transport {
    async fn send(&self, request: Request) -> Result<Response, Unavailability> {
        let reply = self
            .0
            .exchange(MacRequest {
                url: request.url,
                method: request.method,
                headers: request.headers.into_iter().collect(),
                body: request.body,
                seconds: request.timeout.as_secs_f64(),
            })
            .await
            .ok_or(Unavailability::Unreachable)?;
        Ok(Response {
            status: reply.status,
            headers: reply.headers.into_iter().collect(),
            body: reply.body,
        })
    }
}

#[derive(uniffi::Record)]
pub struct MacRead {
    pub account: String,
    pub source: String,
    pub address: Option<String>,
    pub site: Option<String>,
    pub settings: Vec<u8>,
    pub home: String,
    pub binaries: HashMap<String, String>,
    pub proxy: Option<HashMap<String, String>>,
    pub offline: bool,
    pub os: String,
}

#[derive(uniffi::Object)]
pub struct MacCore {
    base: Env,
}

#[uniffi::export]
impl MacCore {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        let mut base = pulse_platform::replay::offline(PathBuf::new(), SystemClock.now());
        base.files = Arc::new(SystemFiles);
        base.clock = Arc::new(SystemClock);
        base.app_version = include_str!("../../../../VERSION").trim().to_owned();
        Arc::new(Self { base })
    }

    pub fn desktop(
        &self,
        provider: String,
        body: Vec<u8>,
        plan: Option<String>,
    ) -> Option<Vec<u8>> {
        let id: ProviderId = provider.parse().ok()?;
        let reading = pulse_providers::desktop_reading(id, &body, plan, self.base.clock.now())?;
        usage_cache::encode_reading(&reading)
    }

    pub fn codex_details(&self, usage: Option<Vec<u8>>, limits: Vec<u8>) -> Option<Vec<u8>> {
        use pulse_providers::codex_account as codex;
        use serde_json::json;
        let limits = serde_json::from_slice(&limits).ok()?;
        let date = |at: pulse_engine::Instant| at.timestamp_millis() as f64 / 1000.;
        let result = if let Some(usage) = usage {
            let stats = codex::parse_account_usage(
                &self.base,
                &serde_json::from_slice(&usage).ok()?,
                &limits,
            );
            json!({
                "days": stats.days.iter().map(|day|json!({"date":date(day.date),"tokens":day.tokens})).collect::<Vec<_>>(),
                "lifetimeTokens":stats.lifetime_tokens,"peakDailyTokens":stats.peak_daily_tokens,
                "currentStreakDays":stats.current_streak_days,"longestStreakDays":stats.longest_streak_days,
                "availableResetCredits":stats.available_reset_credits,
                "nextExpiringCredit":stats.next_expiring_credit.map(|credit|json!({"title":credit.title,"expiresAt":credit.expires_at.map(date)}))
            })
        } else {
            let (count, expiry) = match codex::reset_credits(&limits) {
                codex::CodexResetCredits::Available { count, next_expiry } => {
                    (Some(count), next_expiry.map(date))
                }
                _ => (None, None),
            };
            let expiring = codex::expiring_credits(&limits).map(|credits| {
                credits
                    .iter()
                    .map(|item| json!({"id":item.id,"expiresAt":date(item.expires_at)}))
                    .collect::<Vec<_>>()
            });
            json!({"count":count,"expiry":expiry,"expiring":expiring})
        };
        serde_json::to_vec(&result).ok()
    }

    #[uniffi::method(async_runtime = "tokio")]
    pub async fn fetch(&self, input: MacRead, host: Arc<dyn MacHost>) -> Option<Vec<u8>> {
        let account: AccountKey = input.account.parse().ok()?;
        let provider = registry::lookup(account.provider)?;
        let source: UsageSource = serde_json::from_value(input.source.into()).ok()?;
        let settings: ProviderSettings = serde_json::from_slice(&input.settings).ok()?;
        let site = input
            .site
            .as_deref()
            .and_then(|id| provider.meta().sites.iter().find(|s| s.id == id));
        let mut env = self.base.clone();
        let home = PathBuf::from(input.home);
        if !home.is_absolute() {
            return None;
        }
        env.paths = Arc::new(pulse_platform::replay::FixedPaths {
            data: home.join("Library/Application Support/Pulse"),
            home,
            configs: Default::default(),
        });
        env.http = Arc::new(Transport(host.clone()));
        env.secrets = Arc::new(Transport(host.clone()));
        env.os_version = input.os;
        #[cfg(target_os = "macos")]
        {
            env.processes = Arc::new(pulse_platform::mac::MacProcesses {
                binaries: input
                    .binaries
                    .into_iter()
                    .map(|(k, v)| (k, v.into()))
                    .collect(),
                proxy: input.proxy.map(|p| p.into_iter().collect()),
                offline: input.offline,
            });
        }
        if matches!(
            account.provider,
            ProviderId::DimAgent | ProviderId::AlibabaTokenPlan | ProviderId::Volcengine
        ) {
            env.processes = Arc::new(Transport(host.clone()));
        }
        let codex = account.provider == ProviderId::Codex && account.is_primary();
        let context = FetchContext {
            account,
            credential: host.credential(),
            server_address: input.address,
            site,
            source,
            settings: &settings,
            env: &env,
        };
        let result = tokio::time::timeout(Duration::from_secs(155), provider.fetch(context)).await;
        if codex {
            pulse_providers::codex_account::shutdown(&env).await;
        }
        usage_cache::encode_reading(&result.ok()?)
    }

    /// Called only after the Swift store has accepted the generation.
    pub fn deliver(&self, host: Arc<dyn MacHost>, input: AlertInput) -> Option<Vec<u8>> {
        use pulse_engine::usage_alerts::{AlertKind, AlertMemory, AlertThreshold};
        let mut memory: AlertMemory = serde_json::from_slice(&input.memory).ok()?;
        let reading = usage_cache::decode_reading(&input.reading)?;
        let raw = usage_cache::decode_reading(&input.raw)?;
        if raw.account != reading.account {
            return None;
        }
        let threshold = match input.threshold {
            0 => AlertThreshold::Off,
            75 => AlertThreshold::SeventyFive,
            80 => AlertThreshold::Eighty,
            90 => AlertThreshold::Ninety,
            95 => AlertThreshold::NinetyFive,
            _ => return None,
        };
        let alerts = memory.alerts(
            &reading,
            raw.state,
            &reading.account,
            threshold,
            input.reset,
            input.failure,
            input.low,
            input.stale,
            pulse_engine::swift_date::unix(input.now)?,
        );
        let data = memory.to_json()?;
        for alert in alerts {
            let (event, detail) = match alert.kind {
                AlertKind::Approaching { percent } => ("approaching", Some(percent.to_string())),
                AlertKind::Spent => ("spent", None),
                AlertKind::Reset => ("reset", None),
                AlertKind::LowBalance { .. } => ("lowBalance", None),
                AlertKind::Unreadable(reason) => (
                    "unreadable",
                    serde_json::to_value(reason)
                        .ok()?
                        .as_str()
                        .map(str::to_owned),
                ),
            };
            host.notify(event.into(), alert.window.map(|w| w.id), detail);
        }
        Some(data)
    }
}
