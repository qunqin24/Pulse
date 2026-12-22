//! Offline differential tests. Report structure and position, never payloads.
#[cfg(test)]
mod samples;
mod scenario;
use pulse_model::{AccountKey, ProviderId};
use pulse_platform::{replay::*, *};
use pulse_providers::{FetchContext, registry};
use scenario::*;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

fn usage(a: &Value, b: &Value, path: &str) -> Check<()> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) if x.len() == y.len() => {
            for (key, actual) in y {
                let child = format!("{path}.{key}");
                usage(x.get(key).ok_or_else(|| child.clone())?, actual, &child)?;
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (left, right)) in x.iter().zip(y).enumerate() {
                usage(left, right, &format!("{path}[{i}]"))?;
            }
        }
        (Value::Number(x), Value::Number(y)) if x.is_f64() || y.is_f64() => {
            let (x, y) = (x.as_f64().ok_or(path)?, y.as_f64().ok_or(path)?);
            if (x - y).abs() > 1e-9 * x.abs().max(y.abs()) {
                return Err(path.into());
            }
        }
        _ if a != b => return Err(path.into()),
        _ => (),
    }
    Ok(())
}

async fn run(s: Scenario, fixtures: &Path) -> Check<usize> {
    let p = registry::lookup(s.provider).ok_or("unregistered provider")?;
    let mut input = s.input;
    if let Some(agents) = input.settings.get_mut("userAgents") {
        if *agents != serde_json::json!([])
            && (s.provider != ProviderId::WorkBuddy
                || *agents != serde_json::json!(["<<AGENT1>>", "<<AGENT2>>"]))
        {
            return Err("userAgents".into());
        }
        expand_json(agents);
    }
    if let Some(v) = input.settings.get_mut("console") {
        let raw = v.as_str().ok_or("console")?;
        if !valid_cookie(raw) && !matches!(raw, "<<COOKIE>>" | "<<TOKEN>>") {
            return Err("console".into());
        }
        *v = Value::String(expand(raw));
    }
    let account: AccountKey = input.account.parse().map_err(|_| "account")?;
    if account.provider != s.provider
        || s.steps.is_empty()
        || s.description.trim().is_empty()
        || s.swift_tests.iter().any(|name| !name.contains('.'))
    {
        return Err("scenario metadata".into());
    }
    let site = input
        .site
        .as_ref()
        .map(|id| {
            p.meta()
                .sites
                .iter()
                .find(|site| site.id == id)
                .ok_or("site")
        })
        .transpose()?;
    let clock = Arc::new(FixedClock::frozen(input.now));
    let memo = Arc::new(MemoryMemo::default());
    let files = Arc::new(input.files(fixtures)?);
    let processes = Arc::new(ReplayProcesses::new(
        input
            .processes
            .iter()
            .map(|p| p.invocation(fixtures))
            .collect::<Check<_>>()?,
    ));
    let mut commands = vec![];
    let mut env = Env {
        clock: clock.clone(),
        memo: memo.clone(),
        files,
        processes: processes.clone(),
        ..offline(input.home.clone(), input.now)
    };
    let count = s.steps.len();
    for (i, step) in s.steps.into_iter().enumerate() {
        let prefix = format!("step {}", i + 1);
        if !clock.advance(step.delta()?) {
            return Err(format!("{prefix}: advance"));
        }
        let http = Arc::new(ReplayHttp::new(
            step.exchanges
                .iter()
                .map(|e| e.exchange(fixtures))
                .collect::<Check<_>>()?,
        ));
        env.http = http.clone();
        // The Swift exporter constructs a new RPC client for each reading.
        // Keep the shared process tape, clock, and observable memo across steps.
        if matches!(s.provider, ProviderId::Codex | ProviderId::Kiro) {
            env.runtime = Arc::default();
        }
        let credential = input.credential(s.provider)?;
        if s.provider == ProviderId::JetBrainsAI {
            // Swift's exporter creates a fresh synthetic login at each step.
            // Never manufacture refresh or identity tokens in the provider.
            let store = MemoryStore::default();
            if let Some(key) = &credential {
                let lifetime =
                    if input.settings.get("expiringLogin").and_then(Value::as_bool) == Some(true) {
                        chrono::TimeDelta::seconds(30)
                    } else {
                        chrono::TimeDelta::hours(1)
                    };
                let expires_at = clock
                    .now()
                    .checked_add_signed(lifetime)
                    .ok_or("login expiry")?;
                store.set_login(
                    &account,
                    StoredLogin::Login(AccountCredentials {
                        access_token: key.clone(),
                        refresh_token: key.clone(),
                        id_token: Some(key.clone()),
                        expires_at,
                        account_id: None,
                        account_name: None,
                        sign_in: "replay".into(),
                    }),
                );
            }
            env.secrets = Arc::new(store);
        }
        let ctx = FetchContext {
            account: account.clone(),
            credential,
            server_address: input.address()?,
            site,
            source: input.source,
            settings: &input.settings,
            env: &env,
        };
        let actual = p.fetch(ctx).await;
        if input.settings.get("creditDays").and_then(Value::as_bool) == Some(true) {
            if s.provider != ProviderId::Qoder {
                return Err("creditDays provider".into());
            }
            let key = input
                .credential(s.provider)?
                .ok_or("creditDays credential")?;
            let history = pulse_providers::fetch_qoder_credit_days(&env, &key, site).await;
            let result = match history {
                Some(history) => {
                    let days: Vec<_> = history.days.iter().map(|day| serde_json::json!({
                        "date": day.date.to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        "used": day.used, "charged": day.charged,
                    })).collect();
                    serde_json::json!({"days": days})
                }
                None => serde_json::json!({}),
            };
            usage(
                step.expected
                    .credit_days
                    .as_ref()
                    .ok_or("missing creditDays")?,
                &result,
                &format!("{prefix}: creditDays"),
            )?;
        } else if step.expected.credit_days.is_some() {
            return Err("unexpected creditDays".into());
        }
        let requests = http
            .finish()
            .map_err(|(n, d)| format!("{prefix}: request {n}: {d:?}"))?;
        let mut expected = step.expected;
        if requests.len() != expected.requests.len() {
            return Err(format!("{prefix}: request count"));
        }
        for (n, (wanted, sent)) in expected.requests.iter().zip(&requests).enumerate() {
            compare(&wanted.request(fixtures)?, sent)
                .map_err(|d| format!("{prefix}: request {}: {d:?}", n + 1))?;
        }
        for process in expected.processes {
            commands.push(process.command(fixtures)?);
        }
        if !processes.matches_so_far(&commands) {
            return Err(format!("{prefix}: processes"));
        }
        for value in expected.memo.values_mut() {
            *value = expand(value);
        }
        if memo.snapshot() != expected.memo {
            return Err(format!("{prefix}: memo"));
        }
        expand_json(&mut expected.usage);
        usage(
            &expected.usage,
            &serde_json::to_value(actual).map_err(|_| "encoding")?,
            &format!("{prefix}: usage"),
        )?;
    }
    processes.finish().map_err(|d| format!("{d:?}"))?;
    Ok(count)
}

