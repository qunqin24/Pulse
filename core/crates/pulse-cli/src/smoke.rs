//! One explicit read, with no access to Pulse's cache, writes or notifications.
use async_trait::async_trait;
use base64::{Engine, engine::general_purpose::STANDARD};
use pulse_model::{
    AccountKey, ProviderId, ProviderUsage, State, Unavailability, UsageRoute, UsageSource,
};
use pulse_platform::{
    Clock, Headers, Http, Paths, Request, Response,
    mac::{MacProcesses, host},
    replay::offline,
    system::{SystemClock, SystemFiles, SystemPaths},
};
use pulse_providers::{FetchContext, ProviderSettings, registry};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf, process::ExitCode, sync::Arc, time::Duration};

#[derive(Deserialize)]
struct Input {
    source: UsageSource,
    credential: Option<String>,
    settings: ProviderSettings,
    binaries: BTreeMap<String, PathBuf>,
    proxy: Option<BTreeMap<String, String>>,
    offline: bool,
    os: String,
}

#[derive(Deserialize)]
struct Exchange {
    status: u16,
    headers: Headers,
    body: String,
}

struct Network(ProviderId);

#[async_trait]
impl Http for Network {
    async fn send(&self, request: Request) -> Result<Response, Unavailability> {
        let input = json!({
            "provider": self.0, "action": "http",
            "method": request.method, "url": request.url, "headers": request.headers,
            "body": request.body.map(|b| STANDARD.encode(b)),
            "seconds": request.timeout.as_secs_f64(),
        });
        let output = host(
            input.to_string().into_bytes(),
            request.timeout + Duration::from_secs(5),
        )
        .await
        .map_err(|_| Unavailability::Unreachable)?;
        let reply: Exchange =
            serde_json::from_slice(&output).map_err(|_| Unavailability::Unreachable)?;
        Ok(Response {
            status: reply.status,
            headers: reply.headers,
            body: STANDARD
                .decode(reply.body)
                .map_err(|_| Unavailability::UnreadableReply)?,
        })
    }
}

// Never serialize ProviderUsage here. Even an ordinary plan, window name,
// metric, identity or response can contain a server-controlled string.
fn live(usage: &ProviderUsage) -> bool {
    // A status-line capture can be recent even when the live endpoint failed.
    matches!(usage.state, State::Live)
        && !usage.is_cached
        && usage.origin != Some(UsageRoute::StatusLine)
}

fn summary(usage: &ProviderUsage, source: UsageSource) -> Value {
    let windows: Vec<_> = usage
        .windows
        .iter()
        .map(|w| {
            json!({
                "kind": w.kind, "usedFraction": w.used_fraction, "resetsAt": w.resets_at,
            })
        })
        .collect();
    let route = usage.origin.or_else(|| {
        live(usage).then_some(match usage.account.provider {
            ProviderId::Zed | ProviderId::OllamaCloud => UsageRoute::WebSession,
            _ => UsageRoute::Endpoint,
        })
    });
    let currency = usage
        .credit_remaining
        .as_ref()
        .map(|b| b.currency.as_str())
        .filter(|v| matches!(*v, "USD" | "CNY" | "EUR" | "GBP"));
    let balance = usage
        .credit_remaining
        .as_ref()
        .map(|b| b.amount)
        .or(usage.codex_credits)
        .or_else(|| {
            if usage.account.provider != ProviderId::Codex {
                return None;
            }
            usage
                .cached_balance_text
                .as_ref()?
                .replace(',', "")
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
        });
    json!({
        "provider": usage.account.provider, "source": source, "route": route,
        "liveRead": live(usage), "currency": currency,
        "state": usage.state, "windows": windows,
        "balance": balance,
        "units": usage.unit_balance.as_ref().map(|b| b.amount),
        "attempts": usage.attempts.iter().map(|a| json!({"route": a.route, "state": a.state})).collect::<Vec<_>>(),
    })
}

