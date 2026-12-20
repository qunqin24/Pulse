use crate::{
    Billing, Credential, FetchContext, ProviderMeta, UsageProvider, gateway, profile_http,
};
use async_trait::async_trait;
use pulse_model::{
    Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource, UsageWindow,
};
use serde_json::Value;

pub struct LLMProxy;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::LlmProxy,
    display_name: "LLM API Key Proxy",
    billing: Billing::Api,
    icon_resource: "extension",
    credential: Credential::KeyAndAddress,
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "llm-proxy",
    discovery_paths: &[],
    reports_spendable_balance: false,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[async_trait]
impl UsageProvider for LLMProxy {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let scope = gateway::scope(ctx.server_address.as_deref(), ctx.trimmed_credential());
        let mut usage = read(&ctx).await;
        usage.source_scope = scope;
        usage
    }
}

async fn read(ctx: &FetchContext<'_>) -> ProviderUsage {
    let Some(key) = ctx.trimmed_credential() else {
        return ProviderUsage::unavailable(ctx.account.clone(), Unavailability::ApiKeyMissing);
    };
    let Some(typed) = ctx
        .server_address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::ServerAddressMissing,
        );
    };
    let Some(endpoint) =
        gateway::root(typed, &["/v1"]).map(|root| format!("{root}/v1/quota-stats"))
    else {
        return ProviderUsage::unavailable(
            ctx.account.clone(),
            Unavailability::ServerAddressRefused,
        );
    };
    let body = match ctx
        .env
        .http
        .send(profile_http::bearer(endpoint, key))
        .await
        .and_then(|reply| profile_http::classify(reply, Unavailability::ApiKeyRefused))
    {
        Ok(body) => body,
        Err(reason) => return ProviderUsage::unavailable(ctx.account.clone(), reason),
    };
    match read_reply(&body) {
        Ok(windows) => {
            let mut usage =
                ProviderUsage::new(ctx.account.clone(), State::Live, Some(ctx.env.clock.now()));
            usage.windows = windows;
            usage
        }
        Err(reason) => ProviderUsage::unavailable(ctx.account.clone(), reason),
    }
}

struct Group {
    remaining_percent: Option<f64>,
    reset_time: Option<String>,
}

fn parse_group(value: &Value) -> Option<Group> {
    let object = value.as_object()?;
    let remaining_percent = match object.get("remaining_percent") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_f64()?),
        Some(_) => return None,
    };
    let reset_time = match object.get("reset_time") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.clone()),
        Some(_) => return None,
    };
    Some(Group {
        remaining_percent,
        reset_time,
    })
}

fn quota_groups(value: Option<&Value>) -> Vec<(Option<String>, Group)> {
    match value {
        Some(Value::Object(map)) => {
            let mut named: Vec<(Option<String>, Group)> = vec![];
            for (name, group) in map {
                let Some(group) = parse_group(group) else {
                    return vec![];
                };
                named.push((Some(name.clone()), group));
            }
            named.sort_by(|a, b| a.0.cmp(&b.0));
            named
        }
        Some(Value::Array(items)) => {
            let mut named: Vec<(Option<String>, Group)> = vec![];
            for item in items {
                let Some(group) = parse_group(item) else {
                    return vec![];
                };
                named.push((None, group));
            }
            named
        }
        _ => vec![],
    }
}

fn read_reply(body: &[u8]) -> Result<Vec<UsageWindow>, Unavailability> {
    let value: Value = serde_json::from_slice(body).map_err(|_| Unavailability::UnreadableReply)?;
    let Some(providers) = value
        .as_object()
        .and_then(|root| root.get("providers"))
        .and_then(Value::as_object)
    else {
        return Err(Unavailability::UnreadableReply);
    };
    let mut keys: Vec<&String> = providers.keys().collect();
    keys.sort();
    let mut windows = vec![];
    for upstream in keys {
        let Some(stats) = providers.get(upstream).and_then(Value::as_object) else {
            return Err(Unavailability::UnreadableReply);
        };
        for (index, (name, group)) in quota_groups(stats.get("quota_groups"))
            .into_iter()
            .enumerate()
        {
            let Some(left) = group
                .remaining_percent
                .filter(|left| left.is_finite() && (0.0..=100.0).contains(left))
            else {
                continue;
            };
            let scope_name = name.as_deref().filter(|name| *name != "default");
            let id_name = name.clone().unwrap_or_else(|| index.to_string());
            let scope = match scope_name {
                Some(name) => format!("{upstream} · {name}"),
                None => upstream.clone(),
            };
            let mut window = UsageWindow::new(
                format!("llmproxy.{upstream}.{id_name}"),
                Kind::Credits,
                (100.0 - left) / 100.0,
                86_400,
                parse_date(group.reset_time.as_deref()),
            );
            window.scope = Some(scope);
            window.reports_length = false;
            window.is_exhausted = left <= 0.0;
            windows.push(window);
        }
    }
    if windows.is_empty() {
        Err(Unavailability::NoLimitsReported)
    } else {
        Ok(windows)
    }
}

