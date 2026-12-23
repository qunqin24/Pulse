//! One read with the platform a standalone host has, and the keys it needs.
//! For trying a provider on Windows before there is a window to do it in.
use crate::summary::{live, summary};
use pulse_host::Host;
use pulse_model::{AccountKey, UsageSource};
use pulse_native::settings::Account;
use serde::Deserialize;
use serde_json::Value;
use std::{
    io::{IsTerminal, Read},
    process::ExitCode,
};

pub const USAGE: &str =
    "read <account> [--source <route>] [--address <url>] | key set|remove <account>";
/// Far above any key or cookie.
const KEY_LIMIT: u64 = 64 * 1024;

fn refuse(reason: &str) -> ExitCode {
    eprintln!("pulse-core: {reason}");
    ExitCode::from(2)
}

/// Never from the arguments: other programs can see those, and shells keep them.
fn typed_key() -> Option<String> {
    if std::io::stdin().is_terminal() {
        return rpassword::prompt_password("Key (not shown): ").ok();
    }
    let mut text = String::new();
    std::io::stdin()
        .take(KEY_LIMIT)
        .read_to_string(&mut text)
        .ok()?;
    // PowerShell can put a byte order mark before piped text.
    Some(text.trim_start_matches('\u{FEFF}').to_owned())
}

pub fn key(action: &str, account: &str) -> ExitCode {
    let Ok(account) = account.parse::<AccountKey>() else {
        return refuse("unknown provider");
    };
    let Some(host) = Host::open() else {
        return refuse("no data folder");
    };
    if host.secrets.is_none() {
        return refuse("keys can only be saved on Windows");
    }
    let saved = match action {
        "remove" => host.set_key(&account, None),
        "set" => match typed_key().filter(|key| !key.trim().is_empty()) {
            Some(key) => host.set_key(&account, Some(&key)),
            None => return refuse("no key given"),
        },
        _ => return refuse(USAGE),
    };
    if saved {
        ExitCode::SUCCESS
    } else {
        eprintln!("pulse-core: the key store could not be changed");
        ExitCode::FAILURE
    }
}

pub async fn read(account: &str, options: &[&str]) -> ExitCode {
    let Ok(account) = account.parse::<AccountKey>() else {
        return refuse("unknown provider");
    };
    let Some(mut host) = Host::open() else {
        return refuse("no data folder");
    };
    let mut source = None;
    for pair in options.chunks(2) {
        match pair {
            ["--source", name] => match UsageSource::deserialize(Value::from(*name)) {
                Ok(route) => source = Some(route),
                Err(_) => return refuse("unknown route"),
            },
            // For this read only; nothing is written to the settings file.
            ["--address", address] => {
                let accounts = &mut host.settings.accounts;
                let id = account.id();
                let at = accounts.iter().position(|a| a.id == id).unwrap_or_else(|| {
                    accounts.push(Account::new(&account));
                    accounts.len() - 1
                });
                accounts[at].server_address = Some((*address).to_owned());
            }
            _ => return refuse(USAGE),
        }
    }
    let usage = tokio::select! {
        biased;
        // Dropping the read also ends any tool it started.
        _ = tokio::signal::ctrl_c() => return ExitCode::from(130),
        usage = host.read(account, source) => usage,
    };
    println!(
        "{}",
        summary(&usage, source.unwrap_or(UsageSource::Automatic))
    );
    if live(&usage) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
