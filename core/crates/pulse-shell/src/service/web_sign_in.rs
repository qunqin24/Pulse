//! "Sign in…" on a provider's page: a window of Pulse's own that the settings
//! program opens with WebView2 (`windows/PulseSettings/SignInWindow.cs`), in a
//! profile of its own that is cleared afterwards. The window hands over what
//! that profile holds for the provider, and it is kept as a pasted cookie is.
use super::{Command, Core};
use pulse_host::browsers::{WindowCookie, signed_in};
use pulse_model::AccountKey;
use pulse_providers::{
    Credential,
    browser_sessions::{self, Session},
    registry,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// No Debug: this is the secret itself.
#[derive(Deserialize)]
pub struct Cookie {
    name: String,
    value: String,
    /// With a leading dot when subdomains share it.
    domain: String,
    path: String,
    secure: bool,
}

/// What came of the last one handed over.
pub(super) struct Answer {
    account: AccountKey,
    /// The number the window gave it, so that it knows its own.
    turn: u64,
    saved: bool,
    said: Option<String>,
}

/// What the settings window needs to offer a sign-in, and to hold one.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSignInView {
    /// The provider's own page.
    pub url: &'static str,
    /// Cookies of this host and the ones under it are handed over.
    pub host: Option<&'static str>,
    /// With them, what this parent domain shares; only named cookies are kept.
    pub shared: Option<&'static str>,
    /// Or these values, which a page of this origin keeps.
    pub origin: Option<&'static str>,
    pub keys: &'static [&'static str],
    /// Where the window's profiles are made. Empty with sample data.
    pub folder: String,
    pub button: String,
    pub note: String,
    pub title: String,
    pub instruction: String,
    pub save: String,
    pub cancel: String,
    /// Said when this PC has no WebView2.
    pub missing: String,
    /// Said when the page has crashed.
    pub stopped: String,
    pub turn: u64,
    pub saved: bool,
    pub said: Option<String>,
}

impl Core {
    pub(super) fn web_sign_in(&self, account: &AccountKey, name: &str) -> Option<WebSignInView> {
        let site = self.backend.site(account);
        let url = browser_sessions::sign_in_page(account.provider, site)?;
        let (host, origin) = match browser_sessions::looked_for(account.provider, site)? {
            Session::Cookies { host } => (Some(host), None),
            Session::Stored { origin } => (None, Some(origin)),
            Session::Live { .. } => return None,
        };
        let keys = match &registry::lookup(account.provider)?.meta().credential {
            Credential::BrowserStorage { keys, .. } => *keys,
            _ if super::consoles::is_console(account) && origin.is_some() => {
                &browser_sessions::DEEPSEEK_KEYS
            }
            _ => &[],
        };
        let answer = self
            .signed
            .as_ref()
            .filter(|answer| answer.account == *account);
        let say = |key| self.words.say(key);
        Some(WebSignInView {
            url,
            host,
            shared: host
                .and(browser_sessions::shared(account.provider))
                .map(|(domain, _)| domain),
            origin,
            keys,
            folder: self.backend.sign_in_folder(),
            button: say("Sign in…"),
            note: say(
                "Opens the provider's own page in a window of Pulse's, and keeps only this provider's sign-in. Signing in with Google doesn't work there.",
            ),
            title: self.words.fill("Sign in to %@", &[name]),
            instruction: say("Sign in on the page below, then press Save sign-in."),
            save: say("Save sign-in"),
            cancel: say("Cancel"),
            missing: say(if super::consoles::is_console(account) {
                "Microsoft Edge WebView2 Runtime isn't installed on this PC."
            } else {
                "Microsoft Edge WebView2 Runtime isn't installed on this PC. Paste the cookie instead."
            }),
            stopped: say(super::year_recap::STOPPED),
            turn: answer.map_or(0, |answer| answer.turn),
            saved: answer.is_some_and(|answer| answer.saved),
            said: answer.and_then(|answer| answer.said.clone()),
        })
    }

    pub(super) fn obey_about_web(&mut self, command: Command) -> Option<Command> {
        let Command::WebSignIn {
            id,
            turn,
            cookies,
            values,
        } = command
        else {
            return Some(command);
        };
        if let Ok(account) = id.parse::<AccountKey>() {
            self.keep_web_sign_in(account, turn, cookies, &values);
        }
        None
    }

    fn keep_web_sign_in(
        &mut self,
        account: AccountKey,
        turn: u64,
        cookies: Vec<Cookie>,
        values: &BTreeMap<String, String>,
    ) {
        let site = self.backend.site(&account);
        if browser_sessions::sign_in_page(account.provider, site).is_none()
            || !self.backend.settings().is_enabled(&account)
        {
            return;
        }
        let cookies = cookies
            .into_iter()
            .map(|cookie| WindowCookie {
                name: cookie.name,
                value: cookie.value,
                host: cookie.domain,
                path: cookie.path,
                secure: cookie.secure,
            })
            .collect();
        let found = signed_in(account.provider, site, cookies, values);
        let (saved, said) = match found {
            None => (false, Some(self.not_signed_in(&account))),
            Some(sign_in) => {
                self.save_failed = !self.keep_sign_in(&account, &sign_in);
                if !self.save_failed {
                    self.forget_answer(&account);
                    self.store.reset_reading(&account);
                }
                (!self.save_failed, None)
            }
        };
        self.signed = Some(Answer {
            account,
            turn,
            saved,
            said,
        });
    }
}

#[cfg(test)]
#[path = "web_sign_in_tests.rs"]
mod tests;
