//! What DeepSeek's and OpenCode's web consoles recorded for the whole account,
//! as a ledger. Swift's `DeepSeekConsole`, `OpenCodeConsole`,
//! `OpenCodeConsolePager` and `OpenCodeConsoleHistory`.
use crate::usage_ledger::{
    LedgerCalendar, LedgerDay, LedgerOrigin, LedgerSlot, UsageLedger, adding_tokens,
};
use chrono::Offset;
use chrono::TimeZone;
use pulse_model::Instant;
use pulse_platform::{Env, Request, Response};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Mutex,
    time::Duration,
};

use crate::tokens::TokenTally;

/// A fresh answer is reused this long, in seconds.
const FRESH: i64 = 60;

#[derive(Clone)]
pub enum Read {
    Answered(Box<UsageLedger>),
    SignedOut,
    Failed,
}

fn fingerprint(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn millis(at: i64) -> Option<Instant> {
    chrono::DateTime::from_timestamp_millis(at)
}

async fn get(env: &Env, url: String, headers: &[(&str, &str)]) -> Option<Response> {
    let mut request = Request::get(url);
    request.timeout = Duration::from_secs(20);
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    for (name, value) in headers {
        request.headers.insert((*name).into(), (*value).into());
    }
    env.http.send(request).await.ok()
}

// DeepSeek

/// The console's own "last 30 days": today and the twenty-nine before it.
const DEEPSEEK_DAYS: i64 = 30;

#[derive(Default)]
struct DeepSeekCache(Mutex<Option<(String, Instant, Read)>>);

/// Number or text; unreadable or absurd is nothing, never 0.
fn figure(value: &Option<Value>) -> Option<f64> {
    let read = match value.as_ref()? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    };
    read.filter(|read| read.is_finite() && read.abs() < 1e15)
}

#[derive(Deserialize)]
struct Envelope<Body> {
    code: Option<i64>,
    data: Option<Inner<Body>>,
}

#[derive(Deserialize)]
struct Inner<Body> {
    biz_code: Option<i64>,
    biz_data: Option<Body>,
}

#[derive(Deserialize)]
struct Amount {
    bucket: Option<f64>,
    series: Option<Vec<AmountSeries>>,
}

#[derive(Deserialize)]
struct AmountSeries {
    model: Option<String>,
    buckets: Option<Vec<AmountBucket>>,
}

#[derive(Deserialize)]
struct AmountBucket {
    time: f64,
    usage: Option<BTreeMap<String, Value>>,
}

#[derive(Deserialize)]
struct Cost {
    data: Option<Vec<Purse>>,
}

#[derive(Deserialize)]
struct Purse {
    currency: Option<String>,
    series: Option<Vec<CostSeries>>,
}

#[derive(Deserialize)]
struct CostSeries {
    buckets: Option<Vec<CostBucket>>,
}

#[derive(Deserialize)]
struct CostBucket {
    time: f64,
    cost: Option<Value>,
}

enum Refused {
    SignedOut,
    Failed,
}

async fn deep_seek_get<Body: DeserializeOwned>(
    env: &Env,
    path: &str,
    query: &str,
    token: &str,
) -> Result<Body, Refused> {
    let bearer = format!("Bearer {token}");
    let url = format!("https://platform.deepseek.com{path}?{query}");
    let reply = get(env, url, &[("Authorization", &bearer)])
        .await
        .ok_or(Refused::Failed)?;
    match reply.status {
        200 => {}
        // Only 401: a refused token answers 200 with a 400xx code, and a 403
        // is the firewall, which a new sign-in cannot fix.
        401 => return Err(Refused::SignedOut),
        _ => return Err(Refused::Failed),
    }
    let envelope: Envelope<Body> =
        serde_json::from_slice(&reply.body).map_err(|_| Refused::Failed)?;
    if let Some(code) = envelope.code.filter(|code| *code != 0) {
        return Err(if (40_000..40_100).contains(&code) {
            Refused::SignedOut
        } else {
            Refused::Failed
        });
    }
    envelope
        .data
        .filter(|data| data.biz_code.unwrap_or(0) == 0)
        .and_then(|data| data.biz_data)
        .ok_or(Refused::Failed)
}

