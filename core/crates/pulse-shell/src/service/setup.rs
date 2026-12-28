//! The first-run window (`ProviderSetupView.swift`): which services to
//! monitor, and then where the panel is. And the later offer of services a
//! newer version brought. Nothing of a provider is read for either: presence
//! alone says what is on this PC.
use super::{Command, Core};
use crate::placement::Dock;
use pulse_model::{AccountKey, ProviderId};
use pulse_providers::{Billing, Credential, ProviderMeta, registry};
use serde::Serialize;

/// What `Picture.open` says when the window is due.
pub(super) const PAGE: &str = "setup";

#[derive(Default)]
pub(super) struct Setup {
    /// Services found here that this version brought, offered once.
    offered: Vec<ProviderId>,
    open: Option<Open>,
    raised: u32,
    /// The message on its way.
    due: Option<String>,
}

struct Open {
    /// The first choice, rather than the offer after an update.
    initial: bool,
    /// Drawn for its pictures, with services switched on.
    sample: bool,
    rows: Vec<ProviderId>,
}

#[derive(Serialize)]
struct Message<'a> {
    setup: Option<&'a SetupView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupView {
    /// A newer one brings the window forward.
    pub raised: u32,
    pub initial: bool,
    pub title: String,
    pub explanation: String,
    pub groups: Vec<SetupGroup>,
    /// The button that checks every service that can be read at once.
    pub ready: String,
    pub not_now: String,
    pub done: String,
    /// The step after the choice. None where there is none.
    pub place: Option<SetupPlace>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupGroup {
    pub title: String,
    pub rows: Vec<SetupRow>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupRow {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub detected: Option<String>,
    /// What reading it takes.
    pub access: String,
    /// Found here and readable with nothing more to enter.
    pub ready: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupPlace {
    pub title: String,
    pub text: String,
    pub settings: String,
    pub done: String,
    /// "left", "right", "top" or "bottom".
    pub edge: &'static str,
    pub docked: bool,
}

/// Whether nothing can be read until a key, a browser session or a sign-in is
/// added in Settings (`needsSetupInSettings`).
fn needs_setup(meta: &ProviderMeta) -> bool {
    use ProviderId as P;
    match meta.id {
        P::ClaudeCode
        | P::Codex
        | P::Kiro
        | P::Antigravity
        | P::Cursor
        | P::Grok
        | P::GrokBot
        | P::OpenCodeGo
        | P::GlmCoding
        | P::CommandCode
        | P::Devin
        | P::Volcengine => false,
        // Its app cannot be asked on Windows.
        P::WorkBuddy => true,
        P::OllamaCloud
        | P::XiaomiMiMo
        | P::Qoder
        | P::StepFun
        | P::Copilot
        | P::KimiCode
        | P::Zai
        | P::Minimax
        | P::DeepSeek
        | P::V2ex
        | P::Sub2api
        | P::NewAPI => true,
        _ => {
            !meta.routes.contains(&pulse_model::UsageSource::SavedLogin)
                && !matches!(
                    meta.credential,
                    Credential::LocalLogin | Credential::ApiKey { optional: true }
                )
        }
    }
}

/// What a service's reading uses, said before it is switched on
/// (`monitoringAccessDescription`), in words true on Windows.
fn access(meta: &ProviderMeta) -> &'static str {
    use ProviderId as P;
    match meta.id {
        P::ClaudeCode => {
            "Reads the login Claude Code saved, or the session of the Claude desktop app."
        }
        P::Codex => "Reads Codex's auth.json and may run codex app-server with its saved login.",
        P::Kiro => {
            "Runs Kiro CLI's native ACP usage method with its saved login. Pulse does not read or store Kiro credentials."
        }
        P::Antigravity => {
            "Asks the language server of a running Antigravity app, or the agy CLI with its saved login when you choose it."
        }
        P::Cursor => "Reads the login saved in Grok Build's local database.",
        P::Grok => "Reads the login the Grok CLI saved in auth.json.",
        P::GrokBot => {
            "Uses the Grok Build account you sign in to in Settings, or the login the Grok Build app saved."
        }
        P::OpenCodeGo => "Uses a key entered in Settings, or reads OpenCode's auth.json.",
        P::GlmCoding => "Uses a key entered in Settings, or reads the saved GLM key files.",
        P::CommandCode => "Uses a key entered in Settings, or reads Command Code's auth.json.",
        P::Devin => {
            "Reads Devin's web login from a Chromium browser, or the plan the Devin app saved."
        }
        P::Volcengine => {
            "Runs arkcli with its saved login, or uses access keys entered in Settings."
        }
        P::Copilot => "Uses the GitHub login you connect in Settings.",
        P::Gemini => "Reads the login Gemini CLI saved.",
        P::Codebuff => "Uses a key entered in Settings, or reads the login the codebuff CLI saved.",
        P::HuggingFace => "Uses a token entered in Settings, or reads the one hf auth login saved.",
        P::KiloCode => "Uses a key entered in Settings, or reads the login Kilo Code saved.",
        P::JetBrainsAI => {
            "Reads the AI quota your JetBrains IDE saves on this PC. After you sign in to a JetBrains account, Pulse asks JetBrains for it when the IDE saved none."
        }
        P::NousPortal => "Reads the Nous Portal login Hermes Agent saved.",
        P::OpenDesign => {
            "Reads your open-design.ai sign-in from a browser when you press Read, or else the login the Open Design app saved. Either is sent only to open-design.ai."
        }
        P::Windsurf => "Reads windsurf.com's sign-in from a Chromium browser when you press Read.",
        P::TypeSafe => "Uses the Cookie header you paste in Settings.",
        P::GitKraken => "Uses only the access token you enter in Settings.",
        P::AlibabaTokenPlan => {
            "Runs the Bailian CLI (bl) with its saved login. Pulse does not read or store its credentials."
        }
        P::DimAgent => {
            "Runs dim usage --json with the CLI's saved login. Pulse does not read or store its credentials."
        }
        _ => match meta.credential {
            Credential::KeyAndAddress => {
                "Sends the key you enter only to the server address you enter."
            }
            Credential::SessionCookie { .. } | Credential::BrowserStorage { .. } => {
                "Uses a browser session that you add in Settings."
            }
            Credential::ApiKey { .. } | Credential::LocalLogin => {
                "Uses only the API key you enter in Settings."
            }
        },
    }
}

fn built_in() -> impl Iterator<Item = &'static ProviderMeta> {
    registry::ALL.iter().map(|provider| provider.meta())
}

