//! What a live read may print: figures and states, no text from a server.
use pulse_model::{ProviderId, ProviderUsage, State, UsageRoute, UsageSource};
use serde_json::{Value, json};

// Never serialize ProviderUsage here. Even an ordinary plan, window name,
// metric, identity or response can contain a server-controlled string.
pub fn live(usage: &ProviderUsage) -> bool {
    // A status-line capture can be recent even when the live endpoint failed.
    matches!(usage.state, State::Live)
        && !usage.is_cached
        && usage.origin != Some(UsageRoute::StatusLine)
}

pub fn summary(usage: &ProviderUsage, source: UsageSource) -> Value {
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

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::{AccountKey, CreditAmount, Kind, UsageWindow};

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
