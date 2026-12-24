//! The most of each quarter-hour and day Pulse has seen an agent's store hold,
//! so that a store which deletes its old records does not take them out of
//! Token spend: Swift's `AgentArchive.swift`, in the same file format. Claude
//! Code's and Codex's are kept file by file instead, by their reader.
//!
//! These agents are read from whole stores into one ledger, with no record of
//! which file a figure came from, so history is a high-water mark: while the
//! readers stay the same, a past quarter-hour's work only grows, so a later
//! read holding less means the store lost records. What is shown is the live
//! ledger plus whatever the marks hold beyond it. Docs/token-spend.md has the
//! rules and their limits.
use crate::{SpendAgent, TokenTally};
use chrono::{NaiveDate, NaiveTime, TimeZone};
use chrono_tz::Tz;
use pulse_engine::{
    Instant, ModelPriceLookup, PriceTable,
    usage_ledger::{
        Buckets, LedgerCalendar, LedgerDay, LedgerOrigin, LedgerSession, LedgerSlot, SlotTimings,
        TokenCountSum, UsageLedger, UsageLedgerReader, adding_tokens,
    },
};
use pulse_platform::Storage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const FORMAT: i64 = 1;

/// The Mac's `AgentCache.version` these readers answer to. Raise it with the
/// Mac's when a reader counts the same records differently: the kept ledgers
/// are then read again, and older marks stand only for days the new readers
/// see nothing on.
pub const READINGS: i64 = 17;

type ByModel = BTreeMap<String, TokenTally>;
type Counts = BTreeMap<String, i64>;

/// Every field has a default, so that one added later does not make an older
/// archive unreadable and drop the history.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AgentArchive {
    pub format: i64,
    /// The `READINGS` the marks were taken under.
    pub readings: i64,
    /// The time zone the day marks were cut in.
    pub time_zone: String,
    /// Classified tokens by quarter-hour (UTC quarter index since 1970), then
    /// raw model id.
    pub slots: BTreeMap<String, ByModel>,
    /// Each quarter-hour's unclassified tokens, which a slot keeps without a
    /// model.
    pub slot_extra: Counts,
    /// Classified tokens in no quarter-hour (aggregate records), by local day
    /// (`yyyy-MM-dd`, in `time_zone`) and model.
    pub day_rest: BTreeMap<String, ByModel>,
    /// Unclassified tokens by local day and raw model id.
    pub day_unclassified: BTreeMap<String, Counts>,
    pub has_aggregate_timing: bool,
    pub has_partial_counts: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<LedgerOrigin>,
    /// Sessions a stable read had and a later one did not, as they last read.
    /// Their money is kept as it was priced then.
    pub sessions: BTreeMap<String, LedgerSession>,
}

impl Default for AgentArchive {
    fn default() -> Self {
        Self {
            format: FORMAT,
            readings: READINGS,
            time_zone: String::new(),
            slots: BTreeMap::new(),
            slot_extra: BTreeMap::new(),
            day_rest: BTreeMap::new(),
            day_unclassified: BTreeMap::new(),
            has_aggregate_timing: false,
            has_partial_counts: false,
            origin: None,
            sessions: BTreeMap::new(),
        }
    }
}

impl AgentArchive {
    /// **Not Devin Desktop**: its records are counted only where they do not
    /// mirror Devin CLI's databases, so rows the CLI deletes would come back
    /// under Desktop while the CLI's marks still held them, counted twice.
    pub fn keeps(agent: SpendAgent) -> bool {
        agent != SpendAgent::DevinDesktop
    }

    pub fn file(agent: SpendAgent) -> String {
        format!("archive-agent-{}.json", agent.id())
    }

    pub fn empty(calendar: LedgerCalendar) -> Self {
        Self {
            time_zone: zone_name(calendar),
            ..Self::default()
        }
    }

