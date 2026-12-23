//! The pure judgements around the card: reminders, outages, the window
//! starter, the recap notice, diagnostics and the curve. The Mac keeps the
//! state and the files; this side only answers.
use crate::calc::{WindowRecord, instant, reference, window};
use pulse_engine::{
    AccountKey, Estimate, Instant, ProviderId, UnitBalance, UsageSource,
    connection_diagnostic::ConnectionDiagnostic,
    outage_memory::{Component, OutageMemory, ServiceState},
    quota_history::{Point, QuotaCurveSpan, QuotaHistory},
    recap_notice::{RecapNoticeRule, RecapPeriod},
    reset_reminders::{ResetReminderMemory, ResetReminderRule, ResetSubject},
    response_log,
    usage_cache::decode_reading,
    usage_report::{BalanceFormatting, StoredRail, encode_with},
    window_primer::{
        PrimerHours, PrimerOutcome, PrimerReset, PrimerRun, WindowPrimer, WindowState,
    },
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

// MARK: - Reset reminders

#[derive(uniffi::Record)]
pub struct DeadlineRecord {
    pub key: String,
    pub at: f64,
}

/// The weekly reset a reading has something left to lose at.
#[derive(uniffi::Record)]
pub struct WeeklyRecord {
    pub window_id: Option<String>,
    pub at: f64,
}

/// `reading` is an encoded reading. Nil hands the question to Swift.
#[uniffi::export]
pub fn weekly_deadline(reading: Vec<u8>, now: f64) -> Option<WeeklyRecord> {
    let reading = decode_reading(&reading)?;
    Some(
        match ResetReminderRule::weekly_deadline(&reading, instant(now)?) {
            Some(deadline) => WeeklyRecord {
                window_id: match &deadline.subject {
                    ResetSubject::WeeklyReset(window) => Some(window.id.clone()),
                    ResetSubject::CreditExpiry { .. } => None,
                },
                at: reference(deadline.at),
            },
            None => WeeklyRecord {
                window_id: None,
                at: 0.0,
            },
        },
    )
}

#[uniffi::export]
pub fn drops_held_weekly(reason: String) -> Option<bool> {
    let reason = serde_json::from_value(Value::String(reason)).ok()?;
    Some(ResetReminderRule::drops_held_weekly(reason))
}

/// Which credits still have a deadline, by position.
#[uniffi::export]
pub fn credit_deadlines(expiries: Vec<f64>, read_at: f64, now: f64) -> Option<Vec<u32>> {
    let now = instant(now)?;
    let read_at = instant(read_at)?;
    if (now - read_at).as_seconds_f64() > 86_400.0 {
        return Some(vec![]);
    }
    Some(
        expiries
            .iter()
            .enumerate()
            .filter(|(_, at)| instant(**at).is_some_and(|at| at > now))
            .filter_map(|(index, _)| u32::try_from(index).ok())
            .collect(),
    )
}

#[derive(uniffi::Record)]
pub struct DueRecord {
    pub index: u32,
    pub stage: i64,
}

#[derive(uniffi::Record)]
pub struct ReminderRecord {
    pub memory: Vec<u8>,
    pub due: Vec<DueRecord>,
}

fn deadlines(records: &[DeadlineRecord]) -> Option<Vec<(String, Instant)>> {
    records
        .iter()
        .map(|d| Some((d.key.clone(), instant(d.at)?)))
        .collect()
}

#[uniffi::export]
pub fn reset_reminders(
    memory: Vec<u8>,
    records: Vec<DeadlineRecord>,
    now: f64,
) -> Option<ReminderRecord> {
    let mut memory: ResetReminderMemory = serde_json::from_slice(&memory).ok()?;
    let due = memory.due(&deadlines(&records)?, instant(now)?);
    Some(ReminderRecord {
        memory: memory.to_json()?,
        due: due
            .into_iter()
            .filter_map(|(index, stage)| {
                Some(DueRecord {
                    index: u32::try_from(index).ok()?,
                    stage,
                })
            })
            .collect(),
    })
}

#[derive(uniffi::Record)]
pub struct NextRecord {
    pub at: Option<f64>,
}

#[uniffi::export]
pub fn next_reminder(
    memory: Vec<u8>,
    records: Vec<DeadlineRecord>,
    now: f64,
) -> Option<NextRecord> {
    let memory: ResetReminderMemory = serde_json::from_slice(&memory).ok()?;
    Some(NextRecord {
        at: memory
            .next(&deadlines(&records)?, instant(now)?)
            .map(reference),
    })
}

// MARK: - Outages

#[derive(uniffi::Record)]
pub struct ComponentRecord {
    pub id: String,
    pub state: String,
}

#[derive(uniffi::Record)]
pub struct OutageRecord {
    pub memory: Vec<u8>,
    /// Positions in the list given.
    pub worse: Vec<u32>,
    pub recovered: Vec<u32>,
}

#[uniffi::export]
pub fn outage_changes(
    memory: Vec<u8>,
    components: Vec<ComponentRecord>,
    page: String,
) -> Option<OutageRecord> {
    let mut memory: OutageMemory = serde_json::from_slice(&memory).ok()?;
    let page: ProviderId = page.parse().ok()?;
    let components: Option<Vec<Component>> = components
        .into_iter()
        .enumerate()
        .map(|(position, c)| {
            let state: ServiceState = serde_json::from_value(Value::String(c.state)).ok()?;
            Some(Component::new(c.id, position.to_string(), state))
        })
        .collect();
    let change = memory.changes(&components?, page);
    Some(OutageRecord {
        memory: memory.to_bytes()?,
        worse: change
            .worse
            .iter()
            .filter_map(|c| c.name.parse().ok())
            .collect(),
        recovered: change
            .recovered
            .iter()
            .filter_map(|c| c.name.parse().ok())
            .collect(),
    })
}

#[uniffi::export]
pub fn outage_keep_only(memory: Vec<u8>, pages: Vec<String>) -> Option<Vec<u8>> {
    let mut memory: OutageMemory = serde_json::from_slice(&memory).ok()?;
    let pages: Vec<ProviderId> = pages.iter().filter_map(|p| p.parse().ok()).collect();
    memory.keep_only(&pages);
    memory.to_bytes()
}

// MARK: - The window starter

#[derive(Clone, Copy, uniffi::Record)]
pub struct HoursRecord {
    pub start: i32,
    pub end: i32,
}

#[derive(uniffi::Record)]
pub struct RunRecord {
    pub date: f64,
    /// `sent`, `toolMissing`, `failed` or `timedOut`.
    pub outcome: String,
}

#[derive(uniffi::Record)]
pub struct ResetSeenRecord {
    pub date: f64,
    pub seen_at: f64,
}

#[derive(uniffi::Record)]
pub struct PrimerRecord {
    pub reset: Option<ResetSeenRecord>,
    pub clock_armed: bool,
    pub current: Option<WindowRecord>,
    pub nil_since: Option<f64>,
}

fn hours(h: HoursRecord) -> PrimerHours {
    PrimerHours::new(h.start, h.end)
}

fn zone(name: &str) -> Option<chrono_tz::Tz> {
    name.parse().ok()
}

fn run(record: Option<&RunRecord>) -> Option<PrimerRun> {
    let record = record?;
    Some(PrimerRun {
        date: instant(record.date)?,
        outcome: match record.outcome.as_str() {
            "sent" => PrimerOutcome::Sent,
            "toolMissing" => PrimerOutcome::ToolMissing,
            "timedOut" => PrimerOutcome::TimedOut,
            _ => PrimerOutcome::Failed,
        },
    })
}

fn state(record: &PrimerRecord) -> Option<WindowState> {
    let reset = match &record.reset {
        Some(r) => Some(PrimerReset {
            date: instant(r.date)?,
            seen_at: instant(r.seen_at)?,
        }),
        None => None,
    };
    Some(WindowState::restore(
        reset,
        record.clock_armed,
        record.current.as_ref().map(window),
        record.nil_since.and_then(instant),
    ))
}

/// The state after a reading; `current` is the window just recorded, which
/// the caller already holds.
#[uniffi::export]
pub fn primer_record(
    held: PrimerRecord,
    seen: Option<WindowRecord>,
    received_at: f64,
    now: f64,
    last: Option<RunRecord>,
) -> Option<PrimerRecord> {
    let mut state = state(&held)?;
    let seen = seen.as_ref().map(window);
    state.record(
        seen.as_ref(),
        instant(received_at)?,
        instant(now)?,
        run(last.as_ref()).as_ref(),
    );
    Some(PrimerRecord {
        reset: state.reset.map(|r| ResetSeenRecord {
            date: reference(r.date),
            seen_at: reference(r.seen_at),
        }),
        clock_armed: state.clock_armed(),
        current: None,
        nil_since: state.nil_since().map(reference),
    })
}

#[derive(uniffi::Record)]
pub struct StartRecord {
    pub at: Option<f64>,
}

#[uniffi::export]
pub fn primer_next_start(
    held: PrimerRecord,
    last: Option<RunRecord>,
    now: f64,
    allowed: HoursRecord,
    timezone: String,
) -> Option<StartRecord> {
    Some(StartRecord {
        at: state(&held)?
            .next_start(
                run(last.as_ref()).as_ref(),
                instant(now)?,
                hours(allowed),
                zone(&timezone)?,
            )
            .map(reference),
    })
}

#[uniffi::export]
pub fn primer_due_by_clock(
    held: PrimerRecord,
    last: Option<RunRecord>,
    now: f64,
    allowed: HoursRecord,
    timezone: String,
) -> Option<bool> {
    Some(state(&held)?.due_by_clock(
        run(last.as_ref()).as_ref(),
        instant(now)?,
        hours(allowed),
        zone(&timezone)?,
    ))
}

#[uniffi::export]
pub fn primer_is_due(
    reset: Option<f64>,
    current: Option<WindowRecord>,
    now: f64,
    allowed: HoursRecord,
    timezone: String,
) -> Option<bool> {
    Some(WindowPrimer::is_due(
        reset.and_then(instant),
        current.as_ref().map(window).as_ref(),
        instant(now)?,
        hours(allowed),
        zone(&timezone)?,
    ))
}

#[uniffi::export]
pub fn primer_next_allowed(date: f64, allowed: HoursRecord, timezone: String) -> Option<f64> {
    Some(reference(
        hours(allowed).next(instant(date)?, zone(&timezone)?),
    ))
}

#[uniffi::export]
pub fn primer_contains(date: f64, allowed: HoursRecord, timezone: String) -> Option<bool> {
    Some(hours(allowed).contains(instant(date)?, zone(&timezone)?))
}

#[uniffi::export]
pub fn primer_needs_fresh(due_by_clock: bool, received_at: Option<f64>, now: f64) -> Option<bool> {
    Some(WindowPrimer::needs_fresh_reading(
        due_by_clock,
        received_at.and_then(instant),
        instant(now)?,
    ))
}

#[uniffi::export]
pub fn primer_eligible(record: WindowRecord, estimated: bool, provider: String) -> Option<bool> {
    let mut window = window(&record);
    window.estimate = estimated.then_some(Estimate::YourBudget);
    Some(WindowPrimer::eligible(&window, provider.parse().ok()?))
}

// MARK: - The recap notice

/// The month (`yyyy-MM`) a notice may be about, or an empty string for none.
#[uniffi::export]
pub fn recap_candidate(now: f64, offset_seconds: i32) -> Option<String> {
    let offset = chrono::FixedOffset::east_opt(offset_seconds)?;
    Some(
        RecapNoticeRule::candidate(instant(now)?, offset)
            .map_or_else(String::new, RecapPeriod::key),
    )
}

#[uniffi::export]
pub fn recap_identifier(key: String) -> Option<String> {
    Some(RecapNoticeRule::identifier(RecapPeriod::from_key(&key)?))
}

// MARK: - Diagnostics

/// `displayed` is an encoded reading; `checked` is one carrying the last
/// check's state and attempts, stamped with when it ran.
#[uniffi::export]
#[allow(clippy::too_many_arguments)]
pub fn diagnostic_report(
    account: String,
    preference: String,
    displayed: Vec<u8>,
    checked: Option<Vec<u8>>,
    checked_at: Option<f64>,
    last_success: Option<f64>,
    version: String,
    now: f64,
) -> Option<String> {
    let account = account.parse().ok()?;
    let preference: UsageSource = serde_json::from_value(Value::String(preference)).ok()?;
    let displayed = decode_reading(&displayed)?;
    let diagnostic = match checked {
        Some(bytes) => {
            let checked = decode_reading(&bytes)?;
            Some(ConnectionDiagnostic {
                checked_at: instant(checked_at?)?,
                state: checked.state,
                attempts: checked.attempts,
                last_successful_reading_at: last_success.and_then(instant),
                responses: vec![],
            })
        }
        None => None,
    };
    Some(ConnectionDiagnostic::report(
        &account,
        preference,
        &displayed,
        diagnostic.as_ref(),
        &version,
        instant(now)?,
    ))
}

#[uniffi::export]
pub fn redacted_text(text: String) -> String {
    response_log::redacted_text(&text)
}

#[uniffi::export]
pub fn is_secret_name(name: String) -> bool {
    response_log::is_secret_name(&name)
}

// MARK: - `Pulse --json`

#[derive(uniffi::Record)]
pub struct ReportAccount {
    pub id: String,
    pub name: String,
    pub label: String,
    pub pinned: Option<String>,
    /// The balance as the card words it.
    pub balance: Option<String>,
    pub reading: Option<Vec<u8>>,
}

/// The caller words every balance, so nothing is formatted here.
struct Worded;
impl BalanceFormatting for Worded {
    fn format_credit(&self, _amount: f64, _currency: &str) -> String {
        String::new()
    }
    fn format_unit_balance(&self, _provider: ProviderId, _balance: &UnitBalance) -> Option<String> {
        None
    }
}

#[uniffi::export]
pub fn usage_report(accounts: Vec<ReportAccount>, generated_at: f64) -> Option<String> {
    let mut rail = StoredRail::default();
    let mut readings = BTreeMap::new();
    let mut worded = HashMap::new();
    for account in accounts {
        let key: AccountKey = account.id.parse().ok()?;
        rail.accounts.push(key);
        rail.labels.insert(account.id.clone(), account.label);
        if let Some(pinned) = account.pinned {
            rail.pinned_windows.insert(account.id.clone(), pinned);
        }
        worded.insert(account.id.clone(), (account.name, account.balance));
        if let Some(bytes) = account.reading {
            let mut reading = decode_reading(&bytes)?;
            reading.credit_remaining = None;
            reading.cached_balance_text = None;
            readings.insert(account.id, reading);
        }
    }
    let bytes = encode_with(&rail, &readings, instant(generated_at)?, &Worded)?;
    let mut report: Value = serde_json::from_slice(&bytes).ok()?;
    for account in report.get_mut("accounts")?.as_array_mut()? {
        let (name, balance) = worded.get(account.get("id")?.as_str()?)?.clone();
        let account = account.as_object_mut()?;
        account.insert("name".into(), name.into());
        if let Some(balance) = balance {
            account.insert("creditBalance".into(), balance.into());
        }
    }
    let mut out = String::new();
    pretty(&report, 0, &mut out);
    Some(out)
}

/// `JSONEncoder` with sorted keys, pretty printed and slashes left alone.
fn pretty(value: &Value, level: usize, out: &mut String) {
    let pad = |level: usize, out: &mut String| out.extend(std::iter::repeat_n("  ", level));
    match value {
        Value::Object(map) => {
            out.push('{');
            out.push('\n');
            for (index, (key, child)) in map.iter().enumerate() {
                if index > 0 {
                    out.push_str(",\n");
                }
                pad(level + 1, out);
                out.push_str(&Value::String(key.clone()).to_string());
                out.push_str(" : ");
                pretty(child, level + 1, out);
            }
            out.push('\n');
            pad(level, out);
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            out.push('\n');
            for (index, child) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(",\n");
                }
                pad(level + 1, out);
                pretty(child, level + 1, out);
            }
            out.push('\n');
            pad(level, out);
            out.push(']');
        }
        Value::Number(number) => match number.as_i64() {
            Some(whole) => out.push_str(&whole.to_string()),
            None => out.push_str(&swift_number(number.as_f64().unwrap_or(0.0))),
        },
        other => out.push_str(&other.to_string()),
    }
}

