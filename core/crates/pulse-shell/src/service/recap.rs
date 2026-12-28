//! The recap window: built from the records Token spend reads, and told only
//! while it is open. Swift's `RecapWindowModel`.
use super::{Command, Core, lock};
use crate::notices;
use crate::recap::{
    self, Price, RecapView,
    data::{self, Kind, Recap},
    periods,
};
use chrono::{Offset, TimeZone};
use pulse_engine::{
    prices::CustomModelPrices,
    recap_notice::{RecapNoticeRule, RecapPeriod},
    usage_ledger::LedgerCalendar,
};
use pulse_native::settings::Settings;
use serde::Serialize;
use std::sync::{Arc, Mutex};

/// Of which read, which period, on which day.
type Key = (u64, RecapPeriod, chrono::NaiveDate);
/// What was built, until the loop takes it.
type Brought = Arc<Mutex<Option<(Key, Option<Arc<Recap>>)>>>;

#[derive(Default)]
pub struct Desk {
    open: bool,
    /// Counts the times it was asked for, so that the window program knows
    /// an old line from a new wish.
    raised: u32,
    /// None for the one the window opens on.
    period: Option<RecapPeriod>,
    kind: Option<Kind>,
    told: String,
    built: Option<(Key, Arc<Recap>)>,
    building: Option<Key>,
    brought: Brought,
}

/// Its name comes first, so that the window can tell it from the picture.
#[derive(Serialize)]
struct Message<'a> {
    recap: &'a RecapView,
}

impl Core {
    /// A command of the recap window. `None` once obeyed.
    pub(super) fn obey_about_recap(&mut self, command: Command) -> Option<Command> {
        let Command::Recap { id, value } = command else {
            return Some(command);
        };
        if id == "open" {
            let desk = &mut self.recap;
            desk.open = true;
            desk.raised += 1;
            desk.told.clear();
            if let Some(period) =
                RecapPeriod::from_key(&value).filter(|p| data::bounds(*p).is_some())
            {
                desk.period = Some(period);
                desk.kind = None;
            }
        } else if self.recap.open {
            self.do_recap(&id, &value);
        }
        None
    }

    fn do_recap(&mut self, id: &str, value: &str) {
        match id {
            "close" => {
                self.recap = Desk {
                    raised: self.recap.raised,
                    ..Desk::default()
                };
                self.spend.watched = false;
            }
            "period" => {
                if let Some(period) =
                    RecapPeriod::from_key(value).filter(|p| data::bounds(*p).is_some())
                {
                    self.recap.period = Some(period);
                    self.recap.kind = None;
                }
            }
            "kind" => {
                let Some(kind) = Kind::ALL.into_iter().find(|kind| kind.id() == value) else {
                    return;
                };
                let now = self.recap_now();
                let earliest = self.recap_earliest();
                let first = self.first_weekday;
                match self.recap.period {
                    Some(period) => {
                        self.recap.period =
                            Some(periods::switched(period, kind, earliest, now, first));
                        self.recap.kind = None;
                    }
                    None => self.recap.kind = Some(kind),
                }
            }
            "price" => {
                let amount = match recap::price_typed(value) {
                    Price::Amount(amount) => Some(amount),
                    Price::None => None,
                    // The field shows the saved price again.
                    Price::Refused => {
                        self.recap.told.clear();
                        return;
                    }
                };
                self.save_failed = !self
                    .backend
                    .choose(&|settings| settings.recap.price = amount);
                self.recap.told.clear();
            }
            "hide" => {
                let on = value == "on";
                self.save_failed = !self
                    .backend
                    .choose(&|settings| settings.recap.hides_projects = on);
            }
            "turnOn" => self.turn_on_reading(),
            "retry" => self.spend.read_again(),
            _ => {}
        }
    }

    fn recap_now(&self) -> chrono::NaiveDateTime {
        LedgerCalendar::in_zone(self.clock.zone()).local(self.clock.now())
    }

    pub(super) fn recap_today(&self) -> chrono::NaiveDate {
        self.recap_now().date()
    }

    fn recap_earliest(&self) -> Option<chrono::NaiveDate> {
        let read = self.spend.read()?;
        data::earliest(
            &read.scanned.ledgers,
            LedgerCalendar::in_zone(self.clock.zone()),
        )
    }

