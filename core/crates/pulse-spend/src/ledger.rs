//! Swift's `AgentUsageLedger.build`: decoded records into the same priced
//! ledger every other reader makes.
use crate::{AgentUsageRecord, TokenTally};
use pulse_engine::{
    Instant, ModelPriceLookup, PriceTable,
    usage_ledger::{
        Buckets, LedgerCalendar, LedgerDay, LedgerOrigin, LedgerSession, LedgerSlot, SessionDay,
        SlotTimings, TokenCountSum, UsageLedger, UsageLedgerReader, UsageProject,
    },
};
use std::collections::{BTreeMap, BTreeSet, HashSet};

type Totals = (i64, f64, i64);

fn add(total: &mut Totals, tokens: i64, cost: f64, unpriced: i64) {
    total.0 = total.0.saturating_add(tokens);
    total.1 += cost;
    total.2 = total.2.saturating_add(unpriced);
}

struct Running {
    totals: Totals,
    start: Instant,
    end: Instant,
    name: Option<String>,
    title: Option<String>,
    project: Option<UsageProject>,
    has_aggregate: bool,
    slots: BTreeMap<String, Totals>,
    days: BTreeMap<Instant, Totals>,
}

fn non_blank(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.trim().is_empty())
}

fn merge(buckets: &mut Buckets, key: &str, model: &str, tally: &TokenTally) {
    let held = buckets
        .entry(key.to_owned())
        .or_default()
        .entry(model.to_owned())
        .or_default();
    *held = held.clone() + tally.clone();
}

fn count_unknown<K: Ord>(
    map: &mut BTreeMap<K, BTreeMap<String, i64>>,
    key: K,
    model: &str,
    n: i64,
) {
    let held = map
        .entry(key)
        .or_default()
        .entry(model.to_owned())
        .or_insert(0);
    *held = held.saturating_add(n);
}

