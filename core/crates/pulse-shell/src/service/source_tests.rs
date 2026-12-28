use super::*;
use crate::words::{LANGUAGES, Words};
use pulse_providers::registry;

fn meta(id: ProviderId) -> &'static ProviderMeta {
    registry::lookup(id).expect("built in").meta()
}

fn offered(id: ProviderId, claude_desktop: bool, chosen: UsageSource) -> Vec<String> {
    let routes = routes(meta(id), claude_desktop, chosen);
    routes.into_iter().map(written).collect()
}

#[test]
fn only_routes_that_work_here_are_offered() {
    use UsageSource::{Automatic, DesktopApp};
    let claude = |desktop, chosen| offered(ProviderId::ClaudeCode, desktop, chosen);
    assert_eq!(claude(false, Automatic), ["", "endpoint", "tooling"]);
    assert_eq!(
        claude(true, Automatic),
        ["", "endpoint", "tooling", "desktopApp"]
    );
    // A route already chosen stays offered, so that it can be seen.
    assert_eq!(claude(false, DesktopApp), claude(true, Automatic));
    assert_eq!(
        offered(ProviderId::Antigravity, false, Automatic),
        ["", "tooling"]
    );
    assert_eq!(offered(ProviderId::WorkBuddy, false, DesktopApp), [""]);
    assert_eq!(
        offered(ProviderId::GrokBot, false, Automatic),
        ["", "pulseSignIn", "savedLogin"]
    );
}

#[test]
fn the_route_is_saved_as_the_mac_names_it() {
    use pulse_model::UsageSource;
    for source in registry::ALL
        .iter()
        .flat_map(|provider| provider.meta().routes.iter().copied())
    {
        assert_eq!(read(&written(source)), Some(source));
        let account = pulse_native::settings::Account {
            source: Some(written(source)),
            ..Default::default()
        };
        assert!(account.source() == source, "{source:?}");
    }
    assert_eq!(read("nonsense"), None);
    assert_eq!(read(""), Some(UsageSource::Automatic));
}

#[test]
fn every_provider_names_its_route_in_every_language() {
    for language in LANGUAGES {
        let words = Words::new(language);
        for provider in registry::ALL {
            let meta = provider.meta();
            let routes = routes(meta, true, UsageSource::Automatic);
            let mut said = Vec::new();
            if routes.len() > 1 {
                for route in routes {
                    said.extend([title(meta.id, route), detail(meta.id, route)]);
                }
            } else if let Some((name, note)) = stated(meta) {
                said.extend([name, note]);
            } else {
                panic!("{:?} has no route to name", meta.id);
            }
            for key in said {
                // Product names are not translated.
                let product = matches!(key, "CLI" | "Kiro CLI ACP" | "Dim CLI" | "Bailian CLI");
                assert!(product || words.has(key), "{language}: {key}");
            }
        }
    }
}
