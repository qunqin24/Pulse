//! The robot in a ring: its rows on an account's page, and what `pulse-robot`
//! is told about each (`UsageRingView` and `AccountPanelGroup` on the Mac).
use super::Core;
use crate::{
    options::{ChoiceView, Kind, OptionView},
    ring_colour,
    view::{AccountView, Tone},
    words::Words,
};
use pulse_engine::reset_watch::ResetWatch;
use pulse_model::{AccountKey, Instant, ProviderId, ProviderUsage};
use pulse_native::settings::Account;
use pulse_providers::registry;
use pulse_robot::{Facts, Sink, Stage, cast, rules};

pub(super) struct Robots {
    stage: Stage,
    resets: ResetWatch,
}

impl Robots {
    pub fn new(sink: Sink) -> Self {
        Self {
            stage: Stage::new(sink),
            resets: ResetWatch::new(),
        }
    }

    pub fn observe(&mut self, reading: &ProviderUsage, now: Instant) {
        self.resets.observe(reading, now);
    }

    pub fn forget(&mut self, account: &AccountKey) {
        self.resets.forget(account);
    }

    pub fn view(&mut self, ids: Vec<String>, still: bool, scale: f64) {
        self.stage.view(ids, still, scale);
    }
}

fn brand(provider: ProviderId) -> Option<u32> {
    registry::lookup(provider).and_then(|provider| provider.meta().brand_colour)
}

impl Core {
    /// Tells the stage what each robot shows, from the picture just made.
    pub(super) fn turn_robots(&mut self, accounts: &[AccountView]) {
        let settings = self.backend.settings();
        let now = self.clock.now();
        let facts: Vec<Facts> = accounts
            .iter()
            .filter(|account| account.robot)
            .filter_map(|account| {
                let owner = account.owner.as_ref().unwrap_or(&account.id);
                let key: AccountKey = owner.parse().ok()?;
                let entry = settings.account(&key);
                Some(Facts {
                    id: account.id.clone(),
                    brand: brand(key.provider),
                    colour: entry.and_then(|entry| entry.robot_colour.clone()),
                    figure: entry.and_then(|entry| entry.robot_figure.clone()),
                    has_reading: account.message.is_none(),
                    spent: account
                        .ring
                        .as_ref()
                        .is_some_and(|ring| ring.tone == Tone::Spent),
                    working: account.working,
                    refreshing: account.refreshing,
                    activity: !settings.look.still_rings,
                    just_reset: self.robots.resets.just_reset_default(&key, now),
                    just_finished: self.activity.just_finished(key.provider, now),
                    second_ring: account.second.is_some(),
                    dark: !settings.look.light,
                    fluffy: entry.is_some_and(|entry| entry.robot_fluffy),
                })
            })
            .collect();
        self.robots.stage.cast(cast(&facts));
    }
}

fn chosen(entry: &Account) -> Option<String> {
    entry.robot_colour.as_deref().and_then(ring_colour::read)
}

/// Makes the change of one of the five rows. False when it says nothing known.
pub(super) fn put(entry: &mut Account, provider: ProviderId, id: &str, value: &str) -> bool {
    match (id, value) {
        ("robot", "on") => entry.robot = true,
        ("robot", "off") => entry.robot = false,
        ("robotColour", "automatic") => entry.robot_colour = None,
        // Starts from the colour the robot has on its own.
        ("robotColour", "custom") => {
            entry.robot_colour = chosen(entry).or_else(|| {
                let inks = rules::inks(&[brand(provider).map(rules::Ink::rgb)]);
                inks.first().map(|ink| ink.hex().to_ascii_uppercase())
            });
        }
        ("robotInk", value) => match ring_colour::read(value) {
            Some(colour) => entry.robot_colour = Some(colour),
            None => return false,
        },
        ("robotFigure", "") => entry.robot_figure = None,
        ("robotFigure", value) => match rules::offered(value) {
            Some(figure) => entry.robot_figure = Some(figure.into()),
            None => return false,
        },
        ("robotMaterial", "flat") => entry.robot_fluffy = false,
        ("robotMaterial", "fluffy") => entry.robot_fluffy = true,
        _ => return false,
    }
    true
}

