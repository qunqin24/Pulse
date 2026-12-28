//! One ring per model group, for the one provider with more than one budget,
//! and Qoder's three parts: the rows of an account's page that change what its
//! rings show (`RailSlot` and `AccountPanelGroup` on the Mac).
use super::Core;
use crate::{
    options::{Kind, OptionView},
    words::Words,
};
use pulse_model::{AccountKey, ProviderId, ProviderUsage};
use pulse_native::settings::{Account, Settings};
use serde_json::Value;

pub const SPLIT: &str = "split";
/// Followed by the group's name.
pub const GROUP: &str = "ringFor:";
pub const PARTS: &str = "showsParts";
/// The total, which a pin from before the parts existed points at.
const QODER_TOTAL: &str = "qoder.credits";

/// How many rings a split account can have. Fixed, so that a reading with one
/// group more stays one ring and hides no limit.
const MOST: usize = 3;

pub fn splits(provider: ProviderId) -> bool {
    provider == ProviderId::Antigravity
}

/// The groups a reading carries, in the provider's order. None when any limit
/// belongs to no group, which would leave it without a ring.
pub fn groups(usage: &ProviderUsage) -> Vec<String> {
    if usage.windows.iter().any(|window| window.scope.is_none()) {
        return Vec::new();
    }
    let mut groups = Vec::new();
    for scope in usage
        .windows
        .iter()
        .filter_map(|window| window.scope.as_ref())
    {
        if !groups.contains(scope) {
            groups.push(scope.clone());
        }
    }
    groups
}

/// The groups that have a ring of their own, or none where the account keeps
/// one ring: not split, fewer than two groups, more than there is room for, or
/// a choice that matches nothing the reading carries.
pub fn rings(usage: &ProviderUsage, entry: Option<&Account>) -> Vec<String> {
    let Some(entry) = entry.filter(|entry| entry.split && splits(usage.account.provider)) else {
        return Vec::new();
    };
    let groups = groups(usage);
    if !(2..=MOST).contains(&groups.len()) {
        return Vec::new();
    }
    match &entry.shown_groups {
        Some(shown) => groups.into_iter().filter(|g| shown.contains(g)).collect(),
        None => groups,
    }
}

/// The same reading with one group's limits, so that every figure drawn from it
/// is about that group.
pub fn only(usage: &ProviderUsage, group: &str) -> ProviderUsage {
    let mut usage = usage.clone();
    usage
        .windows
        .retain(|window| window.scope.as_deref() == Some(group));
    usage
}

fn shows(entry: &Account, group: &str) -> bool {
    entry
        .shown_groups
        .as_ref()
        .is_none_or(|shown| shown.iter().any(|known| known == group))
}

/// Switches a group's ring. The last one shown stays: with no ring the account
/// would be gone from the rail.
pub fn choose(entry: &mut Account, known: &[String], group: &str, on: bool) {
    let mut chosen = entry.shown_groups.clone().unwrap_or_else(|| known.to_vec());
    chosen.retain(|name| name != group);
    if on {
        chosen.push(group.to_owned());
    } else if !chosen.iter().any(|name| known.contains(name)) {
        return;
    }
    // Every known group shown is the same as no choice, and saved so.
    let every = known.iter().all(|group| chosen.contains(group));
    entry.shown_groups = (!every).then_some(chosen);
}

fn shows_parts(entry: Option<&Account>) -> bool {
    entry.is_some_and(|entry| entry.options.get(PARTS).and_then(Value::as_bool) == Some(true))
}

pub fn rows(
    words: &Words,
    account: &AccountKey,
    entry: Option<&Account>,
    usage: Option<&ProviderUsage>,
) -> Vec<OptionView> {
    let row = |id: String, icon: &str, name: String, note: &str, on: bool| OptionView {
        id,
        account: Some(account.id()),
        kind: Kind::Switch,
        icon: format!("line-{icon}"),
        name,
        note: Some(words.say(note)),
        value: if on { "on" } else { "off" }.into(),
        choices: Vec::new(),
        enabled: true,
    };
    let mut rows = Vec::new();
    if splits(account.provider) {
        let split = entry.is_some_and(|entry| entry.split);
        rows.push(row(
            SPLIT.into(),
            "split-view",
            words.say("A ring for each model group"),
            "One ring per model group.",
            split,
        ));
        if let Some(entry) = entry.filter(|_| split) {
            let known = usage.map(groups).unwrap_or_default();
            let shown = known.iter().filter(|group| shows(entry, group)).count();
            rows.extend(known.iter().map(|group| {
                let on = shows(entry, group);
                OptionView {
                    enabled: !on || shown > 1,
                    ..row(
                        format!("{GROUP}{group}"),
                        "loader",
                        words.fill("Ring for %@", &[group]),
                        if on {
                            "Shown on the panel."
                        } else {
                            "Not shown on the panel."
                        },
                        on,
                    )
                }
            }));
        }
    }
    if account.provider == ProviderId::Qoder && account.is_primary() {
        rows.push(row(
            PARTS.into(),
            "chart-donut",
            words.say("Show each part of the credits"),
            "Plan credits, a top-up pack and dedicated credits are spent separately. The total can look ample while one of them is nearly gone.",
            shows_parts(entry),
        ));
    }
    rows
}

