//! The animated year in review: its place on the settings pages and in the
//! menu while it is offered, and the year its window is given to play. Swift's
//! `YearRecapWindowController`; the figures are `recap/year_story.rs`.
use super::{Command, Core, lock};
use crate::recap::{
    self,
    data::Recap,
    deck,
    year_story::{self, YearStory},
};
use crate::view::YearOffer;
use pulse_engine::{
    prices::CustomModelPrices, recap_notice::RecapPeriod, usage_ledger::LedgerCalendar,
};
use pulse_native::settings::Settings;
use serde::Serialize;
use std::sync::{Arc, Mutex};

/// The longest line to oneself that is kept.
const LONGEST_LINE: usize = 200;

/// Of which read, and the story made of it.
type Brought = Arc<Mutex<Option<(u64, Option<YearStory>)>>>;

#[derive(Default)]
pub struct Show {
    /// The year the open window is for.
    year: Option<i32>,
    raised: u32,
    told: String,
    /// The window has its year, and needs the records no longer.
    played: bool,
    building: Option<u64>,
    brought: Brought,
    /// The last try found no work in the year.
    empty: Option<u64>,
}

/// What its window shows until it has the year, and then the year.
pub(super) const STOPPED: &str = "The page stopped working. Close this window and open it again.";

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YearView {
    /// Goes up each time the window is asked for.
    pub raised: u32,
    pub title: String,
    /// "needsReading", "loading", "failed", "empty", "ready" or "playing".
    pub state: &'static str,
    pub heading: String,
    pub detail: String,
    pub button: String,
    pub progress: Option<f64>,
    pub step: String,
    /// Said when this PC has no WebView2.
    pub missing: String,
    /// Said when the page has crashed.
    pub stopped: String,
    pub language: &'static str,
    /// The line to oneself that was kept for this year.
    pub kept: Option<String>,
    /// In the one line that says "ready".
    pub story: Option<YearStory>,
}

/// Its name comes first, so that the window can tell it from the picture.
#[derive(Serialize)]
struct Message<'a> {
    year: &'a YearView,
}

/// What a window made from the records shows until it has them.
pub(super) struct Waiting {
    pub state: &'static str,
    pub heading: String,
    pub detail: String,
    pub button: String,
    pub progress: Option<f64>,
    pub step: String,
}

impl Waiting {
    pub fn saying(state: &'static str, heading: String, detail: String) -> Self {
        Self {
            state,
            heading,
            detail,
            button: String::new(),
            progress: None,
            step: String::new(),
        }
    }
}

impl Core {
    /// None once the records are read.
    pub(super) fn waits_for_records(&self, settings: &Settings) -> Option<Waiting> {
        let say = |key: &str| self.words.say(key);
        if !super::spend::is_on(settings) {
            // Token spend's own switch is what lets the records be read.
            return Some(Waiting {
                button: say("Turn on and continue"),
                ..Waiting::saying(
                    "needsReading",
                    say("The recap needs Token spend"),
                    say(
                        "Pulse makes this from the usage records your AI tools keep on this PC. Reading them can be turned off again under Token spend.",
                    ),
                )
            });
        }
        if self.spend.read().is_some() {
            return None;
        }
        if self.spend.has_failed() {
            return Some(Waiting {
                button: say("Retry"),
                ..Waiting::saying(
                    "failed",
                    say("The records could not be read."),
                    String::new(),
                )
            });
        }
        let step = self.spend.step();
        Some(Waiting {
            progress: step.map(|step| step.index as f64 / step.total.max(1) as f64),
            step: step.map_or_else(String::new, |step| {
                format!("{}/{}", step.index + 1, step.total)
            }),
            ..Waiting::saying(
                "loading",
                step.map_or_else(
                    || say("Reading…"),
                    |step| self.words.fill("Reading %@…", &[step.agent.name()]),
                ),
                say("The first read of a long history can take a minute or two."),
            )
        })
    }

    /// The button of a recap that waits for the switches of Token spend. Both
    /// of them: with either off, no record is read.
    pub(super) fn turn_on_reading(&mut self) {
        self.save_failed = !self.backend.choose(&|settings| {
            settings.token_spend.on = true;
            settings.hides_local_usage = false;
        });
    }

    /// The year that can be played today.
    fn offered_year(&self) -> Option<i32> {
        let today = self.recap_today();
        year_story::offered(today).or_else(|| self.backend.offers_a_year(today))
    }

    pub(super) fn year_offer(&self, settings: &Settings) -> Option<YearOffer> {
        let year = self.offered_year()?;
        let say = |key: &str| self.words.say(key);
        Some(YearOffer {
            title: self.year_title(year),
            text: say("See what you and AI did this past year. Open until January 30."),
            play: say("Play"),
            close: say("Close"),
            banner: settings.recap.year_banner_closed != Some(year),
        })
    }

    fn year_title(&self, year: i32) -> String {
        self.words.fill("%@ Year in Review", &[&year.to_string()])
    }

