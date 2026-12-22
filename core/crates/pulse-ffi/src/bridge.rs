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
    fn credential(&self) -> Option<String>;
    fn notify(&self, event: String, window: Option<String>, detail: Option<String>);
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
        let context = FetchContext {
            account,
            credential: host.credential(),
            server_address: input.address,
            site,
            source,
            settings: &settings,
            env: &env,
        };
        let result = tokio::time::timeout(Duration::from_secs(155), provider.fetch(context))
            .await
            .ok()?;
        usage_cache::encode_reading(&result)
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