/// `tz` is whole hours in seconds. A zone off the hour is sent as the hour
/// below with the rest moved into the range, as the console does.
fn deep_seek_range(env: &Env, now: Instant) -> Option<String> {
    let calendar = LedgerCalendar::from_clock(env.clock.as_ref());
    let today = calendar.start_of_day(now);
    let first = calendar.add_days(today, -(DEEPSEEK_DAYS - 1))?;
    let end = calendar.add_days(today, 1)?;
    let offset = i64::from(
        env.clock
            .zone()
            .offset_from_utc_datetime(&now.naive_utc())
            .fix()
            .local_minus_utc(),
    );
    let hours = offset.div_euclid(3600) * 3600;
    let rest = offset - hours;
    Some(format!(
        "start={}&end={}&tz={hours}",
        first.timestamp() + rest,
        end.timestamp() + rest
    ))
}

/// Yuan and dollars cannot be added or picked by amount: the currency chosen
/// for the ring, else the first with any money, else the first.
fn purse<'a>(cost: &'a Cost, preferred: Option<&str>) -> Option<&'a Purse> {
    let purses: Vec<&Purse> = cost
        .data
        .iter()
        .flatten()
        .filter(|purse| purse.currency.as_deref().is_some_and(|c| !c.is_empty()))
        .collect();
    let has_money = |purse: &Purse| {
        purse
            .series
            .iter()
            .flatten()
            .flat_map(|series| series.buckets.iter().flatten())
            .any(|bucket| figure(&bucket.cost).is_some_and(|cost| cost > 0.))
    };
    let chosen = preferred.and_then(|code| {
        purses
            .iter()
            .copied()
            .find(|purse| purse.currency.as_deref() == Some(code))
    });
    chosen
        .filter(|purse| has_money(purse))
        .or_else(|| purses.iter().copied().find(|purse| has_money(purse)))
        .or(chosen)
        .or_else(|| purses.first().copied())
}

fn deep_seek_ledger(
    calendar: LedgerCalendar,
    now: Instant,
    amount: &Amount,
    cost: &Cost,
    preferred: Option<&str>,
) -> UsageLedger {
    // A bucket's middle, not its start: across a clock change a start sits an
    // hour off midnight.
    let half = amount.bucket.filter(|width| *width > 0.).unwrap_or(86_400.) / 2.;
    let day =
        |time: f64| millis(((time + half) * 1000.) as i64).map(|at| calendar.start_of_day(at));
    let mut tallies: BTreeMap<Instant, BTreeMap<String, TokenTally>> = BTreeMap::new();
    for series in amount.series.iter().flatten() {
        let model = series.model.clone().unwrap_or_default();
        for bucket in series.buckets.iter().flatten() {
            let (Some(usage), Some(date)) = (&bucket.usage, day(bucket.time)) else {
                continue;
            };
            let count = |name: &str| figure(&usage.get(name).cloned()).unwrap_or(0.).max(0.) as i64;
            let kinds = TokenTally {
                input: count("PROMPT_CACHE_MISS_TOKEN"),
                cache_read: count("PROMPT_CACHE_HIT_TOKEN"),
                output: count("RESPONSE_TOKEN"),
                ..TokenTally::default()
            };
            if kinds.total() == 0 {
                continue;
            }
            let held = tallies
                .entry(date)
                .or_default()
                .entry(model.clone())
                .or_default();
            *held = held.checked_add(&kinds).unwrap_or_else(|| held.clone());
        }
    }
    let purse = purse(cost, preferred);
    let mut money: BTreeMap<Instant, f64> = BTreeMap::new();
    for series in purse
        .and_then(|purse| purse.series.as_ref())
        .into_iter()
        .flatten()
    {
        for bucket in series.buckets.iter().flatten() {
            let charged = figure(&bucket.cost).filter(|charged| *charged != 0.);
            if let (Some(charged), Some(date)) = (charged, day(bucket.time)) {
                *money.entry(date).or_default() += charged;
            }
        }
    }
    let today = calendar.start_of_day(now);
    let mut days = Vec::new();
    let mut date = calendar
        .add_days(today, -(DEEPSEEK_DAYS - 1))
        .unwrap_or(today);
    while date <= today {
        let models = tallies.get(&date).cloned().unwrap_or_default();
        let tally = models.values().fold(TokenTally::default(), |sum, next| {
            sum.checked_add(next).unwrap_or(sum)
        });
        let named: BTreeMap<String, TokenTally> = models
            .into_iter()
            .filter(|(name, _)| !name.is_empty())
            .collect();
        let mut entry = LedgerDay::new(
            date,
            tally.total(),
            money.get(&date).copied().unwrap_or(0.),
            0,
            named
                .iter()
                .map(|(name, t)| (name.clone(), t.total()))
                .collect(),
        );
        entry.tally = tally;
        entry.model_tallies = named;
        days.push(entry);
        let Some(next) = calendar.add_days(date, 1) else {
            break;
        };
        date = next;
    }
    let mut ledger = UsageLedger::empty();
    // No money at all: tokens alone, with no "$0.00" claiming it was free.
    ledger.origin = if purse.is_none() {
        LedgerOrigin::ProviderStatistics
    } else {
        LedgerOrigin::ProviderLogs
    };
    ledger.currency = purse.and_then(|purse| purse.currency.clone());
    ledger.has_aggregate_timing = true;
    ledger.earliest = days
        .iter()
        .find(|day| day.tokens > 0 || day.cost != 0.)
        .map(|day| day.date);
    ledger.days = days;
    ledger
}

