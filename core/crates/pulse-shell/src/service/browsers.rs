//! "Read from browser" on a provider's page, as on the Mac: which browser, and
//! a button that looks for the provider's sign-in there. What is found is
//! saved as a pasted cookie is; Devin's is only said to be there, since it is
//! read again at every refresh.
use super::{Command, Core, lock};
use crate::options::{ChoiceView, Kind, OptionView, SectionView};
use pulse_host::browsers::{Browser, Installed, Outcome};
use pulse_model::{AccountKey, ProviderId};
use pulse_native::settings::Settings;
use pulse_providers::browser_sessions::{self, Session};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
};

/// The rows' own names.
const BROWSER: &str = "browser";
const READ: &str = "readBrowser";

enum News {
    Installed(AccountKey, Installed),
    // Never logged or shown: this holds the sign-in itself.
    Read(u64, Outcome<Option<String>>),
}

/// The browsers found on this computer, the read that is running, and what the
/// last one came to.
#[derive(Default)]
pub(super) struct Shelf {
    installed: BTreeMap<String, Installed>,
    /// Looked up since the panel was last opened.
    asked: BTreeSet<String>,
    count: u64,
    running: Option<(u64, AccountKey)>,
    said: Option<(AccountKey, String)>,
    /// Accounts whose browser turned out to keep its cookies closed.
    closed: BTreeSet<String>,
    told: Arc<Mutex<Vec<News>>>,
}

impl Shelf {
    fn drop_read(&mut self, account: &AccountKey) {
        self.closed.remove(&account.id());
        if self.running.as_ref().is_some_and(|(_, at)| at == account) {
            self.running = None;
        }
        if self.said.as_ref().is_some_and(|(at, _)| at == account) {
            self.said = None;
        }
    }

    /// What a read was started for no longer holds: the site or the browser is
    /// another one, a key was saved by hand, or the account is off. What it
    /// still finds is dropped.
    pub(super) fn overtaken_by(&mut self, command: &Command) {
        let id = match command {
            // A browser may have been installed or made the default since.
            Command::Looked => return self.asked.clear(),
            Command::Enable { id, .. }
            | Command::Key { id, .. }
            | Command::Site { id, .. }
            | Command::SignOut { id }
            | Command::WebSignIn { id, .. }
            | Command::RemoveAccount { id } => id,
            Command::Set {
                id: row,
                account: Some(id),
                ..
            } if matches!(
                row.as_str(),
                "enabled" | "site" | BROWSER | super::consoles::REMOVE
            ) =>
            {
                id
            }
            _ => return,
        };
        if let Ok(account) = id.parse() {
            self.drop_read(&account);
        }
    }
}

impl Core {
    fn session(&self, account: &AccountKey) -> Option<Session> {
        browser_sessions::looked_for(account.provider, self.backend.site(account))
    }

    /// Asked at every turn of the loop.
    pub(super) fn hear_browsers(&mut self) {
        let told = std::mem::take(&mut *lock(&self.shelf.told));
        for news in told {
            match news {
                News::Installed(account, installed) => {
                    self.shelf.installed.insert(account.id(), installed);
                }
                News::Read(number, outcome) => {
                    let running = self.shelf.running.take_if(|(at, _)| *at == number);
                    if let Some((_, account)) = running {
                        if matches!(outcome, Outcome::Closed(_)) {
                            self.shelf.closed.insert(account.id());
                        } else {
                            self.shelf.closed.remove(&account.id());
                        }
                        let said = self.came_to(&account, outcome);
                        self.shelf.said = said.map(|said| (account, said));
                    }
                }
            }
        }
        // Only for what is switched on, and only their folders' names.
        for account in self.backend.settings().enabled_accounts() {
            if self.session(&account).is_none() || !self.shelf.asked.insert(account.id()) {
                continue;
            }
            let look = self.backend.clone().browsers(account.clone());
            let (told, done) = (self.shelf.told.clone(), self.done.clone());
            tokio::spawn(async move {
                if let Some(installed) = look.await {
                    lock(&told).push(News::Installed(account, installed));
                    done.notify_one();
                }
            });
        }
    }

