//! The request for a star on GitHub, by the Mac's rules (`StarRequest.swift`):
//! once in all, at the top of the settings window, when Pulse has been here
//! for two weeks and was used on seven of their days.
use super::{Command, Core};
use crate::{options::REPOSITORY, view::StarView, words::Words};
use chrono::NaiveDate;
use pulse_model::Instant;
use pulse_platform::Storage;
use serde::{Deserialize, Serialize};

const FILE: &str = "star-request.json";
const MINIMUM_AGE: i64 = 14;
const MINIMUM_DAYS: u32 = 7;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Record {
    since: Option<Instant>,
    days: u32,
    last_day: Option<NaiveDate>,
    shown: bool,
}

impl Record {
    /// The first sighting starts the count, and each new day adds one.
    fn note(&mut self, now: Instant, day: NaiveDate) {
        self.since.get_or_insert(now);
        if self.last_day != Some(day) {
            self.last_day = Some(day);
            self.days += 1;
        }
    }

    fn is_due(&self, now: Instant) -> bool {
        !self.shown
            && self.days >= MINIMUM_DAYS
            && self
                .since
                .is_some_and(|since| (now - since).num_days() >= MINIMUM_AGE)
    }
}

#[derive(Default)]
pub(super) struct Star {
    record: Option<Record>,
    /// Offered, and not closed yet.
    offered: bool,
}

impl Star {
    fn count(&mut self, storage: &dyn Storage, now: Instant, day: NaiveDate) {
        let record = self.record.get_or_insert_with(|| {
            storage
                .load(FILE)
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        });
        let before = record.clone();
        record.note(now, day);
        if *record != before {
            save(storage, record);
        }
        self.offered |= record.is_due(now);
    }

    /// The settings window has it on screen, which spends the request.
    fn spend(&mut self, storage: &dyn Storage) {
        if let Some(record) = self.record.as_mut().filter(|record| !record.shown) {
            record.shown = true;
            save(storage, record);
        }
    }

    pub(super) fn view(&self, words: &Words) -> Option<StarView> {
        self.offered.then(|| StarView {
            text: words.say("You have used Pulse for two weeks. If it has been useful, a star on GitHub helps others find it."),
            button: words.say("Star on GitHub"),
            address: REPOSITORY.into(),
        })
    }
}

fn save(storage: &dyn Storage, record: &Record) {
    if let Ok(bytes) = serde_json::to_vec(record) {
        storage.save(FILE, Some(bytes));
    }
}

impl Core {
    pub(super) fn count_this_day(&mut self) {
        let today = self.recap_today();
        self.star
            .count(self.backend.storage().as_ref(), self.clock.now(), today);
    }

    pub(super) fn obey_about_the_star(&mut self, command: Command) -> Option<Command> {
        let Command::Star { id } = command else {
            return Some(command);
        };
        match id.as_str() {
            "shown" if self.star.offered => self.star.spend(self.backend.storage().as_ref()),
            // It ends with the window it was shown in.
            "close" => {
                let spent = self.star.record.as_ref().is_some_and(|record| record.shown);
                self.star.offered &= !spent;
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeDelta, TimeZone, Utc};
    use pulse_platform::replay::MemoryStorage;

    /// Pulse running on each of these days after the first.
    fn after(storage: &MemoryStorage, days: &[i64]) -> Star {
        let start = Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap();
        let mut star = Star::default();
        for day in days {
            let now = start + TimeDelta::days(*day);
            star.count(storage, now, now.date_naive());
            star.count(storage, now, now.date_naive());
        }
        star
    }

    #[test]
    fn it_waits_for_two_weeks_and_seven_days_of_use() {
        let shown = |days: &[i64]| {
            after(&MemoryStorage::default(), days)
                .view(&Words::new("en"))
                .is_some()
        };
        assert!(!shown(&[0, 1, 2, 3, 4, 5, 6, 7, 13]));
        assert!(!shown(&[0, 1, 2, 3, 4, 20]));
        assert!(shown(&[0, 1, 2, 3, 4, 5, 14]));
    }

    #[test]
    fn it_is_asked_once() {
        let storage = MemoryStorage::default();
        let mut star = after(&storage, &[0, 1, 2, 3, 4, 5, 14]);
        assert!(star.offered);
        star.spend(&storage);
        assert!(star.offered, "it stays until the window is closed");
        assert!(!after(&storage, &[15, 16]).offered);
    }
}