    /// The archive, an empty one when there is none yet, or **None when a file
    /// is there and cannot be read** (damaged, written by a later build, or
    /// held by another program), which must then be neither used nor written
    /// over.
    pub fn load(
        storage: &dyn Storage,
        agent: SpendAgent,
        calendar: LedgerCalendar,
    ) -> Option<Self> {
        let name = Self::file(agent);
        let Some(data) = storage.load(&name) else {
            return storage
                .metadata(&name)
                .is_none()
                .then(|| Self::empty(calendar));
        };
        let mut value: Value = serde_json::from_slice(&data).ok()?;
        // An array would otherwise read as an archive with nothing in it.
        value
            .as_object_mut()?
            .entry("timeZone")
            .or_insert_with(|| zone_name(calendar).into());
        let mut archive: Self = serde_json::from_value(value).ok()?;
        if archive.format > FORMAT {
            return None;
        }
        // Only these sources changed how individual rows are read in version
        // 17. Deleted work on mixed days stays for the others.
        let reread = [
            SpendAgent::OpenCode,
            SpendAgent::KiloCli,
            SpendAgent::Grok,
            SpendAgent::KimiCli,
            SpendAgent::DevinCli,
            SpendAgent::MiCode,
        ];
        if archive.readings == 16 && !reread.contains(&agent) {
            archive.readings = 17;
        }
        Some(archive)
    }

    /// Written whole or not at all, by the storage.
    pub fn save(&self, storage: &dyn Storage, agent: SpendAgent) -> bool {
        serde_json::to_vec(self).is_ok_and(|data| storage.save(&Self::file(agent), Some(data)))
    }

    /// Raises the marks to a stable read, and to the stable read before it,
    /// whose sessions missing now are kept. True when anything moved.
    pub fn absorb(
        &mut self,
        live: &UsageLedger,
        previous: Option<&UsageLedger>,
        calendar: LedgerCalendar,
    ) -> bool {
        let now = Marks::of(live, calendar);
        let mut next = self.aligned(&now, calendar);
        if let Some(previous) = previous {
            next.raise(&Marks::of(previous, calendar));
        }
        next.raise(&now);
        if !live.days.is_empty() {
            next.origin = Some(live.origin);
            next.has_aggregate_timing |= live.has_aggregate_timing;
            next.has_partial_counts |= live.has_partial_counts;
        }

        let live_ids: BTreeSet<&str> = live.sessions.iter().map(|s| s.id.as_str()).collect();
        for session in previous.map_or(&[][..], |previous| &previous.sessions) {
            if !live_ids.contains(session.id.as_str()) {
                next.sessions.insert(session.id.clone(), session.clone());
            }
        }
        next.sessions
            .retain(|id, _| !live_ids.contains(id.as_str()));

        if next == *self {
            return false;
        }
        *self = next;
        true
    }

    fn raise(&mut self, marks: &Marks) {
        raise_models(&mut self.slots, &marks.slots);
        for (key, &extra) in &marks.slot_extra {
            raise_count(&mut self.slot_extra, key, extra);
        }
        raise_models(&mut self.day_rest, &marks.day_rest);
        for (day, models) in &marks.day_unclassified {
            for (model, &count) in models {
                raise_count(
                    self.day_unclassified.entry(day.clone()).or_default(),
                    model,
                    count,
                );
            }
        }
    }

