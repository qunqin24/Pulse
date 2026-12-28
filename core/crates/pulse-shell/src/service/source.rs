//! "Read usage from", which starts the Mac's Connection group: a choice where
//! there is more than one route, else the one route named. A route that cannot
//! work on Windows is not offered.
use super::Core;
use crate::options::{ChoiceView, Kind, OptionView};
use pulse_model::{AccountKey, ProviderId, UsageSource};
use pulse_native::settings::Settings;
use pulse_providers::{Credential, ProviderMeta};
use serde::Deserialize;
use serde::de::value::{Error, StrDeserializer};

pub(super) const ROW: &str = "source";

/// The routes a reading can take here, Automatic first.
pub(super) fn routes(
    meta: &ProviderMeta,
    claude_desktop: bool,
    chosen: UsageSource,
) -> Vec<UsageSource> {
    let works = |route: &UsageSource| match meta.id {
        // The WorkBuddy app cannot be asked on Windows, which leaves the
        // browser session, and that is what Automatic reads.
        ProviderId::WorkBuddy => *route == UsageSource::Automatic,
        // Antigravity is read from its app unless the CLI is chosen
        // (`providers/antigravity.rs`): naming the app again would be the same.
        ProviderId::Antigravity => *route != UsageSource::DesktopApp,
        ProviderId::ClaudeCode => {
            *route != UsageSource::DesktopApp || claude_desktop || *route == chosen
        }
        _ => true,
    };
    meta.routes.iter().copied().filter(works).collect()
}

/// As `settings.json` and the Mac write it. "" is Automatic.
fn written(source: UsageSource) -> String {
    if source == UsageSource::Automatic {
        return String::new();
    }
    let value = serde_json::to_value(source).ok();
    let name = value.as_ref().and_then(|value| value.as_str());
    name.unwrap_or_default().to_owned()
}

fn read(value: &str) -> Option<UsageSource> {
    if value.is_empty() {
        return Some(UsageSource::Automatic);
    }
    let text: StrDeserializer<'_, Error> = StrDeserializer::new(value);
    UsageSource::deserialize(text).ok()
}

fn title(provider: ProviderId, source: UsageSource) -> &'static str {
    use ProviderId as P;
    use UsageSource as S;
    match (source, provider) {
        (S::Automatic, P::Antigravity) => "Desktop app",
        (S::Tooling, P::Antigravity) => "CLI",
        (S::DesktopApp, P::JetBrainsAI) => "IDE's saved quota",
        (S::PulseSignIn, P::JetBrainsAI) => "JetBrains account",
        (S::PulseSignIn, P::GrokBot) => "Grok Build account",
        (S::SavedLogin, P::GrokBot) => "Grok Build app's login",
        (S::Automatic, _) => "Automatic",
        (S::Endpoint, _) => "Usage endpoint",
        (S::Tooling, _) => "Provider tooling",
        (S::DesktopApp, _) => "Desktop app",
        (S::ApiKey, _) => "API key",
        (S::BrowserSession, _) => "Browser session",
        (S::SavedLogin, _) => "Saved login",
        (S::PulseSignIn, _) => "Sign-in in Pulse",
    }
}

/// What the chosen route does. A `%@` in it is the provider's name.
fn detail(provider: ProviderId, source: UsageSource) -> &'static str {
    use ProviderId as P;
    use UsageSource as S;
    match (source, provider) {
        (S::Automatic, P::OpenCodeGo | P::DeepSeek) => {
            "Uses the key when it answers, else the console session."
        }
        (S::Automatic, P::OpenDesign) => {
            "Uses the browser session, else the login the Open Design app saved."
        }
        (S::Automatic, P::JetBrainsAI) => {
            "Reads the quota the IDE saved, else asks JetBrains once you sign in."
        }
        (S::Automatic, P::GrokBot) => {
            "Uses your Grok Build sign-in in Pulse, else the Grok Build app's login."
        }
        (
            S::Automatic,
            P::GlmCoding | P::CommandCode | P::Codebuff | P::HuggingFace | P::KiloCode,
        ) => "Uses the key you entered, else the login saved on this PC.",
        (S::Automatic, P::Antigravity) => {
            "Asks the language server Antigravity runs while it is open."
        }
        (S::Automatic, _) => "Use the endpoint when possible, the other route when not.",
        (S::ApiKey, P::OpenCodeGo) => "Uses the key you entered, or the one OpenCode saved.",
        (S::ApiKey, _) => "Uses only the key you entered.",
        (S::BrowserSession, _) => "Reads the console with your signed-in browser session.",
        (S::SavedLogin, P::GlmCoding) => "Uses the key file a GLM tool saved on this PC.",
        (S::SavedLogin, P::GrokBot) => {
            "Reads your account's limits with the login Grok Build saved."
        }
        (S::DesktopApp, P::JetBrainsAI) => "Reads only the quota the IDE saved.",
        (S::SavedLogin, _) | (S::DesktopApp, P::OpenDesign) => {
            "Uses the login %@ saved on this PC."
        }
        (S::PulseSignIn, P::JetBrainsAI) => "Asks JetBrains with the account you signed in to.",
        (S::PulseSignIn, _) => "Asks Grok Build with the account you signed in to.",
        (S::Endpoint, P::Volcengine) => {
            "Signs Volcengine's usage API with the access keys you entered."
        }
        (S::Tooling, P::Volcengine) => "Asks arkcli, using the login it already saved.",
        (S::Endpoint, P::Devin) => "Asks Devin for your quota, with the token you entered.",
        (S::Tooling, P::Devin) => "Reads what Devin saved the last time it started.",
        (S::Tooling, P::Antigravity) => "Asks the agy CLI, using the login it already saved.",
        (S::Tooling, P::ClaudeCode) => {
            "Uses whatever Claude Code last reported to its status line."
        }
        (S::Tooling, _) => "Asks the Codex app server, which signs in on its own.",
        (S::Endpoint, P::ClaudeCode) => {
            "Reads your account's limits with the login Claude Code saved."
        }
        (S::Endpoint, _) => "Reads your account's limits with the login Codex saved.",
        (S::DesktopApp, P::ClaudeCode) => {
            "Uses the session the Claude desktop app is signed in with."
        }
        (S::DesktopApp, _) => "Asks the language server Antigravity runs while it is open.",
    }
}