#[allow(clippy::too_many_lines)]
pub fn build(
    records: &[AgentUsageRecord],
    prices: &PriceTable,
    namespace: &str,
    vendor: Option<&str>,
    calendar: LedgerCalendar,
    origin: LedgerOrigin,
) -> UsageLedger {
    let mut known_buckets = Buckets::new();
    let mut event_buckets = Buckets::new();
    let mut event_unknown: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    let mut day_unknown: BTreeMap<Instant, BTreeMap<String, i64>> = BTreeMap::new();
    let mut seen: HashSet<&str> = HashSet::new();
    let mut sessions: BTreeMap<String, Running> = BTreeMap::new();
    let mut has_aggregate_timing = false;
    let mut has_partial_counts = false;
    let mut accepted_models: BTreeSet<String> = BTreeSet::new();
    let mut accepted_total = TokenCountSum::default();
    let mut silent_replies = 0i64;
    let mut lookup = ModelPriceLookup::new(prices);

    for record in records {
        let Some(model) = non_blank(Some(&record.model)) else {
            continue;
        };
        let tally = &record.tally;
        let extra = record.unclassified_tokens;
        let Some(known) = tally.checked_total() else {
            continue;
        };
        let Some(total) = TokenTally::checked_sum(&[known, extra]).filter(|n| *n > 0) else {
            continue;
        };
        if !tally.has_valid_subsets() {
            continue;
        }
        let Some(replies) =
            TokenTally::checked_sum(&[silent_replies, tally.replies_without_cache_fields])
        else {
            continue;
        };
        let duplicate = non_blank(record.deduplication_id.as_deref());
        if duplicate.is_some_and(|id| seen.contains(id)) {
            continue;
        }
        let key = calendar.slot_key(record.timestamp);
        let Some(day) = calendar
            .slot_date(&key)
            .map(|start| calendar.start_of_day(start))
        else {
            continue;
        };
        if !accepted_total.add(Some(total)) {
            continue;
        }
        if let Some(id) = duplicate {
            seen.insert(id);
        }
        silent_replies = replies;
        accepted_models.insert(model.to_owned());

        if known > 0 {
            merge(&mut known_buckets, &key, model, tally);
            if !record.is_aggregate {
                merge(&mut event_buckets, &key, model, tally);
            }
        }
        if extra > 0 {
            count_unknown(&mut day_unknown, day, model, extra);
            if !record.is_aggregate {
                count_unknown(&mut event_unknown, key.clone(), model, extra);
            }
        }
        has_aggregate_timing |= record.is_aggregate;
        has_partial_counts |= record.is_partial;

        let Some(session) = non_blank(record.session_id.as_deref()) else {
            continue;
        };
        let price = lookup.price(model, vendor);
        let money = price
            .as_ref()
            .map_or(0.0, |p| record.tally.cost_breakdown(p).total());
        let unpriced = if price.is_none() { total } else { extra };
        let name = non_blank(record.session_name.as_deref());
        let title = non_blank(record.title.as_deref());
        let project = UsageProject::new(record.project.as_deref());
        let running = sessions
            .entry(session.to_owned())
            .or_insert_with(|| Running {
                totals: (0, 0.0, 0),
                start: record.timestamp,
                end: record.timestamp,
                name: None,
                title: None,
                project: None,
                has_aggregate: false,
                slots: BTreeMap::new(),
                days: BTreeMap::new(),
            });
        add(&mut running.totals, total, money, unpriced);
        running.start = running.start.min(record.timestamp);
        running.end = running.end.max(record.timestamp);
        if running.name.is_none() {
            running.name = name.map(str::to_owned);
        }
        if running.title.is_none() {
            running.title = title.map(str::to_owned);
        }
        if running.project.is_none() {
            running.project = project;
        }
        add(running.days.entry(day).or_default(), total, money, unpriced);
        if record.is_aggregate {
            running.has_aggregate = true;
        } else {
            add(
                running.slots.entry(key).or_default(),
                total,
                money,
                unpriced,
            );
        }
    }

    if known_buckets.is_empty() && day_unknown.is_empty() {
        return UsageLedger::empty();
    }
    let timings = SlotTimings::new();
    let mut ledger = UsageLedgerReader::price(&known_buckets, prices, calendar, vendor, &timings);

    let mut unpriced: BTreeSet<String> = ledger.unpriced_models.iter().cloned().collect();
    for model in &accepted_models {
        if let Some(price) = lookup.price(model, vendor) {
            if let Some(name) = price.name {
                ledger.model_names.insert(model.clone(), name);
            }
        } else {
            unpriced.insert(model.clone());
        }
    }
    ledger.unpriced_models = unpriced.into_iter().collect();

    let priced_events =
        UsageLedgerReader::price(&event_buckets, prices, calendar, vendor, &timings);
    let mut slots: BTreeMap<Instant, LedgerSlot> = priced_events
        .slots
        .iter()
        .map(|slot| (slot.start, slot.clone()))
        .collect();
    for (key, models) in &event_unknown {
        let Some(start) = calendar.slot_date(key) else {
            continue;
        };
        let extra = models.values().fold(0i64, |a, &b| a.saturating_add(b));
        let slot = slots
            .entry(start)
            .or_insert_with(|| LedgerSlot::new(start, 0, 0.0));
        slot.tokens = slot.tokens.saturating_add(extra);
        slot.unpriced_tokens = slot.unpriced_tokens.saturating_add(extra);
        slot.timings.clear();
    }
    ledger.slots = slots.into_values().collect();

    let mut by_date: BTreeMap<Instant, LedgerDay> =
        ledger.days.drain(..).map(|day| (day.date, day)).collect();
    for (date, models) in &day_unknown {
        let day = by_date
            .entry(*date)
            .or_insert_with(|| LedgerDay::new(*date, 0, 0.0, 0, BTreeMap::new()));
        let mut extra = 0i64;
        for (model, &n) in models {
            let held = day.models.entry(model.clone()).or_insert(0);
            *held = held.saturating_add(n);
            let held = day
                .model_unclassified_tokens
                .entry(model.clone())
                .or_insert(0);
            *held = held.saturating_add(n);
            extra = extra.saturating_add(n);
        }
        day.tokens = day.tokens.saturating_add(extra);
        day.unpriced_tokens = day.unpriced_tokens.saturating_add(extra);
    }
    let (Some(&first), Some(&last)) = (by_date.keys().next(), by_date.keys().next_back()) else {
        return UsageLedger::empty();
    };
    let mut days = Vec::new();
    let mut cursor = first;
    while cursor <= last {
        days.push(
            by_date
                .get(&cursor)
                .cloned()
                .unwrap_or_else(|| LedgerDay::new(cursor, 0, 0.0, 0, BTreeMap::new())),
        );
        match calendar.add_one_day(cursor) {
            Some(next) if next > cursor => cursor = next,
            _ => break,
        }
    }
    ledger.days = days;
    ledger.earliest = Some(first);
    ledger.has_aggregate_timing = has_aggregate_timing;
    ledger.has_partial_counts = has_partial_counts
        || accepted_total.is_partial
        || ledger.has_partial_counts
        || priced_events.has_partial_counts;
    ledger.origin = origin;
    let mut rows: Vec<LedgerSession> = sessions
        .into_iter()
        .map(|(id, running)| LedgerSession {
            id: format!("{namespace}#{id}"),
            name: running.name.unwrap_or(id),
            title: running.title,
            is_review: false,
            project: running.project,
            start: running.start,
            end: running.end,
            tokens: running.totals.0,
            cost: running.totals.1,
            unpriced_tokens: running.totals.2,
            slots: if running.has_aggregate {
                vec![]
            } else {
                UsageLedgerReader::session_slots(&running.slots, calendar)
            },
            days: running
                .days
                .into_iter()
                .map(|(date, t)| SessionDay {
                    date,
                    tokens: t.0,
                    cost: t.1,
                    unpriced_tokens: t.2,
                })
                .collect(),
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.end));
    ledger.sessions = rows;
    ledger
}
