//! The user's documentation on the website, as the Mac's `Documentation.swift`.
//! `Scripts/site_docs.py` makes every page in every language, so an address
//! needs no fallback (Docs/website.md).
use pulse_model::AccountKey;

const SITE: &str = "https://qunqin24.github.io/Pulse/";

/// `page` as the website has it: "extensions", or "setup/codex". `language` is
/// Pulse's own.
pub fn url(page: &str, language: &str) -> String {
    let folder = match language {
        "zh-Hans" => "zh/".to_owned(),
        "en" => String::new(),
        other => format!("{}/", other.to_ascii_lowercase()),
    };
    format!("{SITE}{folder}docs/{page}/")
}

/// The Mac's `ConnectionRemedy.helpURL`. An extension has no setup page: what
/// it has to print is what somebody with a failing one needs.
pub fn help(account: &AccountKey, language: &str) -> String {
    match pulse_providers::registry::lookup(account.provider) {
        Some(provider) => url(&format!("setup/{}", provider.meta().setup_slug), language),
        None => url("extensions", language),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::LANGUAGES;
    use pulse_model::ProviderId;
    use std::path::Path;

    fn root() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
    }

    #[test]
    fn each_language_has_the_websites_folder() {
        let strings = std::fs::read(root().join("site/strings.json")).unwrap();
        let strings: serde_json::Value = serde_json::from_slice(&strings).unwrap();
        for language in LANGUAGES {
            let folder = strings[language]["path"].as_str().unwrap();
            assert_eq!(
                url("setup/codex", language),
                format!("{SITE}{folder}docs/setup/codex/"),
                "{language}"
            );
        }
    }

    #[test]
    fn every_page_linked_to_is_there() {
        for provider in ProviderId::ALL {
            let address = help(&AccountKey::primary(*provider), "en");
            let page = address
                .split("/docs/")
                .nth(1)
                .unwrap()
                .trim_end_matches('/');
            let file = if page.starts_with("setup/") {
                format!("Docs/{page}.md")
            } else {
                format!("Docs/guide/en/{page}.md")
            };
            assert!(root().join(&file).is_file(), "{file}");
        }
        for language in LANGUAGES {
            for page in ["extensions", "integrations"] {
                let file = format!("Docs/guide/{language}/{page}.md");
                assert!(root().join(&file).is_file(), "{file}");
            }
        }
    }
}
