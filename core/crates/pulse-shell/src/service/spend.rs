//! The Token spend page: reading every agent's records in the background, and
//! telling the page while it is open. Swift's `SpendPaneModel` and
//! `SpendWarmer`.
//!
//! Reading and adding up happen on threads of their own. The loop only starts
//! them, takes what they bring, and puts the open page into words.
use super::{Command, Core, lock};
use crate::{
    backend::{SpendJob, SpendRead},
    spend::{self, Figures, Look, PAGE_SIZES, SpendView, Told},
};
use chrono::{NaiveDate, Weekday};
use pulse_engine::{prices::CustomModelPrices, usage_ledger::LedgerCalendar};
use pulse_model::Instant;
use pulse_native::settings::{Settings, TokenSpend};
use pulse_spend::{
    Bounds, DayColumn, ModelSpendSummary, SpendAgent, SpendSpan,
    scan::{Kept, Progress},
};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Seconds after Pulse starts before the first read, so that it does not hold
/// up the readings everybody waits for.
const FIRST_READ: i64 = 20;
/// Seconds between two reads nobody is looking at.
const READ_EVERY: i64 = 10 * 60;
/// Seconds what is read counts as new for a page that is opened.
const PAGE_FRESH: i64 = 2 * 60;
/// Places of the page kept as they were worked out, for the way back.
const PLACES_KEPT: usize = 12;

/// What a place of the page is worked out from.
#[derive(Clone, PartialEq)]
struct Key {
    /// Of the read.
    serial: u64,
    span: (Bounds, NaiveDate),
    agent: Option<SpendAgent>,
    model: Option<String>,
    first_weekday: Weekday,
}

impl Key {
    /// The same place before the last read: better than nothing for a moment.
    fn is_same_place(&self, other: &Self) -> bool {
        Self {
            serial: self.serial,
            ..other.clone()
        } == *self
    }
}

type Worked = (Key, Arc<Figures>);

/// A read under way.
struct Reading {
    goes_on: Arc<AtomicBool>,
    /// The page says that it is being read, and what.
    shown: bool,
}

impl Drop for Reading {
    /// Ends it after the agent it is at.
    fn drop(&mut self) {
        self.goes_on.store(false, Ordering::Relaxed);
    }
}

/// What a read ended with. The outer None: it is still going on.
type Brought = Arc<Mutex<Option<Option<SpendRead>>>>;

pub struct Spend {
    started: Instant,
    /// The first day of the week where the page is open.
    open: Option<Weekday>,
    look: Look,
    told: String,
    reading: Option<Reading>,
    progress: Arc<Mutex<Option<Progress>>>,
    brought: Brought,
    kept: Arc<Mutex<Kept>>,
    read: Option<SpendRead>,
    read_at: Option<Instant>,
    failed: bool,
    serial: u64,
    /// Wanted at once: whether every record is read again.
    wanted: Option<bool>,
    was_on: bool,
    places: Vec<Worked>,
    working: Option<Key>,
    worked: Arc<Mutex<Option<Worked>>>,
    /// The recap window wants the records as well.
    pub(super) watched: bool,
    /// And the year in review's, until it has its year.
    pub(super) awaited: bool,
}

/// What is sent beside the picture. The name comes first, so that the window
/// can tell the two apart without reading them.
#[derive(Serialize)]
struct Message {
    spend: Option<SpendView>,
}

pub(super) fn is_on(settings: &Settings) -> bool {
    settings.token_spend.on && !settings.hides_local_usage
}

impl Spend {
    pub fn new(started: Instant, settings: &Settings) -> Self {
        Self {
            started,
            open: None,
            look: Look::default(),
            told: String::new(),
            reading: None,
            progress: Arc::default(),
            brought: Arc::default(),
            kept: Arc::default(),
            read: None,
            read_at: None,
            failed: false,
            serial: 0,
            wanted: None,
            was_on: is_on(settings),
            places: Vec::new(),
            working: None,
            worked: Arc::default(),
            watched: false,
            awaited: false,
        }
    }

    /// Ends what is under way and forgets all of it.
    fn stop(&mut self) {
        self.reading = None;
        // Not shared with the read that is ending.
        self.brought = Arc::default();
        self.progress = Arc::default();
        self.worked = Arc::default();
        self.kept = Arc::default();
        self.read = None;
        self.read_at = None;
        self.failed = false;
        self.wanted = None;
        self.places.clear();
        self.working = None;
        self.look = Look::default();
    }

