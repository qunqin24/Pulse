//! What a notification says. Which ones there are is decided by the rules in
//! `pulse-engine`; a status, never an event, so that it is still true when it
//! is read later.
use crate::{view::Teller, words::Words};
use pulse_engine::{
    outage_memory::{Change, Component, ServiceState},
    reset_reminders::{ResetReminder, ResetSubject},
    usage_alerts::{AlertKind, UsageAlert},
};
use pulse_model::{AccountKey, Instant, UsageWindow};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoticeView {
    pub title: String,
    pub text: String,
    /// What pressing it opens: a recap's month as `2026-11`, or "" for
    /// Settings.
    pub recap: String,
}

fn notice(name: &str, about: &str, text: String) -> NoticeView {
    NoticeView {
        title: if about.is_empty() {
            name.to_owned()
        } else {
            format!("{name} · {about}")
        },
        text,
        recap: String::new(),
    }
}

/// Two sentences. A full-width full stop carries its own space.
fn joined(first: String, second: String) -> String {
    if first.is_empty() || second.is_empty() || first.ends_with('。') {
        first + &second
    } else {
        format!("{first} {second}")
    }
}

/// "A, B, and C", as each language lists things.
fn listed(words: &Words, items: &[String]) -> String {
    let Some((last, rest)) = items.split_last() else {
        return String::new();
    };
    if rest.is_empty() {
        return last.clone();
    }
    let (between, before_last) = match words.language {
        "zh-Hans" => ("、", "和"),
        "zh-Hant" => ("、", "和"),
        "ja" => ("、", "、"),
        "ko" => (", ", " 및 "),
        "ru" => (", ", " и "),
        _ if rest.len() > 1 => (", ", ", and "),
        _ => (", ", " and "),
    };
    format!("{}{before_last}{last}", rest.join(between))
}

pub fn test(words: &Words) -> NoticeView {
    let text = "This is a test notification. Pulse's notifications look like this.";
    notice("Pulse", "", words.say(text))
}

pub fn recap(words: &Words, month: &str, key: String) -> NoticeView {
    NoticeView {
        recap: key,
        ..notice(
            &words.say("Monthly Recap"),
            "",
            words.fill("Your %@ recap is ready", &[month]),
        )
    }
}

pub fn update(words: &Words, version: &str) -> NoticeView {
    notice("Pulse", "", words.fill("Pulse %@ is available", &[version]))
}