impl Core {
    /// At the start of a launch, before anything is read: what is offered, and
    /// whether the window is due. It records which services this version has,
    /// so that each newer one is offered once.
    pub(super) fn begin_setup(&mut self, demo: bool) {
        // Sample data says it is that; a settings file that can't be read says
        // so too, and its owner is not new here.
        if !demo && self.backend.notice().is_some() {
            return;
        }
        let settings = self.backend.settings();
        let all: Vec<String> = built_in().map(|meta| meta.id.raw().into()).collect();
        let on = settings.enabled_accounts();
        // A file from before the list was kept knows every service.
        if let Some(known) = settings
            .offered_providers
            .as_ref()
            .filter(|_| !on.is_empty())
        {
            self.setup.offered = built_in()
                .filter(|meta| {
                    !known.iter().any(|id| id == meta.id.raw())
                        && self.detected.contains(meta.id.raw())
                        && !settings.is_enabled(&AccountKey::primary(meta.id))
                })
                .map(|meta| meta.id)
                .collect();
        }
        if settings.offered_providers.as_ref() != Some(&all) {
            self.backend
                .choose(&|settings| settings.offered_providers = Some(all.clone()));
        }
        if !demo && (on.is_empty() || !self.setup.offered.is_empty()) {
            self.open = Some(PAGE.into());
        }
    }

    /// A command about the window. `None` once obeyed.
    pub(super) fn obey_about_setup(&mut self, command: Command) -> Option<Command> {
        let Command::Setup { id, value } = command else {
            return Some(command);
        };
        match id.as_str() {
            "open" => {
                self.detect();
                if self.backend.settings().enabled_accounts().is_empty() {
                    self.show_setup(true, false);
                } else if !self.setup.offered.is_empty() {
                    self.show_setup(false, false);
                }
            }
            // For the pictures of it, whatever is switched on.
            "sample" => self.show_setup(true, true),
            "finish" => self.finish_setup(&value),
            "close" => self.setup.open = None,
            _ => {}
        }
        None
    }

    fn show_setup(&mut self, initial: bool, sample: bool) {
        let mut listed: Vec<&ProviderMeta> = built_in()
            .filter(|meta| initial || self.setup.offered.contains(&meta.id))
            .collect();
        // Detected first, then by name.
        listed.sort_by_key(|meta| {
            (
                !self.detected.contains(meta.id.raw()),
                meta.display_name.to_lowercase(),
            )
        });
        self.setup.raised += 1;
        let view = self.setup_view(initial, &listed);
        self.setup.due = serde_json::to_string(&Message { setup: Some(&view) }).ok();
        self.setup.open = Some(Open {
            initial,
            sample,
            rows: listed.iter().map(|meta| meta.id).collect(),
        });
    }

