//! Qoder's usage history on its settings page: today, 7 days and 31 days in
//! credits, and the month day by day. Swift's `QoderCreditsGroup`.
use crate::view::{Teller, amount};
use pulse_providers::QoderCreditDays;
use serde::Serialize;

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditFigure {
    pub label: String,
    pub used: String,
    pub charged: String,
    /// Said by a screen reader.
    pub spoken: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditDay {
    /// Of the busiest day, 0 to 1.
    pub height: f64,
    pub at: String,
    pub value: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditsView {
    pub title: String,
    /// Said instead of the figures.
    pub message: Option<String>,
    pub figures: Vec<CreditFigure>,
    pub chart: String,
    pub days: Vec<CreditDay>,
    pub from: String,
    pub until: String,
    pub about: String,
    pub note: String,
    /// What the button says, where there is something to ask again.
    pub button: Option<String>,
}

pub enum Read<'a> {
    Reading,
    NoSession,
    Failed,
    Days(&'a QoderCreditDays),
}

impl Teller<'_> {
    pub fn credits(&self, read: Read) -> CreditsView {
        let mut view = CreditsView {
            title: self.words.say("Usage history"),
            message: None,
            figures: Vec::new(),
            chart: self.words.say("Credits used per day"),
            days: Vec::new(),
            from: String::new(),
            until: String::new(),
            about: String::new(),
            note: String::new(),
            button: None,
        };
        let days = match read {
            Read::Reading => {
                view.message = Some(self.words.say("Reading the account's records…"));
                return view;
            }
            Read::NoSession => {
                view.message = Some(self.words.say(
                    "Read the session from your browser above to see the account's usage history.",
                ));
                return view;
            }
            Read::Failed => {
                view.message = Some(self.words.say("Couldn't read the history."));
                view.button = Some(self.words.say("Retry"));
                return view;
            }
            Read::Days(days) => days,
        };
        for (label, count) in [
            (self.words.say("Today"), 1),
            (self.words.fill("Last %@ days", &["7"]), 7),
            (
                self.words.fill("Last %@ days", &["31"]),
                QoderCreditDays::SPAN,
            ),
        ] {
            let (used, charged) = days.total(count);
            let (used, charged) = (amount(used), amount(charged));
            view.figures.push(CreditFigure {
                label,
                spoken: self
                    .words
                    .fill("%@ credits used, %@ charged", &[&used, &charged]),
                charged: self.words.fill("Charged %@", &[&charged]),
                used,
            });
        }
        let peak = days.days.iter().map(|day| day.used).fold(0.01, f64::max);
        view.days = days
            .days
            .iter()
            .map(|day| CreditDay {
                height: day.used / peak,
                at: self.day(day.date),
                value: self.words.fill(
                    "%@ credits used, %@ charged",
                    &[&amount(day.used), &amount(day.charged)],
                ),
            })
            .collect();
        if let (Some(first), Some(last)) = (view.days.first(), view.days.last()) {
            view.from = first.at.clone();
            view.until = last.at.clone();
        }
        view.about = self.words.say("From Qoder's usage records, in credits.");
        view.note = self.words.say(
            "The whole account, editor and CLI alike. Used is before discounts and free allowances; charged is what was deducted.",
        );
        view.button = Some(self.words.say("Refresh"));
        view
    }
}

#[cfg(test)]
mod tests {
    use crate::words::{LANGUAGES, Words};

    #[test]
    fn every_sentence_of_the_history_is_in_every_language() {
        for language in LANGUAGES.iter().filter(|language| **language != "en") {
            let words = Words::new(language);
            for key in [
                "Usage history",
                "Reading the account's records…",
                "Read the session from your browser above to see the account's usage history.",
                "Couldn't read the history.",
                "Retry",
                "Charged %@",
                "Credits used per day",
                "%@ credits used, %@ charged",
                "From Qoder's usage records, in credits.",
                "The whole account, editor and CLI alike. Used is before discounts and free allowances; charged is what was deducted.",
            ] {
                assert_ne!(words.say(key), key, "{language}: {key}");
            }
        }
    }
}
