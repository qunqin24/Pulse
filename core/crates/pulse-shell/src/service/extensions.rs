//! Extensions: the programs the user added, their page of the settings window
//! and each one's own, as on the Mac (`ExtensionsSettingsView.swift`).
use super::{Command, Core, name_of};
use crate::{
    extensions::{self, Found},
    options::{Kind, OptionView, PageView, SectionView},
    view::{Needs, ServiceView, Teller},
};
use pulse_model::{AccountKey, ProviderId, ProviderUsage};
use pulse_native::{extensions::Extension, settings::Settings};

const GUIDE: &str = "https://github.com/qunqin24/Pulse/blob/main/Docs/extensions.md";

impl Core {
    /// Reads the folder again. One that has gone is switched off, so that a
    /// program later put under its id does not run unasked.
    pub(super) fn look_for_extensions(&mut self) {
        self.backend.scan_extensions();
        let found = self.backend.extensions();
        let settings = self.backend.settings();
        if found.scan.listed {
            for account in settings.enabled_accounts() {
                if account.provider == ProviderId::PulseExtension
                    && found.of(&account).is_none()
                    && self
                        .backend
                        .change(&account, &|entry| entry.enabled = false)
                {
                    self.store.set_enabled(false, &account);
                }
            }
        }
        self.store.apply_extensions(found.accounts());
        for account in found.accounts() {
            self.store
                .set_enabled(self.backend.settings().is_enabled(&account), &account);
        }
    }

    pub(super) fn obey_about_extensions(&mut self, command: Command) -> Option<Command> {
        match &command {
            Command::Set { id, account, .. } => match id.as_str() {
                "lookAgain" => self.look_for_extensions(),
                "openExtensions" => {
                    self.backend.open_extensions(None);
                }
                "openExtension" => {
                    if let Some(Ok(account)) = account.as_ref().map(|id| id.parse()) {
                        self.backend.open_extensions(Some(&account));
                    }
                }
                _ => return Some(command),
            },
            _ => return Some(command),
        }
        None
    }

    fn line(
        &self,
        id: String,
        account: Option<&AccountKey>,
        kind: Kind,
        icon: &str,
        name: String,
        note: Option<String>,
    ) -> OptionView {
        OptionView {
            id,
            account: account.map(AccountKey::id),
            kind,
            icon: icon.into(),
            name,
            note,
            value: String::new(),
            choices: Vec::new(),
            enabled: true,
        }
    }

    pub(super) fn extension_page(&self, settings: &Settings, found: &Found) -> PageView {
        let row = |id: &str, kind, icon: &str, name: &str, note: Option<String>| {
            self.line(id.into(), None, kind, icon, self.words.say(name), note)
        };
        let about = row(
            "extensionsAbout",
            Kind::Fact,
            "line-info",
            "Extensions",
            Some(self.words.say(
                "An extension is a program you add that reports one account's usage. Pulse draws its output as a ring, runs it only once you switch it on, and gives it no credentials.",
            )),
        );
        let folder = vec![
            OptionView {
                choices: vec![self.says("Show in Explorer")],
                ..row(
                    "openExtensions",
                    Kind::Button,
                    "line-server-rack",
                    "Extensions folder",
                    Some(self.backend.extensions_folder()),
                )
            },
            OptionView {
                choices: vec![self.says("Look again")],
                ..row(
                    "lookAgain",
                    Kind::Button,
                    "line-rotate-cw",
                    "Look again",
                    Some(self.words.say(
                        "Pulse reads this folder when it starts. After adding or changing an extension, look again.",
                    )),
                )
            },
            OptionView {
                value: GUIDE.into(),
                choices: vec![self.says("Open")],
                ..row(
                    "extensionGuide",
                    Kind::Link,
                    "line-link",
                    "How to write an extension",
                    None,
                )
            },
        ];
        let mut listed: Vec<OptionView> = found
            .scan
            .extensions
            .iter()
            .map(|extension| {
                let account = extensions::account(&extension.id);
                let state = if settings.is_enabled(&account) {
                    "Shown in the panel"
                } else {
                    "Off"
                };
                OptionView {
                    choices: vec![self.says("Settings…")],
                    ..self.line(
                        "showExtension".into(),
                        Some(&account),
                        Kind::Button,
                        &found.icon(&extension.id),
                        extension.name.clone(),
                        Some(self.words.say(state)),
                    )
                }
            })
            .collect();
        if listed.is_empty() {
            listed.push(row(
                "noExtensions",
                Kind::Fact,
                "extension",
                "None yet",
                Some(self.words.say(
                    "Each extension is a folder of its own, holding pulse-extension.json and its program.",
                )),
            ));
        }
        let broken: Vec<OptionView> = found
            .scan
            .problems
            .iter()
            .map(|problem| {
                let (key, with) = extensions::why(problem);
                let reason = match with {
                    Some(with) => self.words.fill(key, &[&with]),
                    None => self.words.say(key),
                };
                self.line(
                    format!("problem.{}", problem.folder),
                    None,
                    Kind::Fact,
                    "line-triangle-alert",
                    problem.folder.clone(),
                    Some(reason),
                )
            })
            .collect();
        let section = |title: Option<&str>, rows| SectionView {
            title: title.map(|title| self.words.say(title)),
            rows,
        };
        let mut sections = vec![
            section(None, vec![about]),
            section(Some("Folder"), folder),
            section(Some("Found"), listed),
        ];
        if !broken.is_empty() {
            sections.push(section(Some("Couldn't be used"), broken));
        }
        PageView {
            id: "extensions",
            place: "extensions",
            icon: "extension",
            title: self.words.say("Manage extensions"),
            sections,
        }
    }