    pub(super) fn choose_browser(&mut self, account: &AccountKey, id: &str) -> bool {
        let browser = Browser::from_id(id).map(|browser| browser.id().to_owned());
        let done = self
            .backend
            .change(account, &|entry| entry.browser.clone_from(&browser));
        // Devin's sign-in is wherever the browser is.
        if done && matches!(self.session(account), Some(Session::Live { .. })) {
            self.forget_answer(account);
            self.store.reset_reading(account);
        }
        done
    }

    /// Whether "Read from browser" can be offered as a remedy, and what the last
    /// read came to. Not for a browser that cannot be asked, or that turned
    /// out to keep its cookies closed.
    pub(super) fn browser_repair(&self, account: &AccountKey) -> (bool, Option<String>) {
        let settings = self.backend.settings();
        let said = self.shelf.said.as_ref().filter(|(at, _)| at == account);
        let said = said.map(|(_, said)| said.clone());
        let installed = self.shelf.installed.get(&account.id());
        let possible = self.session(account).is_some()
            && settings.is_enabled(account)
            && !self.shelf.closed.contains(&account.id())
            && installed.is_some_and(|installed| match chosen(&settings, account) {
                Some(browser) => installed.browsers.contains(&browser),
                None => installed.default.is_some(),
            });
        (possible, said)
    }

    pub(super) fn read_browser(&mut self, account: &AccountKey) {
        if self.session(account).is_none() || !self.backend.settings().is_enabled(account) {
            return;
        }
        self.shelf.said = None;
        self.shelf.count += 1;
        let number = self.shelf.count;
        self.shelf.running = Some((number, account.clone()));
        let read = tokio::spawn(self.backend.clone().read_browser(account.clone()));
        let (told, done) = (self.shelf.told.clone(), self.done.clone());
        tokio::spawn(async move {
            // Even a read that broke must give its button back.
            let outcome = read.await.unwrap_or(Outcome::Nothing);
            lock(&told).push(News::Read(number, outcome));
            done.notify_one();
        });
    }

    /// Keeps what was found, and says what came of it. None when it could not
    /// be saved, which the window says by itself.
    fn came_to(
        &mut self,
        account: &AccountKey,
        outcome: Outcome<Option<String>>,
    ) -> Option<String> {
        Some(match outcome {
            Outcome::Found(browser, found) => {
                if let Some(sign_in) = found {
                    self.save_failed = !self.keep_sign_in(account, &sign_in);
                    if self.save_failed {
                        return None;
                    }
                    self.forget_answer(account);
                    self.store.reset_reading(account);
                } else {
                    self.store.refresh_account(account);
                }
                self.words.fill("Read from %@.", &[browser.name()])
            }
            Outcome::Nothing => self.not_signed_in(account),
            Outcome::NoBrowser => self.no_browser(account),
            Outcome::Locked(browser) => self.words.fill(
                "%@ keeps its files locked while it is open. Close it, then read again.",
                &[browser.name()],
            ),
            Outcome::Closed(browser) if is_console(account) => self.words.fill(
                "%@ doesn't let other apps read its cookies. Use Sign in…, or sign in with Firefox and read it from there.",
                &[browser.name()],
            ),
            Outcome::Closed(browser) => self.words.fill(
                "%@ doesn't let other apps read its cookies. Paste the cookie instead, or sign in with Firefox and read it from there.",
                &[browser.name()],
            ),
        })
    }