    fn is_due(&self, now: Instant) -> bool {
        if self.reading.is_some() {
            return false;
        }
        let since = |at: Instant| (now - at).num_seconds().abs();
        match self.read_at {
            _ if self.wanted.is_some() => true,
            None => self.is_watched() || since(self.started) >= FIRST_READ,
            Some(at) => {
                since(at)
                    >= if self.is_watched() {
                        PAGE_FRESH
                    } else {
                        READ_EVERY
                    }
            }
        }
    }

    fn is_watched(&self) -> bool {
        self.open.is_some() || self.watched || self.awaited
    }

    /// What was last read, for the recap.
    pub(super) fn read(&self) -> Option<&SpendRead> {
        self.read.as_ref()
    }

    /// Counts the reads that brought something.
    pub(super) fn serial(&self) -> u64 {
        self.serial
    }

    pub(super) fn has_failed(&self) -> bool {
        self.failed && self.read.is_none()
    }

    /// Which agent the read under way is at.
    pub(super) fn step(&self) -> Option<Progress> {
        *lock(&self.progress)
    }

    pub(super) fn read_again(&mut self) {
        self.wanted = Some(true);
    }

    fn model(&self) -> Option<&ModelSpendSummary> {
        let (_, figures) = self.places.last()?;
        figures
            .model
            .as_ref()
            .filter(|model| Some(model.name.as_str()) == self.look.model.as_deref())
    }
}

/// `2026-12-24`.
fn day(value: &str) -> Option<NaiveDate> {
    value.parse().ok()
}

/// One of the page's saved choices. False for one that does not exist.
fn put(saved: &mut TokenSpend, id: &str, value: &str, today: NaiveDate) -> bool {
    let (first, last) = spend::chosen_days(saved, today);
    let mut choose = |first: NaiveDate, last: NaiveDate| {
        saved.first_day = Some(first.to_string());
        saved.last_day = Some(last.to_string());
        true
    };
    match (id, day(value).map(|day| day.min(today))) {
        ("span", _) => match SpendSpan::with_id(value) {
            Some(span) => {
                saved.span = Some(span.id().into());
                true
            }
            None => false,
        },
        ("activity", _) if spend::ACTIVITY_VIEWS.iter().any(|(id, _)| *id == value) => {
            saved.activity = Some(value.into());
            true
        }
        // The other end gives way.
        ("firstDay", Some(day)) => choose(day, last.max(day)),
        ("lastDay", Some(day)) => choose(first.min(day), day),
        _ => false,
    }
}

impl Core {
    /// Where the records are has changed, so they are all read again.
    pub(super) fn spend_again(&mut self) {
        self.spend.wanted = Some(true);
    }

    /// A command of the page. `None` for any other.
    pub(super) fn obey_about_spend(&mut self, command: Command) -> Option<Command> {
        let Command::Spend { id, value } = command else {
            return Some(command);
        };
        if self.spend.open.is_some() || id == "open" {
            self.do_spend(&id, &value);
        }
        None
    }