fn parse_date(text: Option<&str>) -> Option<Instant> {
    let text = text?;
    if text.is_empty() {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.with_timezone(&chrono::Utc))
}

#[cfg(test)]
mod tests {
    use super::*;

    // LLMProxyTests.groups, LLMProxyTests.spendLeftOff
    #[test]
    fn fixture_groups() {
        let body =
            include_bytes!("../../../../../Tests/PulseTests/Fixtures/llm-proxy-quota-stats.json");
        let windows = read_reply(body).unwrap();
        assert_eq!(windows.len(), 3);
        assert_eq!(
            windows.iter().map(|w| w.scope.clone()).collect::<Vec<_>>(),
            vec![
                Some("anthropic".into()),
                Some("gemini_cli · gemini-2.5-pro".into()),
                Some("openai".into())
            ]
        );
        assert_eq!(
            windows.iter().map(|w| w.used_fraction).collect::<Vec<_>>(),
            vec![0.2, 1.0, 0.58]
        );
        assert!(windows.iter().all(|w| w.kind == Kind::Credits));
        assert!(windows[1].is_exhausted);
        assert_eq!(
            windows[1].resets_at,
            parse_date(Some("2026-05-18T08:00:00.123Z"))
        );
        assert_eq!(
            windows[2].resets_at,
            parse_date(Some("2026-05-18T12:00:00Z"))
        );
        assert!(windows.iter().all(|w| !w.reports_length));
    }

    // LLMProxyTests.malformedGroups
    #[test]
    fn malformed_groups() {
        let json = r#"{"providers":{"a":{"quota_groups":"nope"},"b":{"quota_groups":[{"remaining_percent":90}]}}}"#;
        let windows = read_reply(json.as_bytes()).unwrap();
        assert_eq!(
            windows.iter().map(|w| w.scope.clone()).collect::<Vec<_>>(),
            vec![Some("b".into())]
        );
    }

    // LLMProxyTests.noFigures
    #[test]
    fn no_figures() {
        let json = r#"{"providers":{"a":{"quota_groups":[{"remaining_percent":-1},{"remaining_percent":150},{}]},"b":{}}}"#;
        assert!(matches!(
            read_reply(json.as_bytes()),
            Err(Unavailability::NoLimitsReported)
        ));
    }

    // LLMProxyTests.unreadable
    #[test]
    fn unreadable() {
        for json in ["not json", "[]", "{}"] {
            assert!(
                matches!(
                    read_reply(json.as_bytes()),
                    Err(Unavailability::UnreadableReply)
                ),
                "{json}"
            );
        }
        assert!(matches!(
            read_reply(br#"{"providers":{"a":"nope"}}"#),
            Err(Unavailability::UnreadableReply)
        ));
    }

    // LLMProxyTests.route
    #[test]
    fn route() {
        let root = gateway::root("https://proxy.example.com", &["/v1"])
            .map(|root| format!("{root}/v1/quota-stats"));
        let versioned = gateway::root("https://proxy.example.com/v1", &["/v1"])
            .map(|root| format!("{root}/v1/quota-stats"));
        assert_eq!(
            root.as_deref(),
            Some("https://proxy.example.com/v1/quota-stats")
        );
        assert_eq!(root, versioned);
    }

    #[test]
    fn default_and_named_groups() {
        let json = r#"{"providers":{"b":{"quota_groups":{"z":{"remaining_percent":100},"default":{"remaining_percent":50,"reset_time":"2026-05-18T12:00:00Z"}}},"a":{"quota_groups":{}}}}"#;
        let windows = read_reply(json.as_bytes()).unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].id, "llmproxy.b.default");
        assert_eq!(windows[0].scope, Some("b".into()));
        assert_eq!(windows[0].used_fraction, 0.5);
        assert_eq!(windows[1].id, "llmproxy.b.z");
        assert_eq!(windows[1].scope, Some("b · z".into()));
        assert_eq!(windows[1].used_fraction, 0.0);
        assert!(!windows[1].is_exhausted);
    }
}