    /// The marks made comparable with a ledger read now: day marks moved into
    /// this zone, and marks from other readers cut to the days the live ledger
    /// has nothing on. Applied before raising **and** before showing, so a read
    /// too unsettled to raise anything shows no stale mark either.
    fn aligned(&self, live: &Marks, calendar: LedgerCalendar) -> Self {
        let mut next = self.clone();
        let seen = live.days(calendar);
        let zone = zone_name(calendar);
        if next.time_zone != zone {
            let old: Option<Tz> = next.time_zone.parse().ok();
            let moved = |day: &str| -> Option<String> {
                let noon = date_of(day)?.and_time(NaiveTime::from_hms_opt(12, 0, 0)?);
                let at = match old {
                    Some(zone) => zone.from_local_datetime(&noon).earliest()?.to_utc(),
                    None => calendar.slot_date(&format!("{day} 12:00"))?,
                };
                Some(day_key(at, calendar))
            };
            // Nothing seen on the day or either neighbour.
            let quiet = |day: &str| {
                date_of(day).is_some_and(|date| {
                    [date.pred_opt(), Some(date), date.succ_opt()]
                        .into_iter()
                        .flatten()
                        .all(|near| !seen.contains(&near.format("%Y-%m-%d").to_string()))
                })
            };
            let mut rest = BTreeMap::new();
            let mut unclassified: BTreeMap<String, Counts> = BTreeMap::new();
            for (day, models) in &next.day_rest {
                if let Some(day) = moved(day).filter(|day| quiet(day)) {
                    raise_models(&mut rest, &BTreeMap::from([(day, models.clone())]));
                }
            }
            for (day, models) in &next.day_unclassified {
                if let Some(day) = moved(day).filter(|day| quiet(day)) {
                    for (model, &count) in models {
                        raise_count(unclassified.entry(day.clone()).or_default(), model, count);
                    }
                }
            }
            next.day_rest = rest;
            next.day_unclassified = unclassified;
            next.time_zone = zone;
        }
        if next.readings != READINGS {
            let unseen = |key: &str| !seen.contains(&day_of_slot(key, calendar));
            next.slots.retain(|key, _| unseen(key));
            next.slot_extra.retain(|key, _| unseen(key));
            next.day_rest.retain(|day, _| !seen.contains(day));
            next.day_unclassified.retain(|day, _| !seen.contains(day));
            // What the old readers flagged is not the new ones' to answer for.
            next.has_aggregate_timing = false;
            next.has_partial_counts = false;
            next.readings = READINGS;
        }
        next
    }

