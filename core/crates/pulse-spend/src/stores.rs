//! The legacy agent stores (Swift's `OpenCodeStore`, `KimiCLIStore`,
//! `GrokStore` and `DevinCLIStore`), each read straight into a priced ledger.
use crate::{
    TokenTally,
    support::{self, count_or_zero},
};
use pulse_engine::{
    Instant, ModelPriceLookup, PriceTable, swift_date,
    usage_ledger::{
        Buckets, LedgerCalendar, LedgerSession, SlotTimings, TokenCountSum, UsageLedger,
        UsageLedgerReader, UsageProject,
    },
};
use pulse_platform::Files;
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};

pub struct Pricing<'a> {
    pub prices: &'a PriceTable,
    pub calendar: LedgerCalendar,
}

type Totals = (i64, f64, i64);

fn add(total: &mut Totals, tokens: i64, cost: f64, unpriced: i64) {
    total.0 = total.0.saturating_add(tokens);
    total.1 += cost;
    total.2 = total.2.saturating_add(unpriced);
}

fn merge(buckets: &mut Buckets, key: &str, model: &str, tally: &TokenTally) {
    let held = buckets
        .entry(key.to_owned())
        .or_default()
        .entry(model.to_owned())
        .or_default();
    *held = held.clone() + tally.clone();
}

fn finish(
    buckets: &Buckets,
    mut sessions: Vec<LedgerSession>,
    counted: &TokenCountSum,
    pricing: &Pricing<'_>,
    vendor: Option<&str>,
) -> UsageLedger {
    if buckets.is_empty() {
        let mut ledger = UsageLedger::empty();
        ledger.has_partial_counts = counted.is_partial;
        return ledger;
    }
    let mut ledger = UsageLedgerReader::price(
        buckets,
        pricing.prices,
        pricing.calendar,
        vendor,
        &SlotTimings::new(),
    );
    sessions.sort_by_key(|session| std::cmp::Reverse(session.end));
    ledger.sessions = sessions;
    ledger.has_partial_counts |= counted.is_partial;
    ledger
}

/// One session while its requests are added up.
#[derive(Default)]
struct Run {
    totals: Totals,
    first: Option<Instant>,
    last: Option<Instant>,
    slots: BTreeMap<String, Totals>,
}

impl Run {
    fn add(&mut self, at: Instant, key: &str, tokens: i64, cost: f64, unpriced: i64) {
        add(&mut self.totals, tokens, cost, unpriced);
        self.first = Some(self.first.map_or(at, |x| x.min(at)));
        self.last = Some(self.last.map_or(at, |x| x.max(at)));
        add(
            self.slots.entry(key.to_owned()).or_default(),
            tokens,
            cost,
            unpriced,
        );
    }

    fn session(
        &self,
        id: String,
        name: String,
        title: Option<String>,
        project: Option<UsageProject>,
        calendar: LedgerCalendar,
    ) -> Option<LedgerSession> {
        Some(LedgerSession {
            id,
            name,
            title,
            is_review: false,
            project,
            start: self.first?,
            end: self.last?,
            tokens: self.totals.0,
            cost: self.totals.1,
            unpriced_tokens: self.totals.2,
            slots: UsageLedgerReader::session_slots(&self.slots, calendar),
            days: vec![],
        })
    }
}

fn money(
    lookup: &mut ModelPriceLookup<'_>,
    model: &str,
    vendor: Option<&str>,
    tally: &TokenTally,
) -> Option<f64> {
    lookup
        .price(model, vendor)
        .map(|price| tally.cost_breakdown(&price).total())
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_owned()
}

// MARK: - SQLite, read in place

/// A column as `sqlite3_column_text` would hand it over.
fn column_text(row: &rusqlite::Row<'_>, column: usize) -> Option<String> {
    match row.get_ref(column).ok()? {
        ValueRef::Null => None,
        ValueRef::Integer(value) => Some(value.to_string()),
        ValueRef::Real(value) => Some(value.to_string()),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            Some(String::from_utf8_lossy(bytes).into_owned())
        }
    }
}