    /// A command about the year in review. `None` once obeyed.
    pub(super) fn obey_about_the_year(&mut self, command: Command) -> Option<Command> {
        let Command::YearRecap { id, value } = command else {
            return Some(command);
        };
        match id.as_str() {
            "open" => {
                let year = self.offered_year()?;
                let show = &mut self.year;
                if show.year != Some(year) {
                    *show = Show {
                        raised: show.raised,
                        ..Show::default()
                    };
                }
                show.year = Some(year);
                show.raised += 1;
                show.told.clear();
            }
            "close" => {
                self.year = Show {
                    raised: self.year.raised,
                    ..Show::default()
                };
                self.spend.awaited = false;
            }
            "dismiss" => {
                if let Some(year) = self.offered_year() {
                    self.keep_choice(&|recap| recap.year_banner_closed = Some(year));
                }
            }
            "keep" => {
                let line: String = value.trim().chars().take(LONGEST_LINE).collect();
                if let Some(year) = self.year.year.filter(|_| !line.is_empty()) {
                    self.keep_choice(&|recap| {
                        recap.year_lines.insert(year.to_string(), line.clone());
                    });
                }
            }
            "turnOn" => self.turn_on_reading(),
            "retry" => self.spend.read_again(),
            _ => {}
        }
        None
    }

    fn keep_choice(&mut self, change: &dyn Fn(&mut pulse_native::settings::RecapChoices)) {
        self.save_failed = !self.backend.choose(&|settings| change(&mut settings.recap));
    }

    /// What the window is to be told, once it has changed.
    pub(super) fn turn_year(&mut self) -> Option<String> {
        let year = self.year.year?;
        let view = self.year_view(year);
        let text = serde_json::to_string(&Message { year: &view }).ok()?;
        if view.state == "ready" {
            // From here on the line that would be told is another one.
            self.year.played = true;
            self.year.told = serde_json::to_string(&Message {
                year: &self.year_view(year),
            })
            .ok()?;
            self.spend.awaited = false;
            return Some(text);
        }
        if text == self.year.told {
            return None;
        }
        self.year.told.clone_from(&text);
        Some(text)
    }

    fn year_view(&mut self, year: i32) -> YearView {
        let settings = self.backend.settings();
        let mut view = YearView {
            raised: self.year.raised,
            title: self.year_title(year),
            language: self.words.language,
            missing: self
                .words
                .say("Microsoft Edge WebView2 Runtime isn't installed on this PC."),
            stopped: self.words.say(STOPPED),
            ..YearView::default()
        };
        if self.year.played {
            view.state = "playing";
            return view;
        }
        self.spend.awaited = super::spend::is_on(&settings);
        let waiting = self.waits_for_records(&settings).unwrap_or_else(|| {
            let serial = self.spend.serial();
            if let Some(story) = self.build_year(year, &settings) {
                view.kept = settings.recap.year_lines.get(&year.to_string()).cloned();
                view.story = Some(story);
                return Waiting::saying("ready", String::new(), String::new());
            }
            if self.year.empty == Some(serial) {
                let period = recap::period_title(self.words.language, RecapPeriod::Year(year));
                return Waiting::saying(
                    "empty",
                    self.words.fill("No records for %@", &[&period]),
                    self.words
                        .say("Nothing in this PC's usage records falls in this period."),
                );
            }
            Waiting::saying("loading", self.words.say("Reading…"), String::new())
        });
        view.state = waiting.state;
        view.heading = waiting.heading;
        view.detail = waiting.detail;
        view.button = waiting.button;
        view.progress = waiting.progress;
        view.step = waiting.step;
        view
    }

    /// Takes the story that was made, or has it made. Projects keep their
    /// names there: the switch that hides them is for the cards.
    fn build_year(&mut self, year: i32, settings: &Settings) -> Option<YearStory> {
        let serial = self.spend.serial();
        if let Some((built, story)) = lock(&self.year.brought).take() {
            if self.year.building == Some(built) {
                self.year.building = None;
            }
            if story.is_some() {
                return story;
            }
            self.year.empty = Some(built);
        }
        if self.year.empty == Some(serial) || self.year.building == Some(serial) {
            return None;
        }
        let read = self.spend.read()?;
        self.year.building = Some(serial);
        let ledgers = read.scanned.ledgers.clone();
        let prices =
            CustomModelPrices::load(self.backend.storage().as_ref()).applying(&read.published);
        let (brought, done) = (self.year.brought.clone(), self.done.clone());
        let (now, calendar) = (self.clock.now(), LedgerCalendar::in_zone(self.clock.zone()));
        let (price, language) = (settings.recap.price, self.words.language);
        tokio::task::spawn_blocking(move || {
            let story = Recap::build(RecapPeriod::Year(year), &ledgers, &prices, now, calendar)
                .and_then(|recap| {
                    let paid = deck::payback(&recap, price).map(|payback| payback.paid());
                    YearStory::build(&recap, &ledgers, paid, language, now, calendar)
                });
            *lock(&brought) = Some((serial, story));
            done.notify_one();
        });
        None
    }
}

#[cfg(test)]
#[path = "year_recap_tests.rs"]
mod tests;