/// A `Double` as `JSONEncoder` writes it: the shortest spelling, whole values
/// without a fraction, small and huge ones with a two-digit exponent.
fn swift_number(value: f64) -> String {
    let size = value.abs();
    if size != 0.0 && !(1e-4..9_007_199_254_740_992.0).contains(&size) {
        let text = format!("{value:e}");
        let Some((mantissa, exponent)) = text.split_once('e') else {
            return text;
        };
        let exponent: i32 = exponent.parse().unwrap_or(0);
        let sign = if exponent < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exponent.abs());
    }
    format!("{value}")
}

// MARK: - The quota curve

#[derive(uniffi::Record)]
pub struct PointRecord {
    pub at: f64,
    pub used_fraction: f64,
    pub resets_at: Option<f64>,
    pub cycle_id: Option<String>,
    pub cycle: i32,
}

#[derive(uniffi::Record)]
pub struct SeriesRecord {
    pub segments: Vec<Vec<PointRecord>>,
    pub start: Option<f64>,
    pub end: Option<f64>,
}

/// `points`: the window's stored ones, already those of its own estimate and
/// balance denominator.
#[uniffi::export]
pub fn quota_series(
    record: WindowRecord,
    cycle_id: Option<String>,
    points: Vec<PointRecord>,
    span: String,
    now: f64,
) -> Option<SeriesRecord> {
    let mut window = window(&record);
    window.cycle_id = cycle_id;
    window.estimate = None;
    window.balance_denominator = None;
    let stored: Option<Vec<Point>> = points
        .into_iter()
        .map(|p| {
            Some(Point::new(
                instant(p.at)?,
                p.used_fraction,
                p.resets_at.and_then(instant),
                p.cycle_id,
                None,
                None,
                p.cycle,
            ))
        })
        .collect();
    let span = match span.as_str() {
        "day" => QuotaCurveSpan::Day,
        "week" => QuotaCurveSpan::Week,
        _ => QuotaCurveSpan::CurrentWindow,
    };
    let series = QuotaHistory::series_of(stored?, &window, span, instant(now)?);
    Some(SeriesRecord {
        start: series.domain.map(|d| reference(d.0)),
        end: series.domain.map(|d| reference(d.1)),
        segments: series
            .segments
            .into_iter()
            .map(|segment| {
                segment
                    .into_iter()
                    .map(|p| PointRecord {
                        at: reference(p.at),
                        used_fraction: p.used_fraction,
                        resets_at: p.resets_at.map(reference),
                        cycle_id: p.cycle_id,
                        cycle: p.cycle,
                    })
                    .collect()
            })
            .collect(),
    })
}