fn column_bytes(row: &rusqlite::Row<'_>, column: usize) -> Option<Vec<u8>> {
    match row.get_ref(column).ok()? {
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) if !bytes.is_empty() => Some(bytes.to_vec()),
        ValueRef::Integer(value) => Some(value.to_string().into_bytes()),
        ValueRef::Real(value) => Some(value.to_string().into_bytes()),
        _ => None,
    }
}

/// A column as `sqlite3_column_int64` would hand it over.
fn column_int(row: &rusqlite::Row<'_>, column: usize) -> i64 {
    match row.get_ref(column) {
        Ok(ValueRef::Integer(value)) => value,
        Ok(ValueRef::Real(value)) => value as i64,
        Ok(ValueRef::Text(bytes)) => std::str::from_utf8(bytes)
            .ok()
            .and_then(|text| text.trim().parse::<f64>().ok())
            .map_or(0, |value| value as i64),
        _ => 0,
    }
}

/// Calls `row` once per result. A statement that will not prepare yields
/// nothing: a schema mismatch reads as no rows.
fn each(db: &Connection, sql: &str, mut row: impl FnMut(&rusqlite::Row<'_>)) {
    let Ok(mut statement) = db.prepare(sql) else {
        return;
    };
    let Ok(mut rows) = statement.query([]) else {
        return;
    };
    while let Ok(Some(next)) = rows.next() {
        row(next);
    }
}

// MARK: - OpenCode and Kilo CLI

#[derive(Clone, PartialEq, Eq, Hash)]
struct RowKey {
    modern: bool,
    id: String,
    session: String,
    created: i64,
    updated: i64,
    bytes: i64,
}

#[derive(Clone)]
enum Decoded {
    Usage {
        model: String,
        at: Instant,
        tally: TokenTally,
    },
    None,
    Overflow,
}

/// Normalised counters kept between scans, never message bodies.
#[derive(Default)]
pub struct OpenCodeIndex {
    inode: Option<u64>,
    rows: HashMap<RowKey, Decoded>,
    pub bytes_fetched: usize,
}

pub fn open_code(
    files: &dyn Files,
    path: &Path,
    pricing: &Pricing<'_>,
    vendor: Option<&str>,
    index: &mut OpenCodeIndex,
) -> UsageLedger {
    let Some(db) = support::open_in_place(path) else {
        return UsageLedger::empty();
    };
    // Metadata and the selected bodies come from one snapshot.
    if db.execute_batch("BEGIN").is_err() {
        return UsageLedger::empty();
    }
    let inode = files.identity(path);
    let old = if inode.is_some() && index.inode == inode {
        std::mem::take(&mut index.rows)
    } else {
        HashMap::new()
    };
    let mut next = OpenCodeIndex {
        inode,
        rows: HashMap::new(),
        bytes_fetched: index.bytes_fetched,
    };
    let ledger = open_code_build(&db, path, pricing, vendor, &old, &mut next);
    let _ = db.execute_batch("ROLLBACK");
    *index = next;
    ledger
}

#[allow(clippy::too_many_lines)]
fn open_code_build(
    db: &Connection,
    path: &Path,
    pricing: &Pricing<'_>,
    vendor: Option<&str>,
    old: &HashMap<RowKey, Decoded>,
    next: &mut OpenCodeIndex,
) -> UsageLedger {
    // `session_v2` first, then `session` for any it lacks.
    type Meta = (Option<String>, Option<String>, Option<String>);
    let mut meta: HashMap<String, Meta> = HashMap::new();
    for sql in [
        "SELECT id, slug, title, directory FROM session_v2",
        "SELECT id, slug, title, directory FROM session",
    ] {
        each(db, sql, |row| {
            if let Some(id) = column_text(row, 0) {
                meta.entry(id).or_insert_with(|| {
                    (
                        column_text(row, 1),
                        column_text(row, 2),
                        column_text(row, 3),
                    )
                });
            }
        });
    }

    let mut buckets = Buckets::new();
    let mut runs: BTreeMap<String, Run> = BTreeMap::new();
    let mut tallies: BTreeMap<String, TokenTally> = BTreeMap::new();
    let mut lookup = ModelPriceLookup::new(pricing.prices);
    let mut seen: HashSet<String> = HashSet::new();
    let mut counted = TokenCountSum::default();
    for modern in [true, false] {
        let table = if modern { "session_message" } else { "message" };
        let filter = if modern {
            " WHERE type = 'assistant'"
        } else {
            ""
        };
        let fields = support::columns(db, table);
        if !fields.contains("data") {
            continue;
        }
        let id = if fields.contains("id") { "id" } else { "NULL" };
        let mut body = db
            .prepare(&format!("SELECT data FROM {table} WHERE rowid=?"))
            .ok()
            .filter(|_| {
                ["id", "time_created", "time_updated"]
                    .iter()
                    .all(|c| fields.contains(*c))
            });
        let projection = if body.is_some() {
            "rowid, time_created, time_updated, octet_length(data)"
        } else {
            "data"
        };
        let mut overflowed = false;
        each(
            db,
            &format!("SELECT {id}, session_id, {projection} FROM {table}{filter}"),
            |row| {
                let Some(session) = column_text(row, 1) else {
                    return;
                };
                let message = column_text(row, 0);
                if message.as_ref().is_some_and(|m| seen.contains(m)) {
                    return;
                }
                let result = if let Some(body) = body.as_mut() {
                    let updated = column_int(row, 4);
                    let key = message.as_ref().map(|id| RowKey {
                        modern,
                        id: id.clone(),
                        session: session.clone(),
                        created: column_int(row, 3),
                        updated,
                        bytes: column_int(row, 5),
                    });
                    let result = if let Some(hit) = key.as_ref().and_then(|k| old.get(k)) {
                        hit.clone()
                    } else {
                        let data = body
                            .query_row([column_int(row, 2)], |r| Ok(column_bytes(r, 0)))
                            .ok()
                            .flatten();
                        let Some(data) = data else {
                            return;
                        };
                        next.bytes_fetched += data.len();
                        open_code_decode(&data, modern)
                    };
                    if let Some(key) = key
                        && updated > 0
                        && next.rows.len() < 50_000
                    {
                        next.rows.insert(key, result.clone());
                    }
                    result
                } else {
                    let Some(data) = column_bytes(row, 2) else {
                        return;
                    };
                    next.bytes_fetched += data.len();
                    open_code_decode(&data, modern)
                };
                if let Some(message) = message {
                    seen.insert(message);
                }
                match result {
                    Decoded::Usage { model, at, tally } => {
                        let checked = tally.checked_total();
                        if !counted.add(checked) {
                            return;
                        }
                        let Some(total) = checked else {
                            return;
                        };
                        let price = money(&mut lookup, &model, vendor, &tally);
                        let key = pricing.calendar.slot_key(at);
                        merge(&mut buckets, &key, &model, &tally);
                        let unpriced = if price.is_none() { total } else { 0 };
                        runs.entry(session.clone()).or_default().add(
                            at,
                            &key,
                            total,
                            price.unwrap_or(0.0),
                            unpriced,
                        );
                        let held = tallies.entry(session).or_default();
                        *held = held.clone() + tally;
                    }
                    Decoded::Overflow => overflowed = true,
                    Decoded::None => {}
                }
            },
        );
        if overflowed {
            counted.add(None);
        }
    }

    let sessions = runs
        .iter()
        .filter_map(|(id, run)| {
            let info = meta.get(id);
            let mut session = run.session(
                format!("{}#{id}", pulse_platform::path_text(path)),
                info.and_then(|m| m.0.clone()).unwrap_or_else(|| id.clone()),
                info.and_then(|m| m.1.clone()),
                UsageProject::new(info.and_then(|m| m.2.as_deref())),
                pricing.calendar,
            )?;
            session.tokens = tallies.get(id).map_or(0, TokenTally::total);
            Some(session)
        })
        .collect();
    finish(&buckets, sessions, &counted, pricing, vendor)
}

fn open_code_decode(data: &[u8], modern: bool) -> Decoded {
    let Ok(Value::Object(root)) = serde_json::from_slice::<Value>(data) else {
        return Decoded::None;
    };
    if !modern && root.get("role").and_then(Value::as_str) != Some("assistant") {
        return Decoded::None;
    }
    let model = root.get("modelID").and_then(Value::as_str).or_else(|| {
        root.get("model")?
            .as_object()?
            .get("id")
            .and_then(Value::as_str)
    });
    let Some(model) = model else {
        return Decoded::None;
    };
    let Some(counts) = root.get("tokens").and_then(Value::as_object) else {
        return Decoded::None;
    };
    let created = root
        .get("time")
        .and_then(|t| t.get("created"))
        .and_then(support::count)
        .filter(|n| *n > 0);
    let Some(at) = created.and_then(|ms| swift_date::unix(ms as f64 / 1000.0)) else {
        return Decoded::None;
    };
    open_code_tally(counts, !modern).map_or_else(
        |overflow| {
            if overflow {
                Decoded::Overflow
            } else {
                Decoded::None
            }
        },
        |tally| Decoded::Usage {
            model: model.to_owned(),
            at,
            tally,
        },
    )
}

/// Output with its reasoning, counted once. `Err(true)` is an overflow,
/// `Err(false)` nothing to count.
fn open_code_tally(
    counts: &Map<String, Value>,
    totalless_folded: bool,
) -> Result<TokenTally, bool> {
    let empty = Map::new();
    let cache = counts
        .get("cache")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let read = |map: &Map<String, Value>, key: &str| count_or_zero(map.get(key)).ok_or(false);
    let input = read(counts, "input")?;
    let cache_write = read(cache, "write")?;
    let cache_read = read(cache, "read")?;
    let output = read(counts, "output")?;
    let reasoning = read(counts, "reasoning")?;
    let total = read(counts, "total")?;
    let mut tally = TokenTally {
        input,
        cache_write,
        cache_read,
        output,
        ..Default::default()
    };
    let base = tally.checked_total().ok_or(true)?;
    let stated = counts.get("total").is_some_and(|v| !v.is_null());
    let folded = output >= reasoning
        && if stated {
            total > 0 && total == base
        } else {
            totalless_folded
        };
    if !folded {
        base.checked_add(reasoning).ok_or(true)?;
        tally.output = tally.output.saturating_add(reasoning);
    }
    if base > 0 || tally.output > 0 {
        Ok(tally)
    } else {
        Err(false)
    }
}

// MARK: - Kimi CLI and Kimi Code

const UNNAMED_KIMI: &str = "kimi (unnamed)";

struct Request {
    at: Instant,
    tally: TokenTally,
    model: String,
    legacy: bool,
    session: PathBuf,
}

impl Request {
    fn identity(&self) -> (i64, i64, i64, i64, i64) {
        (
            self.at.timestamp(),
            self.tally.input,
            self.tally.cache_write,
            self.tally.cache_read,
            self.tally.output,
        )
    }
}

/// Seconds in the legacy log, milliseconds in Kimi Code's.
fn kimi_date(value: Option<&Value>) -> Option<Instant> {
    let seconds = match value {
        Some(Value::Bool(flag)) => f64::from(u8::from(*flag)),
        Some(value) => value.as_f64().unwrap_or(0.0),
        None => 0.0,
    };
    if !seconds.is_finite() || seconds <= 0.0 {
        return None;
    }
    swift_date::unix(if seconds > 10_000_000_000.0 {
        seconds / 1000.0
    } else {
        seconds
    })
}

fn kimi_tally(usage: &Value, keys: [&str; 4]) -> Option<TokenTally> {
    let read = |key: &str| count_or_zero(usage.get(key));
    let tally = TokenTally {
        input: read(keys[0])?,
        cache_write: read(keys[1])?,
        cache_read: read(keys[2])?,
        output: read(keys[3])?,
        ..Default::default()
    };
    (tally.checked_total() != Some(0)).then_some(tally)
}

fn kimi_request(line: &Value, file: &Path) -> Option<Request> {
    let parent = file.parent()?;
    if line.get("type").and_then(Value::as_str) == Some("usage.record") {
        let usage = line.get("usage").filter(|u| u.is_object())?;
        let tally = kimi_tally(
            usage,
            [
                "inputOther",
                "inputCacheCreation",
                "inputCacheRead",
                "output",
            ],
        )?;
        let at = kimi_date(line.get("time"))?;
        let agents = parent.parent()?;
        let session = if agents.file_name().is_some_and(|n| n == "agents") {
            agents.parent()?
        } else {
            parent
        };
        let model = line
            .get("model")
            .and_then(Value::as_str)
            .and_then(support::model_id)
            .unwrap_or(UNNAMED_KIMI);
        return Some(Request {
            at,
            tally,
            model: model.to_owned(),
            legacy: false,
            session: session.to_owned(),
        });
    }
    let usage = line
        .get("message")?
        .get("payload")?
        .get("token_usage")
        .filter(|u| u.is_object())?;
    let tally = kimi_tally(
        usage,
        [
            "input_other",
            "input_cache_creation",
            "input_cache_read",
            "output",
        ],
    )?;
    let at = kimi_date(line.get("timestamp"))?;
    Some(Request {
        at,
        tally,
        model: UNNAMED_KIMI.to_owned(),
        legacy: true,
        session: parent.to_owned(),
    })
}

pub fn kimi(files: &dyn Files, roots: &[PathBuf], pricing: &Pricing<'_>) -> UsageLedger {
    let mut lookup = ModelPriceLookup::new(pricing.prices);
    let mut requests = Vec::new();
    for file in support::files(files, roots, &[], &["wire.jsonl"], &[]) {
        let Some(data) = files.read(&file) else {
            continue;
        };
        requests.extend(support::json_lines(&data).filter_map(|line| kimi_request(&line, &file)));
    }
    let migrated: HashSet<_> = requests
        .iter()
        .filter(|r| !r.legacy)
        .map(Request::identity)
        .collect();
    let mut buckets = Buckets::new();
    let mut runs: BTreeMap<PathBuf, (bool, Run)> = BTreeMap::new();
    let mut counted = TokenCountSum::default();
    for request in &requests {
        if request.legacy && migrated.contains(&request.identity()) {
            continue;
        }
        let checked = request.tally.checked_total();
        if !counted.add(checked) {
            continue;
        }
        let Some(total) = checked else {
            continue;
        };
        let key = pricing.calendar.slot_key(request.at);
        let price = money(&mut lookup, &request.model, None, &request.tally);
        merge(&mut buckets, &key, &request.model, &request.tally);
        let run = runs
            .entry(request.session.clone())
            .or_insert_with(|| (request.legacy, Run::default()));
        let unpriced = if price.is_none() { total } else { 0 };
        run.1
            .add(request.at, &key, total, price.unwrap_or(0.0), unpriced);
    }

    let mut workspaces: HashMap<PathBuf, HashMap<String, String>> = HashMap::new();
    let mut sessions = Vec::new();
    for (directory, (legacy, run)) in &runs {
        if run.totals.0 <= 0 {
            continue;
        }
        let state = files
            .read(&directory.join("state.json"))
            .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
            .filter(Value::is_object);
        let mut project = None;
        if !legacy
            && let Some(bucket) = directory.parent()
            && let Some(home) = bucket.parent().and_then(Path::parent)
        {
            let known = workspaces
                .entry(home.to_owned())
                .or_insert_with(|| kimi_workspaces(files, home));
            let stated = state
                .as_ref()
                .and_then(|s| s.get("cwd"))
                .and_then(Value::as_str);
            project = UsageProject::new(stated)
                .or_else(|| UsageProject::new(known.get(&name_of(bucket)).map(String::as_str)));
        }
        let title = state
            .as_ref()
            .and_then(|s| s.get(if *legacy { "custom_title" } else { "title" }))
            .and_then(Value::as_str)
            .and_then(UsageLedgerReader::title);
        let id = if *legacy {
            directory.join("wire.jsonl")
        } else {
            directory.clone()
        };
        sessions.extend(run.session(
            pulse_platform::path_text(&id),
            name_of(directory),
            title,
            project,
            pricing.calendar,
        ));
    }
    finish(&buckets, sessions, &counted, pricing, None)
}

/// `workspaces.json`: each session bucket's folder.
fn kimi_workspaces(files: &dyn Files, home: &Path) -> HashMap<String, String> {
    let root = files
        .read(&home.join("workspaces.json"))
        .and_then(|data| serde_json::from_slice::<Value>(&data).ok());
    let entries = root
        .as_ref()
        .and_then(|r| r.get("workspaces"))
        .and_then(Value::as_object)
        .filter(|entries| entries.values().all(Value::is_object));
    entries
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| Some((key.clone(), value.get("root")?.as_str()?.to_owned())))
        .collect()
}