async fn check(id: &str) -> Result<bool, &'static str> {
    let (id, source) = id
        .split_once(':')
        .map_or((id, None), |(id, route)| (id, Some(route)));
    let id: ProviderId = id.parse().map_err(|_| "unknownProvider")?;
    let provider = registry::lookup(id).ok_or("unsupportedProvider")?;
    let paths = SystemPaths::current().ok_or("homeUnavailable")?;
    let request = json!({"provider": id, "action": "prepare", "source": source});
    let data = host(request.to_string().into_bytes(), Duration::from_secs(12))
        .await
        .map_err(|_| "hostUnavailable")?;
    let value: Value = serde_json::from_slice(&data).map_err(|_| "hostUnavailable")?;
    match value["error"].as_str() {
        Some("disabled") => return Err("disabled"),
        Some("unsupportedProvider") => return Err("unsupportedProvider"),
        Some("unsupportedRoute") => return Err("unsupportedRoute"),
        Some("proxy") => return Err("proxy"),
        Some(_) => return Err("hostUnavailable"),
        None => {}
    }
    let input: Input = serde_json::from_value(value).map_err(|_| "hostUnavailable")?;
    if !provider.meta().routes.contains(&input.source) {
        return Err("unsupportedRoute");
    }
    if input.source == UsageSource::DesktopApp {
        let data = pulse_platform::mac::desktop(id.raw())
            .await
            .map_err(|_| "hostUnavailable")?;
        let usage = pulse_providers::desktop_reading(id, &data, None, SystemClock.now())
            .unwrap_or_else(|| {
                let reason = serde_json::from_value::<Unavailability>(Value::String(
                    String::from_utf8_lossy(&data).into(),
                ))
                .unwrap_or(Unavailability::UnreadableReply);
                ProviderUsage::unavailable(AccountKey::primary(id), reason)
            });
        println!("{}", summary(&usage, input.source));
        return Ok(live(&usage));
    }
    let mut env = offline(paths.home().to_owned(), pulse_model::Instant::UNIX_EPOCH);
    env.paths = Arc::new(paths);
    env.clock = Arc::new(SystemClock);
    env.files = Arc::new(SystemFiles);
    env.os_version = input.os;
    env.app_version = include_str!("../../../../VERSION").trim().into();
    env.http = Arc::new(Network(id));
    env.processes = Arc::new(MacProcesses {
        binaries: input.binaries,
        proxy: input.proxy,
        offline: input.offline,
    });
    let ctx = FetchContext {
        account: AccountKey::primary(id),
        source: input.source,
        credential: input.credential,
        server_address: None,
        site: None,
        settings: &input.settings,
        env: &env,
    };
    let reading = tokio::time::timeout(Duration::from_secs(155), provider.fetch(ctx)).await;
    if id == ProviderId::Codex {
        pulse_providers::codex_account::shutdown(&env).await;
    }
    let usage = reading.map_err(|_| "timedOut")?;
    println!("{}", summary(&usage, input.source));
    Ok(live(&usage))
}

pub async fn run(id: &str) -> ExitCode {
    use tokio::signal::unix::{SignalKind, signal};
    let Ok(mut terminate) = signal(SignalKind::terminate()) else {
        return ExitCode::FAILURE;
    };
    // Dropping the read also tears down any private child process group.
    let result = tokio::select! {
        biased;
        _ = tokio::signal::ctrl_c() => return ExitCode::from(130),
        _ = terminate.recv() => return ExitCode::from(143),
        result = check(id) => result,
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(reason) => {
            eprintln!("smoke: {reason}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::{CreditAmount, Kind, UsageWindow};

    #[test]
    fn captured_and_cached_readings_do_not_pass_live_check() {
        let mut usage = ProviderUsage::new(
            AccountKey::primary(ProviderId::ClaudeCode),
            State::Live,
            None,
        );
        usage.origin = Some(UsageRoute::StatusLine);
        assert!(!live(&usage));
        usage.origin = Some(UsageRoute::Endpoint);
        assert!(live(&usage));
        usage.is_cached = true;
        assert!(!live(&usage));
    }

    #[test]
    fn output_omits_untrusted_strings_and_account_identifiers() {
        let mut usage = ProviderUsage::new(
            AccountKey {
                provider: ProviderId::Codex,
                slot: "private".into(),
            },
            State::Live,
            None,
        );
        usage.plan = Some("private".into());
        usage.credit_remaining = Some(CreditAmount {
            amount: 4.5,
            currency: "private".into(),
        });
        usage
            .windows
            .push(UsageWindow::new("private", Kind::Daily, 0.25, 86400, None));
        let value = summary(&usage, UsageSource::Tooling);
        assert!(!value.to_string().contains("private"));
        assert_eq!(value["balance"], 4.5);
        assert_eq!(value["windows"][0]["usedFraction"], 0.25);
    }
}