/// Today and the twenty-nine days before it, for every key and machine.
pub async fn deep_seek(env: &Env, token: &str, currency: Option<&str>) -> Read {
    let cache = env.runtime.shared::<DeepSeekCache>();
    let now = env.clock.now();
    let asked = fingerprint(&format!("{token}\n{}", currency.unwrap_or_default()));
    let held = |cache: &DeepSeekCache| {
        let held = cache.0.lock().unwrap_or_else(|e| e.into_inner());
        held.as_ref()
            .filter(|(key, at, _)| *key == asked && (now - *at).num_seconds() < FRESH)
            .map(|(_, _, read)| read.clone())
    };
    // Any outcome, so that a refused token is not asked again at once.
    if let Some(read) = held(&cache) {
        return read;
    }
    let Some(query) = deep_seek_range(env, now) else {
        return Read::Failed;
    };
    let (amount, cost) = tokio::join!(
        deep_seek_get::<Amount>(env, "/api/v0/usage/by_api_key/amount", &query, token),
        deep_seek_get::<Cost>(env, "/api/v0/usage/by_api_key/cost", &query, token),
    );
    let read = match (amount, cost) {
        (Ok(amount), Ok(cost)) => {
            let calendar = LedgerCalendar::from_clock(env.clock.as_ref());
            Read::Answered(Box::new(deep_seek_ledger(
                calendar, now, &amount, &cost, currency,
            )))
        }
        (Err(Refused::SignedOut), _) | (_, Err(Refused::SignedOut)) => Read::SignedOut,
        _ => Read::Failed,
    };
    *cache.0.lock().unwrap_or_else(|e| e.into_inner()) = Some((asked, now, read.clone()));
    read
}

// OpenCode

const LOG_FILE: &str = "opencode-console-log.json";
/// The console keeps 30 days; one more is asked so that a month's chart starts
/// on a whole day. In milliseconds.
const SPAN: i64 = 31 * 86_400_000;
/// How far behind the last read the next one starts: a request still running
/// then began before it, and its counts are only known once it ends.
const OVERLAP: i64 = 15 * 60_000;
const PAGE_SIZE: usize = 100;
/// More than six requests at once slowed the console.
const CONCURRENT: usize = 6;
/// Over a whole read. A history needing more is partial and resumed next time.
const PAGE_LIMIT: usize = 200;
const RETRY: Duration = Duration::from_secs(1);

/// Only what a ledger needs: each entry also carries the request's city, the
/// key's id and headers, which are never read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    started_at: f64,
    product: Option<String>,
    model: Option<String>,
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    cache_read_tokens: Option<i64>,
    cache_write_tokens: Option<i64>,
    /// Dollars as charged; absent if it failed before anything was spent.
    cost: Option<f64>,
}