    /// "Your September recap is ready", in the first days of October, once,
    /// and only where the records show work in September.
    pub(super) fn announce_recap(&mut self, settings: &Settings) {
        if !settings.notifications.on_recap || !super::spend::is_on(settings) {
            return;
        }
        let Some(read) = self.spend.read() else {
            return;
        };
        let now = self.clock.now();
        let zone = self.clock.zone();
        let offset = zone.offset_from_utc_datetime(&now.naive_utc()).fix();
        let announced = settings
            .recap
            .announced
            .as_deref()
            .and_then(RecapPeriod::from_key);
        let calendar = LedgerCalendar::in_zone(zone);
        let due = RecapNoticeRule::due(
            now,
            announced,
            |month| data::tokens_of(&read.scanned.ledgers, month, now, calendar),
            offset,
        );
        let Some(month @ RecapPeriod::Month { month: number, .. }) = due else {
            return;
        };
        let key = month.key();
        // Remembered before it is shown: a month is announced once.
        self.save_failed = !self
            .backend
            .choose(&|settings| settings.recap.announced = Some(key.clone()));
        let words = &self.words;
        let notice = notices::recap(words, &recap::month_name(words, number), key);
        self.notices.push(notice);
    }

    /// Takes what was built, and has the wanted recap built where it is not.
    fn build_recap(&mut self, period: RecapPeriod, today: chrono::NaiveDate) {
        let Some(read) = self.spend.read() else {
            return;
        };
        let key = (self.spend.serial(), period, today);
        if let Some((built, recap)) = lock(&self.recap.brought).take() {
            if self.recap.building == Some(built) {
                self.recap.building = None;
            }
            self.recap.built = recap.map(|recap| (built, recap));
        }
        let current = self
            .recap
            .built
            .as_ref()
            .is_some_and(|(held, _)| *held == key);
        if current || self.recap.building == Some(key) {
            return;
        }
        self.recap.building = Some(key);
        let ledgers = read.scanned.ledgers.clone();
        let prices =
            CustomModelPrices::load(self.backend.storage().as_ref()).applying(&read.published);
        let (brought, done) = (self.recap.brought.clone(), self.done.clone());
        let (now, calendar) = (self.clock.now(), LedgerCalendar::in_zone(self.clock.zone()));
        tokio::task::spawn_blocking(move || {
            let built = Recap::build(period, &ledgers, &prices, now, calendar);
            *lock(&brought) = Some((key, built.map(Arc::new)));
            done.notify_one();
        });
    }

    /// What the window is to be told, once it has changed.
    pub(super) fn turn_recap(&mut self) -> Option<String> {
        if !self.recap.open {
            return None;
        }
        let view = self.recap_view();
        let text = serde_json::to_string(&Message { recap: &view }).ok()?;
        if text == self.recap.told {
            return None;
        }
        self.recap.told.clone_from(&text);
        Some(text)
    }

    fn recap_view(&mut self) -> RecapView {
        let settings = self.backend.settings();
        let now = self.recap_now();
        let today = now.date();
        let earliest = self.recap_earliest();
        let first_weekday = self.first_weekday;
        let kind = self
            .recap
            .period
            .map(data::kind)
            .or(self.recap.kind)
            .unwrap_or(Kind::Month);
        let period = self
            .recap
            .period
            .unwrap_or_else(|| periods::default_period(kind, earliest, now, first_weekday));
        // Once the records have said where they begin, the period stays: a
        // window left open over 05:00 is not moved to another day.
        if self.spend.read().is_some() {
            self.recap.period = Some(period);
            self.recap.kind = None;
        }
        // Token spend's own switch is what lets the records be read.
        let on = super::spend::is_on(&settings);
        self.spend.watched = on;
        if on {
            self.build_recap(period, today);
        }
        let teller = self.teller(&settings);
        let language = teller.words.language;
        let mut view = recap::frame(teller.words, kind);
        view.price = recap::price_text(settings.recap.price, language);
        view.hides = settings.recap.hides_projects;
        view.raised = self.recap.raised;
        recap::choose(&mut view, language, period, earliest, today, first_weekday);

        if let Some(waiting) = self.waits_for_records(&settings) {
            view.state = waiting.state.into();
            view.heading = waiting.heading;
            view.detail = waiting.detail;
            view.button = waiting.button;
            view.progress = waiting.progress;
            view.step = waiting.step;
            return view;
        }
        let say = |key: &str| teller.words.say(key);

        // The last one of this period does for the moment the next takes.
        let Some((_, built)) = self
            .recap
            .built
            .as_ref()
            .filter(|(held, _)| held.1 == period)
        else {
            view.state = "loading".into();
            view.heading = say("Reading…");
            return view;
        };
        if built.is_empty() {
            view.state = "empty".into();
            view.heading = teller.words.fill(
                "No records for %@",
                &[&recap::period_title(language, period)],
            );
            view.detail = say("Nothing in this PC's usage records falls in this period.");
        } else {
            view.state = "ready".into();
            view.cards = recap::draw(
                built,
                teller.words,
                teller.money.clone(),
                teller.clock24,
                settings.recap.price,
                settings.recap.hides_projects,
            );
        }
        view
    }
}

#[cfg(test)]
#[path = "recap_tests.rs"]
mod tests;