    pub(super) fn not_signed_in(&self, account: &AccountKey) -> String {
        let site = self.backend.site(account);
        let host = match self.session(account) {
            Some(Session::Cookies { host }) => host,
            Some(Session::Stored { origin }) => origin.trim_start_matches("https://"),
            _ => "",
        };
        match account.provider {
            ProviderId::DeepSeek => self
                .words
                .say("No DeepSeek console sign-in found. Sign in at platform.deepseek.com first."),
            ProviderId::OpenCodeGo => self
                .words
                .say("No OpenCode console session found. Sign in at opencode.ai first."),
            ProviderId::Devin => self
                .words
                .say("No Devin session found. Sign in at app.devin.ai first."),
            ProviderId::OllamaCloud => self
                .words
                .say("No Ollama session found. Sign in at ollama.com first."),
            ProviderId::XiaomiMiMo => self
                .words
                .say("No Xiaomi session found. Sign in at mimo.mi.com first."),
            ProviderId::Qoder => self
                .words
                .fill("No Qoder session found. Sign in at %@ first.", &[host]),
            ProviderId::StepFun => self
                .words
                .fill("No StepFun session found. Sign in at %@ first.", &[host]),
            _ => self.words.fill(
                "No session found. Sign in at %@ first.",
                &[site.map_or(host, |site| site.sign_in)],
            ),
        }
    }

    /// There is none at all, or the default one is not among them.
    fn no_browser(&self, account: &AccountKey) -> String {
        let installed = self.shelf.installed.get(&account.id());
        let none = installed.is_some_and(|installed| installed.browsers.is_empty());
        let chosen = chosen(&self.backend.settings(), account).is_some();
        if account.provider == ProviderId::DeepSeek && (none || chosen) {
            return self.words.say(
                "No Chromium browser was found. Sign in at platform.deepseek.com in Chrome, Edge, Brave or Arc.",
            );
        }
        self.words.say(if !none && !chosen {
            "Pulse can't read your default browser. Choose a browser from the list."
        } else if matches!(self.session(account), Some(Session::Cookies { .. })) {
            "No browser cookie store was found."
        } else {
            "No Chromium browser was found."
        })
    }

    /// Below the field for pasting. None for a provider not read this way.
    pub(super) fn browser_group(
        &self,
        account: &AccountKey,
        settings: &Settings,
    ) -> Option<SectionView> {
        self.session(account)?;
        if !settings.is_enabled(account) {
            return None;
        }
        let installed = self.shelf.installed.get(&account.id());
        let chosen = chosen(settings, account);
        let default = installed.and_then(|installed| installed.default);
        let mut choices = vec![ChoiceView {
            id: String::new(),
            name: match default {
                Some(browser) => self.words.fill("Default browser (%@)", &[browser.name()]),
                None => self.words.say("Default browser"),
            },
        }];
        // The one chosen stays in the list when it is gone from the computer.
        let known = installed.map_or(&[][..], |installed| &installed.browsers);
        choices.extend(
            Browser::ALL
                .into_iter()
                .filter(|browser| known.contains(browser) || chosen == Some(*browser))
                .map(|browser| ChoiceView {
                    id: browser.id().into(),
                    name: browser.name().into(),
                }),
        );
        let said = self.shelf.said.as_ref().filter(|(at, _)| at == account);
        let note = match (said, chosen.or(default)) {
            (Some((_, said)), _) => Some(said.clone()),
            (None, Some(browser)) => Some(self.words.fill("Only %@.", &[browser.name()])),
            // Nothing is known of the browsers yet.
            (None, None) => installed.map(|_| self.no_browser(account)),
        };
        let reading = self
            .shelf
            .running
            .as_ref()
            .is_some_and(|(_, at)| at == account);
        let section = SectionView {
            title: None,
            rows: vec![
                OptionView {
                    value: chosen
                        .map(|browser| browser.id().into())
                        .unwrap_or_default(),
                    choices,
                    ..self.row(account, Kind::Choice, BROWSER, "globe", "Browser")
                },
                OptionView {
                    enabled: !reading,
                    ..self.button(
                        account,
                        READ,
                        "user-round",
                        "Read from browser",
                        "Read",
                        note,
                    )
                },
            ],
        };
        Some(if is_console(account) {
            self.console_section(account, section, said.is_some())
        } else {
            section
        })
    }
}

fn is_console(account: &AccountKey) -> bool {
    super::consoles::is_console(account)
}

fn chosen(settings: &Settings, account: &AccountKey) -> Option<Browser> {
    Browser::from_id(settings.account(account)?.browser.as_deref()?)
}

#[cfg(test)]
#[path = "browsers_tests.rs"]
mod tests;