    /// The live ledger with what the marks hold beyond it added in, priced now,
    /// and the kept sessions the added work can account for. The live ledger
    /// itself when the marks hold nothing more.
    #[allow(clippy::too_many_lines)]
    pub fn merged(
        &self,
        live: &UsageLedger,
        prices: &PriceTable,
        vendor: Option<&str>,
        calendar: LedgerCalendar,
    ) -> UsageLedger {
        let now = Marks::of(live, calendar);
        let marks = self.aligned(&now, calendar);
        let none = TokenTally::default();

        let mut events = Buckets::new();
        for (key, models) in &marks.slots {
            let Some(start) = start_of_slot(key) else {
                continue;
            };
            let held = now.slots.get(key);
            for (model, high) in models {
                let seen = held.and_then(|held| held.get(model)).unwrap_or(&none);
                let more = beyond(high, seen);
                if more.total() > 0 {
                    let total = events
                        .entry(calendar.slot_key(start))
                        .or_default()
                        .entry(model.clone())
                        .or_default();
                    // Two quarter-hours share a key in the hour clocks repeat.
                    *total = total.clone() + more;
                }
            }
        }
        let mut extras: BTreeMap<Instant, i64> = BTreeMap::new();
        for (key, &high) in &marks.slot_extra {
            let seen = now.slot_extra.get(key).copied().unwrap_or(0);
            if high > seen
                && let Some(start) = start_of_slot(key)
            {
                extras.insert(start, difference(high, seen));
            }
        }
        // Keyed within the day so that the shared pricing places them on it;
        // their slots are not used. Noon, which no clock change skips.
        let mut rest = Buckets::new();
        for (day, models) in &marks.day_rest {
            let held = now.day_rest.get(day);
            for (model, high) in models {
                let seen = held.and_then(|held| held.get(model)).unwrap_or(&none);
                let more = beyond(high, seen);
                if more.total() > 0 {
                    rest.entry(format!("{day} 12:00"))
                        .or_default()
                        .insert(model.clone(), more);
                }
            }
        }
        let mut unclassified: BTreeMap<String, Counts> = BTreeMap::new();
        for (day, models) in &marks.day_unclassified {
            let held = now.day_unclassified.get(day);
            for (model, &high) in models {
                let seen = held.and_then(|held| held.get(model)).copied().unwrap_or(0);
                if high > seen {
                    unclassified
                        .entry(day.clone())
                        .or_default()
                        .insert(model.clone(), difference(high, seen));
                }
            }
        }
        if events.is_empty() && extras.is_empty() && rest.is_empty() && unclassified.is_empty() {
            return live.clone();
        }

        let timings = SlotTimings::new();
        let priced_events = UsageLedgerReader::price(&events, prices, calendar, vendor, &timings);
        let priced_rest = UsageLedgerReader::price(&rest, prices, calendar, vendor, &timings);

        let mut days: BTreeMap<Instant, LedgerDay> = BTreeMap::new();
        let mut counted = TokenCountSum::default();
        for day in &live.days {
            if counted.add(Some(day.tokens)) {
                days.insert(calendar.start_of_day(day.date), day.clone());
            }
        }
        let mut room: BTreeMap<Instant, i64> = BTreeMap::new();
        for day in priced_events.days.iter().chain(&priced_rest.days) {
            if day.tokens <= 0 || !counted.add(Some(day.tokens)) {
                continue;
            }
            let date = calendar.start_of_day(day.date);
            combine_day(&mut days, date, day);
            let held = room.entry(date).or_default();
            *held = adding_tokens(*held, day.tokens);
        }
        let mut names = live.model_names.clone();
        for (model, name) in priced_events
            .model_names
            .iter()
            .chain(&priced_rest.model_names)
        {
            names.entry(model.clone()).or_insert_with(|| name.clone());
        }
        let mut unpriced: BTreeSet<String> = live
            .unpriced_models
            .iter()
            .chain(&priced_events.unpriced_models)
            .chain(&priced_rest.unpriced_models)
            .cloned()
            .collect();
        let mut lookup = ModelPriceLookup::new(prices);
        for (key, models) in &unclassified {
            let Some(date) = date_of(key).and_then(|date| calendar.day(date)) else {
                continue;
            };
            let values: Vec<i64> = models.values().copied().collect();
            let total = TokenTally::checked_sum(&values);
            if !counted.add(total) {
                continue;
            }
            let Some(count) = total else {
                continue;
            };
            let mut added = LedgerDay::new(date, count, 0.0, count, models.clone());
            added.model_unclassified_tokens = models.clone();
            combine_day(&mut days, date, &added);
            let held = room.entry(date).or_default();
            *held = adding_tokens(*held, count);
            // Named where the price list names it; never priced.
            for model in models.keys() {
                if let Some(price) = lookup.price(model, vendor) {
                    if let Some(name) = price.name {
                        names.entry(model.clone()).or_insert(name);
                    }
                } else {
                    unpriced.insert(model.clone());
                }
            }
        }

        let mut slots: BTreeMap<Instant, LedgerSlot> = BTreeMap::new();
        let mut timed = TokenCountSum::default();
        for slot in live.slots.iter().chain(&priced_events.slots) {
            if timed.add(Some(slot.tokens)) {
                combine_slot(&mut slots, slot);
            }
        }
        for (&start, &extra) in &extras {
            if timed.add(Some(extra)) {
                let mut added = LedgerSlot::new(start, extra, 0.0);
                added.unpriced_tokens = extra;
                combine_slot(&mut slots, &added);
            }
        }

        let mut merged = live.clone();
        merged.days = calendar_days(&days, calendar);
        merged.earliest = merged.days.first().map(|day| day.date);
        // A skipped day can no longer be reconciled with the finer series.
        let loses_timing = counted.is_partial || timed.is_partial;
        merged.slots = if loses_timing {
            Vec::new()
        } else {
            slots.into_values().collect()
        };
        if counted.is_partial {
            let accepted: BTreeSet<&String> =
                days.values().flat_map(|day| day.models.keys()).collect();
            names.retain(|model, _| accepted.contains(model));
            unpriced.retain(|model| accepted.contains(model));
        }
        merged.model_names = names;
        merged.unpriced_models = unpriced.into_iter().collect();
        // Hours are withheld only when what was added has no hour of its own.
        merged.has_aggregate_timing = live.has_aggregate_timing
            || loses_timing
            || (marks.has_aggregate_timing && (!rest.is_empty() || !unclassified.is_empty()));
        merged.has_partial_counts = live.has_partial_counts
            || marks.has_partial_counts
            || loses_timing
            || priced_events.has_partial_counts
            || priced_rest.has_partial_counts;
        if live.days.is_empty()
            && let Some(origin) = marks.origin
        {
            merged.origin = origin;
        }
        merged
            .sessions
            .extend(marks.kept_sessions(room, live, calendar));
        merged
            .sessions
            .sort_by_key(|session| std::cmp::Reverse(session.end));
        merged
    }

