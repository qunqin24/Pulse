//! Which way Antigravity is read. The Mac offers this for every provider with
//! more than one route; here it is offered for Antigravity alone, because its
//! CLI is asked only when chosen (`providers/antigravity.rs`).
use super::Core;
use crate::options::{ChoiceView, Kind, OptionView};
use pulse_model::{AccountKey, ProviderId, UsageSource};
use pulse_native::settings::Settings;

pub(super) const ROW: &str = "source";
const CLI: &str = "tooling";

impl Core {
    pub(super) fn antigravity_source(
        &self,
        account: &AccountKey,
        settings: &Settings,
    ) -> Option<OptionView> {
        if account.provider != ProviderId::Antigravity {
            return None;
        }
        let cli = settings
            .account(account)
            .is_some_and(|entry| entry.source() == UsageSource::Tooling);
        let note = if cli {
            "Asks the agy CLI, using the login it already saved."
        } else {
            "Asks the language server Antigravity runs while it is open."
        };
        Some(OptionView {
            choices: [("", "Desktop app"), (CLI, "CLI")]
                .map(|(id, name)| ChoiceView {
                    id: id.into(),
                    name: self.words.say(name),
                })
                .into(),
            note: Some(self.words.say(note)),
            value: if cli { CLI.into() } else { String::new() },
            ..self.row(account, Kind::Choice, ROW, "link", "Read usage from")
        })
    }

    /// False when it could not be saved.
    pub(super) fn choose_source(&mut self, account: &AccountKey, value: &str) -> bool {
        if account.provider != ProviderId::Antigravity {
            return true;
        }
        let cli = value == CLI;
        let done = self.backend.change(account, &|entry| {
            entry.source = cli.then(|| CLI.into());
        });
        if done {
            let source = if cli {
                UsageSource::Tooling
            } else {
                UsageSource::Automatic
            };
            self.forget_answer(account);
            self.store.set_source(source, account);
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_route_is_saved_as_the_mac_names_it() {
        let account = pulse_native::settings::Account {
            source: Some(CLI.into()),
            ..Default::default()
        };
        assert!(account.source() == UsageSource::Tooling);
    }
}