impl Item {
    /// Input is fresh input; cache reads are counted beside it.
    fn tally(&self) -> TokenTally {
        TokenTally {
            input: self.input_tokens.unwrap_or(0),
            cache_write: self.cache_write_tokens.unwrap_or(0),
            cache_read: self.cache_read_tokens.unwrap_or(0),
            output: self.output_tokens.unwrap_or(0),
            ..TokenTally::default()
        }
    }
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    items: Vec<Item>,
    next_cursor: Option<String>,
}

enum Reply {
    Page(Page),
    SignedOut,
    Failed,
}

/// Milliseconds, both ends included.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Range {
    since: i64,
    until: i64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Saved {
    org: String,
    items: Vec<Item>,
    complete: bool,
    pending: Vec<Range>,
    checked_through: Option<i64>,
}

async fn fetch_page(
    env: Env,
    cookie: String,
    org: String,
    range: Range,
    cursor: Option<String>,
    retry: Duration,
) -> Reply {
    let mut url = url::Url::parse("https://opencode.ai/console/api/request-logs")
        .unwrap_or_else(|_| unreachable!("a fixed address"));
    {
        let mut query = url.query_pairs_mut();
        query
            .append_pair("since", &range.since.to_string())
            .append_pair("category", "inference")
            .append_pair("limit", &PAGE_SIZE.to_string())
            .append_pair("until", &range.until.to_string());
        if let Some(cursor) = &cursor {
            query.append_pair("cursor", cursor);
        }
    }
    let headers = [("Cookie", cookie.as_str()), ("x-org-id", org.as_str())];
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(retry * attempt).await;
        }
        let Some(reply) = get(&env, url.to_string(), &headers).await else {
            continue;
        };
        match reply.status {
            200 => {}
            401 | 403 => return Reply::SignedOut,
            _ => continue,
        }
        match serde_json::from_slice(&reply.body) {
            Ok(page) => return Reply::Page(page),
            Err(_) if reply.body.iter().take(64).any(|byte| *byte == b'<') => {
                return Reply::SignedOut;
            }
            Err(_) => {}
        }
    }
    Reply::Failed
}

/// A page says which interval is covered and how dense its older edge is.
/// About one more page of time is split off there, so that quiet weeks cost
/// one request and a busy day several at once.
fn split(range: Range, items: &[Item]) -> Option<[Range; 2]> {
    let dates: Vec<i64> = items
        .iter()
        .map(|item| item.started_at.round() as i64)
        .collect();
    if !dates
        .iter()
        .all(|at| (range.since..=range.until).contains(at))
    {
        return None;
    }
    let (oldest, newest) = (*dates.iter().min()?, *dates.iter().max()?);
    if oldest <= range.since || oldest >= range.until {
        return None;
    }
    let width = newest - oldest;
    let pivot = oldest.checked_sub(width)?;
    (width >= 1000 && pivot > range.since && pivot < oldest).then_some([
        Range {
            since: pivot,
            until: oldest,
        },
        Range {
            since: range.since,
            until: pivot,
        },
    ])
}

struct Walk {
    pending: Vec<Range>,
    signed_out: bool,
    failed: bool,
}

struct Job {
    range: Range,
    cursor: Option<String>,
    seen: BTreeSet<String>,
}