    /// The kept sessions whose work the added days can hold, oldest first.
    ///
    /// **A session is shown only if the tokens it lost are still lost.** When
    /// the store folded a deleted session's messages into one still there,
    /// nothing is added on its days, and showing the old row as well would
    /// count a project's work twice.
    fn kept_sessions(
        &self,
        mut room: BTreeMap<Instant, i64>,
        live: &UsageLedger,
        calendar: LedgerCalendar,
    ) -> Vec<LedgerSession> {
        let live_ids: BTreeSet<&str> = live.sessions.iter().map(|s| s.id.as_str()).collect();
        let mut ordered: Vec<&LedgerSession> = self
            .sessions
            .values()
            .filter(|session| !live_ids.contains(session.id.as_str()))
            .collect();
        ordered.sort_by(|a, b| (a.start, &a.id).cmp(&(b.start, &b.id)));
        let mut kept = Vec::new();
        for session in ordered {
            let parts: Vec<(Instant, i64)> = if !session.days.is_empty() {
                session.days.iter().map(|d| (d.date, d.tokens)).collect()
            } else if !session.slots.is_empty() {
                session.slots.iter().map(|s| (s.start, s.tokens)).collect()
            } else {
                vec![(session.start, session.tokens)]
            };
            let mut by_day: BTreeMap<Instant, i64> = BTreeMap::new();
            let mut counted = TokenCountSum::default();
            for (at, tokens) in parts {
                if counted.add(Some(tokens)) {
                    let held = by_day.entry(calendar.start_of_day(at)).or_default();
                    *held = adding_tokens(*held, tokens);
                }
            }
            let fits = by_day
                .iter()
                .all(|(day, tokens)| room.get(day).copied().unwrap_or(0) >= *tokens);
            if counted.is_partial || counted.total != session.tokens || !fits {
                continue;
            }
            for (day, tokens) in by_day {
                if let Some(held) = room.get_mut(&day) {
                    *held -= tokens;
                }
            }
            kept.push(session.clone());
        }
        kept
    }
}

/// One ledger in the archive's terms.
struct Marks {
    slots: BTreeMap<String, ByModel>,
    slot_extra: Counts,
    day_rest: BTreeMap<String, ByModel>,
    day_unclassified: BTreeMap<String, Counts>,
}