/// Whether any account keeps more than its one ring.
pub fn any(settings: &Settings, readings: &[(ProviderUsage, Option<String>)]) -> bool {
    readings
        .iter()
        .any(|(usage, _)| !rings(usage, settings.account(&usage.account)).is_empty())
}

impl Core {
    /// Makes the change of one of these rows. None for another row.
    pub(super) fn set_rings(
        &mut self,
        account: &AccountKey,
        id: &str,
        value: &str,
    ) -> Option<bool> {
        let on = value == "on";
        let backend = self.backend.clone();
        if id == SPLIT {
            return Some(backend.change(account, &|entry| entry.split = on));
        }
        if let Some(group) = id.strip_prefix(GROUP) {
            let known = groups(&self.reading(account));
            return Some(backend.change(account, &|entry| choose(entry, &known, group, on)));
        }
        if id != PARTS || account.provider != ProviderId::Qoder {
            return None;
        }
        // Turning the parts on frees a ring pinned to the total, which would
        // otherwise hold it away from the part closest to spent.
        let done = backend.change(account, &|entry| {
            entry.options.insert(PARTS.into(), on.into());
            if on && entry.pinned_window.as_deref() == Some(QODER_TOTAL) {
                entry.pinned_window = None;
            }
        });
        if done {
            let pin = backend
                .settings()
                .account(account)
                .and_then(|entry| entry.pinned_window.clone());
            self.store.set_pinned_window(account, pin.as_deref());
            self.forget_answer(account);
            self.store.reset_reading(account);
        }
        Some(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::{Instant, Kind as Span, State, UsageWindow};
    use serde_json::Value;

    fn reading(scopes: &[Option<&str>]) -> ProviderUsage {
        let at: Instant = "2026-12-28T12:00:00Z".parse().unwrap();
        let account = AccountKey::primary(ProviderId::Antigravity);
        let mut usage = ProviderUsage::new(account, State::Live, Some(at));
        usage.windows = scopes
            .iter()
            .enumerate()
            .map(|(at, scope)| {
                let mut window = UsageWindow::new(format!("w{at}"), Span::Weekly, 0.5, 60, None);
                window.scope = scope.map(str::to_owned);
                window
            })
            .collect();
        usage
    }

    fn split(shown: Option<&[&str]>) -> Account {
        Account {
            split: true,
            shown_groups: shown.map(|names| names.iter().map(|n| (*n).to_owned()).collect()),
            ..Account::default()
        }
    }

    #[test]
    fn a_ring_for_each_group_up_to_three_and_one_where_a_limit_has_none() {
        let two = reading(&[Some("Gemini"), Some("Claude and GPT"), Some("Gemini")]);
        assert_eq!(
            rings(&two, Some(&split(None))),
            ["Gemini", "Claude and GPT"]
        );
        assert!(rings(&two, Some(&Account::default())).is_empty());
        assert!(rings(&reading(&[Some("Gemini")]), Some(&split(None))).is_empty());
        let mixed = reading(&[Some("Gemini"), None]);
        assert!(rings(&mixed, Some(&split(None))).is_empty());
        let four = reading(&[Some("a"), Some("b"), Some("c"), Some("d")]);
        assert!(rings(&four, Some(&split(None))).is_empty());
        assert_eq!(only(&two, "Gemini").windows.len(), 2);
    }

    /// Up to the rail and back through the rows of the account's page.
    #[test]
    fn a_split_account_has_a_ring_and_a_card_for_each_group() {
        use crate::{Command, Options, backend::Backend, demo::Demo, service::Service};
        use std::{
            sync::{Arc, mpsc::channel},
            time::{Duration, Instant},
        };

        let (send, told) = channel::<String>();
        let service = Service::over(
            || Some(Arc::new(Demo::new()) as Arc<dyn Backend>),
            Options {
                culture: "en-US".into(),
                clock24: true,
                first_weekday: None,
                demo: true,
            },
            move |text: &str| {
                let _ = send.send(text.to_owned());
            },
        );
        let Some(service) = service else {
            panic!("the service did not start");
        };
        let until = |wanted: &dyn Fn(&Value) -> bool| {
            let end = Instant::now() + Duration::from_secs(30);
            loop {
                let wait = end.saturating_duration_since(Instant::now());
                let text = told.recv_timeout(wait).expect("the picture");
                let picture: Value = serde_json::from_str(&text).unwrap();
                if wanted(&picture) {
                    return picture;
                }
            }
        };
        service.send(Command::Enable {
            id: "antigravity".into(),
            on: true,
        });
        let set = |id: &str, value: &str| {
            service.send(Command::Set {
                id: id.into(),
                account: Some("antigravity".into()),
                value: value.into(),
            });
        };
        set("split", "on");
        set("robot", "on");
        let rings = |picture: &Value| -> Vec<Value> {
            picture["rings"].as_array().cloned().unwrap_or_default()
        };
        let of_it = |picture: &Value| -> Vec<Value> {
            rings(picture)
                .into_iter()
                .filter(|ring| ring["owner"] == "antigravity")
                .collect()
        };
        let picture = until(&|picture| {
            let split = of_it(picture);
            split.len() == 3 && split.iter().all(|ring| ring["robot"] == true)
        });
        let split = of_it(&picture);
        assert_eq!(split[0]["id"], "antigravity@Gemini");
        assert_eq!(split[1]["name"], "Antigravity · Claude and GPT");
        assert_eq!(split[1]["limits"].as_array().unwrap().len(), 1);
        assert_ne!(split[0]["figure"], split[1]["figure"]);
        // The list of accounts stays one to an account.
        let listed = picture["accounts"].as_array().unwrap();
        assert_eq!(
            listed.iter().filter(|a| a["id"] == "antigravity").count(),
            1
        );

        set("ringFor:Gemini", "off");
        set("ringFor:Claude and GPT", "off");
        set("ringFor:Gemini 4 Argon", "off");
        let picture = until(&|picture| of_it(picture).len() == 1);
        assert_eq!(of_it(&picture)[0]["id"], "antigravity@Gemini 4 Argon");

        set("split", "off");
        until(&|picture| picture["rings"].is_null() && picture["accounts"].is_array());
    }

    #[test]
    fn the_parts_are_asked_for_and_free_a_ring_pinned_to_the_total() {
        use crate::{Command, Options, backend::Backend, demo::Demo, service::Service};
        use std::{
            sync::{Arc, mpsc::channel},
            time::{Duration, Instant},
        };

        let (send, told) = channel::<String>();
        let demo = Arc::new(Demo::new());
        let qoder = AccountKey::primary(ProviderId::Qoder);
        demo.change(&qoder, &|entry| {
            entry.enabled = true;
            entry.pinned_window = Some(QODER_TOTAL.into());
        });
        let kept = demo.clone();
        let service = Service::over(
            move || Some(kept.clone() as Arc<dyn Backend>),
            Options {
                culture: "en-US".into(),
                clock24: true,
                first_weekday: None,
                demo: true,
            },
            move |text: &str| {
                let _ = send.send(text.to_owned());
            },
        );
        let Some(service) = service else {
            panic!("the service did not start");
        };
        service.send(Command::Set {
            id: PARTS.into(),
            account: Some("qoder".into()),
            value: "on".into(),
        });
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            let wait = end.saturating_duration_since(Instant::now());
            told.recv_timeout(wait).expect("the picture");
            let settings = demo.settings();
            let entry = settings.account(&qoder);
            if shows_parts(entry) {
                assert_eq!(entry.and_then(|entry| entry.pinned_window.as_deref()), None);
                break;
            }
        }
    }

    #[test]
    fn the_last_group_shown_stays() {
        let known = ["a".to_owned(), "b".to_owned()];
        let mut entry = split(None);
        choose(&mut entry, &known, "a", false);
        assert_eq!(entry.shown_groups.as_deref(), Some(&["b".to_owned()][..]));
        choose(&mut entry, &known, "b", false);
        assert_eq!(entry.shown_groups.as_deref(), Some(&["b".to_owned()][..]));
        choose(&mut entry, &known, "a", true);
        assert_eq!(entry.shown_groups, None);
        // A choice from before the groups were renamed keeps one ring.
        let two = reading(&[Some("a"), Some("b")]);
        assert!(rings(&two, Some(&split(Some(&["old"])))).is_empty());
    }
}