impl Teller<'_> {
    pub fn alert(&self, alert: &UsageAlert, name: &str) -> NoticeView {
        let limit = alert.window.as_ref();
        let about = match &alert.kind {
            AlertKind::Unreadable(_) => self.words.say("Can't be read"),
            AlertKind::LowBalance { .. } => self.words.say("Balance"),
            _ => limit.map(|window| self.name(window)).unwrap_or_default(),
        };
        let text = match &alert.kind {
            AlertKind::Unreadable(Some(reason)) => self.message(&alert.account, *reason),
            AlertKind::Unreadable(None) => self.words.say(
                "The last few checks didn't get through, so the panel is showing older figures.",
            ),
            AlertKind::Approaching { .. } => {
                let figure = limit.map(|window| self.percent(window)).unwrap_or_default();
                let said = if self.choices.remaining {
                    "%@ left."
                } else {
                    "%@ used."
                };
                joined(self.words.fill(said, &[&figure]), self.comes_back(limit))
            }
            AlertKind::Spent => joined(
                self.words.say("This limit is spent."),
                self.comes_back(limit),
            ),
            AlertKind::Reset => self.words.say("This limit has reset."),
            AlertKind::LowBalance { remaining } => self.words.fill(
                "%@ left.",
                &[&self.money(remaining.amount, &remaining.currency)],
            ),
        };
        notice(name, &about, text)
    }

    /// Nothing when the provider doesn't say.
    fn comes_back(&self, window: Option<&UsageWindow>) -> String {
        window
            .and_then(|window| window.resets_at)
            .map(|at| self.words.fill("Resets %@", &[&self.moment(at)]))
            .unwrap_or_default()
    }

    /// "1 day", "2 hr", "25 min". Whole hours from 55 minutes up, so that a
    /// mark seen a little late still reads as the mark.
    fn left(&self, until: Instant) -> String {
        let minutes = ((until - self.now).num_seconds() as f64 / 60.)
            .round()
            .max(1.);
        if minutes < 55. {
            return self.words.fill("%@ min", &[&minutes.to_string()]);
        }
        let hours = (minutes / 60.).round().max(1.);
        if hours >= 24. {
            self.words.say("1 day")
        } else {
            self.words.fill("%@ hr", &[&hours.to_string()])
        }
    }

    /// One for each weekly limit, and one for all of an account's credits.
    pub fn reminders(
        &self,
        due: &[ResetReminder],
        name: impl Fn(&AccountKey) -> String,
    ) -> Vec<NoticeView> {
        let mut notices = Vec::new();
        let mut credits: Vec<(&AccountKey, Vec<Instant>)> = Vec::new();
        for reminder in due {
            let deadline = &reminder.deadline;
            match &deadline.subject {
                ResetSubject::WeeklyReset(window) => notices.push(notice(
                    &name(&deadline.account),
                    &self.name(window),
                    self.words.fill(
                        "%@ left. Resets in %@, at %@.",
                        &[
                            // What is left is the point, whichever way the
                            // rings count.
                            &format!("{}%", window.percent_value(true)),
                            &self.left(deadline.at),
                            &self.moment(deadline.at),
                        ],
                    ),
                )),
                ResetSubject::CreditExpiry { .. } => {
                    match credits
                        .iter_mut()
                        .find(|(known, _)| **known == deadline.account)
                    {
                        Some((_, times)) => times.push(deadline.at),
                        None => credits.push((&deadline.account, vec![deadline.at])),
                    }
                }
            }
        }
        for (account, times) in credits {
            let Some(soonest) = times.iter().min() else {
                continue;
            };
            let (left, at) = (self.left(*soonest), self.moment(*soonest));
            let text = if times.len() == 1 {
                self.words.fill("One expires in %@, at %@.", &[&left, &at])
            } else {
                self.words.fill(
                    "%@ are about to expire, the first in %@, at %@.",
                    &[&times.len().to_string(), &left, &at],
                )
            };
            let about = self.words.say("Limit reset credits");
            notices.push(notice(&name(account), &about, text));
        }
        notices
    }

    pub fn outage(&self, name: &str, company: &str, change: &Change) -> NoticeView {
        let state = |component: &Component| {
            self.words.say(match component.state {
                ServiceState::Operational => "Operational",
                ServiceState::Degraded => "Degraded performance",
                ServiceState::PartialOutage => "Partial outage",
                ServiceState::FullOutage => "Full outage",
                ServiceState::Maintenance => "Under maintenance",
                ServiceState::Unrecognised => "Unrecognised status",
            })
        };
        let worse: Vec<String> = change
            .worse
            .iter()
            .map(|component| {
                self.words
                    .fill("%@ (%@)", &[&component.name, &state(component)])
            })
            .collect();
        let back: Vec<String> = change
            .recovered
            .iter()
            .map(|component| component.name.clone())
            .collect();
        let sentence = |items: &[String], key: &str, first: Option<&str>| {
            if items.is_empty() {
                return String::new();
            }
            let items = listed(self.words, items);
            let values: Vec<&str> = first.into_iter().chain([items.as_str()]).collect();
            self.words.fill(key, &values)
        };
        notice(
            name,
            &self.words.say("Service status"),
            joined(
                sentence(&worse, "%@ reports %@.", Some(company)),
                sentence(&back, "Back to normal: %@.", None),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::Choices;
    use pulse_engine::reset_reminders::ResetDeadline;
    use pulse_model::{CreditAmount, Kind, ProviderId, Unavailability};

    fn at(text: &str) -> Instant {
        text.parse().unwrap()
    }

    fn teller(words: &Words) -> Teller<'_> {
        Teller {
            words,
            now: at("2026-12-01T12:00:00Z"),
            zone: chrono_tz::UTC,
            clock24: true,
            choices: Choices::USUAL,
            money: Default::default(),
        }
    }

    fn window(used: f64, resets: &str) -> UsageWindow {
        UsageWindow::new("week", Kind::Weekly, used, 604_800, Some(at(resets)))
    }

    fn alert(kind: AlertKind) -> UsageAlert {
        UsageAlert {
            account: AccountKey::primary(ProviderId::Codex),
            kind,
            window: Some(window(0.92, "2026-12-01T14:05:00Z")),
        }
    }

    #[test]
    fn a_limit_is_said_as_it_stands() {
        let words = Words::new("en");
        let said = |kind| teller(&words).alert(&alert(kind), "Codex");
        let near = said(AlertKind::Approaching { percent: 90 });
        assert_eq!(near.title, "Codex · Weekly limit");
        assert_eq!(near.text, "92% used. Resets 14:05");
        assert_eq!(
            said(AlertKind::Spent).text,
            "This limit is spent. Resets 14:05"
        );
        assert_eq!(said(AlertKind::Reset).text, "This limit has reset.");
        let silent = said(AlertKind::Unreadable(Some(Unavailability::Unreachable)));
        assert_eq!(silent.title, "Codex · Can't be read");
        assert_eq!(silent.text, "The service didn't respond.");
        let low = said(AlertKind::LowBalance {
            remaining: CreditAmount {
                amount: 4.5,
                currency: "CNY".into(),
            },
        });
        assert_eq!(
            (low.title.as_str(), low.text.as_str()),
            ("Codex · Balance", "¥4.50 left.")
        );

        let words = Words::new("zh-CN");
        assert_eq!(
            teller(&words).alert(&alert(AlertKind::Spent), "Codex").text,
            "这条限额已经用尽。14:05 重置"
        );
    }

    #[test]
    fn a_reminder_says_the_time_that_is_left() {
        let words = Words::new("en");
        let account = AccountKey::primary(ProviderId::Codex);
        let due = |subject, until: &str| ResetReminder {
            deadline: ResetDeadline {
                account: account.clone(),
                subject,
                at: at(until),
            },
            stage: 3_600,
        };
        let credit = |id: &str| ResetSubject::CreditExpiry { id: id.into() };
        let weekly = window(0.65, "2026-12-01T12:59:30Z");
        let notices = teller(&words).reminders(
            &[
                due(ResetSubject::WeeklyReset(weekly), "2026-12-01T12:59:30Z"),
                due(credit("a"), "2026-12-02T11:50:00Z"),
                due(credit("b"), "2026-12-01T12:20:00Z"),
            ],
            |_| "Work".into(),
        );
        assert_eq!(notices.len(), 2);
        assert_eq!(notices[0].text, "35% left. Resets in 1 hr, at 12:59.");
        assert_eq!(notices[1].title, "Work · Limit reset credits");
        assert_eq!(
            notices[1].text,
            "2 are about to expire, the first in 20 min, at 12:20."
        );
        let one = teller(&words).reminders(&[due(credit("a"), "2026-12-02T11:50:00Z")], |_| {
            "Work".into()
        });
        assert_eq!(one[0].text, "One expires in 1 day, at Dec 2, 11:50.");
    }

    #[test]
    fn an_outage_is_the_company_s_word() {
        let down = |name: &str, state| Component::new(name, name, state);
        let change = Change {
            worse: vec![
                down("CLI", ServiceState::PartialOutage),
                down("Codex API", ServiceState::Degraded),
            ],
            recovered: vec![down("Web", ServiceState::Operational)],
        };
        let words = Words::new("en");
        assert_eq!(
            teller(&words).outage("Codex", "OpenAI", &change).text,
            "OpenAI reports CLI (Partial outage) and Codex API (Degraded performance). Back to normal: Web."
        );
        let words = Words::new("zh-CN");
        assert_eq!(
            teller(&words).outage("Codex", "OpenAI", &change).text,
            "OpenAI 公布：CLI（部分中断）和Codex API（性能下降）。已恢复正常：Web。"
        );
    }

    #[test]
    fn every_notice_is_written_in_every_language() {
        for language in crate::words::LANGUAGES {
            let words = Words::new(language);
            for key in [
                "This is a test notification. Pulse's notifications look like this.",
                "Can't be read",
                "Balance",
                "The last few checks didn't get through, so the panel is showing older figures.",
                "%@ left.",
                "%@ used.",
                "This limit is spent.",
                "This limit has reset.",
                "Resets %@",
                "%@ min",
                "%@ hr",
                "1 day",
                "%@ left. Resets in %@, at %@.",
                "One expires in %@, at %@.",
                "%@ are about to expire, the first in %@, at %@.",
                "Limit reset credits",
                "Operational",
                "Degraded performance",
                "Partial outage",
                "Full outage",
                "Under maintenance",
                "Unrecognised status",
                "%@ (%@)",
                "Service status",
                "%@ reports %@.",
                "Back to normal: %@.",
                "Pulse %@ is available",
            ] {
                assert!(words.has(key), "{language}: {key}");
            }
        }
    }
}