impl Marks {
    fn of(ledger: &UsageLedger, calendar: LedgerCalendar) -> Self {
        let mut marks = Self {
            slots: BTreeMap::new(),
            slot_extra: BTreeMap::new(),
            day_rest: BTreeMap::new(),
            day_unclassified: BTreeMap::new(),
        };
        let mut in_slots: BTreeMap<String, ByModel> = BTreeMap::new();
        let none = TokenTally::default();
        for slot in &ledger.slots {
            let key = slot_key(slot.start);
            let day = day_key(slot.start, calendar);
            let mut classified = 0;
            for (model, tally) in &slot.models {
                for held in [
                    marks.slots.entry(key.clone()).or_default(),
                    in_slots.entry(day.clone()).or_default(),
                ] {
                    let held = held.entry(model.clone()).or_default();
                    *held = held.clone() + tally.clone();
                }
                classified = adding_tokens(classified, tally.total());
            }
            if slot.tokens > classified {
                let held = marks.slot_extra.entry(key).or_default();
                *held = adding_tokens(*held, difference(slot.tokens, classified));
            }
        }
        for day in &ledger.days {
            let key = day_key(day.date, calendar);
            for (model, tally) in &day.model_tallies {
                let timed = in_slots.get(&key).and_then(|held| held.get(model));
                let rest = beyond(tally, timed.unwrap_or(&none));
                if rest.total() > 0 {
                    marks
                        .day_rest
                        .entry(key.clone())
                        .or_default()
                        .insert(model.clone(), rest);
                }
            }
            for (model, &count) in &day.model_unclassified_tokens {
                if count > 0 {
                    marks
                        .day_unclassified
                        .entry(key.clone())
                        .or_default()
                        .insert(model.clone(), count);
                }
            }
        }
        marks
    }

    fn days(&self, calendar: LedgerCalendar) -> BTreeSet<String> {
        self.slots
            .keys()
            .chain(self.slot_extra.keys())
            .map(|key| day_of_slot(key, calendar))
            .chain(self.day_rest.keys().cloned())
            .chain(self.day_unclassified.keys().cloned())
            .collect()
    }
}

/// Never below zero, and an older archive's negative count takes nothing off.
fn difference(lhs: i64, rhs: i64) -> i64 {
    lhs.max(0).saturating_sub(rhs.max(0)).max(0)
}

/// Each kind at the larger of the two.
fn highest(a: &TokenTally, b: &TokenTally) -> TokenTally {
    let mut bands = a.context_bands.clone();
    for (band, tally) in &b.context_bands {
        let held = bands.entry(*band).or_insert_with(|| tally.clone());
        *held = highest(held, tally);
    }
    TokenTally {
        input: a.input.max(b.input),
        cache_write: a.cache_write.max(b.cache_write),
        cache_read: a.cache_read.max(b.cache_read),
        output: a.output.max(b.output),
        cache_write1h: a.cache_write1h.max(b.cache_write1h),
        replies_without_cache_fields: a
            .replies_without_cache_fields
            .max(b.replies_without_cache_fields),
        context_bands: bands,
    }
}

/// What `a` holds beyond `b`, kind by kind and never below zero.
fn beyond(a: &TokenTally, b: &TokenTally) -> TokenTally {
    let none = TokenTally::default();
    let mut bands = BTreeMap::new();
    for (band, tally) in &a.context_bands {
        let more = beyond(tally, b.context_bands.get(band).unwrap_or(&none));
        if more.total() > 0 {
            bands.insert(*band, more);
        }
    }
    TokenTally {
        input: difference(a.input, b.input),
        cache_write: difference(a.cache_write, b.cache_write),
        cache_read: difference(a.cache_read, b.cache_read),
        output: difference(a.output, b.output),
        cache_write1h: difference(a.cache_write1h, b.cache_write1h),
        replies_without_cache_fields: difference(
            a.replies_without_cache_fields,
            b.replies_without_cache_fields,
        ),
        context_bands: bands,
    }
}

fn raise_models(held: &mut BTreeMap<String, ByModel>, seen: &BTreeMap<String, ByModel>) {
    for (key, models) in seen {
        let at = held.entry(key.clone()).or_default();
        for (model, tally) in models {
            match at.get_mut(model) {
                Some(high) => *high = highest(high, tally),
                None => {
                    at.insert(model.clone(), tally.clone());
                }
            }
        }
    }
}