/// The one route of a provider with no choice, and what it does. None for one
/// the Mac names no route for.
fn stated(meta: &ProviderMeta) -> Option<(&'static str, &'static str)> {
    use ProviderId as P;
    Some(match meta.id {
        P::Cursor => (
            "Grok Build's own login",
            "Uses the login Grok Build already saved.",
        ),
        P::Grok => (
            "Grok's own login",
            "Uses the login Grok's CLI already saved.",
        ),
        P::Kiro => (
            "Kiro CLI ACP",
            "Uses Kiro CLI's signed-in session without reading its credentials.",
        ),
        P::Gemini => (
            "Gemini CLI's own login",
            "Uses the login Gemini CLI already saved. Using Gemini CLI renews it.",
        ),
        P::NousPortal => (
            "Hermes Agent's login",
            "Uses the login Hermes Agent already saved.",
        ),
        P::DimAgent => ("Dim CLI", "Uses the login saved by dim auth login."),
        P::AlibabaTokenPlan => (
            "Bailian CLI",
            "Uses the login the Bailian CLI already saved.",
        ),
        P::Copilot => (
            "GitHub account",
            "Uses the GitHub account you sign in to below.",
        ),
        _ => match meta.credential {
            Credential::KeyAndAddress => (
                "API key and address",
                "Asks the address you enter below, with its key.",
            ),
            Credential::SessionCookie { .. } | Credential::BrowserStorage { .. } => (
                "Browser session",
                "Uses the session read from your browser below.",
            ),
            Credential::ApiKey { .. } => ("API key", "Uses the key you enter below."),
            Credential::LocalLogin => return None,
        },
    })
}

impl Core {
    /// The route saved for an account.
    pub(super) fn chosen_source(account: &AccountKey, settings: &Settings) -> UsageSource {
        settings
            .account(account)
            .map_or(UsageSource::Automatic, |entry| entry.source())
    }

    /// The first account's alone: an added one is read with its own login.
    pub(super) fn source_row(
        &self,
        meta: &ProviderMeta,
        account: &AccountKey,
        settings: &Settings,
    ) -> Option<OptionView> {
        if !account.is_primary() || meta.id == ProviderId::PulseExtension {
            return None;
        }
        let chosen = Self::chosen_source(account, settings);
        let claude_desktop =
            meta.id == ProviderId::ClaudeCode && self.backend.claude_desktop_available();
        let routes = routes(meta, claude_desktop, chosen);
        if routes.len() < 2 {
            let (name, note) = stated(meta)?;
            return Some(OptionView {
                note: Some(self.words.say(note)),
                value: self.words.say(name),
                ..self.row(account, Kind::Value, ROW, "link", "Read usage from")
            });
        }
        // A route saved and not offered reads as Automatic does.
        let shown = match chosen {
            chosen if routes.contains(&chosen) => chosen,
            _ => UsageSource::Automatic,
        };
        let note = self
            .words
            .fill(detail(meta.id, shown), &[meta.display_name]);
        Some(OptionView {
            choices: routes
                .iter()
                .map(|route| ChoiceView {
                    id: written(*route),
                    name: self.words.say(title(meta.id, *route)),
                })
                .collect(),
            note: Some(note),
            value: written(shown),
            ..self.row(account, Kind::Choice, ROW, "link", "Read usage from")
        })
    }

    /// Saves the route and reads the account again. False when it could not be
    /// saved.
    pub(super) fn choose_source(&mut self, account: &AccountKey, value: &str) -> bool {
        let Some(source) = read(value) else {
            return true;
        };
        let offered = pulse_providers::registry::lookup(account.provider)
            .is_some_and(|provider| provider.meta().routes.contains(&source));
        if !account.is_primary() || !offered {
            return true;
        }
        let done = self.backend.change(account, &|entry| {
            entry.source = (source != UsageSource::Automatic).then(|| written(source));
        });
        if done {
            self.forget_answer(account);
            self.store.set_source(source, account);
        }
        done
    }
}

#[cfg(test)]
#[path = "source_tests.rs"]
mod tests;
