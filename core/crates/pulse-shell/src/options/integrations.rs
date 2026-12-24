//! The "Developer integrations" page, as the Mac's `DeveloperIntegrationsView`.
use super::{ChoiceView, Kind, OptionView, PageView, Pages};
use pulse_engine::usage_report::encode_path;

/// What the page keeps while Pulse runs.
#[derive(Default)]
pub struct Integrations {
    /// The account whose link is offered.
    pub account: Option<String>,
    /// How the last export went.
    pub exported: Option<&'static str>,
}

pub const ACCOUNT: &str = "integrationAccount";
pub const EXPORT: &str = "exportIntegrations";

const GUIDE: &str = "https://github.com/qunqin24/Pulse/blob/main/Docs/integrations.md";

/// A PowerShell string that takes a text as it is. PowerShell also ends one at
/// a curly quote.
pub fn powershell(text: &str) -> String {
    let mut quoted = String::from("'");
    for c in text.chars() {
        quoted.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            quoted.push(c);
        }
    }
    quoted.push('\'');
    quoted
}

/// Where the console program is: beside Pulse.
pub fn program() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("pulse-json.exe")))
        .map_or_else(
            || "pulse-json.exe".to_owned(),
            |path| path.to_string_lossy().into_owned(),
        )
}

impl Pages<'_> {
    fn copy(
        &self,
        id: &str,
        icon: &str,
        name: &str,
        note: &str,
        button: &str,
        text: String,
    ) -> OptionView {
        OptionView {
            value: text,
            choices: ["copy", "copied"]
                .into_iter()
                .zip([button, "Copied"])
                .map(|(id, name)| ChoiceView {
                    id: id.into(),
                    name: self.say(name),
                })
                .collect(),
            ..self.row(Kind::Copy, id, icon, name, note)
        }
    }

    pub(super) fn integrations(&self) -> PageView {
        let kept = self.integrations;
        let command = format!("& {} --json", powershell(&program()));
        let export = OptionView {
            choices: vec![ChoiceView {
                id: "export".into(),
                name: self.say("Export integration files…"),
            }],
            ..self.row(
                Kind::Folder,
                EXPORT,
                "layout-dashboard",
                "Developer kit",
                kept.exported.unwrap_or(
                    "A PowerShell script that shows usage in a prompt or a Windows Terminal tab title.",
                ),
            )
        };
        let mut sections = vec![self.section(
            "Read cached usage",
            vec![
                self.copy(
                    "copyCommand",
                    "code",
                    "pulse-json --json",
                    "Prints Pulse's saved readings without fetching or opening credentials.",
                    "Copy command",
                    command,
                ),
                export,
                self.link(
                    "info",
                    "Installation guide",
                    "Keep Pulse running to update the cache. Every reading includes its age.",
                    GUIDE,
                ),
            ],
        )];
        let chosen = self
            .accounts
            .iter()
            .find(|account| Some(&account.id) == kept.account.as_ref())
            .or_else(|| self.accounts.first());
        if let Some(chosen) = chosen {
            let link = format!("pulse://account/{}", encode_path(&chosen.id));
            let picker = OptionView {
                value: chosen.id.clone(),
                choices: self
                    .accounts
                    .iter()
                    .map(|account| ChoiceView {
                        id: account.id.clone(),
                        name: account.name.clone(),
                    })
                    .collect(),
                ..self.row(Kind::Choice, ACCOUNT, "user-round", "Account", "")
            };
            let start = format!("Start-Process {}", powershell(&link));
            sections.push(self.section(
                "Open an account",
                vec![
                    picker,
                    self.copy(
                        "copyLink",
                        "link",
                        "Account link",
                        "Opens this account's settings in the installed Pulse app.",
                        "Copy link",
                        link,
                    ),
                    self.copy(
                        "copyStart",
                        "code",
                        "Open from terminal",
                        "",
                        "Copy command",
                        start,
                    ),
                ],
            ));
        }
        self.page(
            "integrations",
            "application",
            "line-code",
            "Developer integrations",
            sections,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_text_cannot_end_its_string() {
        assert_eq!(powershell("C:\\a b"), "'C:\\a b'");
        assert_eq!(powershell("it's $x"), "'it''s $x'");
        assert_eq!(powershell("a\u{2019}b"), "'a\u{2019}\u{2019}b'");
    }
}
