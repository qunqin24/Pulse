//! Extra local folders of Antigravity ACP sessions. Folders found by
//! themselves and links made by hand are not settings, so they are not listed
//! here. Swift's `AntigravityFolderRows`.
use super::{Core, lock};
use crate::options::{Kind, OptionView};
use pulse_model::{AccountKey, ProviderId};
use pulse_spend::readers::antigravity_folders::{Change, Failure};
use std::path::PathBuf;

pub(super) const ADD: &str = "antigravityAdd";
pub(super) const REMOVE: &str = "antigravityRemove:";

impl Core {
    pub(super) fn antigravity_folder_rows(&self, account: &AccountKey) -> Vec<OptionView> {
        if account.provider != ProviderId::Antigravity || !account.is_primary() {
            return Vec::new();
        }
        let listed = self.backend.antigravity_folders(None);
        let said = self.folder_said.or_else(|| {
            listed
                .is_err()
                .then_some("Pulse couldn’t read or save the folder list.")
        });
        let note = match said {
            Some(said) => self.words.say(said),
            None => format!(
                "{}\n{}",
                self.words
                    .say("Add missing sessions here. ACP usage counts toward Antigravity CLI."),
                self.words.say(
                    "Type the full path of a conversations folder, its parent, or a folder containing separate chats, then press Enter. For Paperclip, enter acpx."
                ),
            ),
        };
        let mut rows = vec![OptionView {
            note: Some(note),
            ..self.row(
                account,
                Kind::Text,
                ADD,
                "server-rack",
                "Antigravity ACP folders",
            )
        }];
        for folder in listed.unwrap_or_default() {
            let path = folder.to_string_lossy().into_owned();
            let id = format!("{REMOVE}{path}");
            let mut row = self.button(account, &id, "trash", "", "Remove", None);
            row.name = path;
            rows.push(row);
        }
        rows
    }

    pub(super) fn change_folders(&mut self, id: &str, value: &str) {
        let change = match id.strip_prefix(REMOVE) {
            Some(path) => Change::Remove(PathBuf::from(path)),
            None if value.trim().is_empty() => return,
            None => Change::Add(value.to_owned()),
        };
        let done = self.backend.antigravity_folders(Some(change));
        self.folder_said = match &done {
            Ok(_) => None,
            Err(Failure::NoProfiles) => Some(
                "No conversations folder found. Choose a folder with local Antigravity sessions.",
            ),
            Err(Failure::Duplicate) => Some("This folder is already on the list."),
            Err(Failure::Unusable) => Some("Pulse couldn’t read or save the folder list."),
        };
        if done.is_ok() {
            lock(&self.histories).remove(&ProviderId::Antigravity);
            self.spend_again();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::words::{LANGUAGES, Words};

    #[test]
    fn every_sentence_of_the_folders_is_in_every_language() {
        for language in LANGUAGES.iter().filter(|language| **language != "en") {
            let words = Words::new(language);
            for key in [
                "Antigravity ACP folders",
                "Add missing sessions here. ACP usage counts toward Antigravity CLI.",
                "Type the full path of a conversations folder, its parent, or a folder containing separate chats, then press Enter. For Paperclip, enter acpx.",
                "No conversations folder found. Choose a folder with local Antigravity sessions.",
                "This folder is already on the list.",
                "Pulse couldn’t read or save the folder list.",
            ] {
                assert_ne!(words.say(key), key, "{language}: {key}");
            }
        }
    }
}
