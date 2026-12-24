//! "Current usage" on an account's settings page: when it was last read, each
//! limit's figure and reset, and how the week splits. Swift's
//! `AccountLiveUsageGroup`.
use crate::{
    card_parts::ShareView,
    view::{Teller, Tone},
};
use pulse_model::ProviderUsage;
use serde::Serialize;

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLimit {
    pub name: String,
    /// "88% Left" or "12% Used".
    pub figure: String,
    pub reset: String,
    pub fraction: f64,
    pub tone: Tone,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageFact {
    pub name: String,
    pub value: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageNow {
    pub title: String,
    /// Said alone where the account is off.
    pub message: Option<UsageFact>,
    pub last_read: Option<UsageFact>,
    /// What the button beside it says.
    pub refresh: Option<String>,
    pub limits: Vec<UsageLimit>,
    pub share: Option<ShareView>,
    pub share_note: String,
    pub facts: Vec<UsageFact>,
}

impl Teller<'_> {
    pub fn usage_now(&self, usage: &ProviderUsage, enabled: bool) -> UsageNow {
        let fact = |name: &str, value: String| UsageFact {
            name: self.words.say(name),
            value,
        };
        let mut now = UsageNow {
            title: self.words.say("Current usage"),
            message: None,
            last_read: None,
            refresh: None,
            limits: Vec::new(),
            share: None,
            share_note: String::new(),
            facts: Vec::new(),
        };
        if !enabled {
            now.message = Some(fact(
                "Not shown",
                self.words
                    .say("Enable a service in its settings to start monitoring."),
            ));
            return now;
        }
        let view = self.account(usage, String::new(), "", None, None);
        now.last_read = Some(fact(
            "Last read",
            view.updated.unwrap_or_else(|| self.words.say("Not yet")),
        ));
        now.refresh = Some(self.words.say("Refresh"));
        if view.limits.is_empty() {
            now.message = Some(fact("No reading", view.message.unwrap_or_default()));
        }
        now.limits = view
            .limits
            .into_iter()
            .map(|limit| UsageLimit {
                name: limit.name,
                figure: limit.used,
                reset: limit.reset,
                fraction: limit.fraction,
                tone: limit.tone,
            })
            .collect();
        now.share = self.product_share(usage);
        if now.share.is_some() {
            now.share_note = self
                .words
                .say("As Anthropic reports it. Together the shares make up the whole week.");
        }
        if let Some(plan) = view.plan {
            now.facts.push(fact("Plan", plan));
        }
        if let Some(balance) = view.balance {
            now.facts.push(UsageFact {
                name: balance.title,
                value: balance.text,
            });
        }
        now
    }
}

#[cfg(test)]
mod tests {
    use crate::words::{LANGUAGES, Words};

    #[test]
    fn every_sentence_of_current_usage_is_in_every_language() {
        for language in LANGUAGES.iter().filter(|language| **language != "en") {
            let words = Words::new(language);
            for key in [
                "Current usage",
                "Last read",
                "Not yet",
                "Not shown",
                "Enable a service in its settings to start monitoring.",
                "No reading",
                "Refresh",
                "Plan",
                "As Anthropic reports it. Together the shares make up the whole week.",
            ] {
                assert_ne!(words.say(key), key, "{language}: {key}");
            }
        }
    }
}