    fn setup_view(&self, initial: bool, listed: &[&ProviderMeta]) -> SetupView {
        let say = |key| self.words.say(key);
        let groups = [
            (Billing::Subscription, "Subscriptions"),
            (Billing::Api, "API and pay-as-you-go"),
        ]
        .into_iter()
        .filter_map(|(billing, title)| {
            let rows: Vec<SetupRow> = listed
                .iter()
                .filter(|meta| {
                    matches!(meta.billing, Billing::Api) == matches!(billing, Billing::Api)
                })
                .map(|meta| {
                    let found = self.detected.contains(meta.id.raw());
                    SetupRow {
                        id: meta.id.raw().into(),
                        name: meta.display_name.into(),
                        icon: meta.icon_resource.into(),
                        detected: found.then(|| {
                            say(if needs_setup(meta) {
                                "Detected on this PC; needs a key or sign-in in Settings"
                            } else {
                                "Detected on this PC"
                            })
                        }),
                        access: say(access(meta)),
                        ready: found && !needs_setup(meta),
                    }
                })
                .collect();
            (!rows.is_empty()).then(|| SetupGroup {
                title: say(title),
                rows,
            })
        })
        .collect();
        SetupView {
            raised: self.setup.raised,
            initial,
            title: say(if initial {
                "Choose services to monitor"
            } else {
                "New services detected"
            }),
            explanation: say(if initial {
                "Choose at least one service. Pulse reads logins and usage only after you finish; you can change this later in Settings."
            } else {
                "This version supports more services found on this PC. Choose any to add; your current choices stay."
            }),
            groups,
            ready: say("Select services ready to use"),
            not_now: say("Not now"),
            done: say("Done"),
            place: initial.then(|| self.setup_place()).flatten(),
        }
    }

    /// None while the panel is hidden.
    fn setup_place(&self) -> Option<SetupPlace> {
        let rail = self.backend.settings().rail;
        if rail.hidden {
            return None;
        }
        let say = |key| self.words.say(key);
        let dock = rail
            .dock
            .as_deref()
            .and_then(Dock::read)
            .unwrap_or(Dock::Right);
        let edge = dock.edge(rail.across.unwrap_or(1.), rail.down.unwrap_or(0.5));
        Some(SetupPlace {
            title: say("The panel is at the edge of your screen"),
            text: say(if rail.collapses {
                "It folds into a black strip when not in use. Point at the strip to unfold it, point at a ring to see its limits, and drag the panel to move it."
            } else {
                "Point at a ring to see its limits, and drag the panel to move it."
            }),
            settings: say(
                "Settings are in the menu of the Pulse icon in the notification area of the taskbar. Select the icon to see every limit.",
            ),
            done: say("Done"),
            edge: edge.id(),
            docked: dock.is_docked(),
        })
    }

    /// Switches on what was checked, all in one write.
    fn finish_setup(&mut self, value: &str) {
        let Some(open) = &self.setup.open else { return };
        let chosen: Vec<&str> = value.split(',').collect();
        // In order of name, which is the order of a new rail.
        let mut metas: Vec<&ProviderMeta> = built_in()
            .filter(|meta| open.rows.contains(&meta.id) && chosen.contains(&meta.id.raw()))
            .collect();
        metas.sort_by_key(|meta| meta.display_name.to_lowercase());
        let accounts: Vec<AccountKey> = metas
            .iter()
            .map(|meta| AccountKey::primary(meta.id))
            .collect();
        if open.initial && accounts.is_empty() {
            return;
        }
        let done = accounts.is_empty()
            || self.backend.choose(&|settings| {
                for account in &accounts {
                    settings.entry(account).enabled = true;
                }
            });
        self.save_failed = !done;
        if !done {
            self.tell_again = true;
            return;
        }
        self.setup.open = None;
        self.setup.offered.clear();
        for account in &accounts {
            self.forget_answer(account);
            self.store.set_enabled(true, account);
        }
    }

    /// What the window is to be told.
    pub(super) fn turn_setup(&mut self) -> Option<String> {
        // Switching a service on in Settings makes the first choice as well.
        let made = self
            .setup
            .open
            .as_ref()
            .is_some_and(|open| open.initial && !open.sample)
            && !self.backend.settings().enabled_accounts().is_empty();
        if made {
            self.setup.open = None;
            self.setup.due = None;
            return serde_json::to_string(&Message { setup: None }).ok();
        }
        self.setup.due.take()
    }
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
