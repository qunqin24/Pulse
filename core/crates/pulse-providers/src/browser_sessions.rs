//! What of a browser's sign-in each provider reads, as the Mac's
//! `ProviderCredentialModel.readSession` has it: whose site, and which of its
//! cookies or stored values are kept. Everything else is dropped before it
//! leaves the reader.
use crate::{
    Credential, Site,
    providers::{devin, ollama_cloud, qoder, step_fun, xiaomi_mimo},
    registry,
};
use pulse_model::ProviderId;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};

/// Has a space and brackets, so it cannot be a cookie's name.
const WHOLE_SESSION: [&str; 1] = ["(whole session)"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Session {
    /// Cookies of this host and the ones under it.
    Cookies { host: &'static str },
    /// Values a page of this origin kept in a Chromium browser.
    Stored { origin: &'static str },
    /// The same, but read again at every refresh and never saved: a copy would
    /// go stale and could not renew itself.
    Live { origins: &'static [&'static str] },
}

/// Where a provider's sign-in is looked for. None for one that isn't read from
/// a browser, or whose cookies nobody has named (TypeSafe), where only a pasted
/// header works.
pub fn session(provider: ProviderId, site: Option<&Site>) -> Option<Session> {
    if provider == ProviderId::Devin {
        return Some(Session::Live {
            origins: &devin::ORIGINS,
        });
    }
    match &registry::lookup(provider)?.meta().credential {
        Credential::SessionCookie { host, .. } => {
            (!names(provider, site)?.is_empty()).then_some(Session::Cookies {
                host: site.map_or(*host, |site| site.host),
            })
        }
        Credential::BrowserStorage { origin, .. } => Some(Session::Stored { origin }),
        _ => None,
    }
}

fn names(provider: ProviderId, site: Option<&Site>) -> Option<&'static [&'static str]> {
    match &registry::lookup(provider)?.meta().credential {
        Credential::SessionCookie { cookies, .. } => {
            Some(site.map_or(*cookies, |site| site.cookies))
        }
        _ => None,
    }
}

/// Whether every cookie is kept with where it may be sent (`ImportedSession`),
/// since a whole session holds other hosts' cookies too.
pub fn keeps_scope(provider: ProviderId, site: Option<&Site>) -> bool {
    has_profile(provider) && names(provider, site) == Some(&WHOLE_SESSION)
}

/// Those with a filter of their own instead of a list of names.
fn has_profile(provider: ProviderId) -> bool {
    !matches!(
        provider,
        ProviderId::OllamaCloud | ProviderId::XiaomiMiMo | ProviderId::Qoder | ProviderId::StepFun
    )
}

/// The part of a `name=value; …` header that signs in, or None without it.
pub fn keep(provider: ProviderId, site: Option<&Site>, header: &str) -> Option<String> {
    match provider {
        ProviderId::OllamaCloud => ollama_cloud::normalize_cookie(header).ok(),
        ProviderId::XiaomiMiMo => xiaomi_mimo::normalize(header).ok(),
        ProviderId::Qoder => qoder::normalize_cookie(header).ok(),
        ProviderId::StepFun => step_fun::normalize(header).ok(),
        _ => keep_named(header, names(provider, site)?),
    }
}

/// `ProviderProfile.keep`. The first entry must be there; `|` joins
/// alternatives and a trailing `*` stands for the rest of a name.
fn keep_named(header: &str, names: &[&str]) -> Option<String> {
    if names == WHOLE_SESSION {
        return qoder::normalize_cookie(header).ok();
    }
    let matches = |name: &str, entry: &str| {
        entry
            .split('|')
            .any(|pattern| match pattern.strip_suffix('*') {
                Some(start) => {
                    !start.is_empty() && name.len() > start.len() && name.starts_with(start)
                }
                None => name == pattern,
            })
    };
    let first = names.first()?;
    let pairs: Vec<(&str, &str)> = header
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .filter(|(name, value)| !value.is_empty() && names.iter().any(|entry| matches(name, entry)))
        .collect();
    if !pairs.iter().any(|(name, _)| matches(name, first)) {
        return None;
    }
    let mut seen = HashSet::new();
    let kept: Vec<String> = pairs
        .into_iter()
        .filter(|(name, _)| seen.insert(*name))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    Some(kept.join("; "))
}

/// `ProviderProfile.storageCredential`: all the named values as one JSON
/// object, or None when one is missing.
pub fn stored(provider: ProviderId, values: &BTreeMap<String, String>) -> Option<String> {
    let Credential::BrowserStorage { keys, .. } = &registry::lookup(provider)?.meta().credential
    else {
        return None;
    };
    let mut picked = Map::new();
    for key in *keys {
        let raw = values.get(*key)?.trim();
        if raw.is_empty() {
            return None;
        }
        // A page may have kept the value as JSON text, in quotes.
        let value = serde_json::from_str::<String>(raw).unwrap_or_else(|_| raw.to_owned());
        picked.insert((*key).to_owned(), value.into());
    }
    Some(Value::Object(picked).to_string())
}

/// A sign-in read for one refresh, written as it would be pasted.
// No Debug: this is the secret itself.
pub struct Live {
    pub credential: String,
    /// Says which account the figures belong to when the token changes.
    pub account_id: Option<String>,
}

pub fn live(provider: ProviderId, values: &BTreeMap<String, String>) -> Option<Live> {
    (provider == ProviderId::Devin).then(|| devin::from_storage(values))?
}

#[cfg(test)]
mod tests {
    use super::*;

    // ProviderProfileTests.keep
    #[test]
    fn only_the_named_cookies_are_kept() {
        let names = ["session|session_v2", "csrf", "deploy_*"];
        assert_eq!(
            keep_named(
                "_ga=1; csrf=c; session_v2=s; deploy_=x; deploy_7=d; csrf=late",
                &names
            ),
            Some("csrf=c; session_v2=s; deploy_7=d".into())
        );
        assert_eq!(keep_named("csrf=c; deploy_7=d", &names), None);
        assert_eq!(keep_named("session=; csrf=c", &names), None);
        assert_eq!(
            keep_named("session=a=b", &names),
            Some("session=a=b".into())
        );
        assert_eq!(keep_named("session=a", &["*"]), None);
        assert_eq!(keep_named("session=a", &[]), None);
        assert_eq!(
            keep_named("_ga=1; anything=a", &WHOLE_SESSION),
            Some("anything=a".into())
        );
    }

    #[test]
    fn every_cookie_provider_names_its_site() {
        for provider in registry::ALL {
            let meta = provider.meta();
            let found = session(meta.id, meta.sites.first());
            match &meta.credential {
                _ if meta.id == ProviderId::Devin => {
                    assert!(matches!(found, Some(Session::Live { .. })));
                }
                Credential::SessionCookie { .. } if meta.id == ProviderId::TypeSafe => {
                    assert_eq!(found, None);
                }
                Credential::SessionCookie { host, .. } => {
                    let host = meta.sites.first().map_or(*host, |site| site.host);
                    assert_eq!(found, Some(Session::Cookies { host }), "{:?}", meta.id);
                }
                Credential::BrowserStorage { .. } => {
                    assert!(matches!(found, Some(Session::Stored { .. })));
                }
                _ => assert_eq!(found, None, "{:?}", meta.id),
            }
        }
        assert!(keeps_scope(ProviderId::WorkBuddy, None));
        assert!(!keeps_scope(ProviderId::Qoder, None));
        assert!(!keeps_scope(ProviderId::Perplexity, None));
    }

    #[test]
    fn each_site_is_asked_for_its_own_host() {
        let meta = registry::lookup(ProviderId::Qoder).unwrap().meta();
        for site in meta.sites {
            assert_eq!(
                session(meta.id, Some(site)),
                Some(Session::Cookies { host: site.host })
            );
        }
        assert!(meta.sites.len() > 1);
    }

    #[test]
    fn windsurf_needs_all_four_values() {
        let mut values: BTreeMap<String, String> = [
            ("devin_session_token", "\"made-up-token\""),
            ("devin_auth1_token", " made-up-auth "),
            ("devin_account_id", "account"),
            ("devin_primary_org_id", "org"),
            ("something_else", "private"),
        ]
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .into();
        let kept = stored(ProviderId::Windsurf, &values).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&kept).unwrap(),
            serde_json::json!({
                "devin_session_token": "made-up-token",
                "devin_auth1_token": "made-up-auth",
                "devin_account_id": "account",
                "devin_primary_org_id": "org",
            })
        );
        values.remove("devin_account_id");
        assert_eq!(stored(ProviderId::Windsurf, &values), None);
    }
}