// MARK: - Grok Build

/// `String.removingPercentEncoding`: nil for a broken escape or bad UTF-8.
pub(crate) fn percent_decoded(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut out = Vec::with_capacity(text.len());
    let hex = |b: u8| char::from(b).to_digit(16);
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = hex(bytes.next()?)?;
            let low = hex(bytes.next()?)?;
            out.push((high * 16 + low) as u8);
        } else {
            out.push(byte);
        }
    }
    String::from_utf8(out).ok()
}

pub fn grok(files: &dyn Files, root: &Path, pricing: &Pricing<'_>) -> UsageLedger {
    let mut lookup = ModelPriceLookup::new(pricing.prices);
    let mut buckets = Buckets::new();
    let mut sessions = Vec::new();
    let mut counted = TokenCountSum::default();
    let mut directories = files.list(root);
    directories.sort();
    for directory in directories {
        let project = UsageProject::new(percent_decoded(&name_of(&directory)).as_deref());
        let mut runs = files.list(&directory);
        runs.sort();
        for run_directory in runs {
            let file = run_directory.join("updates.jsonl");
            let Some(data) = files.read(&file) else {
                continue;
            };
            let mut run = Run::default();
            let mut title = None;
            for line in support::json_lines(&data) {
                let Some(update) = line
                    .get("params")
                    .and_then(|p| p.get("update"))
                    .filter(|u| u.is_object())
                else {
                    continue;
                };
                let kind = update.get("sessionUpdate").and_then(Value::as_str);
                if title.is_none() && kind == Some("user_message_chunk") {
                    title = UsageLedgerReader::text(update.get("content"))
                        .and_then(|text| UsageLedgerReader::title(&text));
                }
                if kind != Some("turn_completed") {
                    continue;
                }
                let Some(usage) = update.get("usage").filter(|u| u.is_object()) else {
                    continue;
                };
                let Some(at) = line
                    .get("timestamp")
                    .and_then(|v| support::timestamp(v, false))
                else {
                    continue;
                };
                let key = pricing.calendar.slot_key(at);
                let per_model: BTreeMap<&str, &Value> = usage
                    .get("modelUsage")
                    .and_then(Value::as_object)
                    .filter(|m| m.values().all(Value::is_object))
                    .map_or_else(
                        || BTreeMap::from([("grok", usage)]),
                        |m| m.iter().map(|(k, v)| (k.as_str(), v)).collect(),
                    );
                for (model, counts) in per_model {
                    let read = |key: &str| count_or_zero(counts.get(key));
                    // `inputTokens` already holds the cached read and
                    // `outputTokens` the reasoning (#91).
                    let (Some(input), Some(cache_read), Some(cache_write), Some(output)) = (
                        read("inputTokens"),
                        read("cachedReadTokens"),
                        read("cacheCreationTokens"),
                        read("outputTokens"),
                    ) else {
                        continue;
                    };
                    let tally = TokenTally {
                        input: input.saturating_sub(cache_read).max(0),
                        cache_write,
                        cache_read,
                        output,
                        ..Default::default()
                    };
                    let checked = tally.checked_total();
                    if !counted.add(checked) {
                        continue;
                    }
                    let Some(total) = checked.filter(|n| *n > 0) else {
                        continue;
                    };
                    let price = money(&mut lookup, model, None, &tally);
                    merge(&mut buckets, &key, model, &tally);
                    let unpriced = if price.is_none() { total } else { 0 };
                    run.add(at, &key, total, price.unwrap_or(0.0), unpriced);
                }
            }
            if run.totals.0 <= 0 {
                continue;
            }
            sessions.extend(run.session(
                pulse_platform::path_text(&file),
                name_of(&run_directory),
                title,
                project.clone(),
                pricing.calendar,
            ));
        }
    }
    finish(&buckets, sessions, &counted, pricing, None)
}