/// "Robot in the ring", and once it is on, its colour, figure and material.
pub(super) fn rows(
    words: &Words,
    account: &AccountKey,
    entry: Option<&Account>,
) -> Vec<OptionView> {
    let row = |id: &str, kind, icon: &str, name: &str, note: String, value: String| OptionView {
        id: id.into(),
        account: Some(account.id()),
        kind,
        icon: format!("line-{icon}"),
        name: words.say(name),
        note: Some(note),
        value,
        choices: Vec::new(),
        enabled: true,
    };
    let choice = |id: &str, name: String| ChoiceView {
        id: id.into(),
        name,
    };
    let on = entry.is_some_and(|entry| entry.robot);
    let mut shown = vec![row(
        "robot",
        Kind::Switch,
        "bot",
        "Robot in the ring",
        words.say(
            "Replaces the provider's mark and shows what this account is doing. The figures are Open Bot Avatar by Dominik Scholz.",
        ),
        if on { "on" } else { "off" }.into(),
    )];
    let Some(entry) = entry.filter(|_| on) else {
        return shown;
    };
    let colour = chosen(entry);
    let note = if colour.is_none() {
        "The provider's own colour. Where it has none, one that differs from neighbouring robots."
    } else {
        "A colour of your own. The ring keeps its colour."
    };
    shown.push(OptionView {
        choices: vec![
            choice("automatic", words.say("Automatic")),
            choice("custom", words.say("Custom")),
        ],
        ..row(
            "robotColour",
            Kind::Choice,
            "palette",
            "Robot colour",
            words.say(note),
            if colour.is_none() {
                "automatic"
            } else {
                "custom"
            }
            .into(),
        )
    });
    if let Some(colour) = colour {
        shown.push(OptionView {
            choices: ring_colour::SUGGESTIONS
                .iter()
                .map(|colour| choice(colour, (*colour).into()))
                .collect(),
            ..row(
                "robotInk",
                Kind::Colour,
                "pipette",
                "Colour",
                colour.clone(),
                colour,
            )
        });
    }
    let figure = entry.robot_figure.as_deref().and_then(rules::offered);
    let note = if figure.is_none() {
        "Chosen so that neighbouring robots differ."
    } else {
        "Every figure shows the same states."
    };
    let mut choices = vec![choice("", words.say("Automatic"))];
    choices.extend(rules::AUTOMATIC.iter().map(|id| {
        let title = rules::TITLES
            .iter()
            .find(|(known, _)| known == id)
            .map_or(*id, |(_, title)| *title);
        choice(id, words.say(title))
    }));
    shown.push(OptionView {
        choices,
        ..row(
            "robotFigure",
            Kind::Choice,
            "smile",
            "Robot figure",
            words.say(note),
            figure.unwrap_or_default().into(),
        )
    });
    shown.push(OptionView {
        choices: vec![
            choice("flat", words.say("Flat")),
            choice("fluffy", words.say("Fluffy")),
        ],
        note: None,
        ..row(
            "robotMaterial",
            Kind::Choice,
            "grid",
            "Material",
            String::new(),
            if entry.robot_fluffy { "fluffy" } else { "flat" }.into(),
        )
    });
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_follow_the_switch_and_the_colour() {
        let key = AccountKey::primary(ProviderId::Codex);
        let words = Words::keys();
        let mut entry = Account::default();
        assert_eq!(rows(&words, &key, Some(&entry)).len(), 1);
        assert!(put(&mut entry, key.provider, "robot", "on"));
        assert_eq!(rows(&words, &key, Some(&entry)).len(), 4);
        assert!(put(&mut entry, key.provider, "robotColour", "custom"));
        assert_eq!(rows(&words, &key, Some(&entry)).len(), 5);
        assert!(ring_colour::read(entry.robot_colour.as_deref().unwrap_or_default()).is_some());
        // Claude's own colour is where its custom one starts.
        let mut claude = Account::default();
        assert!(put(
            &mut claude,
            ProviderId::ClaudeCode,
            "robotColour",
            "custom"
        ));
        assert_eq!(claude.robot_colour.as_deref(), Some("#D97757"));
        assert!(put(&mut entry, key.provider, "robotColour", "automatic"));
        assert_eq!(entry.robot_colour, None);
        assert!(put(&mut entry, key.provider, "robotFigure", "cat"));
        assert!(!put(&mut entry, key.provider, "robotFigure", "unicorn"));
        assert!(!put(&mut entry, key.provider, "robotInk", "red"));
        assert_eq!(entry.robot_figure.as_deref(), Some("cat"));
        assert!(put(&mut entry, key.provider, "robotMaterial", "fluffy"));
        assert!(entry.robot_fluffy);
        assert!(!put(&mut entry, key.provider, "robotMaterial", "wool"));
    }

    #[test]
    fn switching_a_robot_on_brings_its_frames() {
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
        service.send(Command::Set {
            id: "robot".into(),
            account: Some("codex".into()),
            value: "on".into(),
        });
        service.send(Command::Robots {
            ids: vec!["codex".into()],
            still: false,
            scale: Some(2.0),
        });
        let until = Instant::now() + Duration::from_secs(30);
        let mut pictured = false;
        let mut framed = false;
        while !(pictured && framed) {
            let wait = until.saturating_duration_since(Instant::now());
            let text = told.recv_timeout(wait).unwrap_or_default();
            assert!(!text.is_empty(), "picture {pictured}, frame {framed}");
            pictured |= text.contains("\"robot\":true");
            framed |= text.starts_with("{\"robot\":{\"id\":\"codex\"");
        }
    }

    #[test]
    fn every_word_is_there_in_every_language() {
        for language in crate::words::LANGUAGES {
            let words = Words::new(language);
            let mut keys = vec![
                "Robot in the ring",
                "Replaces the provider's mark and shows what this account is doing. The figures are Open Bot Avatar by Dominik Scholz.",
                "Robot colour",
                "The provider's own colour. Where it has none, one that differs from neighbouring robots.",
                "A colour of your own. The ring keeps its colour.",
                "Robot figure",
                "Material",
                "Flat",
                "Fluffy",
                "Chosen so that neighbouring robots differ.",
                "Every figure shows the same states.",
                "Automatic",
                "Custom",
                "Colour",
            ];
            keys.extend(rules::TITLES.map(|(_, title)| title));
            for key in keys {
                assert!(words.has(key), "{language}: {key}");
            }
        }
    }
}