    fn program_rows(&self, account: &AccountKey, extension: &Extension) -> SectionView {
        let row = |id: &str, kind, icon: &str, name: &str, note: String| {
            let note = Some(note);
            self.line(
                id.into(),
                Some(account),
                kind,
                icon,
                self.words.say(name),
                note,
            )
        };
        SectionView {
            title: Some(self.words.say("Extension")),
            rows: vec![
                OptionView {
                    choices: vec![self.says("Show in Explorer")],
                    ..row(
                        "openExtension",
                        Kind::Button,
                        "line-code",
                        "Program",
                        extension.program.to_string_lossy().into_owned(),
                    )
                },
                OptionView {
                    value: self.words.fill(
                        "%@ seconds",
                        &[&extension.timeout.as_secs().to_string()],
                    ),
                    ..row(
                        "timeLimit",
                        Kind::Value,
                        "line-timer",
                        "Time limit",
                        self.words.say("Stopped if it hasn't answered by then."),
                    )
                },
                OptionView {
                    value: extension.id.clone(),
                    ..row(
                        "extensionId",
                        Kind::Value,
                        "line-hash",
                        "Id",
                        self.words.say(
                            "From pulse-extension.json. Pulse saves this extension's settings under it.",
                        ),
                    )
                },
            ],
        }
    }

    /// Each extension's own page. It has no name row: its manifest names it.
    pub(super) fn extension_services(
        &self,
        settings: &Settings,
        found: &Found,
        teller: &Teller,
        readings: &[(ProviderUsage, Option<String>)],
    ) -> Vec<ServiceView> {
        found
            .scan
            .extensions
            .iter()
            .map(|extension| {
                let account = extensions::account(&extension.id);
                let enabled = settings.is_enabled(&account);
                let entry = settings.account(&account);
                let mut rows = vec![OptionView {
                    value: if enabled { "on" } else { "off" }.into(),
                    ..self.line(
                        "enabled".into(),
                        Some(&account),
                        Kind::Switch,
                        "line-eye",
                        self.words.say("Show in panel"),
                        // What it will do is read before it is switched on.
                        (!enabled).then(|| self.words.say(
                            "Runs a program from your extensions folder on the refresh schedule. Pulse passes it no credentials; what it reads and where it connects are up to the program.",
                        )),
                    )
                }];
                if enabled {
                    rows.extend(self.pin_row(&account, teller, readings));
                    rows.extend(crate::ring_colour::rows(&self.words, &account.id(), entry));
                    rows.extend(super::robot::rows(&self.words, &account, entry));
                    let holds_money = readings.iter().any(|(usage, _)| {
                        usage.account == account && usage.credit_remaining.is_some()
                    });
                    if holds_money {
                        rows.extend(self.balance_rows(&account, entry, readings));
                        rows.push(self.low_balance_row(&account, entry));
                    }
                }
                ServiceView {
                    id: account.id(),
                    name: name_of(settings, found, &account),
                    icon: found.icon(&extension.id),
                    enabled,
                    api: false,
                    rows,
                    groups: vec![self.program_rows(&account, extension)],
                    needs: Needs::Extension,
                    web: None,
                    key_name: String::new(),
                    note: String::new(),
                    saved: None,
                    address: String::new(),
                }
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "extensions_tests.rs"]
mod tests;