    fn do_spend(&mut self, id: &str, value: &str) {
        let page = &mut self.spend;
        let look = &mut page.look;
        let on = value == "on";
        match id {
            "open" => {
                // Windows counts the days from Sunday.
                let sunday = value.parse::<u8>().ok().filter(|day| *day < 7).unwrap_or(1);
                page.open = Weekday::try_from((sunday + 6) % 7)
                    .ok()
                    .or(Some(Weekday::Mon));
                page.told.clear();
            }
            "close" => {
                page.open = None;
                page.look = Look::default();
                page.told.clear();
            }
            "rescan" => page.wanted = Some(true),
            "agent" => {
                if let Some(agent) = SpendAgent::with_id(value) {
                    *look = Look {
                        agent: Some(agent),
                        ..Look::default()
                    };
                }
            }
            "model" => {
                *look = Look {
                    agent: look.agent,
                    model: Some(value.to_owned()),
                    all_models: look.all_models,
                    ..Look::default()
                };
            }
            "back" => {
                *look = Look {
                    agent: look.agent.filter(|_| look.model.is_some()),
                    all_models: look.all_models && look.model.is_some(),
                    ..Look::default()
                };
            }
            "allModels" => look.all_models = on,
            "sort" => {
                let Some(column) = DayColumn::ALL.into_iter().find(|known| known.id() == value)
                else {
                    return;
                };
                look.sort.ascending = look.sort.column == column && !look.sort.ascending;
                look.sort.column = column;
                look.days.index = 0;
            }
            "dayPage" | "sessionPage" => {
                let rows = if id == "dayPage" {
                    &mut look.days
                } else {
                    &mut look.sessions
                };
                rows.index = value.parse().unwrap_or(0);
            }
            "daySize" | "sessionSize" => {
                let rows = if id == "daySize" {
                    &mut look.days
                } else {
                    &mut look.sessions
                };
                if let Some(size) = value.parse().ok().filter(|size| PAGE_SIZES.contains(size)) {
                    (rows.index, rows.size) = (0, size);
                }
            }
            "typePrice" => {
                let settings = self.backend.settings();
                let start = self.spend_told(&settings, |told| {
                    let model = told.figures?.model.as_ref()?;
                    Some(told.price_to_change(model))
                });
                self.spend.look.typing = start;
            }
            "cancelPrice" => (look.typing, look.refused) = (None, false),
            "savePrice" | "restoreModel" | "restorePrice" | "restoreAllPrices" => {
                self.change_price(id, value);
            }
            _ => {
                let today = LedgerCalendar::in_zone(self.clock.zone())
                    .local(self.clock.now())
                    .date();
                // Tried first, as in `set`.
                if put(&mut self.backend.settings().token_spend, id, value, today) {
                    self.save_failed = !self.backend.choose(&|settings| {
                        put(&mut settings.token_spend, id, value, today);
                    });
                    self.spend.look.days.index = 0;
                    self.spend.look.sessions.index = 0;
                }
            }
        }
    }

    /// Keeps or forgets prices of the user's, and works everything out again.
    fn change_price(&mut self, id: &str, value: &str) {
        let storage = self.backend.storage();
        let mut own = CustomModelPrices::load(storage.as_ref());
        let ids: Vec<String> = match id {
            "restorePrice" => vec![value.to_owned()],
            _ => self
                .spend
                .model()
                .map(|model| model.raw_ids.iter().cloned().collect())
                .unwrap_or_default(),
        };
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        match id {
            "restoreAllPrices" => own.clear(),
            "savePrice" => {
                let mut fields = value.split('\n').map(str::to_owned);
                let typed = std::array::from_fn(|_| fields.next().unwrap_or_default());
                let price = spend::typed_price(&typed);
                let look = &mut self.spend.look;
                look.refused = price.is_none();
                look.typing = price.is_none().then_some(typed);
                if price.is_none() {
                    return;
                }
                own.set(&ids, price);
            }
            _ => own.set(&ids, None),
        }
        self.save_failed = !own.save(storage.as_ref());
        // Prices are part of what is kept, so only they are worked out again.
        self.spend.wanted = Some(false);
    }

    /// Starts and ends reads, and returns what the page is to be told.
    pub(super) fn turn_spend(&mut self) -> Option<String> {
        let settings = self.backend.settings();
        let on = is_on(&settings);
        let now = self.clock.now();
        if !on {
            if std::mem::take(&mut self.spend.was_on) {
                self.spend.stop();
            }
            return self.tell_spend(None);
        }
        if !std::mem::replace(&mut self.spend.was_on, true) {
            self.spend.wanted = Some(false);
        }
        self.take_spend(now);
        if self.spend.is_due(now) {
            self.read_spend();
        }
        self.spend.open?;
        self.work_out_spend(&settings, now);
        let view = self.spend_told(&settings, |told| told.page());
        self.tell_spend(Some(view))
    }

    fn tell_spend(&mut self, view: Option<SpendView>) -> Option<String> {
        self.spend.open?;
        let text = serde_json::to_string(&Message { spend: view }).ok()?;
        if text == self.spend.told {
            return None;
        }
        self.spend.told.clone_from(&text);
        Some(text)
    }