fn raise_count(held: &mut Counts, key: &str, count: i64) {
    let high = held.entry(key.to_owned()).or_insert(0);
    *high = (*high).max(count);
}

fn zone_name(calendar: LedgerCalendar) -> String {
    calendar
        .tz()
        .map_or_else(String::new, |zone| zone.name().to_owned())
}

fn day_key(at: Instant, calendar: LedgerCalendar) -> String {
    calendar.local(at).format("%Y-%m-%d").to_string()
}

fn date_of(day: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
}

/// A quarter-hour's key: its UTC quarter index since 1970.
fn slot_key(start: Instant) -> String {
    start.timestamp().div_euclid(900).to_string()
}

fn start_of_slot(key: &str) -> Option<Instant> {
    Instant::from_timestamp(key.parse::<i64>().ok()?.checked_mul(900)?, 0)
}

/// A quarter-hour's local day now.
fn day_of_slot(key: &str, calendar: LedgerCalendar) -> String {
    start_of_slot(key).map_or_else(|| key.to_owned(), |start| day_key(start, calendar))
}

fn combine_day(days: &mut BTreeMap<Instant, LedgerDay>, date: Instant, added: &LedgerDay) {
    let Some(day) = days.get_mut(&date) else {
        days.insert(date, added.clone());
        return;
    };
    day.tokens = adding_tokens(day.tokens, added.tokens);
    day.cost += added.cost;
    day.unpriced_tokens = adding_tokens(day.unpriced_tokens, added.unpriced_tokens);
    for (model, &n) in &added.models {
        let held = day.models.entry(model.clone()).or_insert(0);
        *held = adding_tokens(*held, n);
    }
    day.tally = day.tally.clone() + added.tally.clone();
    for (model, tally) in &added.model_tallies {
        let held = day.model_tallies.entry(model.clone()).or_default();
        *held = held.clone() + tally.clone();
    }
    for (model, &cost) in &added.model_costs {
        let held = day.model_costs.entry(model.clone()).or_default();
        *held = *held + cost;
    }
    for (model, &n) in &added.model_unclassified_tokens {
        let held = day
            .model_unclassified_tokens
            .entry(model.clone())
            .or_insert(0);
        *held = adding_tokens(*held, n);
    }
}

fn combine_slot(slots: &mut BTreeMap<Instant, LedgerSlot>, added: &LedgerSlot) {
    let Some(slot) = slots.get_mut(&added.start) else {
        slots.insert(added.start, added.clone());
        return;
    };
    slot.tokens = adding_tokens(slot.tokens, added.tokens);
    slot.cost += added.cost;
    slot.unpriced_tokens = adding_tokens(slot.unpriced_tokens, added.unpriced_tokens);
    for (model, tally) in &added.models {
        let held = slot.models.entry(model.clone()).or_default();
        *held = held.clone() + tally.clone();
    }
    for (model, &cost) in &added.model_costs {
        *slot.model_costs.entry(model.clone()).or_insert(0.0) += cost;
    }
}

/// Ascending, with the quiet days between filled in.
fn calendar_days(days: &BTreeMap<Instant, LedgerDay>, calendar: LedgerCalendar) -> Vec<LedgerDay> {
    let (Some(&first), Some(&last)) = (days.keys().next(), days.keys().next_back()) else {
        return Vec::new();
    };
    let mut filled = Vec::new();
    let mut cursor = first;
    while cursor <= last {
        filled.push(
            days.get(&cursor)
                .cloned()
                .unwrap_or_else(|| LedgerDay::new(cursor, 0, 0.0, 0, BTreeMap::new())),
        );
        match calendar.add_one_day(cursor) {
            Some(next) if next > cursor => cursor = calendar.start_of_day(next),
            _ => break,
        }
    }
    filled
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