async fn walk(
    env: &Env,
    cookie: &str,
    org: &str,
    ranges: &[Range],
    retry: Duration,
    items: &mut HashMap<String, Item>,
) -> Walk {
    let job = |range| Job {
        range,
        cursor: None,
        seen: BTreeSet::new(),
    };
    let mut queue: std::collections::VecDeque<Job> = ranges.iter().copied().map(job).collect();
    let mut tasks = tokio::task::JoinSet::new();
    let mut active = HashMap::new();
    let mut issued = 0;
    let mut pending = Vec::new();
    let (mut saw, mut failed) = (false, false);
    loop {
        while active.len() < CONCURRENT && issued < PAGE_LIMIT {
            let Some(next) = queue.pop_front() else {
                break;
            };
            let fetch = fetch_page(
                env.clone(),
                cookie.to_owned(),
                org.to_owned(),
                next.range,
                next.cursor.clone(),
                retry,
            );
            let number = issued;
            issued += 1;
            active.insert(number, next);
            tasks.spawn(async move { (number, fetch.await) });
        }
        let Some(done) = tasks.join_next().await else {
            break;
        };
        // A task that broke leaves its range in `active`, which is pending.
        let Ok((number, reply)) = done else {
            continue;
        };
        let Some(mut held) = active.remove(&number) else {
            continue;
        };
        match reply {
            Reply::SignedOut => {
                return Walk {
                    pending: ranges.to_vec(),
                    signed_out: true,
                    failed: false,
                };
            }
            Reply::Failed => {
                pending.push(held.range);
                failed = true;
            }
            Reply::Page(page) => {
                saw |= !page.items.is_empty();
                for item in &page.items {
                    items.insert(item.id.clone(), item.clone());
                }
                let cursor = page
                    .next_cursor
                    .filter(|cursor| !cursor.is_empty() && !page.items.is_empty());
                let Some(cursor) = cursor else {
                    continue;
                };
                if !held.seen.insert(cursor.clone()) {
                    pending.push(held.range);
                } else if let Some(ranges) = split(held.range, &page.items) {
                    queue.extend(ranges.into_iter().map(job));
                } else {
                    // A burst in one millisecond cannot be split by time.
                    held.cursor = Some(cursor);
                    queue.push_back(held);
                }
            }
        }
    }
    pending.extend(active.values().map(|job| job.range));
    pending.extend(queue.iter().map(|job| job.range));
    Walk {
        pending,
        signed_out: false,
        failed: failed && !saw,
    }
}

/// **Go only**: the console logs every product, but the ring is the Go plan's.
fn open_code_ledger(
    calendar: LedgerCalendar,
    now: Instant,
    items: &HashMap<String, Item>,
) -> UsageLedger {
    let start = millis(now.timestamp_millis() - SPAN)
        .map(|at| calendar.start_of_day(at))
        .unwrap_or(now);
    let mut ids: Vec<&String> = items.keys().collect();
    ids.sort();
    let mut by_day: BTreeMap<Instant, LedgerDay> = BTreeMap::new();
    let mut by_slot: BTreeMap<Instant, LedgerSlot> = BTreeMap::new();
    let mut unpriced_models = BTreeSet::new();
    let mut earliest: Option<Instant> = None;
    let add = |held: &mut TokenTally, next: &TokenTally| {
        *held = held.checked_add(next).unwrap_or_else(|| held.clone());
    };
    for item in ids.iter().filter_map(|id| items.get(*id)) {
        let tally = item.tally();
        let Some(at) = millis(item.started_at.round() as i64) else {
            continue;
        };
        // Negative or overflowing counts are the console's error, not usage.
        if item.product.as_deref() != Some("go")
            || at < start
            || at > now
            || tally.checked_total().is_none()
        {
            continue;
        }
        earliest = Some(earliest.map_or(at, |held| held.min(at)));
        let quarter = millis(item.started_at.round() as i64 / 900_000 * 900_000).unwrap_or(at);
        let slot = by_slot.entry(quarter).or_insert_with(|| LedgerSlot {
            start: quarter,
            tokens: 0,
            cost: 0.,
            unpriced_tokens: 0,
            models: BTreeMap::new(),
            timings: BTreeMap::new(),
            model_costs: BTreeMap::new(),
        });
        let date = calendar.start_of_day(at);
        let day = by_day
            .entry(date)
            .or_insert_with(|| LedgerDay::new(date, 0, 0., 0, BTreeMap::new()));
        let cost = item.cost.unwrap_or(0.);
        slot.tokens = adding_tokens(slot.tokens, tally.total());
        slot.cost += cost;
        day.tokens = adding_tokens(day.tokens, tally.total());
        day.cost += cost;
        add(&mut day.tally, &tally);
        if item.cost.is_none() {
            slot.unpriced_tokens = adding_tokens(slot.unpriced_tokens, tally.total());
            day.unpriced_tokens = adding_tokens(day.unpriced_tokens, tally.total());
            if let Some(model) = item.model.as_ref().filter(|_| tally.total() > 0) {
                unpriced_models.insert(model.clone());
            }
        }
        if let Some(model) = &item.model {
            add(slot.models.entry(model.clone()).or_default(), &tally);
            let count = day.models.entry(model.clone()).or_default();
            *count = adding_tokens(*count, tally.total());
            add(day.model_tallies.entry(model.clone()).or_default(), &tally);
        }
    }
    let today = calendar.start_of_day(now);
    let mut days = Vec::new();
    let mut date = start;
    while date <= today {
        days.push(
            by_day
                .remove(&date)
                .unwrap_or_else(|| LedgerDay::new(date, 0, 0., 0, BTreeMap::new())),
        );
        let Some(next) = calendar.add_days(date, 1) else {
            break;
        };
        date = next;
    }
    let mut ledger = UsageLedger::empty();
    ledger.origin = LedgerOrigin::ProviderLogs;
    ledger.days = days;
    ledger.earliest = earliest;
    ledger.unpriced_models = unpriced_models.into_iter().collect();
    ledger.slots = by_slot.into_values().collect();
    ledger
}