// MARK: - Devin CLI

pub fn devin_cli(path: &Path, pricing: &Pricing<'_>) -> UsageLedger {
    let Ok(db) = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return UsageLedger::empty();
    };
    let mut directories: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    each(
        &db,
        "SELECT id, working_directory, title FROM sessions",
        |row| {
            if let Some(id) = column_text(row, 0) {
                directories.insert(id, (column_text(row, 1), column_text(row, 2)));
            }
        },
    );
    let mut buckets = Buckets::new();
    let mut runs: BTreeMap<String, Run> = BTreeMap::new();
    let mut lookup = ModelPriceLookup::new(pricing.prices);
    // One message, two nodes: counted once, by its id or its request.
    let mut seen: HashSet<String> = HashSet::new();
    let mut counted = TokenCountSum::default();
    each(
        &db,
        "SELECT session_id, chat_message, created_at FROM message_nodes",
        |row| {
            let (Some(session), Some(message)) = (column_text(row, 0), column_text(row, 1)) else {
                return;
            };
            let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&message) else {
                return;
            };
            let Some(metadata) = root.get("metadata").and_then(Value::as_object) else {
                return;
            };
            let Some(metrics) = metadata.get("metrics").and_then(Value::as_object) else {
                return;
            };
            let read = |key: &str| count_or_zero(metrics.get(key));
            let (Some(input), Some(cache_write), Some(cache_read), Some(output)) = (
                read("input_tokens"),
                read("cache_creation_tokens"),
                read("cache_read_tokens"),
                read("output_tokens"),
            ) else {
                return;
            };
            let tally = TokenTally {
                input,
                cache_write,
                cache_read,
                output,
                ..Default::default()
            };
            let seconds = column_int(row, 2) as f64;
            let seconds = if seconds > 10_000_000_000.0 {
                seconds / 1000.0
            } else {
                seconds
            };
            let Some(at) = swift_date::unix(seconds).filter(|_| seconds > 0.0) else {
                return;
            };
            let id = root
                .get("message_id")
                .and_then(Value::as_str)
                .or_else(|| metadata.get("request_id").and_then(Value::as_str));
            if id.is_some_and(|id| seen.contains(id)) {
                return;
            }
            let total = tally.checked_total();
            if total == Some(0) || !counted.add(total) {
                return;
            }
            if let Some(id) = id {
                seen.insert(id.to_owned());
            }
            let model = metadata
                .get("generation_model")
                .and_then(Value::as_str)
                .unwrap_or("devin");
            let total = tally.total();
            let key = pricing.calendar.slot_key(at);
            merge(&mut buckets, &key, model, &tally);
            let price = money(&mut lookup, model, None, &tally);
            let unpriced = if price.is_none() { total } else { 0 };
            runs.entry(session)
                .or_default()
                .add(at, &key, total, price.unwrap_or(0.0), unpriced);
        },
    );
    let sessions = runs
        .iter()
        .filter_map(|(id, run)| {
            let info = directories.get(id);
            run.session(
                format!("{}#{id}", pulse_platform::path_text(path)),
                id.clone(),
                info.and_then(|x| x.1.clone()),
                UsageProject::new(info.and_then(|x| x.0.as_deref())),
                pricing.calendar,
            )
        })
        .collect();
    finish(&buckets, sessions, &counted, pricing, None)
}
