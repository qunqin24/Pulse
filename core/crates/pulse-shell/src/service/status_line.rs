//! The rows for Claude Code's status line and for a provider's own page.
use super::Core;
use crate::{
    options::{ChoiceView, Kind, OptionView},
    status_line::Refused,
    usage_pages,
};
use pulse_model::{AccountKey, ProviderId};

pub(super) const ROW: &str = "statusLine";

#[derive(Default)]
pub(super) struct Line {
    connected: bool,
    refused: Option<Refused>,
}

impl Core {
    pub(super) fn look_at_the_line(&mut self) {
        let line = self.backend.status_line();
        self.line.connected = line.is_some_and(|line| line.is_connected());
    }

    /// Only for the account the computer is signed in to.
    pub(super) fn line_row(&self, account: &AccountKey) -> Option<OptionView> {
        if account.provider != ProviderId::ClaudeCode || !account.is_primary() {
            return None;
        }
        let choice = |id: &str, text: &str| ChoiceView {
            id: id.into(),
            name: self.words.say(text),
        };
        let note = self.line.refused.map_or(
            "A backup for when the saved login expires. Your own status line keeps working.",
            Refused::says,
        );
        Some(OptionView {
            note: Some(self.words.say(note)),
            value: if self.line.connected { "on" } else { "off" }.into(),
            choices: vec![
                choice(
                    "title",
                    "Keep reading Claude Code's usage after its login expires?",
                ),
                choice(
                    "text",
                    "Claude Code's saved login lasts a few hours, and only Claude Code can renew it. Claude Code also sends your limits to the registered status line command; with Pulse as that command, usage stays current after the login expires.\n\nThis edits ~/.claude/settings.json and the status line at the bottom of your Claude Code sessions. Your existing status line keeps working, and you can disconnect in Settings.",
                ),
                choice("confirm", "Connect"),
                choice("cancel", "Not now"),
            ],
            ..self.row(
                account,
                Kind::Confirm,
                ROW,
                "terminal",
                "Claude Code status line",
            )
        })
    }

    /// The row, and why the last try at it was refused.
    pub(super) fn line_repair(
        &self,
        account: &AccountKey,
    ) -> Option<(OptionView, Option<&'static str>)> {
        let row = self.line_row(account)?;
        Some((row, self.line.refused.map(Refused::says)))
    }

    /// Connects only for the answer to the question, not for a plain "on".
    pub(super) fn set_line(&mut self, account: &AccountKey, value: &str) {
        let Some(line) = self
            .backend
            .status_line()
            .filter(|_| self.line_row(account).is_some())
        else {
            self.tell_again = true;
            return;
        };
        let backend = &self.backend;
        let done = match value {
            "confirmed" => line.connect(|before| {
                backend.choose(&|settings| settings.status_line_before.clone_from(&before))
            }),
            "off" => line.disconnect(backend.settings().status_line_before.as_ref()),
            _ => return,
        };
        self.line.refused = done.err();
        self.look_at_the_line();
        // The switch has already moved, and goes back when nothing was done.
        self.tell_again = true;
        if self.line.refused.is_none() {
            self.store.refresh_account(account);
        }
    }

    pub(super) fn usage_page_row(&self, account: &AccountKey) -> Option<OptionView> {
        let page = usage_pages::of(account.provider)?;
        Some(OptionView {
            value: page.into(),
            choices: vec![ChoiceView {
                id: "open".into(),
                name: self.words.say("Open"),
            }],
            ..self.row(account, Kind::Link, "usagePage", "compass", "Usage page")
        })
    }
}