fn entries(dir: &Path) -> Check<Vec<PathBuf>> {
    let mut paths = vec![];
    for entry in fs::read_dir(dir).map_err(|_| "scenario directory")? {
        let path = entry.map_err(|_| "scenario entry")?.path();
        if path.is_symlink() {
            return Err("scenario link".into());
        }
        if !path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
        {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}
pub async fn run_all() -> Check<(usize, usize)> {
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let fixtures = core.join("../Tests/PulseTests/Fixtures");
    let root = core.join("parity/scenarios");
    let (mut cases, mut steps) = (0, 0);
    for provider in registry::ALL {
        let dir = root.join(provider.meta().id.raw());
        if entries(&dir)?.is_empty() {
            return Err("registered provider without scenarios".into());
        }
    }
    for dir in entries(&root)? {
        for file in entries(&dir)? {
            let label = file.strip_prefix(&root).map_err(|_| "path")?.display();
            let s: Scenario =
                serde_json::from_slice(&fs::read(&file).map_err(|_| "scenario file")?)
                    .map_err(|e| format!("{label}: schema at line {}", e.line()))?;
            if dir.file_name() != Some(s.provider.raw().as_ref())
                || file.extension() != Some("json".as_ref())
            {
                return Err("scenario path".into());
            }
            steps += run(s, &fixtures)
                .await
                .map_err(|e| format!("{label}: {e}"))?;
            cases += 1;
        }
    }
    Ok((cases, steps))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[tokio::test]
    async fn parity() -> Check<()> {
        let (cases, steps) = run_all().await?;
        println!("{cases} scenarios, {steps} steps");
        Ok(())
    }
    #[test]
    fn comparison() {
        assert!(usage(&json!(1.), &json!(1.0000000001), "n").is_ok());
        for (a, b) in [
            (json!(0.), json!(1e-15)),
            (json!([1, 2]), json!([2, 1])),
            (json!({"a":null}), json!({})),
            (json!("00.000Z"), json!("00.001Z")),
        ] {
            assert!(usage(&a, &b, "usage").is_err());
        }
    }
}