    fn take_spend(&mut self, now: Instant) {
        let page = &mut self.spend;
        if let Some(brought) = lock(&page.brought).take() {
            page.reading = None;
            page.read_at = Some(now);
            page.failed = brought.is_none();
            if brought.is_some() {
                page.read = brought;
                page.serial += 1;
            }
        }
        if page.reading.is_none() {
            *lock(&page.progress) = None;
        }
        if let Some((key, figures)) = lock(&page.worked).take() {
            if page.working.as_ref() == Some(&key) {
                page.working = None;
            }
            // Those of an earlier read are of no more use.
            page.places
                .retain(|(held, _)| held.serial == key.serial && *held != key);
            page.places.push((key, figures));
            let extra = page.places.len().saturating_sub(PLACES_KEPT);
            page.places.drain(..extra);
        }
    }

    fn read_spend(&mut self) {
        let page = &mut self.spend;
        let wanted = page.wanted.take();
        let afresh = wanted == Some(true);
        // Behind the figures, unless there are none or the user asked.
        let shown = afresh || page.read.is_none();
        let goes_on = Arc::new(AtomicBool::new(true));
        page.reading = Some(Reading {
            goes_on: goes_on.clone(),
            shown,
        });
        let (progress, done) = (page.progress.clone(), self.done.clone());
        let job = SpendJob {
            kept: page.kept.clone(),
            afresh,
            goes_on: Arc::new(move |step| {
                if shown && step.is_some() {
                    *lock(&progress) = step;
                    done.notify_one();
                }
                goes_on.load(Ordering::Relaxed)
            }),
        };
        let read = tokio::spawn(self.backend.clone().spend(job));
        let (brought, done) = (page.brought.clone(), self.done.clone());
        tokio::spawn(async move {
            // One that broke must not leave the page waiting.
            let read = read.await.ok().flatten();
            *lock(&brought) = Some(read);
            done.notify_one();
        });
    }

    /// Has the open place worked out, where it is not yet.
    fn work_out_spend(&mut self, settings: &Settings, now: Instant) {
        let page = &mut self.spend;
        let (Some(read), Some(first_weekday)) = (&page.read, page.open) else {
            return;
        };
        let calendar = LedgerCalendar::in_zone(self.clock.zone());
        let today = calendar.local(now).date();
        let saved = &settings.token_spend;
        let bounds =
            spend::chosen_span(saved).bounds(spend::chosen_days(saved, today), now, calendar);
        let key = Key {
            serial: page.serial,
            span: (bounds, today),
            agent: page.look.agent,
            model: page.look.model.clone(),
            first_weekday,
        };
        if let Some(at) = page.places.iter().position(|(held, _)| *held == key) {
            // The open one is the last, which `model` and the page use.
            let open = page.places.remove(at);
            page.places.push(open);
            return;
        }
        if page.working.as_ref() == Some(&key) {
            return;
        }
        page.working = Some(key.clone());
        let ledgers = read.scanned.ledgers.clone();
        let own = CustomModelPrices::load(self.backend.storage().as_ref());
        let custom: BTreeSet<String> = own.iter().map(|(id, _)| id.to_owned()).collect();
        let (worked, done) = (page.worked.clone(), self.done.clone());
        tokio::task::spawn_blocking(move || {
            let figures = spend::figures(
                &ledgers,
                key.agent,
                key.model.as_deref(),
                (key.span.0, now),
                calendar,
                key.first_weekday,
                &custom,
            );
            *lock(&worked) = Some((key, Arc::new(figures)));
            done.notify_one();
        });
    }

    /// What the page is made from, as far as it is known.
    fn spend_told<T>(&self, settings: &Settings, make: impl FnOnce(&Told) -> T) -> T {
        let page = &self.spend;
        let teller = self.teller(settings);
        let own = CustomModelPrices::load(self.backend.storage().as_ref());
        let nothing = Default::default();
        let figures = page.places.last().filter(|(held, _)| {
            page.working
                .as_ref()
                .is_none_or(|wanted| wanted == held || wanted.is_same_place(held))
        });
        let progress = *lock(&page.progress);
        make(&Told {
            teller: &teller,
            saved: &settings.token_spend,
            look: &page.look,
            figures: figures.map(|(_, figures)| figures.as_ref()),
            custom: &own,
            published: page.read.as_ref().map_or(&nothing, |read| &read.published),
            limited: page
                .read
                .as_ref()
                .is_some_and(|read| !read.scanned.incomplete.is_empty()),
            reading: page.wanted == Some(true)
                || page.reading.as_ref().is_some_and(|reading| reading.shown),
            failed: page.failed && page.read.is_none(),
            progress,
        })
    }
}

#[cfg(test)]
#[path = "spend_tests.rs"]
mod tests;