/// The workspace's log, kept on disk so that only what is new is asked for.
pub async fn open_code(env: &Env, cookie: &str) -> Read {
    open_code_retrying(env, cookie, RETRY).await
}

async fn open_code_retrying(env: &Env, cookie: &str, retry: Duration) -> Read {
    let org = match pulse_providers::console_workspace(env, cookie).await {
        Ok(org) => org,
        Err(true) => return Read::SignedOut,
        Err(false) => return Read::Failed,
    };
    let saved: Saved = env
        .storage
        .load(LOG_FILE)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .filter(|saved: &Saved| saved.org == org)
        .unwrap_or_default();
    let now = env.clock.now();
    let at = now.timestamp_millis();
    let calendar = LedgerCalendar::from_clock(env.clock.as_ref());
    let mut items: HashMap<String, Item> = saved
        .items
        .into_iter()
        .map(|item| (item.id.clone(), item))
        .collect();
    let complete = saved.complete && saved.pending.is_empty();
    let snapshot = |items: &HashMap<String, Item>, complete: bool| {
        let mut ledger = open_code_ledger(calendar, now, items);
        ledger.has_partial_counts = !complete;
        Read::Answered(Box::new(ledger))
    };
    if complete
        && saved
            .checked_through
            .is_some_and(|checked| at >= checked && at - checked < FRESH * 1000)
    {
        return snapshot(&items, true);
    }
    let horizon = at - SPAN;
    let ranges = if !complete && saved.pending.is_empty() {
        vec![Range {
            since: horizon,
            until: at,
        }]
    } else {
        let latest = saved
            .checked_through
            .or_else(|| items.values().map(|item| item.started_at as i64).max())
            .unwrap_or(horizon);
        std::iter::once(Range {
            since: horizon.max(latest.min(at) - OVERLAP),
            until: at,
        })
        .chain(saved.pending.iter().filter_map(|range| {
            let range = Range {
                since: horizon.max(range.since),
                until: at.min(range.until),
            };
            (range.since <= range.until).then_some(range)
        }))
        .collect()
    };
    let walked = walk(env, cookie, &org, &ranges, retry, &mut items).await;
    if walked.signed_out {
        return Read::SignedOut;
    }
    let complete = walked.pending.is_empty() && !walked.failed;
    items.retain(|_, item| item.started_at as i64 >= horizon - 86_400_000);
    let kept = Saved {
        org,
        items: items.values().cloned().collect(),
        complete,
        pending: walked.pending,
        checked_through: Some(at),
    };
    if let Ok(bytes) = serde_json::to_vec(&kept) {
        env.storage.save(LOG_FILE, Some(bytes));
    }
    if walked.failed && items.is_empty() {
        return Read::Failed;
    }
    snapshot(&items, complete)
}

/// The records of a sign-in that was removed or replaced.
pub fn forget_open_code(env: &Env) {
    env.storage.save(LOG_FILE, None);
}

#[cfg(test)]
#[path = "console_history_tests.rs"]
mod tests;
