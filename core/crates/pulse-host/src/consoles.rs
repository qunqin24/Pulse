//! The second sign-in of DeepSeek's and OpenCode's web consoles, sealed in a
//! slot of its own beside the key.
use crate::Host;
use pulse_model::AccountKey;
use pulse_providers::browser_sessions;
use serde_json::{Value, json};

const SLOT: &str = "console";

/// DeepSeek's token as it is kept, with the browser it was read from: only
/// such a one is renewed from there.
pub(crate) fn kept_token(token: &str, browser: Option<&str>) -> String {
    json!({"token": token, "browser": browser}).to_string()
}

/// What is sent: the token out of what was kept, or a cookie header as it is.
fn sent(kept: &str) -> String {
    serde_json::from_str::<Value>(kept)
        .ok()
        .and_then(|kept| Some(kept.get("token")?.as_str()?.to_owned()))
        .unwrap_or_else(|| kept.to_owned())
}

fn kept_browser(kept: &str) -> Option<String> {
    let kept: Value = serde_json::from_str(kept).ok()?;
    Some(kept.get("browser")?.as_str()?.to_owned())
}

impl Host {
    fn kept_console(&self, account: &AccountKey) -> Option<String> {
        browser_sessions::console(account.provider)?;
        if !account.is_primary() {
            return None;
        }
        self.secrets.as_ref()?.key(account.provider, Some(SLOT))
    }

    /// The token or cookie header the console is asked with.
    pub fn console(&self, account: &AccountKey) -> Option<String> {
        self.kept_console(account).map(|kept| sent(&kept))
    }

    /// Keeps one, or removes it. False when nothing was changed.
    pub fn set_console(&self, account: &AccountKey, kept: Option<&str>) -> bool {
        account.is_primary()
            && browser_sessions::console(account.provider).is_some()
            && self
                .secrets
                .as_ref()
                .is_some_and(|secrets| secrets.set_key(account.provider, Some(SLOT), kept))
    }

    /// The console turned the kept token away: the one the same browser holds
    /// now, kept in its place. None when it holds no other, or when what is
    /// kept changed while the browser was being read.
    pub async fn renew_console(&self, account: &AccountKey) -> Option<String> {
        let refused = self.kept_console(account)?;
        let browser = crate::browsers::Browser::from_id(&kept_browser(&refused)?)?;
        let provider = account.provider;
        let found = self
            .with_browsers(move |browsers| browsers.console(provider, Some(browser)))
            .await?;
        let crate::browsers::Outcome::Found(_, found) = found else {
            return None;
        };
        if sent(&found) == sent(&refused) || self.kept_console(account)? != refused {
            return None;
        }
        self.set_console(account, Some(&found))
            .then(|| sent(&found))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::host;
    use pulse_model::ProviderId;

    #[test]
    fn the_console_keeps_beside_the_key() {
        let folder = tempfile::tempdir().unwrap();
        let host = host(folder.path(), "{}");
        let account = AccountKey::primary(ProviderId::DeepSeek);
        assert!(host.set_key(&account, Some("sk-made-up")));
        let kept = kept_token("made-up-token", Some("chrome"));
        assert!(host.set_console(&account, Some(&kept)));
        assert_eq!(host.console(&account).as_deref(), Some("made-up-token"));
        assert!(host.has_key(&account));
        assert!(host.set_console(&account, None));
        assert_eq!(host.console(&account), None);
        assert!(host.has_key(&account));
        let other = AccountKey::primary(ProviderId::Zai);
        assert!(!host.set_console(&other, Some("made-up")));
    }
}
