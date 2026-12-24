//! DeepSeek's and OpenCode's web consoles: a second sign-in, read from a
//! browser or made in Pulse's window as a cookie provider's is, and kept
//! beside the key. Swift's `DeepSeekConsoleGroup` and `OpenCodeConsoleGroup`.
use super::{Core, lock};
use crate::options::{Kind, SectionView};
use pulse_model::{AccountKey, ProviderId};
use pulse_providers::browser_sessions;

pub(super) const REMOVE: &str = "removeConsole";
const ABOUT: &str = "consoleAbout";
/// Says which card may show the account's records; no sign-in in itself.
pub(crate) const HISTORY: &str = "accountHistory";

/// Whether what a browser is read for is the console's sign-in.
pub(super) fn is_console(account: &AccountKey) -> bool {
    browser_sessions::session(account.provider, None).is_none()
        && browser_sessions::console(account.provider).is_some()
}

impl Core {
    /// Keeps what a browser or the sign-in window held. False when it could
    /// not be saved.
    pub(super) fn keep_sign_in(&mut self, account: &AccountKey, sign_in: &str) -> bool {
        if !is_console(account) {
            return self.backend.set_key(account, Some(sign_in));
        }
        self.keep_console(account, Some(sign_in))
    }

    pub(super) fn keep_console(&mut self, account: &AccountKey, sign_in: Option<&str>) -> bool {
        let done = self.backend.set_console(account, sign_in)
            && self.backend.change(account, &|entry| match sign_in {
                Some(_) => {
                    entry.options.insert(HISTORY.into(), true.into());
                }
                None => {
                    entry.options.remove(HISTORY);
                }
            });
        // Another sign-in's records must not stay on the card.
        lock(&self.histories).remove(&account.provider);
        self.forget_answer(account);
        self.store.reset_reading(account);
        done
    }

    /// The browser rows under the console's name, with what is kept and what
    /// it is for.
    pub(super) fn console_section(
        &self,
        account: &AccountKey,
        mut section: SectionView,
        said: bool,
    ) -> SectionView {
        let deep_seek = account.provider == ProviderId::DeepSeek;
        let (title, label, kept_says, about) = if deep_seek {
            (
                "DeepSeek console",
                "Account usage",
                "Kept. The detailed card reads the whole account with it.",
                "DeepSeek's console usage for the account: every key and machine, by day, with what was charged. It also gives the balance when no key is set or the key is refused. Pulse keeps only the console's sign-in, encrypted on this PC.",
            )
        } else {
            (
                "OpenCode console",
                "Account request log",
                "Kept. The detailed card reads every request on the account with it.",
                "OpenCode's console keeps 30 days of requests: every machine and app on the account, and what each cost. It also gives the plan's limits when no key is set or the key is refused. Pulse keeps only the console's sign-in cookies, encrypted on this PC.",
            )
        };
        let kept = self.backend.has_console(account);
        if let Some(read) = section.rows.last_mut() {
            read.name = self.words.say(label);
            if kept && !said {
                read.note = Some(self.words.say(kept_says));
            }
        }
        if kept {
            section
                .rows
                .push(self.button(account, REMOVE, "trash", "Sign-in", "Remove", None));
        }
        section.rows.push(crate::options::OptionView {
            name: self.words.say(about),
            ..self.row(account, Kind::Fact, ABOUT, "info", "")
        });
        section.title = Some(self.words.say(title));
        section
    }
}

#[cfg(test)]
#[path = "consoles_tests.rs"]
mod tests;
