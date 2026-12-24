//! Token spend ledger: transcript parsing, pricing, sessions, cache and codec.
use crate::compression;
use crate::{
    Instant, ModelPrice, ModelPriceLookup, ModelPrices, PriceTable, TokenCost, TokenTally,
    swift_date,
};
use base64::Engine;
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, TimeDelta, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use pulse_model::ProviderId;
use pulse_platform::{Clock, Env, Files, Storage, has_drive, path_text, slashed};
use regex::Regex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use unicode_segmentation::UnicodeSegmentation;

pub const CACHE_VERSION: i64 = 10;
pub const MAX_COMPRESSED_LINE: usize = 64 * 1024 * 1024;
pub const MAX_COMPRESSED_BYTES: usize = 4 * 1024 * 1024 * 1024;

/// Swift's `addingTokens`: overflow or a negative operand keeps `lhs`.
pub fn adding_tokens(lhs: i64, rhs: i64) -> i64 {
    if lhs < 0 || rhs < 0 {
        return lhs;
    }
    lhs.checked_add(rhs).unwrap_or(lhs)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenCountSum {
    pub total: i64,
    pub is_partial: bool,
}

impl TokenCountSum {
    pub fn add(&mut self, count: Option<i64>) -> bool {
        let Some(count) = count else {
            self.is_partial = true;
            return false;
        };
        if count < 0
            || i64::MAX
                .checked_sub(self.total)
                .is_none_or(|left| count > left)
        {
            self.is_partial = true;
            return false;
        }
        self.total = self.total.saturating_add(count);
        true
    }
}

/// A plain-side time zone. A fixed offset keeps every calculation deterministic;
/// a platform calendar with DST transitions can replace these two conversions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CalendarZone {
    Fixed(i32),
    Named(Tz),
}

/// The local calendar used by slot keys, day boundaries and DST transitions.
/// Fixed offsets remain available for deterministic tests; named zones use
/// `chrono-tz` like `Clock::zone`, with `Clock`'s repeated/missing wall-time
/// rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LedgerCalendar {
    /// The fixed offset in seconds. Named zones store 0 here; use `tz()`/methods
    /// for zone-aware conversion.
    pub offset_seconds: i32,
    zone: CalendarZone,
}

impl LedgerCalendar {
    pub const fn utc() -> Self {
        Self {
            offset_seconds: 0,
            zone: CalendarZone::Fixed(0),
        }
    }
    pub const fn fixed(offset_seconds: i32) -> Self {
        Self {
            offset_seconds,
            zone: CalendarZone::Fixed(offset_seconds),
        }
    }
    pub fn in_zone(zone: Tz) -> Self {
        Self {
            offset_seconds: 0,
            zone: CalendarZone::Named(zone),
        }
    }
    pub fn zone(zone: Tz) -> Self {
        Self::in_zone(zone)
    }
    pub fn from_clock(clock: &dyn Clock) -> Self {
        Self::in_zone(clock.zone())
    }
    pub fn tz(&self) -> Option<Tz> {
        match self.zone {
            CalendarZone::Named(zone) => Some(zone),
            CalendarZone::Fixed(_) => None,
        }
    }
    fn shifted(&self, at: Instant) -> NaiveDateTime {
        match self.zone {
            CalendarZone::Fixed(offset) => (at + TimeDelta::seconds(i64::from(offset))).naive_utc(),
            CalendarZone::Named(zone) => at.with_timezone(&zone).naive_local(),
        }
    }
    fn local_to_instant(&self, local: NaiveDateTime) -> Option<Instant> {
        match self.zone {
            CalendarZone::Fixed(offset) => DateTime::<Utc>::from_naive_utc_and_offset(local, Utc)
                .checked_sub_signed(TimeDelta::seconds(i64::from(offset))),
            CalendarZone::Named(zone) => zone
                .from_local_datetime(&local)
                .latest()
                .map(|value| value.to_utc()),
        }
    }
    fn start_of_day_date(&self, date: NaiveDate) -> Option<Instant> {
        match self.zone {
            CalendarZone::Fixed(_) => self.local_to_instant(date.and_time(NaiveTime::MIN)),
            CalendarZone::Named(zone) => {
                let midnight = date.and_time(NaiveTime::MIN);
                (0..1440).find_map(|minute| {
                    let local = midnight.checked_add_signed(TimeDelta::minutes(minute))?;
                    zone.from_local_datetime(&local)
                        .earliest()
                        .map(|value| value.to_utc())
                })
            }
        }
    }
    pub fn start_of_day(&self, at: Instant) -> Instant {
        let date = self.shifted(at).date();
        self.start_of_day_date(date).unwrap_or(at)
    }
    pub fn add_days(&self, at: Instant, days: i64) -> Option<Instant> {
        match self.zone {
            CalendarZone::Fixed(_) => at.checked_add_signed(TimeDelta::days(days)),
            CalendarZone::Named(zone) => {
                let local = at.with_timezone(&zone).naive_local();
                let target = local.checked_add_signed(TimeDelta::days(days))?;
                if target.time() == NaiveTime::MIN {
                    self.start_of_day_date(target.date())
                } else {
                    zone.from_local_datetime(&target)
                        .earliest()
                        .or_else(|| zone.from_local_datetime(&target).latest())
                        .map(|value| value.to_utc())
                }
            }
        }
    }
    pub fn add_one_day(&self, at: Instant) -> Option<Instant> {
        self.add_days(at, 1)
    }
    /// The clock on the wall at this moment.
    pub fn local(&self, at: Instant) -> NaiveDateTime {
        self.shifted(at)
    }
    /// The hour of the day, 0 to 23.
    pub fn hour(&self, at: Instant) -> u32 {
        self.shifted(at).hour()
    }
    /// The first moment of the hour this moment is in.
    pub fn start_of_hour(&self, at: Instant) -> Instant {
        let local = self.shifted(at);
        at - TimeDelta::seconds(i64::from(local.minute() * 60 + local.second()))
            - TimeDelta::nanoseconds(i64::from(local.nanosecond()))
    }
    /// The first moment of a calendar day.
    pub fn day(&self, date: NaiveDate) -> Option<Instant> {
        self.start_of_day_date(date)
    }
    pub fn slot_key(&self, at: Instant) -> String {
        let step = 900.0;
        let seconds = unix_seconds(at);
        let floored = (seconds / step).floor() * step;
        let instant = swift_date::unix(floored).unwrap_or(at);
        self.shifted(instant).format("%Y-%m-%d %H:%M").to_string()
    }
    pub fn slot_date(&self, key: &str) -> Option<Instant> {
        let fields = SlotDates::fields(key)?;
        let date = NaiveDate::from_ymd_opt(fields.year, fields.month, fields.day)?;
        let time = NaiveTime::from_hms_opt(fields.hour, fields.minute, 0)?;
        self.local_to_instant(date.and_time(time))
    }
}

fn unix_seconds(at: Instant) -> f64 {
    at.timestamp() as f64 + f64::from(at.timestamp_subsec_nanos()) / 1e9
}

fn seconds_between(from: Instant, to: Instant) -> f64 {
    let delta = to.signed_duration_since(from);
    delta.num_seconds() as f64 + f64::from(delta.subsec_nanos()) / 1e9
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotFields {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

pub struct SlotDates;

impl SlotDates {
    pub fn fields(key: &str) -> Option<SlotFields> {
        let bytes = key.as_bytes();
        if bytes.len() != 16
            || bytes.get(4) != Some(&b'-')
            || bytes.get(7) != Some(&b'-')
            || bytes.get(10) != Some(&b' ')
            || bytes.get(13) != Some(&b':')
        {
            return None;
        }
        fn number(bytes: &[u8], range: std::ops::Range<usize>) -> Option<u32> {
            let slice = bytes.get(range)?;
            let mut value = 0u32;
            for &byte in slice {
                if !byte.is_ascii_digit() {
                    return None;
                }
                value = value.checked_mul(10)?.checked_add(u32::from(byte - b'0'))?;
            }
            Some(value)
        }
        let year = number(bytes, 0..4)?;
        let month = number(bytes, 5..7)?;
        let day = number(bytes, 8..10)?;
        let hour = number(bytes, 11..13)?;
        let minute = number(bytes, 14..16)?;
        Some(SlotFields {
            year: i32::try_from(year).ok()?,
            month,
            day,
            hour,
            minute,
        })
    }
    pub fn date(key: &str, calendar: LedgerCalendar) -> Option<Instant> {
        calendar.slot_date(key)
    }
}

mod swift_json_f64 {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        if value.is_finite() && value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
            serializer.serialize_i64(*value as i64)
        } else {
            serializer.serialize_f64(*value)
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        f64::deserialize(deserializer)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyTiming {
    pub output_tokens: i64,
    #[serde(with = "swift_json_f64")]
    pub seconds: f64,
    pub replies: i64,
    #[serde(with = "swift_json_f64")]
    pub first_token_seconds: f64,
    pub first_token_turns: i64,
}

impl Default for ReplyTiming {
    fn default() -> Self {
        Self {
            output_tokens: 0,
            seconds: 0.0,
            replies: 0,
            first_token_seconds: 0.0,
            first_token_turns: 0,
        }
    }
}

impl ReplyTiming {
    pub const MINIMUM_OUTPUT: i64 = 100;
    pub const LONGEST: f64 = 10.0 * 60.0;
    pub const LONGEST_FIRST_TOKEN: f64 = 2.0 * 60.0;

    pub fn new(
        output_tokens: i64,
        seconds: f64,
        replies: i64,
        first_token_seconds: f64,
        first_token_turns: i64,
    ) -> Self {
        Self {
            output_tokens,
            seconds,
            replies,
            first_token_seconds,
            first_token_turns,
        }
    }
    pub fn first_token(after: f64) -> Option<Self> {
        if after > 0.0 && after <= Self::LONGEST_FIRST_TOKEN {
            Some(Self {
                first_token_seconds: after,
                first_token_turns: 1,
                ..Self::default()
            })
        } else {
            None
        }
    }
    pub fn output(output_tokens: i64, from: Instant, to: Instant) -> Option<Self> {
        let seconds = seconds_between(from, to);
        if output_tokens >= Self::MINIMUM_OUTPUT && seconds > 0.0 && seconds <= Self::LONGEST {
            Some(Self {
                output_tokens,
                seconds,
                replies: 1,
                ..Self::default()
            })
        } else {
            None
        }
    }
    pub fn add(&self, other: &Self) -> Self {
        Self {
            output_tokens: adding_tokens(self.output_tokens, other.output_tokens),
            seconds: self.seconds + other.seconds,
            replies: adding_tokens(self.replies, other.replies),
            first_token_seconds: self.first_token_seconds + other.first_token_seconds,
            first_token_turns: adding_tokens(self.first_token_turns, other.first_token_turns),
        }
    }
}

pub fn tally_cost(tally: &TokenTally, price: &ModelPrice) -> f64 {
    tally.cost(price)
}

pub fn tally_total(tally: &TokenTally) -> i64 {
    tally.checked_total().unwrap_or(i64::MAX)
}

mod swift_date_opt {
    use super::Instant;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(at: &Option<Instant>, s: S) -> Result<S::Ok, S::Error> {
        match at {
            Some(at) => {
                let value = (at.timestamp() - 978_307_200) as f64
                    + f64::from(at.timestamp_subsec_nanos()) / 1e9;
                s.serialize_some(&value)
            }
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Instant>, D::Error> {
        let Some(value) = Option::<f64>::deserialize(d)? else {
            return Ok(None);
        };
        crate::swift_date::unix(value + 978_307_200.0)
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom("date out of range"))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "case")]
pub enum ProjectIdentity {
    #[serde(rename = "directory")]
    Directory { _0: String },
    #[serde(rename = "label")]
    Label { _0: String },
    #[serde(rename = "source")]
    Source { _0: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageProject {
    pub identity: ProjectIdentity,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum IdentityWire {
    Directory(OneString),
    Label(OneString),
    Source(OneString),
}

impl From<ProjectIdentity> for IdentityWire {
    fn from(value: ProjectIdentity) -> Self {
        let one = |s: String| OneString { _0: s };
        match value {
            ProjectIdentity::Directory { _0 } => Self::Directory(one(_0)),
            ProjectIdentity::Label { _0 } => Self::Label(one(_0)),
            ProjectIdentity::Source { _0 } => Self::Source(one(_0)),
        }
    }
}

impl From<IdentityWire> for ProjectIdentity {
    fn from(value: IdentityWire) -> Self {
        match value {
            IdentityWire::Directory(OneString { _0 }) => Self::Directory { _0 },
            IdentityWire::Label(OneString { _0 }) => Self::Label { _0 },
            IdentityWire::Source(OneString { _0 }) => Self::Source { _0 },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct OneString {
    #[serde(rename = "_0")]
    _0: String,
}

#[derive(Serialize)]
struct ProjectOut {
    identity: IdentityWire,
    name: String,
}

impl Serialize for UsageProject {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        ProjectOut {
            identity: self.identity.clone().into(),
            name: self.name.clone(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for UsageProject {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct In {
            identity: IdentityWire,
            name: String,
        }
        let raw = In::deserialize(deserializer)?;
        let identity = ProjectIdentity::from(raw.identity);
        if let ProjectIdentity::Directory { _0 } = &identity {
            let repository = Self::repository_of(_0);
            if repository != *_0 {
                let name = repository
                    .split('/')
                    .rfind(|s| !s.is_empty())
                    .unwrap_or("/")
                    .to_owned();
                return Ok(Self {
                    identity: ProjectIdentity::Directory { _0: repository },
                    name,
                });
            }
        }
        Ok(Self {
            identity,
            name: raw.name,
        })
    }
}

impl UsageProject {
    pub fn new(value: Option<&str>) -> Option<Self> {
        Self::recorded(value?, cfg!(windows))
    }
    fn recorded(value: &str, windows: bool) -> Option<Self> {
        let value = value.trim();
        if value.is_empty() {
            return None;
        }
        let path = slashed(value, windows);
        let start = if windows && has_drive(&path) {
            Some("")
        } else if windows && path.starts_with("//") {
            Some("//")
        } else {
            path.starts_with('/').then_some("/")
        };
        if let Some(start) = start {
            if Self::is_scratch_directory(&path) {
                return None;
            }
            let joined = path
                .split('/')
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("/");
            let path = Self::repository_of(&format!("{start}{joined}"));
            let name = path
                .split('/')
                .rfind(|s| !s.is_empty())
                .unwrap_or("/")
                .to_owned();
            Some(Self {
                identity: ProjectIdentity::Directory { _0: path },
                name,
            })
        } else {
            let name = if value.contains("://") {
                url::Url::parse(value).ok().and_then(|url| {
                    let last = url.path_segments()?.rfind(|s| !s.is_empty())?;
                    Some(last.to_owned())
                })
            } else {
                None
            }
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| value.to_owned());
            Some(Self {
                identity: ProjectIdentity::Label {
                    _0: value.to_owned(),
                },
                name,
            })
        }
    }
    pub fn source(source: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            identity: ProjectIdentity::Source { _0: source.into() },
            name: name.into(),
        }
    }
    pub fn path(&self) -> Option<&str> {
        match &self.identity {
            ProjectIdentity::Directory { _0 } => Some(_0),
            _ => None,
        }
    }
    pub fn repository_of(path: &str) -> String {
        if let Some(index) = path.find("/.claude/worktrees/").filter(|i| *i > 0) {
            path.get(..index).unwrap_or(path).to_owned()
        } else {
            path.to_owned()
        }
    }
    pub fn is_scratch_directory(path: &str) -> bool {
        let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        for index in 0..parts.len() {
            if index + 1 < parts.len()
                && parts.get(index) == Some(&"deepseek-harness")
                && parts.get(index + 1) == Some(&"default-workspace")
            {
                return true;
            }
            if index + 3 < parts.len()
                && parts.get(index) == Some(&"Documents")
                && parts.get(index + 1) == Some(&"Codex")
                && parts.get(index + 2).is_some_and(|part| Self::is_date(part))
            {
                return true;
            }
        }
        false
    }
    fn is_date(part: &str) -> bool {
        let bytes = part.as_bytes();
        if bytes.len() != 10 {
            return false;
        }
        bytes.iter().enumerate().all(|(index, byte)| {
            if index == 4 || index == 7 {
                *byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
    }
    pub fn unless_scratch(&self) -> Option<Self> {
        if self.path().is_some_and(Self::is_scratch_directory) {
            None
        } else {
            Some(self.clone())
        }
    }
    pub fn display_name(for_project: &Self, among: &[Self]) -> String {
        let peers: Vec<&Self> = among
            .iter()
            .filter(|peer| *peer != for_project && peer.name == for_project.name)
            .collect();
        if peers.is_empty() {
            return for_project.name.clone();
        }
        let Some(path) = for_project.path() else {
            if let ProjectIdentity::Source { _0 } = &for_project.identity {
                return _0.clone();
            }
            return for_project.name.clone();
        };
        let parts: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        let max = parts.len().max(2);
        for count in 2..=max {
            let suffix: String = parts
                .iter()
                .rev()
                .take(count)
                .rev()
                .copied()
                .collect::<Vec<_>>()
                .join("/");
            if peers.iter().all(|peer| {
                let Some(other) = peer.path() else {
                    return suffix != peer.name;
                };
                let other_parts: Vec<&str> = other.split('/').filter(|s| !s.is_empty()).collect();
                let other_suffix: String = other_parts
                    .iter()
                    .rev()
                    .take(count)
                    .rev()
                    .copied()
                    .collect::<Vec<_>>()
                    .join("/");
                other_suffix != suffix
            }) {
                return suffix;
            }
        }
        path.to_owned()
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerDay {
    #[serde(with = "crate::swift_date")]
    pub date: Instant,
    pub tokens: i64,
    pub cost: f64,
    pub unpriced_tokens: i64,
    pub models: BTreeMap<String, i64>,
    #[serde(default)]
    pub tally: TokenTally,
    #[serde(default)]
    pub model_tallies: BTreeMap<String, TokenTally>,
    #[serde(default)]
    pub model_costs: BTreeMap<String, TokenCost>,
    #[serde(default)]
    pub model_unclassified_tokens: BTreeMap<String, i64>,
}

impl LedgerDay {
    pub fn new(
        date: Instant,
        tokens: i64,
        cost: f64,
        unpriced_tokens: i64,
        models: BTreeMap<String, i64>,
    ) -> Self {
        Self {
            date,
            tokens,
            cost,
            unpriced_tokens,
            models,
            ..Self::default()
        }
    }
}

impl std::fmt::Debug for LedgerDay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LedgerDay")
            .field("date", &self.date)
            .field("tokens", &self.tokens)
            .field("cost", &self.cost)
            .field("unpriced_tokens", &self.unpriced_tokens)
            .field("models", &self.models)
            .field("tally", &self.tally)
            .field("model_tallies", &self.model_tallies)
            .field("model_unclassified_tokens", &self.model_unclassified_tokens)
            .finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerSlot {
    #[serde(with = "crate::swift_date")]
    pub start: Instant,
    pub tokens: i64,
    pub cost: f64,
    #[serde(default)]
    pub unpriced_tokens: i64,
    #[serde(default)]
    pub models: BTreeMap<String, TokenTally>,
    #[serde(default)]
    pub timings: BTreeMap<String, ReplyTiming>,
    #[serde(default)]
    pub model_costs: BTreeMap<String, f64>,
}

impl LedgerSlot {
    pub fn new(start: Instant, tokens: i64, cost: f64) -> Self {
        Self {
            start,
            tokens,
            cost,
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDay {
    #[serde(with = "crate::swift_date")]
    pub date: Instant,
    pub tokens: i64,
    pub cost: f64,
    #[serde(default)]
    pub unpriced_tokens: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedgerSession {
    pub id: String,
    pub name: String,
    pub title: Option<String>,
    #[serde(default)]
    pub is_review: bool,
    pub project: Option<UsageProject>,
    #[serde(with = "crate::swift_date")]
    pub start: Instant,
    #[serde(with = "crate::swift_date")]
    pub end: Instant,
    pub tokens: i64,
    pub cost: f64,
    #[serde(default)]
    pub unpriced_tokens: i64,
    #[serde(default)]
    pub slots: Vec<LedgerSlot>,
    #[serde(default)]
    pub days: Vec<SessionDay>,
}

impl LedgerSession {
    pub fn estimated_cost(&self) -> Option<f64> {
        if self.tokens > 0 && self.unpriced_tokens == self.tokens {
            None
        } else {
            Some(self.cost)
        }
    }
    pub fn names_itself(&self) -> bool {
        self.title.is_some() || self.is_review
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LedgerOrigin {
    #[default]
    LocalTranscripts,
    ImportedRecords,
    ProviderStatistics,
    ProviderLogs,
}

impl LedgerOrigin {
    pub fn supports_token_spend(self) -> bool {
        matches!(self, Self::LocalTranscripts | Self::ImportedRecords)
    }
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageLedger {
    #[serde(default)]
    pub origin: LedgerOrigin,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(default)]
    pub has_aggregate_timing: bool,
    #[serde(default)]
    pub has_partial_counts: bool,
    #[serde(default = "default_true")]
    pub reports_cache_reads: bool,
    pub days: Vec<LedgerDay>,
    #[serde(skip_serializing_if = "Option::is_none", with = "swift_date_opt")]
    pub earliest: Option<Instant>,
    pub unpriced_models: Vec<String>,
    pub model_names: BTreeMap<String, String>,
    pub slots: Vec<LedgerSlot>,
    #[serde(default)]
    pub sessions: Vec<LedgerSession>,
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq)]
pub enum CacheReading {
    Measured(TokenTally),
    Unrecorded,
    Unvouched,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelCacheRate {
    pub name: String,
    pub rate: f64,
    pub input_tokens: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelSpeed {
    pub name: String,
    pub tokens_per_second: Option<f64>,
    pub first_token: Option<f64>,
    pub output_tokens: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelShare {
    pub name: String,
    pub tokens: i64,
    pub share: f64,
}

impl UsageLedger {
    pub fn empty() -> Self {
        Self {
            origin: LedgerOrigin::LocalTranscripts,
            currency: None,
            has_aggregate_timing: false,
            has_partial_counts: false,
            reports_cache_reads: true,
            days: vec![],
            earliest: None,
            unpriced_models: vec![],
            model_names: BTreeMap::new(),
            slots: vec![],
            sessions: vec![],
        }
    }

    pub fn spend(&self, since: Instant) -> (i64, f64) {
        let mut tokens = 0i64;
        let mut cost = 0.0;
        for slot in &self.slots {
            if slot.start < since
                || slot.tokens < 0
                || slot.tokens > i64::MAX.saturating_sub(tokens)
            {
                continue;
            }
            tokens = tokens.saturating_add(slot.tokens);
            cost += slot.cost;
        }
        (tokens, cost)
    }

    fn share<R>(&self, start: Instant, end: Instant, value: impl Fn(&LedgerSlot) -> R) -> f64
    where
        R: Into<f64>,
    {
        let quarter = 900.0;
        let mut total = 0.0;
        for slot in &self.slots {
            let slot_end = slot
                .start
                .checked_add_signed(TimeDelta::seconds(900))
                .unwrap_or(slot.start);
            let overlap_end = if slot_end < end { slot_end } else { end };
            let overlap_start = if slot.start > start {
                slot.start
            } else {
                start
            };
            if overlap_end <= overlap_start {
                continue;
            }
            let overlap = seconds_between(overlap_start, overlap_end);
            total += value(slot).into() * (overlap / quarter).min(1.0);
        }
        total
    }

    pub fn cost(&self, from: Instant, to: Instant) -> f64 {
        self.share(from, to, |slot| slot.cost)
    }

    pub fn cost_models(
        &self,
        from: Instant,
        to: Instant,
        includes: impl Fn(&str) -> bool,
    ) -> Option<f64> {
        let quarter = 900.0;
        let mut total = 0.0;
        for slot in &self.slots {
            let slot_end = slot
                .start
                .checked_add_signed(TimeDelta::seconds(900))
                .unwrap_or(slot.start);
            let overlap_end = if slot_end < to { slot_end } else { to };
            let overlap_start = if slot.start > from { slot.start } else { from };
            if overlap_end <= overlap_start {
                continue;
            }
            if slot.tokens > slot.unpriced_tokens
                && (slot.models.is_empty() || slot.model_costs.is_empty())
            {
                return None;
            }
            let money: f64 = slot
                .model_costs
                .iter()
                .filter(|(model, _)| includes(model))
                .map(|(_, value)| *value)
                .sum();
            let overlap = seconds_between(overlap_start, overlap_end);
            total += money * (overlap / quarter).min(1.0);
        }
        Some(total)
    }

    pub fn tokens(&self, from: Instant, to: Instant) -> f64 {
        self.share(from, to, |slot| slot.tokens as f64)
    }

    pub fn total_days(days: &[LedgerDay]) -> (i64, f64, i64) {
        let mut counted = TokenCountSum::default();
        let mut cost = 0.0;
        let mut unpriced = 0i64;
        for day in days {
            if !counted.add(Some(day.tokens)) {
                continue;
            }
            cost += day.cost;
            unpriced = adding_tokens(unpriced, day.unpriced_tokens);
        }
        (counted.total, cost, unpriced)
    }

    pub fn total_over_last(
        &self,
        count: i64,
        now: Instant,
        calendar: LedgerCalendar,
    ) -> (i64, f64, i64) {
        let days = self.recent(count, now, calendar);
        Self::total_days(&days)
    }

    pub fn all_time(&self) -> (i64, f64, i64) {
        Self::total_days(&self.days)
    }

    pub fn shown_cost(cost: f64, tokens: i64, unpriced: i64) -> Option<f64> {
        if tokens > 0 && unpriced >= tokens {
            None
        } else {
            Some(cost)
        }
    }

    pub fn today(&self, now: Instant, calendar: LedgerCalendar) -> Option<LedgerDay> {
        let last = self.days.last()?;
        (calendar.start_of_day(last.date) == calendar.start_of_day(now)).then(|| last.clone())
    }

    pub fn recent(&self, count: i64, now: Instant, calendar: LedgerCalendar) -> Vec<LedgerDay> {
        if count <= 0 {
            return vec![];
        }
        let Some(first) = self.days.first() else {
            return vec![];
        };
        let today = calendar.start_of_day(now);
        let Some(start) = calendar.add_days(today, -(count - 1)) else {
            return vec![];
        };
        let mut by_date: BTreeMap<Instant, &LedgerDay> = BTreeMap::new();
        for day in &self.days {
            by_date
                .entry(calendar.start_of_day(day.date))
                .or_insert(day);
        }
        let first_day = calendar.start_of_day(first.date);
        let start_day = calendar.start_of_day(start);
        let mut cursor = if start_day > first_day {
            start_day
        } else {
            first_day
        };
        let mut span = Vec::new();
        while cursor <= today {
            if let Some(day) = by_date.get(&cursor) {
                span.push((*day).clone());
            } else {
                span.push(LedgerDay::new(cursor, 0, 0.0, 0, BTreeMap::new()));
            }
            let Some(next) = calendar.add_days(cursor, 1) else {
                break;
            };
            let next_day = calendar.start_of_day(next);
            if next_day <= cursor {
                break;
            }
            cursor = next_day;
        }
        span
    }

    pub fn cache_hit_rate(
        &self,
        over_last: i64,
        now: Instant,
        calendar: LedgerCalendar,
    ) -> Option<f64> {
        let span = self.recent(over_last, now, calendar);
        let CacheReading::Measured(tally) = self.cache_reading(&span) else {
            return None;
        };
        let input = tally
            .input
            .checked_add(tally.cache_write)?
            .checked_add(tally.cache_read)?;
        if input <= 0 {
            return None;
        }
        Some(tally.cache_read as f64 / input as f64)
    }

    pub fn cache_reading(&self, span: &[LedgerDay]) -> CacheReading {
        if !self.reports_cache_reads {
            return CacheReading::Unrecorded;
        }
        if self.has_partial_counts {
            return CacheReading::Unvouched;
        }
        let mut tally = TokenTally::default();
        for day in span {
            if day.tally.checked_total() != Some(day.tokens) {
                return CacheReading::Unvouched;
            }
            let Some(combined) = tally.checked_add(&day.tally) else {
                return CacheReading::Unvouched;
            };
            tally = combined;
        }
        let mut by_model: BTreeMap<String, TokenTally> = BTreeMap::new();
        let mut split = true;
        for day in span {
            if day.tokens > 0 && day.model_tallies.is_empty() {
                split = false;
            }
            for (raw, model) in &day.model_tallies {
                let old = by_model.get(raw).cloned().unwrap_or_default();
                by_model.insert(raw.clone(), old + model.clone());
            }
        }
        let measured = if split {
            let mut sum = TokenTally::default();
            for model in by_model.values().filter(|t| !t.reports_no_cache()) {
                sum = sum + model.clone();
            }
            sum
        } else {
            tally
        };
        if measured.reports_no_cache() {
            CacheReading::Unrecorded
        } else {
            CacheReading::Measured(measured)
        }
    }

    pub fn cache_hit_rates_by_model(
        &self,
        over_last: i64,
        now: Instant,
        calendar: LedgerCalendar,
    ) -> Vec<ModelCacheRate> {
        if self.has_partial_counts || !self.reports_cache_reads {
            return vec![];
        }
        let mut tallies: BTreeMap<String, TokenTally> = BTreeMap::new();
        let mut unvouched: HashSet<String> = HashSet::new();
        for day in self.recent(over_last, now, calendar) {
            for (raw, tokens) in &day.models {
                if *tokens <= 0 {
                    continue;
                }
                let name = self
                    .model_names
                    .get(raw)
                    .cloned()
                    .unwrap_or_else(|| raw.clone());
                let tallied = day.model_tallies.get(raw).filter(|t| {
                    t.checked_total() == Some(*tokens)
                        && day.model_unclassified_tokens.get(raw).copied().unwrap_or(0) == 0
                });
                let Some(tallied) = tallied else {
                    unvouched.insert(name);
                    continue;
                };
                let old = tallies.get(&name).cloned().unwrap_or_default();
                let Some(combined) = old.checked_add(tallied) else {
                    unvouched.insert(name);
                    continue;
                };
                tallies.insert(name, combined);
            }
        }
        let mut result: Vec<ModelCacheRate> = Vec::new();
        for (name, tally) in tallies {
            if unvouched.contains(&name) || tally.reports_no_cache() {
                continue;
            }
            let Some(input) = tally
                .input
                .checked_add(tally.cache_write)
                .and_then(|n| n.checked_add(tally.cache_read))
            else {
                continue;
            };
            if input <= 0 {
                continue;
            }
            result.push(ModelCacheRate {
                name,
                rate: tally.cache_read as f64 / input as f64,
                input_tokens: input,
            });
        }
        result.sort_by(|a, b| {
            if a.input_tokens != b.input_tokens {
                b.input_tokens.cmp(&a.input_tokens)
            } else {
                a.name.cmp(&b.name)
            }
        });
        result
    }

    pub const FEWEST_TIMED_REPLIES: i64 = 5;
    pub const SPEED_SPAN: f64 = 24.0 * 3600.0;

    pub fn output_speeds_by_model(&self, since: Instant) -> Vec<ModelSpeed> {
        let mut timings: BTreeMap<String, ReplyTiming> = BTreeMap::new();
        for slot in &self.slots {
            if slot.start < since {
                continue;
            }
            for (raw, timing) in &slot.timings {
                let name = self
                    .model_names
                    .get(raw)
                    .cloned()
                    .unwrap_or_else(|| raw.clone());
                let old = timings.get(&name).cloned().unwrap_or_default();
                timings.insert(name, old.add(timing));
            }
        }
        let mut speeds: Vec<ModelSpeed> = Vec::new();
        for (name, timing) in timings {
            let speed = if timing.replies >= Self::FEWEST_TIMED_REPLIES && timing.seconds > 0.0 {
                Some(timing.output_tokens as f64 / timing.seconds)
            } else {
                None
            };
            let first_token = if timing.first_token_turns >= Self::FEWEST_TIMED_REPLIES {
                Some(timing.first_token_seconds / timing.first_token_turns as f64)
            } else {
                None
            };
            if speed.is_none() && first_token.is_none() {
                continue;
            }
            speeds.push(ModelSpeed {
                name,
                tokens_per_second: speed,
                first_token,
                output_tokens: if speed.is_none() {
                    0
                } else {
                    timing.output_tokens
                },
            });
        }
        speeds.sort_by(|a, b| {
            if a.output_tokens != b.output_tokens {
                b.output_tokens.cmp(&a.output_tokens)
            } else {
                a.name.cmp(&b.name)
            }
        });
        speeds
    }

    pub fn model_shares(
        &self,
        over_last: i64,
        now: Instant,
        calendar: LedgerCalendar,
    ) -> Vec<ModelShare> {
        let mut totals: BTreeMap<String, i64> = BTreeMap::new();
        let mut counted = TokenCountSum::default();
        for day in self.recent(over_last, now, calendar) {
            for (raw, tokens) in &day.models {
                if *tokens <= 0 {
                    continue;
                }
                if !counted.add(Some(*tokens)) {
                    return vec![];
                }
                let model = self
                    .model_names
                    .get(raw)
                    .cloned()
                    .unwrap_or_else(|| raw.clone());
                let old = totals.get(&model).copied().unwrap_or(0);
                totals.insert(model, old.saturating_add(*tokens));
            }
        }
        if counted.total <= 0 {
            return vec![];
        }
        let mut shares: Vec<ModelShare> = totals
            .into_iter()
            .map(|(name, tokens)| ModelShare {
                name,
                tokens,
                share: tokens as f64 / counted.total as f64,
            })
            .collect();
        shares.sort_by(|a, b| {
            if a.tokens != b.tokens {
                b.tokens.cmp(&a.tokens)
            } else {
                a.name.cmp(&b.name)
            }
        });
        shares
    }

    pub fn busiest_day(
        &self,
        over_last: i64,
        now: Instant,
        calendar: LedgerCalendar,
    ) -> Option<LedgerDay> {
        let mut best: Option<LedgerDay> = None;
        for day in self.recent(over_last, now, calendar) {
            if best
                .as_ref()
                .is_none_or(|current| day.tokens > current.tokens)
            {
                best = Some(day);
            }
        }
        best
    }

    pub fn top_model(
        &self,
        over_last: i64,
        now: Instant,
        calendar: LedgerCalendar,
    ) -> Option<(String, f64)> {
        let recent = self.recent(over_last, now, calendar);
        let window = if recent.iter().any(|day| day.tokens > 0) {
            recent
        } else {
            self.days.clone()
        };
        let mut totals: BTreeMap<String, i64> = BTreeMap::new();
        let mut counted = TokenCountSum::default();
        for day in window {
            for (model, tokens) in day.models {
                if !counted.add(Some(tokens)) {
                    return None;
                }
                let old = totals.get(&model).copied().unwrap_or(0);
                totals.insert(model, old.saturating_add(tokens));
            }
        }
        if counted.total <= 0 {
            return None;
        }
        let mut leader: Option<(String, i64)> = None;
        for (model, tokens) in totals {
            if leader.as_ref().is_none_or(|(_, best)| tokens > *best) {
                leader = Some((model, tokens));
            }
        }
        let (model, tokens) = leader?;
        let name = self.model_names.get(&model).cloned().unwrap_or(model);
        Some((name, tokens as f64 / counted.total as f64))
    }

    /// `CardLedgers`' `UsageLedger.adding`.
    pub fn adding(ledgers: &[Self], calendar: LedgerCalendar) -> Self {
        let present: Vec<&Self> = ledgers
            .iter()
            .filter(|ledger| !ledger.days.is_empty())
            .collect();
        if present.len() <= 1 {
            return present
                .first()
                .map(|ledger| (*ledger).clone())
                .unwrap_or_else(Self::empty);
        }
        let mut tokens: BTreeMap<Instant, i64> = BTreeMap::new();
        let mut costs: BTreeMap<Instant, f64> = BTreeMap::new();
        let mut unpriced: BTreeMap<Instant, i64> = BTreeMap::new();
        let mut models: BTreeMap<Instant, BTreeMap<String, i64>> = BTreeMap::new();
        let mut tallies: BTreeMap<Instant, TokenTally> = BTreeMap::new();
        let mut counted = TokenCountSum::default();
        for day in present.iter().flat_map(|ledger| ledger.days.iter()) {
            if !counted.add(Some(day.tokens)) {
                continue;
            }
            let tally = tallies.get(&day.date).cloned().unwrap_or_default();
            tallies.insert(day.date, tally + day.tally.clone());
            let total = tokens.get(&day.date).copied().unwrap_or(0);
            tokens.insert(day.date, total.saturating_add(day.tokens));
            *costs.entry(day.date).or_insert(0.0) += day.cost;
            let unp = unpriced.get(&day.date).copied().unwrap_or(0);
            unpriced.insert(day.date, adding_tokens(unp, day.unpriced_tokens));
            let entry = models.entry(day.date).or_default();
            for (model, value) in &day.models {
                let old = entry.get(model).copied().unwrap_or(0);
                entry.insert(model.clone(), adding_tokens(old, *value));
            }
        }
        let (Some(first), Some(last)) = (
            tokens.keys().next().copied(),
            tokens.keys().next_back().copied(),
        ) else {
            return Self::empty();
        };
        let mut days = Vec::new();
        let mut date = first;
        while date <= last {
            let mut day = LedgerDay::new(
                date,
                tokens.get(&date).copied().unwrap_or(0),
                costs.get(&date).copied().unwrap_or(0.0),
                unpriced.get(&date).copied().unwrap_or(0),
                models.get(&date).cloned().unwrap_or_default(),
            );
            day.tally = tallies.get(&date).cloned().unwrap_or_default();
            days.push(day);
            let Some(next) = calendar.add_one_day(date) else {
                break;
            };
            date = next;
        }
        let earliest = present.iter().filter_map(|ledger| ledger.earliest).min();
        let mut unpriced_models: Vec<String> = present
            .iter()
            .flat_map(|ledger| ledger.unpriced_models.iter().cloned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        unpriced_models.sort();
        let mut model_names: BTreeMap<String, String> = BTreeMap::new();
        for ledger in &present {
            for (key, value) in &ledger.model_names {
                model_names
                    .entry(key.clone())
                    .or_insert_with(|| value.clone());
            }
        }
        let mut slots: Vec<LedgerSlot> = Vec::new();
        if !counted.is_partial {
            for ledger in &present {
                slots.extend(ledger.slots.iter().cloned());
            }
            slots.sort_by_key(|slot| slot.start);
        }
        Self {
            origin: if present
                .iter()
                .any(|ledger| ledger.origin == LedgerOrigin::ImportedRecords)
            {
                LedgerOrigin::ImportedRecords
            } else {
                LedgerOrigin::LocalTranscripts
            },
            currency: None,
            has_aggregate_timing: false,
            has_partial_counts: counted.is_partial
                || present.iter().any(|ledger| ledger.has_partial_counts),
            reports_cache_reads: true,
            days,
            earliest,
            unpriced_models,
            model_names,
            slots,
            sessions: vec![],
        }
    }
}

// ---------------------------------------------------------------------------
// Reply timings

// ---------------------------------------------------------------------------
// Transcript cache codec and FileCache

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedReply {
    pub slot: String,
    pub model: String,
    pub tally: TokenTally,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<ReplyTiming>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running_total: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_fork: Option<bool>,
}

impl ScannedReply {
    pub fn new(slot: String, model: String, tally: TokenTally) -> Self {
        Self {
            slot,
            model,
            tally,
            timing: None,
            running_total: None,
            from_fork: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stamp {
    pub size: i64,
    #[serde(with = "swift_json_f64")]
    pub modified: f64,
}

impl Stamp {
    pub fn new(size: i64, modified: f64) -> Self {
        Self { size, modified }
    }
    pub fn of_file(files: &dyn Files, path: &Path) -> Option<Self> {
        let length = match files.length(path) {
            Some(length) => length,
            None => u64::try_from(files.read(path)?.len()).ok()?,
        };
        let modified = files.modified(path)?;
        Some(Self {
            size: i64::try_from(length).ok()?,
            modified: unix_seconds(modified),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub stamp: Stamp,
    pub days: BTreeMap<String, BTreeMap<String, TokenTally>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_review: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timings: Option<BTreeMap<String, BTreeMap<String, ReplyTiming>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replies: Option<BTreeMap<String, ScannedReply>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running_totals: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_counts: Option<bool>,
}

impl FileEntry {
    pub fn is_fork(&self) -> bool {
        self.replies
            .as_ref()
            .is_some_and(|replies| replies.values().any(|reply| reply.from_fork == Some(true)))
    }
    pub fn reach(&self) -> (i64, i64) {
        let mut own = 0i64;
        for models in self.days.values() {
            for tally in models.values() {
                own = adding_tokens(own, tally_total(tally));
            }
        }
        let mut forked = 0i64;
        if let Some(replies) = &self.replies {
            for reply in replies.values() {
                forked = adding_tokens(forked, tally_total(&reply.tally));
            }
        }
        let readings = self
            .running_totals
            .as_ref()
            .map_or(0i64, |v| v.len() as i64)
            + self.replies.as_ref().map_or(0i64, |v| v.len() as i64);
        (readings, adding_tokens(own, forked))
    }
    pub fn first_slot(&self) -> Option<String> {
        let day = self.days.keys().next().cloned();
        let reply = self
            .replies
            .as_ref()
            .and_then(|replies| replies.values().map(|r| r.slot.clone()).min());
        match (day, reply) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FileCache {
    pub files: BTreeMap<String, FileEntry>,
    #[serde(skip)]
    pub is_from_json: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CacheDelta {
    pub digest: Vec<u8>,
    pub base_size: usize,
    pub paths: BTreeSet<String>,
}

impl FileCache {
    pub fn file_name(provider: ProviderId) -> String {
        format!("ledger-{}-{}.bin", CACHE_VERSION, provider.raw())
    }
    pub fn json_file_name(provider: ProviderId) -> String {
        format!("ledger-{}-{}.json", CACHE_VERSION, provider.raw())
    }
    pub fn delta_file_name(provider: ProviderId) -> String {
        format!("{}.delta", Self::file_name(provider))
    }
    pub fn archive_file_name(provider: ProviderId) -> String {
        format!("archive-ledger-{}.json", provider.raw())
    }

    pub fn load(provider: ProviderId, storage: &dyn Storage) -> Self {
        let mut delta = CacheDelta::default();
        Self::load_with_delta(provider, storage, &mut delta)
    }

    pub fn load_with_delta(
        provider: ProviderId,
        storage: &dyn Storage,
        delta: &mut CacheDelta,
    ) -> Self {
        let base = Self::file_name(provider);
        if let Some(data) = storage.load(&base) {
            let Some(mut cache) = TranscriptCacheCodec::decode(&data) else {
                return Self::default();
            };
            if data.len() < 1024 * 1024 {
                return cache;
            }
            let digest = Sha256::digest(&data);
            delta.digest = digest.to_vec();
            delta.base_size = data.len();
            if let Some(patch) = storage.load(&Self::delta_file_name(provider)) {
                if patch.starts_with(&delta.digest)
                    && let Some(updates) =
                        TranscriptCacheCodec::decode(patch.get(delta.digest.len()..).unwrap_or(&[]))
                {
                    delta.paths = updates.files.keys().cloned().collect();
                    for (path, entry) in updates.files {
                        cache.files.insert(path, entry);
                    }
                }
            }
            return cache;
        }
        if let Some(data) = storage.load(&Self::json_file_name(provider)) {
            if let Ok(mut cache) = serde_json::from_slice::<FileCache>(&data) {
                cache.is_from_json = true;
                return cache;
            }
        }
        Self::default()
    }

    pub fn save(
        &self,
        provider: ProviderId,
        storage: &dyn Storage,
        delta: Option<&CacheDelta>,
    ) -> bool {
        if let Some(delta) = delta
            && delta.base_size > 0
            && !delta.paths.is_empty()
        {
            let mut updates = Self::default();
            for path in &delta.paths {
                if let Some(entry) = self.files.get(path) {
                    updates.files.insert(path.clone(), entry.clone());
                }
            }
            let mut patch = delta.digest.clone();
            patch.extend_from_slice(&TranscriptCacheCodec::encode(&updates));
            if patch.len() < delta.base_size / 4 {
                return storage.save(&Self::delta_file_name(provider), Some(patch));
            }
        }
        let data = TranscriptCacheCodec::encode(self);
        if !storage.save(&Self::file_name(provider), Some(data)) {
            return false;
        }
        storage.save(&Self::delta_file_name(provider), None);
        storage.save(&Self::json_file_name(provider), None);
        true
    }
}

pub struct TranscriptCacheCodec;

impl TranscriptCacheCodec {
    const MAGIC: &'static [u8] = b"PLDC";
    const FORMAT: u8 = 1;
    const PARTIAL_FORMAT: u8 = 2;

    pub fn encode(cache: &FileCache) -> Vec<u8> {
        let has_partial = cache
            .files
            .values()
            .any(|e| e.checked_counts == Some(false));
        let mut strings = StringTable::default();
        let mut body = Writer::default();
        body.u32(cache.files.len());
        for (path, entry) in &cache.files {
            body.u32(strings.index(path));
            if has_partial {
                body.bytes.push(if entry.checked_counts == Some(false) {
                    1
                } else {
                    0
                });
            }
            write_entry(entry, &mut body, &mut strings);
        }
        let mut out = Writer::default();
        out.bytes
            .reserve(body.bytes.len() + strings.byte_count + 64);
        out.bytes.extend_from_slice(Self::MAGIC);
        out.bytes.push(if has_partial {
            Self::PARTIAL_FORMAT
        } else {
            Self::FORMAT
        });
        out.u32(strings.list.len());
        for string in &strings.list {
            let utf8 = string.as_bytes();
            out.u32(utf8.len());
            out.bytes.extend_from_slice(utf8);
        }
        out.bytes.extend_from_slice(&body.bytes);
        out.bytes
    }

    pub fn decode(data: &[u8]) -> Option<FileCache> {
        let mut reader = Reader {
            raw: data,
            offset: 0,
        };
        if reader.take(Self::MAGIC.len())? != Self::MAGIC {
            return None;
        }
        let version = reader.byte()?;
        if version != Self::FORMAT && version != Self::PARTIAL_FORMAT {
            return None;
        }
        let string_count = reader.count()?;
        let mut strings: Vec<String> =
            Vec::with_capacity(string_count.min(reader.raw.len().saturating_add(1)));
        for _ in 0..string_count {
            let length = reader.count()?;
            let bytes = reader.take(length)?;
            strings.push(String::from_utf8_lossy(bytes).into_owned());
        }
        let mut cache = FileCache::default();
        let entry_count = reader.count()?;
        for _ in 0..entry_count {
            let path = decode_string(&mut reader, &strings)?;
            let partial = if version == Self::PARTIAL_FORMAT {
                let byte = reader.byte()?;
                if byte > 1 {
                    return None;
                }
                byte
            } else {
                0
            };
            let mut entry = decode_entry(&mut reader, &strings)?;
            if partial == 1 {
                entry.checked_counts = Some(false);
            }
            cache.files.insert(path, entry);
        }
        if !reader.is_at_end() {
            return None;
        }
        Some(cache)
    }
}

#[derive(Default)]
struct StringTable {
    list: Vec<String>,
    numbers: HashMap<String, usize>,
    byte_count: usize,
}
impl StringTable {
    fn index(&mut self, string: &str) -> usize {
        if let Some(number) = self.numbers.get(string) {
            return *number;
        }
        let number = self.list.len();
        self.numbers.insert(string.to_owned(), number);
        self.list.push(string.to_owned());
        self.byte_count = self
            .byte_count
            .saturating_add(string.len())
            .saturating_add(4);
        number
    }
}

#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
}
impl Writer {
    fn u32(&mut self, value: usize) {
        let v = u32::try_from(value).unwrap_or(u32::MAX);
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, value: i64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }
    fn f64(&mut self, value: f64) {
        self.bytes.extend_from_slice(&value.to_bits().to_le_bytes());
    }
    fn byte(&mut self, value: u8) {
        self.bytes.push(value);
    }
}

struct Reader<'a> {
    raw: &'a [u8],
    offset: usize,
}
impl<'a> Reader<'a> {
    fn is_at_end(&self) -> bool {
        self.offset == self.raw.len()
    }
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.offset.checked_add(count)?;
        let slice = self.raw.get(self.offset..end)?;
        self.offset = end;
        Some(slice)
    }
    fn byte(&mut self) -> Option<u8> {
        self.take(1)?.first().copied()
    }
    fn count(&mut self) -> Option<usize> {
        let bytes: [u8; 4] = self.take(4)?.try_into().ok()?;
        let value = u32::from_le_bytes(bytes) as usize;
        if value > self.raw.len() {
            return None;
        }
        Some(value)
    }
    fn i64(&mut self) -> Option<i64> {
        let bytes: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(i64::from_le_bytes(bytes))
    }
    fn f64(&mut self) -> Option<f64> {
        let bytes: [u8; 8] = self.take(8)?.try_into().ok()?;
        Some(f64::from_bits(u64::from_le_bytes(bytes)))
    }
}

fn decode_string(reader: &mut Reader<'_>, strings: &[String]) -> Option<String> {
    let index = reader.count()?;
    strings.get(index).cloned()
}

fn read_tally(reader: &mut Reader<'_>) -> Option<TokenTally> {
    let mut tally = TokenTally {
        input: reader.i64()?,
        cache_write: reader.i64()?,
        cache_read: reader.i64()?,
        output: reader.i64()?,
        cache_write1h: reader.i64()?,
        replies_without_cache_fields: reader.i64()?,
        context_bands: BTreeMap::new(),
    };
    let band_count = reader.count()?;
    if band_count > 0 {
        let mut bands = BTreeMap::new();
        for _ in 0..band_count {
            let band = reader.i64()?;
            bands.insert(band, read_tally(reader)?);
        }
        tally.context_bands = bands;
    }
    Some(tally)
}

fn read_timing(reader: &mut Reader<'_>) -> Option<ReplyTiming> {
    Some(ReplyTiming {
        output_tokens: reader.i64()?,
        seconds: reader.f64()?,
        replies: reader.i64()?,
        first_token_seconds: reader.f64()?,
        first_token_turns: reader.i64()?,
    })
}

fn decode_entry(reader: &mut Reader<'_>, strings: &[String]) -> Option<FileEntry> {
    let stamp = Stamp {
        size: reader.i64()?,
        modified: reader.f64()?,
    };
    let flags = reader.byte()?;
    let title = if flags & (1 << 0) != 0 {
        Some(decode_string(reader, strings)?)
    } else {
        None
    };
    let cwd = if flags & (1 << 1) != 0 {
        Some(decode_string(reader, strings)?)
    } else {
        None
    };
    let is_review = if flags & (1 << 2) != 0 {
        Some(flags & (1 << 3) != 0)
    } else {
        None
    };
    let day_count = reader.count()?;
    let mut days = BTreeMap::new();
    for _ in 0..day_count {
        let slot = decode_string(reader, strings)?;
        let model_count = reader.count()?;
        let mut models = BTreeMap::new();
        for _ in 0..model_count {
            let model = decode_string(reader, strings)?;
            models.insert(model, read_tally(reader)?);
        }
        days.insert(slot, models);
    }
    let timings = if flags & (1 << 4) != 0 {
        let slot_count = reader.count()?;
        let mut read = BTreeMap::new();
        for _ in 0..slot_count {
            let slot = decode_string(reader, strings)?;
            let model_count = reader.count()?;
            let mut models = BTreeMap::new();
            for _ in 0..model_count {
                let model = decode_string(reader, strings)?;
                models.insert(model, read_timing(reader)?);
            }
            read.insert(slot, models);
        }
        Some(read)
    } else {
        None
    };
    let replies = if flags & (1 << 5) != 0 {
        let reply_count = reader.count()?;
        let mut read = BTreeMap::new();
        for _ in 0..reply_count {
            let id = decode_string(reader, strings)?;
            let slot = decode_string(reader, strings)?;
            let model = decode_string(reader, strings)?;
            let tally = read_tally(reader)?;
            let reply_flags = reader.byte()?;
            let mut reply = ScannedReply::new(slot, model, tally);
            if reply_flags & (1 << 0) != 0 {
                reply.timing = Some(read_timing(reader)?);
            }
            if reply_flags & (1 << 1) != 0 {
                reply.running_total = Some(decode_string(reader, strings)?);
            }
            if reply_flags & (1 << 2) != 0 {
                reply.from_fork = Some(reply_flags & (1 << 3) != 0);
            }
            read.insert(id, reply);
        }
        Some(read)
    } else {
        None
    };
    let running_totals = if flags & (1 << 6) != 0 {
        let total_count = reader.count()?;
        let mut totals = Vec::new();
        for _ in 0..total_count {
            totals.push(decode_string(reader, strings)?);
        }
        Some(totals)
    } else {
        None
    };
    Some(FileEntry {
        stamp,
        days,
        title,
        cwd,
        is_review,
        timings,
        replies,
        running_totals,
        checked_counts: if flags & (1 << 7) != 0 {
            Some(true)
        } else {
            None
        },
    })
}

fn write_tally(tally: &TokenTally, out: &mut Writer) {
    out.i64(tally.input);
    out.i64(tally.cache_write);
    out.i64(tally.cache_read);
    out.i64(tally.output);
    out.i64(tally.cache_write1h);
    out.i64(tally.replies_without_cache_fields);
    out.u32(tally.context_bands.len());
    for (band, inner) in &tally.context_bands {
        out.i64(*band);
        write_tally(inner, out);
    }
}

fn write_timing(timing: &ReplyTiming, out: &mut Writer) {
    out.i64(timing.output_tokens);
    out.f64(timing.seconds);
    out.i64(timing.replies);
    out.f64(timing.first_token_seconds);
    out.i64(timing.first_token_turns);
}

fn write_entry(entry: &FileEntry, out: &mut Writer, strings: &mut StringTable) {
    out.i64(entry.stamp.size);
    out.f64(entry.stamp.modified);
    let mut flags = 0u8;
    if entry.title.is_some() {
        flags |= 1 << 0;
    }
    if entry.cwd.is_some() {
        flags |= 1 << 1;
    }
    if let Some(is_review) = entry.is_review {
        flags |= 1 << 2;
        if is_review {
            flags |= 1 << 3;
        }
    }
    if entry.timings.is_some() {
        flags |= 1 << 4;
    }
    if entry.replies.is_some() {
        flags |= 1 << 5;
    }
    if entry.running_totals.is_some() {
        flags |= 1 << 6;
    }
    if entry.checked_counts == Some(true) {
        flags |= 1 << 7;
    }
    out.byte(flags);
    if let Some(title) = &entry.title {
        out.u32(strings.index(title));
    }
    if let Some(cwd) = &entry.cwd {
        out.u32(strings.index(cwd));
    }
    out.u32(entry.days.len());
    for (slot, models) in &entry.days {
        out.u32(strings.index(slot));
        out.u32(models.len());
        for (model, tally) in models {
            out.u32(strings.index(model));
            write_tally(tally, out);
        }
    }
    if let Some(timings) = &entry.timings {
        out.u32(timings.len());
        for (slot, models) in timings {
            out.u32(strings.index(slot));
            out.u32(models.len());
            for (model, timing) in models {
                out.u32(strings.index(model));
                write_timing(timing, out);
            }
        }
    }
    if let Some(replies) = &entry.replies {
        out.u32(replies.len());
        for (id, reply) in replies {
            out.u32(strings.index(id));
            out.u32(strings.index(&reply.slot));
            out.u32(strings.index(&reply.model));
            write_tally(&reply.tally, out);
            let mut reply_flags = 0u8;
            if reply.timing.is_some() {
                reply_flags |= 1 << 0;
            }
            if reply.running_total.is_some() {
                reply_flags |= 1 << 1;
            }
            if let Some(from_fork) = reply.from_fork {
                reply_flags |= 1 << 2;
                if from_fork {
                    reply_flags |= 1 << 3;
                }
            }
            out.byte(reply_flags);
            if let Some(timing) = &reply.timing {
                write_timing(timing, out);
            }
            if let Some(total) = &reply.running_total {
                out.u32(strings.index(total));
            }
        }
    }
    if let Some(totals) = &entry.running_totals {
        out.u32(totals.len());
        for total in totals {
            out.u32(strings.index(total));
        }
    }
}

// ---------------------------------------------------------------------------
// Transcript archive

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedKept {
    #[serde(default)]
    pub days: BTreeMap<String, BTreeMap<String, TokenTally>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timings: Option<BTreeMap<String, BTreeMap<String, ReplyTiming>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", alias = "is_review")]
    pub is_review: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claims: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub totals: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", with = "swift_date_opt")]
    pub kept: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptArchive {
    #[serde(default = "default_archive_format")]
    pub format: i64,
    #[serde(default)]
    pub files: BTreeMap<String, ArchivedKept>,
}
fn default_archive_format() -> i64 {
    1
}
impl Default for TranscriptArchive {
    fn default() -> Self {
        Self {
            format: 1,
            files: BTreeMap::new(),
        }
    }
}
impl TranscriptArchive {
    pub const CURRENT_FORMAT: i64 = 1;
    pub fn load(provider: ProviderId, storage: &dyn Storage) -> Option<Self> {
        let name = FileCache::archive_file_name(provider);
        let Some(data) = storage.load(&name) else {
            // A file that is there and cannot be read is not an empty archive.
            return storage.metadata(&name).is_none().then(Self::default);
        };
        let archive: Self = serde_json::from_slice(&data).ok()?;
        if archive.format > Self::CURRENT_FORMAT {
            return None;
        }
        Some(archive)
    }
    pub fn save(&self, provider: ProviderId, storage: &dyn Storage) -> bool {
        let Ok(data) = serde_json::to_vec(self) else {
            return false;
        };
        storage.save(&FileCache::archive_file_name(provider), Some(data))
    }
}

pub struct ClaimDigest;

impl ClaimDigest {
    pub fn of(text: &str) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in text.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }
    pub fn pack(digests: &[u64]) -> Option<String> {
        if digests.is_empty() {
            return None;
        }
        let mut data = Vec::with_capacity(digests.len() * 8);
        for digest in digests {
            data.extend_from_slice(&digest.to_le_bytes());
        }
        Some(base64::engine::general_purpose::STANDARD.encode(data))
    }
    pub fn unpack(packed: Option<&str>) -> Vec<u64> {
        let Some(packed) = packed else {
            return vec![];
        };
        let Ok(data) = base64::engine::general_purpose::STANDARD.decode(packed) else {
            return vec![];
        };
        let mut digests = Vec::new();
        for chunk in data.chunks_exact(8) {
            let bytes: [u8; 8] = match chunk.try_into() {
                Ok(bytes) => bytes,
                Err(_) => continue,
            };
            digests.push(u64::from_le_bytes(bytes));
        }
        digests
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    pub readings: i64,
    pub tokens: i64,
}
impl PartialOrd for Reach {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Reach {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.readings, self.tokens).cmp(&(other.readings, other.tokens))
    }
}

fn reach_of(entry: &FileEntry) -> Reach {
    let (readings, tokens) = entry.reach();
    Reach { readings, tokens }
}
fn counted_tokens_for_kept(entry: &ArchivedKept) -> i64 {
    let mut total = 0i64;
    for models in entry.days.values() {
        for tally in models.values() {
            total = adding_tokens(total, tally_total(tally));
        }
    }
    total
}

// ---------------------------------------------------------------------------
// Transcript line parsers

pub type Buckets = BTreeMap<String, BTreeMap<String, TokenTally>>;
pub type SlotTimings = BTreeMap<String, BTreeMap<String, ReplyTiming>>;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scanned {
    pub days: Buckets,
    pub partial: bool,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub is_review: bool,
    pub timings: SlotTimings,
    pub replies: BTreeMap<String, ScannedReply>,
    pub running_totals: Vec<String>,
}

impl Scanned {
    pub fn all_days(&self) -> Buckets {
        let mut days = self.days.clone();
        for reply in self.replies.values() {
            let old = days
                .get(&reply.slot)
                .and_then(|models| models.get(&reply.model))
                .cloned()
                .unwrap_or_default();
            days.entry(reply.slot.clone())
                .or_default()
                .insert(reply.model.clone(), old + reply.tally.clone());
        }
        days
    }
    pub fn all_timings(&self) -> SlotTimings {
        let mut timings = self.timings.clone();
        for reply in self.replies.values() {
            if let Some(timing) = &reply.timing {
                let old = timings
                    .get(&reply.slot)
                    .and_then(|models| models.get(&reply.model))
                    .cloned()
                    .unwrap_or_default();
                timings
                    .entry(reply.slot.clone())
                    .or_default()
                    .insert(reply.model.clone(), old.add(timing));
            }
        }
        timings
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CountField {
    Missing,
    Value(i64),
    Invalid,
}
impl CountField {
    fn is_missing(self) -> bool {
        matches!(self, Self::Missing)
    }
    fn resolved(self) -> Option<i64> {
        match self {
            Self::Missing => Some(0),
            Self::Value(value) => Some(value),
            Self::Invalid => None,
        }
    }
}

fn agent_count(value: &serde_json::Value) -> Option<i64> {
    use serde_json::Value;
    match value {
        Value::Bool(_) | Value::Null => None,
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                return (int >= 0).then_some(int);
            }
            if let Some(uint) = number.as_u64() {
                return i64::try_from(uint).ok();
            }
            let float = number.as_f64()?;
            if float.is_finite()
                && float >= 0.0
                && float.fract() == 0.0
                && float < 9_223_372_036_854_775_808.0
            {
                Some(float as i64)
            } else {
                None
            }
        }
        Value::String(string) => string
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|value| *value >= 0),
        _ => None,
    }
}

fn count_field(value: Option<&serde_json::Value>) -> CountField {
    let Some(value) = value else {
        return CountField::Missing;
    };
    if value.is_null() {
        return CountField::Missing;
    }
    match agent_count(value) {
        Some(count) => CountField::Value(count),
        None => CountField::Invalid,
    }
}

fn json_object(line: &[u8]) -> Option<serde_json::Map<String, serde_json::Value>> {
    match serde_json::from_slice::<serde_json::Value>(line).ok()? {
        serde_json::Value::Object(object) => Some(object),
        _ => None,
    }
}

fn object_at<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<&'a serde_json::Map<String, serde_json::Value>> {
    object.get(key)?.as_object()
}

fn string_at<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<&'a str> {
    object.get(key)?.as_str()
}

fn json_number_double(value: &serde_json::Value) -> Option<f64> {
    match value {
        serde_json::Value::Number(number) => number.as_f64(),
        serde_json::Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn line_contains(line: &[u8], needle: &str) -> bool {
    find_bytes(line, needle.as_bytes()).is_some()
}

fn timestamp_in(line: &[u8]) -> Option<String> {
    let key = b"\"timestamp\":\"";
    let start = find_bytes(line, key)?.checked_add(key.len())?;
    let rest = line.get(start..)?;
    let end = rest.iter().position(|byte| *byte == b'"')?;
    let raw = rest.get(..end)?;
    String::from_utf8(raw.to_vec()).ok()
}

fn parse_iso_timestamp(text: &str) -> Option<Instant> {
    DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|value| value.with_timezone(&Utc))
}

fn parse_claude_timestamp(text: &str) -> Option<Instant> {
    parse_iso_timestamp(text)
}

#[derive(Clone, Debug, PartialEq)]
struct OpenReply {
    id: String,
    model: String,
    slot: String,
    sent: Option<Instant>,
    finished: Instant,
    output: i64,
    first_token: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct ReplyClock {
    timings: BTreeMap<String, ReplyTiming>,
    pending: Option<Instant>,
    open: Option<OpenReply>,
    last_finished: Option<Instant>,
    done: BTreeSet<String>,
}

impl ReplyClock {
    fn sent(&mut self, at: Instant) {
        self.pending = Some(at);
    }
    fn reply(
        &mut self,
        id: &str,
        model: &str,
        slot: &str,
        output: i64,
        at: Instant,
        streamed: Option<f64>,
    ) {
        if let Some(open) = &mut self.open {
            if open.id == id {
                open.finished = at;
                open.output = output;
                return;
            }
        }
        self.finish();
        if self.done.contains(id) {
            return;
        }
        let sent = self.pending.map(|start| {
            self.last_finished
                .map(|last| if last > start { last } else { start })
                .unwrap_or(start)
        });
        self.pending = None;
        let first_token =
            sent.and_then(|sent| streamed.map(|streamed| seconds_between(sent, at) - streamed));
        self.open = Some(OpenReply {
            id: id.to_owned(),
            model: model.to_owned(),
            slot: slot.to_owned(),
            sent,
            finished: at,
            output,
            first_token,
        });
    }
    fn finish(&mut self) {
        let Some(reply) = self.open.take() else {
            return;
        };
        self.done.insert(reply.id.clone());
        self.last_finished = Some(reply.finished);
        let speed = reply
            .sent
            .and_then(|sent| ReplyTiming::output(reply.output, sent, reply.finished));
        let wait = reply.first_token.and_then(ReplyTiming::first_token);
        if speed.is_none() && wait.is_none() {
            return;
        }
        let mut timing = ReplyTiming::default();
        if let Some(speed) = speed {
            timing = timing.add(&speed);
        }
        if let Some(wait) = wait {
            timing = timing.add(&wait);
        }
        self.timings.insert(reply.id, timing);
    }
}

#[derive(Clone, Debug, PartialEq)]
struct CodexSpan {
    sent: Instant,
    finished: Instant,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct CodexReplyClock {
    timings: SlotTimings,
    sent: Option<Instant>,
    wrote: Option<Instant>,
    closed: Option<CodexSpan>,
}

impl CodexReplyClock {
    fn sent(&mut self, at: Instant) {
        if let (Some(sent), Some(wrote)) = (self.sent, self.wrote) {
            if wrote > sent {
                self.closed = Some(CodexSpan {
                    sent,
                    finished: wrote,
                });
            }
        }
        self.sent = Some(at);
        self.wrote = None;
    }
    fn wrote(&mut self, at: Instant) {
        if self.sent.is_some() {
            self.wrote = Some(at);
        }
    }
    fn first_token(&mut self, after: f64, slot: &str, model: &str) {
        let Some(timing) = ReplyTiming::first_token(after) else {
            return;
        };
        let old = self
            .timings
            .get(slot)
            .and_then(|models| models.get(model))
            .cloned()
            .unwrap_or_default();
        self.timings
            .entry(slot.to_owned())
            .or_default()
            .insert(model.to_owned(), old.add(&timing));
    }
    fn counted(&mut self, output: i64, slot: &str, model: &str) {
        let mut span = self.closed.take();
        if span.is_none() {
            if let (Some(sent), Some(wrote)) = (self.sent, self.wrote) {
                if wrote > sent {
                    span = Some(CodexSpan {
                        sent,
                        finished: wrote,
                    });
                    self.sent = None;
                    self.wrote = None;
                }
            }
        }
        let Some(span) = span else {
            return;
        };
        let Some(timing) = ReplyTiming::output(output, span.sent, span.finished) else {
            return;
        };
        let old = self
            .timings
            .get(slot)
            .and_then(|models| models.get(model))
            .cloned()
            .unwrap_or_default();
        self.timings
            .entry(slot.to_owned())
            .or_default()
            .insert(model.to_owned(), old.add(&timing));
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Cursor {
    scanned: Scanned,
    claude: ReplyClock,
    codex: CodexReplyClock,
    model: Option<String>,
    previous: Option<BTreeMap<String, i64>>,
    last_count_slot: Option<String>,
    forked: bool,
    replaying: bool,
    session: String,
    headed: bool,
}

fn parse_claude_lines(data: &[u8], cursor: &mut Cursor, calendar: LedgerCalendar) -> Scanned {
    let mut scanned = cursor.scanned.clone();
    let mut days = scanned.days.clone();
    let mut replies = scanned.replies.clone();
    let mut clock = cursor.claude.clone();
    for line in data.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        if line_contains(line, "\"type\":\"user\"")
            && let Some(sent) = timestamp_in(line).and_then(|s| parse_claude_timestamp(&s))
        {
            clock.sent(sent);
        }
        let renamed = line_contains(line, "\"customTitle\"");
        if renamed || scanned.title.is_none() || scanned.cwd.is_none() {
            if let Some(root) = json_object(line) {
                if scanned.cwd.is_none()
                    && let Some(cwd) = string_at(&root, "cwd").filter(|cwd| !cwd.is_empty())
                {
                    scanned.cwd = Some(cwd.to_owned());
                }
                let mut named = false;
                if renamed
                    && let Some(title) = string_at(&root, "customTitle").and_then(claude_title)
                {
                    scanned.title = Some(title);
                    named = true;
                }
                if !named
                    && scanned.title.is_none()
                    && string_at(&root, "type") == Some("user")
                    && root.get("isSidechain").and_then(|v| v.as_bool()) != Some(true)
                    && let Some(message) = object_at(&root, "message")
                    && let Some(text) = text_in(message.get("content"))
                    && let Some(title) = claude_title(&text)
                {
                    scanned.title = Some(title);
                }
            }
        }
        if !line_contains(line, "\"usage\"") {
            continue;
        }
        let Some(root) = json_object(line) else {
            continue;
        };
        if string_at(&root, "type") != Some("assistant") {
            continue;
        }
        let Some(message) = object_at(&root, "message") else {
            continue;
        };
        let Some(usage) = object_at(message, "usage") else {
            continue;
        };
        let Some(model) = string_at(message, "model") else {
            continue;
        };
        if model == "<synthetic>" {
            continue;
        }
        let Some(timestamp) = string_at(&root, "timestamp") else {
            continue;
        };
        let Some(at) = parse_claude_timestamp(timestamp) else {
            continue;
        };
        let slot = calendar.slot_key(at);
        let input_field = count_field(usage.get("input_tokens"));
        let written_field = count_field(usage.get("cache_creation_input_tokens"));
        let cache_read_field = count_field(usage.get("cache_read_input_tokens"));
        let output_field = count_field(usage.get("output_tokens"));
        let one_hour_field = match usage.get("cache_creation") {
            Some(value) if !value.is_null() => {
                let Some(object) = value.as_object() else {
                    continue;
                };
                count_field(object.get("ephemeral_1h_input_tokens"))
            }
            _ => CountField::Missing,
        };
        let (Some(input), Some(written), Some(cache_read), Some(output), Some(cache_write_1h)) = (
            input_field.resolved(),
            written_field.resolved(),
            cache_read_field.resolved(),
            output_field.resolved(),
            one_hour_field.resolved(),
        ) else {
            continue;
        };
        let Some(context) = TokenTally::checked_sum(&[input, written, cache_read]) else {
            continue;
        };
        let tally = TokenTally {
            input,
            cache_write: written,
            cache_read,
            output,
            cache_write1h: cache_write_1h.min(written),
            replies_without_cache_fields: if cache_read_field.is_missing()
                && written_field.is_missing()
            {
                1
            } else {
                0
            },
            context_bands: BTreeMap::new(),
        }
        .request(context);
        let Some(total) = tally.checked_total() else {
            continue;
        };
        if let Some(id) = string_at(message, "id") {
            let placed = replies
                .get(id)
                .map(|reply| reply.slot.clone())
                .unwrap_or_else(|| slot.clone());
            replies.insert(
                id.to_owned(),
                ScannedReply::new(placed.clone(), model.to_owned(), tally.clone()),
            );
            let streamed = root
                .get("thinkingDurationMs")
                .or_else(|| root.get("toolInputStreamMs"))
                .and_then(json_number_double)
                .map(|ms| ms / 1000.0);
            clock.reply(id, model, &placed, tally.output, at, streamed);
        } else {
            if total <= 0 {
                continue;
            }
            let old = days
                .get(&slot)
                .and_then(|models| models.get(model))
                .cloned()
                .unwrap_or_default();
            if let Some(merged) = old.checked_add(&tally) {
                days.entry(slot.clone())
                    .or_default()
                    .insert(model.to_owned(), merged);
            } else {
                scanned.partial = true;
            }
        }
    }
    cursor.claude = clock.clone();
    cursor.scanned = scanned.clone();
    cursor.scanned.days = days.clone();
    cursor.scanned.replies = replies.clone();
    clock.finish();
    for (id, timing) in &clock.timings {
        if let Some(reply) = replies.get_mut(id) {
            reply.timing = Some(timing.clone());
        }
    }
    scanned.days = days;
    scanned.replies = replies
        .into_iter()
        .filter(|(_, reply)| tally_total(&reply.tally) > 0)
        .collect();
    scanned
}

fn parse_claude_bytes(data: &[u8], calendar: LedgerCalendar) -> Scanned {
    let mut cursor = Cursor::default();
    parse_claude_lines(data, &mut cursor, calendar)
}

fn codex_counts(
    usage: &serde_json::Map<String, serde_json::Value>,
) -> Option<BTreeMap<String, i64>> {
    let mut counts = BTreeMap::new();
    for (name, key) in [
        ("input", "input_tokens"),
        ("cached", "cached_input_tokens"),
        ("cacheWrite", "cache_write_input_tokens"),
        ("output", "output_tokens"),
    ] {
        match count_field(usage.get(key)) {
            CountField::Missing => continue,
            CountField::Value(value) => {
                counts.insert(name.to_owned(), value);
            }
            CountField::Invalid => return None,
        }
    }
    Some(counts)
}

const CODEX_MODEL_ITEMS: [&str; 6] = [
    "\"role\":\"assistant\"",
    "\"type\":\"reasoning\"",
    "\"type\":\"function_call\"",
    "\"type\":\"custom_tool_call\"",
    "\"type\":\"web_search_call\"",
    "\"type\":\"local_shell_call\"",
];

fn parse_codex_lines(data: &[u8], cursor: &mut Cursor, calendar: LedgerCalendar) -> Scanned {
    let mut scanned = cursor.scanned.clone();
    let mut days = scanned.days.clone();
    let mut replies = scanned.replies.clone();
    let mut running_totals = scanned.running_totals.clone();
    let mut model = cursor.model.clone();
    let mut previous = cursor.previous.clone();
    let mut clock = cursor.codex.clone();
    let mut last_count_slot = cursor.last_count_slot.clone();
    let mut forked = cursor.forked;
    let mut replaying = cursor.replaying;
    let mut session = cursor.session.clone();
    let mut headed = cursor.headed;
    'lines: for line in data.split(|byte| *byte == b'\n') {
        if line.is_empty() {
            continue;
        }
        if !headed
            && line_contains(line, "\"session_meta\"")
            && let Some(root) = json_object(line)
            && string_at(&root, "type") == Some("session_meta")
            && let Some(payload) = object_at(&root, "payload")
        {
            headed = true;
            if let Some(id) = string_at(payload, "id").filter(|id| !id.is_empty()) {
                session = id.to_owned();
            }
            if let Some(parent) = string_at(payload, "forked_from_id").filter(|p| !p.is_empty()) {
                forked = true;
                let _ = parent;
            }
        }
        if line_contains(line, "\"task_started\"")
            && let Some(root) = json_object(line)
            && let Some(payload) = object_at(&root, "payload")
            && string_at(payload, "type") == Some("task_started")
        {
            let turn = string_at(payload, "turn_id").unwrap_or("");
            replaying = forked && turn.starts_with("rollout-");
            continue;
        }
        if line_contains(line, "\"type\":\"response_item\"")
            && let Some(at) = timestamp_in(line).and_then(|s| parse_claude_timestamp(&s))
        {
            if line_contains(line, "_call_output\"") || line_contains(line, "\"role\":\"user\"") {
                clock.sent(at);
            } else if CODEX_MODEL_ITEMS
                .iter()
                .any(|needle| line_contains(line, needle))
            {
                clock.wrote(at);
            }
        }
        if ((scanned.title.is_none() && !scanned.is_review) || scanned.cwd.is_none())
            && (line_contains(line, "\"cwd\"")
                || line_contains(line, "\"\"role\":\"user\"\"")
                || line_contains(line, "\"role\":\"user\""))
            && let Some(root) = json_object(line)
            && let Some(payload) = object_at(&root, "payload")
        {
            if scanned.cwd.is_none()
                && let Some(cwd) = string_at(payload, "cwd").filter(|cwd| !cwd.is_empty())
            {
                scanned.cwd = Some(cwd.to_owned());
            }
            if scanned.title.is_none()
                && !scanned.is_review
                && string_at(payload, "type") == Some("message")
                && string_at(payload, "role") == Some("user")
            {
                if is_codex_review(payload.get("content")) {
                    scanned.is_review = true;
                } else if let Some(title) = codex_title(payload.get("content")) {
                    scanned.title = Some(title);
                }
            }
        }
        if line_contains(line, "\"task_complete\"")
            && let Some(root) = json_object(line)
            && let Some(payload) = object_at(&root, "payload")
            && string_at(payload, "type") == Some("task_complete")
            && let Some(wait) = payload
                .get("time_to_first_token_ms")
                .and_then(json_number_double)
            && let Some(model) = model.clone()
        {
            let slot = last_count_slot.clone().or_else(|| {
                string_at(&root, "timestamp")
                    .and_then(parse_claude_timestamp)
                    .map(|at| calendar.slot_key(at))
            });
            if let Some(slot) = slot {
                clock.first_token(wait / 1000.0, &slot, &model);
            }
            continue;
        }
        let is_count = line_contains(line, "\"token_count\"");
        if !is_count && !line_contains(line, "\"model\"") {
            continue;
        }
        let Some(root) = json_object(line) else {
            continue;
        };
        let empty_payload = serde_json::Map::new();
        let payload = object_at(&root, "payload").unwrap_or(&empty_payload);
        if let Some(named) = string_at(payload, "model") {
            model = Some(named.to_owned());
        }
        if !is_count || string_at(payload, "type") != Some("token_count") {
            continue;
        }
        let Some(info) = object_at(payload, "info") else {
            continue;
        };
        let Some(totals) = object_at(info, "total_token_usage") else {
            continue;
        };
        let Some(timestamp) = string_at(&root, "timestamp") else {
            continue;
        };
        let Some(at) = parse_claude_timestamp(timestamp) else {
            continue;
        };
        let slot = calendar.slot_key(at);
        let Some(model_name) = model.clone() else {
            continue;
        };
        let Some(current) = codex_counts(totals).filter(|counts| !counts.is_empty()) else {
            continue;
        };
        let Some(total_tokens) = count_field(totals.get("total_tokens")).resolved() else {
            continue;
        };
        let last = match info.get("last_token_usage") {
            Some(value) if !value.is_null() => {
                let Some(usage) = value.as_object() else {
                    continue;
                };
                let Some(parsed) = codex_counts(usage) else {
                    continue;
                };
                Some(parsed)
            }
            _ => None,
        };
        let mut prior = previous.clone();
        if prior.is_none() && forked {
            let mut base = BTreeMap::new();
            for (key, value) in &current {
                let last_value = last
                    .as_ref()
                    .and_then(|map| map.get(key))
                    .copied()
                    .unwrap_or(0);
                let Some(difference) = value.checked_sub(last_value) else {
                    continue 'lines;
                };
                base.insert(key.clone(), difference.max(0));
            }
            prior = Some(base);
        }
        let mut delta = BTreeMap::new();
        for (key, value) in &current {
            let prior_value = prior
                .as_ref()
                .and_then(|map| map.get(key))
                .copied()
                .unwrap_or(0);
            let Some(difference) = value.checked_sub(prior_value) else {
                continue 'lines;
            };
            delta.insert(key.clone(), difference.max(0));
        }
        let Some(fresh_input) = delta
            .get("input")
            .copied()
            .unwrap_or(0)
            .checked_sub(delta.get("cached").copied().unwrap_or(0))
        else {
            continue 'lines;
        };
        let tally = TokenTally {
            input: fresh_input.max(0),
            cache_write: delta.get("cacheWrite").copied().unwrap_or(0),
            cache_read: delta.get("cached").copied().unwrap_or(0),
            output: delta.get("output").copied().unwrap_or(0),
            cache_write1h: 0,
            replies_without_cache_fields: 0,
            context_bands: BTreeMap::new(),
        }
        .request(
            last.as_ref()
                .and_then(|m| m.get("input"))
                .copied()
                .unwrap_or(0),
        );
        let Some(tally_total_count) = tally.checked_total() else {
            continue;
        };
        let mut merged_previous = previous.clone().unwrap_or_default();
        for (key, value) in current {
            merged_previous.insert(key, value);
        }
        previous = Some(merged_previous.clone());
        if replaying || tally_total_count <= 0 {
            continue;
        }
        let total = format!(
            "{}:{}:{}:{}",
            previous
                .as_ref()
                .and_then(|map| map.get("input"))
                .copied()
                .unwrap_or(0),
            previous
                .as_ref()
                .and_then(|map| map.get("cached"))
                .copied()
                .unwrap_or(0),
            previous
                .as_ref()
                .and_then(|map| map.get("output"))
                .copied()
                .unwrap_or(0),
            total_tokens
        );
        if forked {
            let id = format!("codex:{session}:{total}");
            if replies.contains_key(&id) {
                continue;
            }
            let mut reply = ScannedReply::new(slot.clone(), model_name.clone(), tally.clone());
            reply.running_total = Some(total);
            reply.from_fork = Some(true);
            replies.insert(id, reply);
        } else {
            let old = days
                .get(&slot)
                .and_then(|models| models.get(&model_name))
                .cloned()
                .unwrap_or_default();
            let Some(merged) = old.checked_add(&tally) else {
                scanned.partial = true;
                continue;
            };
            days.entry(slot.clone())
                .or_default()
                .insert(model_name.clone(), merged);
            running_totals.push(total);
        }
        last_count_slot = Some(slot.clone());
        clock.counted(tally.output, &slot, &model_name);
    }
    scanned.days = days;
    scanned.replies = replies;
    scanned.running_totals = running_totals;
    scanned.timings = clock.timings.clone();
    cursor.scanned = scanned.clone();
    cursor.codex = clock;
    cursor.model = model;
    cursor.previous = previous;
    cursor.last_count_slot = last_count_slot;
    cursor.forked = forked;
    cursor.replaying = replaying;
    cursor.session = session;
    cursor.headed = headed;
    scanned
}

fn parse_codex_bytes(data: &[u8], calendar: LedgerCalendar) -> Scanned {
    let mut cursor = Cursor::default();
    parse_codex_lines(data, &mut cursor, calendar)
}

fn parse_whole(data: &[u8], provider: ProviderId, calendar: LedgerCalendar) -> Scanned {
    match provider {
        ProviderId::ClaudeCode => parse_claude_bytes(data, calendar),
        ProviderId::Codex => parse_codex_bytes(data, calendar),
        _ => Scanned::default(),
    }
}

// ---------------------------------------------------------------------------
// Titles, review detection and links

static LINK_PATTERNS: std::sync::LazyLock<Vec<(Option<Regex>, &'static str)>> =
    std::sync::LazyLock::new(|| {
        vec![
            (Regex::new(r#"!?\[([^\]]+)\]\([^)]*\)"#).ok(), "$1"),
            (Regex::new(r#"!?\[\]\(([^)\s]+)[^)]*\)"#).ok(), "$1"),
            (Regex::new(r#"\[(https?://[^\]\s]+)\]"#).ok(), "$1"),
            (Regex::new(r#"<(https?://[^>\s]+)>"#).ok(), "$1"),
        ]
    });

static LINK_ONLY: std::sync::LazyLock<Option<Regex>> =
    std::sync::LazyLock::new(|| Regex::new(r#"^https?://\S+$"#).ok());

static SCHEME_PREFIX: std::sync::LazyLock<Option<Regex>> =
    std::sync::LazyLock::new(|| Regex::new(r#"^https?://"#).ok());

fn unwrapping_links(line: &str) -> String {
    let mut result = line.to_owned();
    for (pattern, replacement) in LINK_PATTERNS.iter() {
        if let Some(pattern) = pattern {
            result = pattern.replace_all(&result, *replacement).into_owned();
        }
    }
    result
}

fn collapsing_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_link_only(line: &str) -> bool {
    LINK_ONLY
        .as_ref()
        .is_some_and(|pattern| pattern.is_match(line))
}

fn compact_link(link: &str) -> String {
    if let Ok(url) = url::Url::parse(link) {
        if let Some(host) = url.host_str().filter(|host| !host.is_empty()) {
            let segments: Vec<&str> = url
                .path()
                .split('/')
                .filter(|segment| !segment.is_empty())
                .collect();
            let Some(first) = segments.first() else {
                return host.to_owned();
            };
            return format!(
                "{host}/{first}{}",
                if segments.len() > 1 { "/…" } else { "" }
            );
        }
    }
    if let Some(pattern) = SCHEME_PREFIX.as_ref() {
        pattern.replace(link, "").into_owned()
    } else {
        link.to_owned()
    }
}

fn claude_title(text: &str) -> Option<String> {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || (trimmed.starts_with('<') && !trimmed.starts_with("<http"))
        || trimmed.starts_with("Caveat:")
    {
        return None;
    }
    let lines: Vec<String> = trimmed
        .split([
            '\n', '\r', '\u{000B}', '\u{000C}', '\u{0085}', '\u{2028}', '\u{2029}',
        ])
        .map(|line| collapsing_whitespace(&unwrapping_links(line)))
        .filter(|line| !line.is_empty())
        .collect();
    let first = lines.first()?;
    let cleaned = if is_link_only(first) {
        lines
            .iter()
            .find(|line| !is_link_only(line))
            .cloned()
            .unwrap_or_else(|| compact_link(first))
    } else {
        lines.join(" ")
    };
    if cleaned.is_empty() {
        return None;
    }
    let count = cleaned.graphemes(true).count();
    if count <= 70 {
        Some(cleaned)
    } else {
        let prefix: String = cleaned.graphemes(true).take(69).collect();
        Some(format!("{prefix}…"))
    }
}

pub const CODEX_REVIEW_OPENING: &str = "The following is the Codex agent history";

fn text_in(content: Option<&serde_json::Value>) -> Option<String> {
    match content? {
        serde_json::Value::String(text) => Some(text.clone()),
        serde_json::Value::Array(parts) => {
            for part in parts {
                if let Some(text) = part
                    .as_object()
                    .and_then(|object| object.get("text"))
                    .and_then(|value| value.as_str())
                    .filter(|text| !text.is_empty())
                {
                    return Some(text.to_owned());
                }
            }
            None
        }
        _ => None,
    }
}

fn is_codex_review(content: Option<&serde_json::Value>) -> bool {
    text_in(content).is_some_and(|text| text.trim().starts_with(CODEX_REVIEW_OPENING))
}

fn codex_title(content: Option<&serde_json::Value>) -> Option<String> {
    let text = text_in(content)?;
    let mut opening = text.trim().to_owned();
    if opening.starts_with("# AGENTS.md instructions") || opening.starts_with(CODEX_REVIEW_OPENING)
    {
        return None;
    }
    if opening.starts_with("# Context from my IDE setup")
        || opening.starts_with("# Files mentioned by the user")
    {
        let marker = "## My request for Codex:";
        let index = opening.find(marker)?;
        let start = index.checked_add(marker.len())?;
        opening = opening.get(start..).unwrap_or("").to_owned();
    }
    claude_title(&opening)
}

// ---------------------------------------------------------------------------
// File cache scan and ledger reader

#[derive(Clone, Debug, PartialEq, Eq)]
enum ContentStamp {
    Metadata { size: u64, modified: Instant },
    Content { size: u64, digest: [u8; 32] },
}

fn content_stamp(storage: &dyn Storage, name: &str) -> Option<ContentStamp> {
    if let Some((size, modified)) = storage.metadata(name) {
        return Some(ContentStamp::Metadata { size, modified });
    }
    let bytes = storage.load(name)?;
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    Some(ContentStamp::Content {
        size: u64::try_from(bytes.len()).ok()?,
        digest,
    })
}

#[derive(Clone, Debug, PartialEq)]
struct Inputs {
    logs: BTreeMap<String, Stamp>,
    base: Option<ContentStamp>,
    delta: Option<ContentStamp>,
    archive: Option<ContentStamp>,
    prices: PriceTable,
    zone: LedgerCalendar,
}

#[derive(Clone, Debug, PartialEq)]
struct TranscriptBoundary {
    identity: Option<u64>,
    digest: [u8; 32],
}
impl TranscriptBoundary {
    fn of_files(files: &dyn Files, path: &Path, length: usize) -> Option<Self> {
        if length < 4096 {
            return None;
        }
        let identity = files.identity(path);
        let head = files.read_range(path, 0, 4096)?;
        if head.len() != 4096 {
            return None;
        }
        let tail_offset = u64::try_from(length.checked_sub(4096)?).ok()?;
        let tail = files.read_range(path, tail_offset, 4096)?;
        if tail.len() != 4096 {
            return None;
        }
        let mut hasher = Sha256::new();
        hasher.update(head);
        hasher.update(tail);
        Some(Self {
            identity,
            digest: hasher.finalize().into(),
        })
    }
}

fn read_whole_file(files: &dyn Files, path: &Path) -> Option<Vec<u8>> {
    match files.length(path) {
        Some(length) => {
            let length = usize::try_from(length).ok()?;
            files
                .read_range(path, 0, length)
                .or_else(|| if length == 0 { Some(Vec::new()) } else { None })
        }
        None => files.read(path),
    }
}

fn read_file_range(
    files: &dyn Files,
    path: &Path,
    offset: usize,
    length: usize,
) -> Option<Vec<u8>> {
    if length == 0 {
        return Some(Vec::new());
    }
    files.read_range(path, u64::try_from(offset).ok()?, length)
}

#[derive(Clone, Debug, PartialEq)]
struct Checkpoint {
    provider: ProviderId,
    stamp: Stamp,
    boundary: Option<TranscriptBoundary>,
    cursor: Cursor,
}

#[derive(Clone, Debug, Default)]
struct Scan {
    buckets: Buckets,
    timings: SlotTimings,
    files: BTreeMap<String, FileEntry>,
    reusable: bool,
    partial: bool,
}
impl Scan {
    fn add(&mut self, days: &Buckets, file_timings: &SlotTimings) {
        for (day, models) in days {
            for (model, tally) in models {
                let old = self
                    .buckets
                    .get(day)
                    .and_then(|models| models.get(model))
                    .cloned()
                    .unwrap_or_default();
                let Some(sum) = old.checked_add(tally) else {
                    self.partial = true;
                    continue;
                };
                self.buckets
                    .entry(day.clone())
                    .or_default()
                    .insert(model.clone(), sum);
            }
        }
        for (day, models) in file_timings {
            for (model, timing) in models {
                let old = self
                    .timings
                    .get(day)
                    .and_then(|models| models.get(model))
                    .cloned()
                    .unwrap_or_default();
                self.timings
                    .entry(day.clone())
                    .or_default()
                    .insert(model.clone(), old.add(timing));
            }
        }
    }
}

fn is_compressed(path: &str) -> bool {
    path.ends_with(".jsonl.zst")
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
        .to_owned()
}

fn rollout_name(path: &str) -> String {
    let name = file_name(path);
    if is_compressed(&name) {
        name.strip_suffix(".zst").unwrap_or(&name).to_owned()
    } else {
        name
    }
}

fn one_per_rollout<V, M: Ord>(
    entries: &BTreeMap<String, V>,
    measure: impl Fn(&V) -> M,
) -> BTreeMap<String, V>
where
    V: Clone,
{
    let mut chosen: HashMap<String, (String, bool, M)> = HashMap::new();
    for (path, value) in entries {
        let name = rollout_name(path);
        let own = measure(value);
        let plain = !is_compressed(path);
        let replace = match chosen.get(&name) {
            None => true,
            Some(held) => match own.cmp(&held.2) {
                std::cmp::Ordering::Equal => {
                    if held.1 != plain {
                        plain
                    } else {
                        path < &held.0
                    }
                }
                order => order == std::cmp::Ordering::Greater,
            },
        };
        if replace {
            chosen.insert(name, (path.clone(), plain, own));
        }
    }
    let keep: HashSet<String> = chosen.into_values().map(|(path, _, _)| path).collect();
    entries
        .iter()
        .filter(|(path, _)| keep.contains(*path))
        .map(|(path, value)| (path.clone(), value.clone()))
        .collect()
}

fn plain_path(path: &str) -> &str {
    if path.starts_with("/private/") {
        path.get(8..).unwrap_or(path)
    } else {
        path
    }
}

fn is_inside(files: &dyn Files, path: &str, roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| {
        [path_text(root), path_text(&files.canonical(root))]
            .iter()
            .any(|candidate| plain_path(path).starts_with(&format!("{}/", plain_path(candidate))))
    })
}

fn matches_log_file(path: &Path, include_compressed: bool) -> bool {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    path.extension().and_then(|ext| ext.to_str()) == Some("jsonl")
        || (include_compressed && is_compressed(name))
}

fn log_files(files: &dyn Files, roots: &[PathBuf], compressed: bool) -> Vec<PathBuf> {
    let mut result: BTreeSet<PathBuf> = BTreeSet::new();
    for root in roots {
        if !files.exists(root) {
            continue;
        }
        if files.is_file(root) {
            if matches_log_file(root, compressed) {
                result.insert(root.clone());
            }
            continue;
        }
        let mut seen: HashSet<PathBuf> = HashSet::new();
        let mut stack = vec![root.clone()];
        while let Some(directory) = stack.pop() {
            let canonical = files.canonical(&directory);
            if !seen.insert(canonical) {
                continue;
            }
            for child in files.list(&directory) {
                let name = child.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if name.starts_with('.') {
                    continue;
                }
                if files.is_file(&child) {
                    if matches_log_file(&child, compressed) {
                        result.insert(child);
                    }
                } else if files.exists(&child) {
                    stack.push(child);
                }
            }
        }
    }
    result.into_iter().collect()
}

fn load_calendar_cache_roots(
    provider: ProviderId,
    home: &Path,
    moved: &HashMap<ProviderId, PathBuf>,
) -> Vec<PathBuf> {
    let folder = |usual: &str| {
        moved
            .get(&provider)
            .map_or_else(|| home.join(usual), Clone::clone)
    };
    match provider {
        ProviderId::ClaudeCode => vec![folder(".claude").join("projects")],
        ProviderId::Codex => {
            let codex = folder(".codex");
            vec![codex.join("sessions"), codex.join("archived_sessions")]
        }
        _ => vec![],
    }
}

pub struct UsageLedgerReader {
    pub home: PathBuf,
    /// The tools' folders that have been moved from the usual place.
    moved: HashMap<ProviderId, PathBuf>,
    pub calendar: LedgerCalendar,
    cached: HashMap<ProviderId, UsageLedger>,
    validated: HashMap<ProviderId, Inputs>,
    cursors: HashMap<String, Checkpoint>,
    undecodable: HashMap<ProviderId, BTreeMap<String, (Stamp, String)>>,
    parsed_bytes: usize,
}

impl UsageLedgerReader {
    pub fn new(home: impl Into<PathBuf>) -> Self {
        Self {
            home: home.into(),
            moved: HashMap::new(),
            calendar: LedgerCalendar::utc(),
            cached: HashMap::new(),
            validated: HashMap::new(),
            cursors: HashMap::new(),
            undecodable: HashMap::new(),
            parsed_bytes: 0,
        }
    }
    pub fn from_env(env: &Env) -> Self {
        let mut reader = Self::new(env.paths.home().to_path_buf())
            .with_calendar(LedgerCalendar::from_clock(env.clock.as_ref()));
        for (provider, tool) in [
            (ProviderId::ClaudeCode, "claude"),
            (ProviderId::Codex, "codex"),
        ] {
            if let Some(folder) = env.paths.config(tool) {
                reader.moved.insert(provider, folder.to_owned());
            }
        }
        reader
    }
    pub fn with_calendar(mut self, calendar: LedgerCalendar) -> Self {
        self.calendar = calendar;
        self
    }
    pub fn with_clock(mut self, clock: &dyn Clock) -> Self {
        self.calendar = LedgerCalendar::from_clock(clock);
        self
    }
    pub fn parsed_bytes(&self) -> usize {
        self.parsed_bytes
    }
    pub fn notes(&self, provider: ProviderId) -> Vec<String> {
        let mut notes: Vec<String> = self
            .undecodable
            .get(&provider)
            .into_iter()
            .flat_map(|map| map.iter())
            .map(|(path, (_, reason))| format!("{}: {}", file_name(path), reason))
            .collect();
        notes.sort();
        notes
    }

    pub fn slot_key(at: Instant, calendar: LedgerCalendar) -> String {
        calendar.slot_key(at)
    }
    pub fn slot_date(key: &str, calendar: LedgerCalendar) -> Option<Instant> {
        calendar.slot_date(key)
    }
    pub fn title(text: &str) -> Option<String> {
        claude_title(text)
    }
    pub fn compact_link(link: &str) -> String {
        compact_link(link)
    }
    pub fn text(content: Option<&serde_json::Value>) -> Option<String> {
        text_in(content)
    }
    pub fn codex_title(content: Option<&serde_json::Value>) -> Option<String> {
        codex_title(content)
    }
    pub fn is_codex_review(content: Option<&serde_json::Value>) -> bool {
        is_codex_review(content)
    }
    pub fn session_file(path: &str) -> String {
        session_file(path)
    }
    pub fn project(file: &Path, provider: ProviderId) -> Option<UsageProject> {
        project_of(file, provider)
    }
    pub fn is_compressed_path(path: &str) -> bool {
        is_compressed(path)
    }
    pub fn rollout_name(path: &str) -> String {
        rollout_name(path)
    }
    pub fn session_slots(
        totals: &BTreeMap<String, (i64, f64, i64)>,
        calendar: LedgerCalendar,
    ) -> Vec<LedgerSlot> {
        let mut slots: Vec<LedgerSlot> = totals
            .iter()
            .filter_map(|(key, (tokens, cost, unpriced))| {
                let start = calendar.slot_date(key)?;
                let mut slot = LedgerSlot::new(start, *tokens, *cost);
                slot.unpriced_tokens = *unpriced;
                Some(slot)
            })
            .collect();
        slots.sort_by_key(|slot| slot.start);
        slots
    }

    pub fn price(
        buckets: &Buckets,
        prices: &PriceTable,
        calendar: LedgerCalendar,
        vendor: Option<&str>,
        timings: &SlotTimings,
    ) -> UsageLedger {
        priced(buckets, prices, calendar, vendor, timings)
    }

    /// One row per conversation from each file's own buckets.
    pub fn transcript_sessions(
        &self,
        files: &BTreeMap<String, FileEntry>,
        provider: ProviderId,
        prices: &PriceTable,
    ) -> Vec<LedgerSession> {
        self.sessions(files, provider, prices)
    }

    pub fn parse_claude_code(&self, data: &[u8]) -> Scanned {
        parse_claude_bytes(data, self.calendar)
    }
    pub fn parse_file(&self, files: &dyn Files, file: &Path, provider: ProviderId) -> Scanned {
        let data = read_whole_file(files, file).unwrap_or_default();
        parse_whole(&data, provider, self.calendar)
    }
    pub fn parse(&self, files: &dyn Files, file: &Path, provider: ProviderId) -> Scanned {
        self.parse_file(files, file, provider)
    }

    pub fn parse_growing(
        &mut self,
        file: &Path,
        provider: ProviderId,
        stamp: Stamp,
        previous: Option<Stamp>,
        files: &dyn Files,
    ) -> Scanned {
        let actual_len = files.length(file).unwrap_or(0);
        let mut cursor = Cursor::default();
        let key = path_text(file);
        let mut start = 0usize;
        if let Some(old) = self.cursors.remove(&key) {
            let size_ok = stamp.size > old.stamp.size && stamp.modified >= old.stamp.modified;
            let old_size = usize::try_from(old.stamp.size).unwrap_or(usize::MAX);
            let boundary_ok = old.stamp.size >= 4096
                && TranscriptBoundary::of_files(files, file, old_size)
                    .is_some_and(|boundary| Some(boundary) == old.boundary);
            if old.provider == provider && previous == Some(old.stamp) && size_ok && boundary_ok {
                start = usize::try_from(old.stamp.size).unwrap_or(0);
                cursor = old.cursor;
            }
        }
        let available = usize::try_from(actual_len)
            .unwrap_or(usize::MAX)
            .saturating_sub(start);
        let slice = read_file_range(files, file, start, available).unwrap_or_default();
        let progress_bytes = slice.len();
        let progress_newline = slice.last() == Some(&b'\n');
        let calendar = self.calendar;
        let result = match provider {
            ProviderId::ClaudeCode => parse_claude_lines(&slice, &mut cursor, calendar),
            ProviderId::Codex => parse_codex_lines(&slice, &mut cursor, calendar),
            _ => Scanned::default(),
        };
        self.parsed_bytes = self.parsed_bytes.saturating_add(progress_bytes);
        let expected = stamp.size.saturating_sub(start as i64);
        if (progress_bytes as i64) > expected {
            return result;
        }
        if (progress_bytes as i64) < expected {
            let full_len = usize::try_from(actual_len).unwrap_or(0);
            let full = read_file_range(files, file, 0, full_len).unwrap_or_default();
            return parse_whole(&full, provider, calendar);
        }
        let recomputed = Stamp {
            size: i64::try_from(actual_len).unwrap_or(i64::MAX),
            modified: files
                .modified(file)
                .map(unix_seconds)
                .unwrap_or(stamp.modified),
        };
        if progress_newline
            && stamp.size >= 256 * 1024
            && (self.cursors.len() < 8
                || self
                    .cursors
                    .values()
                    .any(|checkpoint| checkpoint.stamp.modified <= stamp.modified))
            && cursor.scanned.replies.len() + cursor.scanned.running_totals.len() <= 10_000
            && recomputed == stamp
            && let Some(boundary) = TranscriptBoundary::of_files(
                files,
                file,
                usize::try_from(stamp.size).unwrap_or(usize::MAX),
            )
        {
            if self.cursors.len() >= 8 {
                if let Some(oldest) = self
                    .cursors
                    .iter()
                    .min_by(|a, b| a.1.stamp.modified.total_cmp(&b.1.stamp.modified))
                    .map(|(key, _)| key.clone())
                {
                    self.cursors.remove(&oldest);
                }
            }
            self.cursors.insert(
                key,
                Checkpoint {
                    provider,
                    stamp,
                    boundary: Some(boundary),
                    cursor,
                },
            );
        }
        result
    }

    fn parse_compressed(
        &self,
        file: &Path,
        provider: ProviderId,
        files: &dyn Files,
    ) -> Result<Scanned, String> {
        if provider != ProviderId::Codex {
            return Ok(Scanned::default());
        }
        let Some(data) = read_whole_file(files, file) else {
            return Err("zstd decode failed: the file could not be opened".into());
        };
        if !data.starts_with(compression::MAGIC) {
            return Err("zstd decode failed: not a zstd stream".into());
        }
        let decoded = compression::decode(&data, compression::LIMIT, MAX_COMPRESSED_BYTES)
            .map_err(|failure| match failure {
                compression::Failure::TooLarge => {
                    "zstd stream exceeded the decoding ceiling".to_owned()
                }
                compression::Failure::Corrupt => {
                    "zstd decode failed: data corruption detected".to_owned()
                }
            })?;
        if !decoded.complete {
            return Err("zstd decode failed: the stream ends inside a frame".into());
        }
        if decoded
            .bytes
            .split(|byte| *byte == b'\n')
            .any(|line| line.len() > MAX_COMPRESSED_LINE)
        {
            return Err("zstd stream exceeded the decoding ceiling".into());
        }
        Ok(parse_codex_bytes(&decoded.bytes, self.calendar))
    }

    pub fn ledger_in_env(
        &mut self,
        env: &Env,
        provider: ProviderId,
        refresh: bool,
        prices: &PriceTable,
    ) -> UsageLedger {
        let now = env.clock.now();
        self.ledger(
            provider,
            refresh,
            prices,
            env.files.as_ref(),
            env.storage.as_ref(),
            now,
        )
    }

    /// Swift's default path: use supplied prices when given, otherwise load
    /// the model price table through the injected HTTP/storage environment.
    pub async fn ledger_with_model_prices(
        &mut self,
        env: &Env,
        model_prices: &ModelPrices,
        provider: ProviderId,
        refresh: bool,
        supplied: Option<&PriceTable>,
    ) -> UsageLedger {
        let prices = match supplied {
            Some(prices) => prices.clone(),
            None => model_prices.prices(env).await,
        };
        self.ledger_in_env(env, provider, refresh, &prices)
    }

    pub fn ledger(
        &mut self,
        provider: ProviderId,
        refresh: bool,
        prices: &PriceTable,
        files: &dyn Files,
        storage: &dyn Storage,
        now: Instant,
    ) -> UsageLedger {
        if !refresh {
            if let Some(cached) = self.cached.get(&provider) {
                return cached.clone();
            }
        }
        self.parsed_bytes = 0;
        let roots = load_calendar_cache_roots(provider, &self.home, &self.moved);
        let mut listed: BTreeMap<String, (PathBuf, Stamp)> = BTreeMap::new();
        for file in log_files(files, &roots, provider == ProviderId::Codex) {
            let Some(stamp) = Stamp::of_file(files, &file) else {
                continue;
            };
            listed.insert(path_text(&file), (file, stamp));
        }
        let logs: BTreeMap<String, Stamp> = listed
            .iter()
            .map(|(path, (_, stamp))| (path.clone(), *stamp))
            .collect();
        let before = Inputs {
            logs: logs.clone(),
            base: content_stamp(storage, &FileCache::file_name(provider)),
            delta: content_stamp(storage, &FileCache::delta_file_name(provider)),
            archive: content_stamp(storage, &FileCache::archive_file_name(provider)),
            prices: prices.clone(),
            zone: self.calendar,
        };
        if let Some(existing) = self.cached.get(&provider) {
            if self.validated.get(&provider) == Some(&before) {
                return existing.clone();
            }
        }
        let scanned = self.scan(provider, &roots, listed, files, storage, now);
        let mut ledger = priced(
            &scanned.buckets,
            prices,
            self.calendar,
            None,
            &scanned.timings,
        );
        ledger.has_partial_counts = ledger.has_partial_counts || scanned.partial;
        if !ledger.has_partial_counts {
            ledger.sessions = self.sessions(&scanned.files, provider, prices);
        }
        let after = Inputs {
            logs,
            base: content_stamp(storage, &FileCache::file_name(provider)),
            delta: content_stamp(storage, &FileCache::delta_file_name(provider)),
            archive: content_stamp(storage, &FileCache::archive_file_name(provider)),
            prices: prices.clone(),
            zone: self.calendar,
        };
        if after.base.is_some() && scanned.reusable {
            self.validated.insert(provider, after);
        } else {
            self.validated.remove(&provider);
        }
        self.cached.insert(provider, ledger.clone());
        ledger
    }

    #[allow(clippy::too_many_lines)]
    fn scan(
        &mut self,
        provider: ProviderId,
        roots: &[PathBuf],
        mut listed: BTreeMap<String, (PathBuf, Stamp)>,
        files: &dyn Files,
        storage: &dyn Storage,
        now: Instant,
    ) -> Scan {
        let archives = true;
        let mut cache_delta = CacheDelta::default();
        let mut cache = FileCache::load_with_delta(provider, storage, &mut cache_delta);
        let mut archive = TranscriptArchive::load(provider, storage);
        let mut archive_changed = false;
        let mut result = Scan::default();
        let mut fresh: BTreeMap<String, FileEntry> = BTreeMap::new();
        let mut names: BTreeSet<String> = BTreeSet::new();
        let mut changed: BTreeSet<String> = BTreeSet::new();
        let mut failed: BTreeMap<String, (Stamp, String)> =
            self.undecodable.get(&provider).cloned().unwrap_or_default();
        failed.retain(|key, value| listed.get(key).is_some_and(|(_, stamp)| *stamp == value.0));
        listed.retain(|key, _| !failed.contains_key(key));
        if provider == ProviderId::Codex {
            let plain: BTreeMap<String, Stamp> = listed
                .iter()
                .filter(|(key, _)| !is_compressed(key))
                .map(|(key, (_, stamp))| (key.clone(), *stamp))
                .collect();
            let chosen = one_per_rollout(&plain, |stamp| stamp.size);
            listed.retain(|key, _| is_compressed(key) || chosen.contains_key(key));
        }
        self.cursors
            .retain(|key, checkpoint| checkpoint.provider != provider || listed.contains_key(key));
        for (key, (file, stamp)) in &listed {
            let known = cache.files.remove(key);
            if let Some(known_entry) = &known {
                if known_entry.checked_counts.is_some() && known_entry.stamp == *stamp {
                    fresh.insert(key.clone(), known_entry.clone());
                    if provider == ProviderId::Codex {
                        names.insert(rollout_name(key));
                    }
                    continue;
                }
            }
            let parsed = if is_compressed(key) {
                self.parse_compressed(file, provider, files)
            } else {
                Ok(self.parse_growing(
                    file,
                    provider,
                    *stamp,
                    known.as_ref().map(|entry| entry.stamp),
                    files,
                ))
            };
            match parsed {
                Ok(scanned) => {
                    changed.insert(key.clone());
                    fresh.insert(
                        key.clone(),
                        FileEntry {
                            stamp: *stamp,
                            days: scanned.days,
                            title: scanned.title,
                            cwd: scanned.cwd,
                            is_review: if scanned.is_review { Some(true) } else { None },
                            timings: Some(scanned.timings),
                            replies: Some(scanned.replies),
                            running_totals: if scanned.running_totals.is_empty() {
                                None
                            } else {
                                Some(scanned.running_totals)
                            },
                            checked_counts: Some(!scanned.partial),
                        },
                    );
                }
                Err(reason) => {
                    failed.insert(key.clone(), (*stamp, reason));
                    if let Some(known_entry) = known {
                        cache.files.insert(key.clone(), known_entry);
                    }
                    continue;
                }
            }
            if provider == ProviderId::Codex {
                names.insert(rollout_name(key));
            }
        }
        self.undecodable.insert(provider, failed);
        let counting = if provider == ProviderId::Codex {
            one_per_rollout(&fresh, reach_of)
        } else {
            fresh.clone()
        };
        if let Some(archive) = &mut archive {
            let back: Vec<String> = archive
                .files
                .keys()
                .filter(|path| fresh.contains_key(*path) || names.contains(&rollout_name(path)))
                .cloned()
                .collect();
            for path in &back {
                archive.files.remove(path);
            }
            if !back.is_empty() {
                archive_changed = true;
            }
        }
        let mut gone: BTreeMap<String, FileEntry> = if !archives {
            BTreeMap::new()
        } else {
            cache
                .files
                .iter()
                .filter(|(path, _)| {
                    !names.contains(&rollout_name(path))
                        && archive
                            .as_ref()
                            .is_none_or(|kept| !kept.files.contains_key(*path))
                        && is_inside(files, path, roots)
                })
                .map(|(path, entry)| (path.clone(), entry.clone()))
                .collect()
        };
        if provider == ProviderId::Codex {
            let kept_names: HashSet<String> = archive
                .as_ref()
                .map(|kept| kept.files.keys().map(|path| rollout_name(path)).collect())
                .unwrap_or_default();
            let filtered: BTreeMap<String, FileEntry> = gone
                .into_iter()
                .filter(|(path, _)| !kept_names.contains(&rollout_name(path)))
                .collect();
            gone = one_per_rollout(&filtered, reach_of);
        }
        let mut merged: BTreeMap<String, FileEntry> = counting.clone();
        for (path, entry) in &gone {
            merged.entry(path.clone()).or_insert_with(|| entry.clone());
        }
        let mut ordered: Vec<(String, FileEntry, String, bool)> = merged
            .into_iter()
            .map(|(key, entry)| {
                let first = entry.first_slot().unwrap_or_default();
                let fork = entry.is_fork();
                (key, entry, first, fork)
            })
            .collect();
        ordered.sort_by(|a, b| {
            if a.3 != b.3 {
                return if !a.3 {
                    std::cmp::Ordering::Less
                } else {
                    std::cmp::Ordering::Greater
                };
            }
            if a.2 != b.2 {
                return a.2.cmp(&b.2);
            }
            let left = rollout_name(&a.0);
            let right = rollout_name(&b.0);
            if left != right {
                left.cmp(&right)
            } else {
                a.0.cmp(&b.0)
            }
        });
        let kept: BTreeMap<String, ArchivedKept> = if provider == ProviderId::Codex {
            let all = archive
                .as_ref()
                .map(|kept| kept.files.clone())
                .unwrap_or_default();
            one_per_rollout(&all, counted_tokens_for_kept)
        } else {
            archive
                .as_ref()
                .map(|kept| kept.files.clone())
                .unwrap_or_default()
        };
        let kept_claims: HashSet<u64> = kept
            .values()
            .flat_map(|entry| ClaimDigest::unpack(entry.claims.as_deref()))
            .collect();
        let kept_totals: HashSet<u64> = kept
            .values()
            .flat_map(|entry| ClaimDigest::unpack(entry.totals.as_deref()))
            .collect();
        let mut claimed: HashSet<String> = HashSet::new();
        let mut totals: HashSet<String> = HashSet::new();
        for (key, entry, _, fork) in ordered {
            let keeping = archive.is_some() && gone.contains_key(&key);
            let mut partial = entry.checked_counts == Some(false);
            let mut days = entry.days.clone();
            let mut file_timings = if fork {
                SlotTimings::new()
            } else {
                entry.timings.clone().unwrap_or_default()
            };
            let mut own_claims: Vec<u64> = Vec::new();
            let mut own_totals: Vec<u64> = if keeping {
                entry
                    .running_totals
                    .clone()
                    .unwrap_or_default()
                    .iter()
                    .map(|total| ClaimDigest::of(total))
                    .collect()
            } else {
                Vec::new()
            };
            if let Some(running_totals) = &entry.running_totals {
                for total in running_totals {
                    totals.insert(total.clone());
                }
            }
            for (id, reply) in entry.replies.clone().unwrap_or_default() {
                if reply.from_fork == Some(true) {
                    if let Some(total) = &reply.running_total {
                        if totals.contains(total) || kept_totals.contains(&ClaimDigest::of(total)) {
                            continue;
                        }
                    }
                }
                if kept_claims.contains(&ClaimDigest::of(&id)) {
                    continue;
                }
                if !claimed.insert(id.clone()) {
                    continue;
                }
                if let Some(total) = &reply.running_total {
                    totals.insert(total.clone());
                    if keeping {
                        own_totals.push(ClaimDigest::of(total));
                    }
                }
                if keeping {
                    own_claims.push(ClaimDigest::of(&id));
                }
                let old = days
                    .get(&reply.slot)
                    .and_then(|models| models.get(&reply.model))
                    .cloned()
                    .unwrap_or_default();
                let Some(sum) = old.checked_add(&reply.tally) else {
                    partial = true;
                    continue;
                };
                days.entry(reply.slot.clone())
                    .or_default()
                    .insert(reply.model.clone(), sum);
                if let Some(timing) = &reply.timing {
                    let old = file_timings
                        .get(&reply.slot)
                        .and_then(|models| models.get(&reply.model))
                        .cloned()
                        .unwrap_or_default();
                    file_timings
                        .entry(reply.slot.clone())
                        .or_default()
                        .insert(reply.model.clone(), old.add(timing));
                }
            }
            result.files.insert(
                key.clone(),
                FileEntry {
                    stamp: entry.stamp,
                    days: days.clone(),
                    title: entry.title.clone(),
                    cwd: entry.cwd.clone(),
                    is_review: entry.is_review,
                    timings: Some(file_timings.clone()),
                    replies: None,
                    running_totals: None,
                    checked_counts: None,
                },
            );
            if keeping {
                if let Some(archive) = &mut archive {
                    archive.files.insert(
                        key.clone(),
                        ArchivedKept {
                            days: days.clone(),
                            timings: if file_timings.is_empty() {
                                None
                            } else {
                                Some(file_timings.clone())
                            },
                            title: entry.title.clone(),
                            cwd: entry.cwd.clone(),
                            is_review: entry.is_review,
                            claims: ClaimDigest::pack(&own_claims),
                            totals: ClaimDigest::pack(&own_totals),
                            kept: Some(now),
                            partial: if partial { Some(true) } else { None },
                        },
                    );
                    archive_changed = true;
                }
            }
            if partial {
                result.partial = true;
            }
            result.add(&days, &file_timings);
        }
        for (path, file) in &kept {
            result.files.insert(
                path.clone(),
                FileEntry {
                    stamp: Stamp::default(),
                    days: file.days.clone(),
                    title: file.title.clone(),
                    cwd: file.cwd.clone(),
                    is_review: file.is_review,
                    timings: file.timings.clone(),
                    replies: None,
                    running_totals: None,
                    checked_counts: None,
                },
            );
            if file.partial == Some(true) {
                result.partial = true;
            }
            let empty = SlotTimings::new();
            result.add(&file.days, file.timings.as_ref().unwrap_or(&empty));
        }
        let kept_safely = !archives
            || !archive_changed
            || archive
                .as_ref()
                .is_some_and(|archive| archive.save(provider, storage));
        let mut reusable = archive.is_some() && kept_safely;
        if !changed.is_empty() || !cache.files.is_empty() || cache.is_from_json {
            let compact = !cache.files.is_empty() || cache.is_from_json;
            cache.files = fresh;
            if archive.is_none() || !kept_safely {
                for (path, entry) in &gone {
                    cache
                        .files
                        .entry(path.clone())
                        .or_insert_with(|| entry.clone());
                }
            }
            cache_delta.paths.extend(changed.iter().cloned());
            let saved = cache.save(
                provider,
                storage,
                if compact { None } else { Some(&cache_delta) },
            );
            reusable = reusable && saved;
        }
        result.reusable = reusable;
        if result.partial {
            result.timings.clear();
        }
        result
    }

    fn sessions(
        &self,
        files: &BTreeMap<String, FileEntry>,
        provider: ProviderId,
        prices: &PriceTable,
    ) -> Vec<LedgerSession> {
        #[derive(Clone, Default)]
        struct Rollup {
            tokens: i64,
            cost: f64,
            unpriced: i64,
            start: Option<Instant>,
            end: Option<Instant>,
            slots: BTreeMap<String, (i64, f64, i64)>,
            title: Option<String>,
            cwd: Option<String>,
            is_review: bool,
            parent_seen: bool,
        }
        let mut rollups: BTreeMap<String, Rollup> = BTreeMap::new();
        let mut lookup = ModelPriceLookup::new(prices);
        let calendar = self.calendar;
        for (path, entry) in files {
            let group = if provider == ProviderId::ClaudeCode {
                session_file(path)
            } else {
                path.clone()
            };
            let mut rollup = rollups.get(&group).cloned().unwrap_or_default();
            for (key, models) in &entry.days {
                let Some(at) = calendar.slot_date(key) else {
                    continue;
                };
                let mut slot = rollup.slots.get(key).copied().unwrap_or((0, 0.0, 0));
                let before = slot.0;
                for (model, tally) in models {
                    let Some(total) = tally.checked_total() else {
                        continue;
                    };
                    if total > i64::MAX.saturating_sub(rollup.tokens) {
                        continue;
                    }
                    rollup.tokens = rollup.tokens.saturating_add(total);
                    slot.0 = slot.0.saturating_add(total);
                    if let Some(price) = lookup.price(model, None) {
                        let money = tally.cost_breakdown(&price).total();
                        rollup.cost += money;
                        slot.1 += money;
                    } else {
                        rollup.unpriced = adding_tokens(rollup.unpriced, total);
                        slot.2 = adding_tokens(slot.2, total);
                    }
                }
                rollup.slots.insert(key.clone(), slot);
                if slot.0 <= before {
                    continue;
                }
                rollup.start = Some(match rollup.start {
                    Some(current) => current.min(at),
                    None => at,
                });
                rollup.end = Some(match rollup.end {
                    Some(current) => current.max(at),
                    None => at,
                });
            }
            if group == *path {
                rollup.parent_seen = true;
                if entry.title.is_some() {
                    rollup.title = entry.title.clone();
                }
                if entry.cwd.is_some() {
                    rollup.cwd = entry.cwd.clone();
                }
                rollup.is_review = entry.is_review == Some(true);
            } else if !rollup.parent_seen {
                if rollup.title.is_none() {
                    rollup.title = entry.title.clone();
                }
                if rollup.cwd.is_none() {
                    rollup.cwd = entry.cwd.clone();
                }
            }
            rollups.insert(group, rollup);
        }
        let mut sessions: Vec<LedgerSession> = Vec::new();
        for (path, rollup) in rollups {
            let (Some(start), Some(end)) = (rollup.start, rollup.end) else {
                continue;
            };
            if rollup.tokens <= 0 {
                continue;
            }
            let rollout = rollout_name(&path);
            let name = Path::new(&rollout)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or(&rollout)
                .to_owned();
            let project = UsageProject::new(rollup.cwd.as_deref())
                .or_else(|| project_of(Path::new(&path), provider));
            let mut slots: Vec<LedgerSlot> = rollup
                .slots
                .iter()
                .filter_map(|(key, value)| {
                    let start = calendar.slot_date(key)?;
                    let mut slot = LedgerSlot::new(start, value.0, value.1);
                    slot.unpriced_tokens = value.2;
                    Some(slot)
                })
                .collect();
            slots.sort_by_key(|slot| slot.start);
            sessions.push(LedgerSession {
                id: path,
                name,
                title: rollup.title,
                is_review: rollup.is_review,
                project,
                start,
                end,
                tokens: rollup.tokens,
                cost: rollup.cost,
                unpriced_tokens: rollup.unpriced,
                slots,
                days: vec![],
            });
        }
        sessions.sort_by_key(|session| std::cmp::Reverse(session.end));
        sessions
    }
}

fn session_file(path: &str) -> String {
    if !path.ends_with(".jsonl") {
        return path.to_owned();
    }
    let Some(index) = path.find("/subagents/") else {
        return path.to_owned();
    };
    if index == 0 {
        return path.to_owned();
    }
    let prefix = path.get(..index).unwrap_or(path);
    format!("{prefix}.jsonl")
}

fn project_of(file: &Path, provider: ProviderId) -> Option<UsageProject> {
    if provider != ProviderId::ClaudeCode {
        return None;
    }
    let parent = file.parent()?;
    let folder = parent.file_name()?.to_str()?;
    let last = folder.split('-').rfind(|part| !part.is_empty())?;
    Some(UsageProject::source(path_text(parent), last.to_owned()))
}

fn priced(
    buckets: &Buckets,
    prices: &PriceTable,
    calendar: LedgerCalendar,
    vendor: Option<&str>,
    timings: &SlotTimings,
) -> UsageLedger {
    if buckets.is_empty() {
        return UsageLedger::empty();
    }
    let mut unpriced: BTreeSet<String> = BTreeSet::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    let mut slots: Vec<LedgerSlot> = Vec::new();
    let mut day_tokens: BTreeMap<Instant, i64> = BTreeMap::new();
    let mut day_cost: BTreeMap<Instant, f64> = BTreeMap::new();
    let mut day_unpriced: BTreeMap<Instant, i64> = BTreeMap::new();
    let mut day_models: BTreeMap<Instant, BTreeMap<String, i64>> = BTreeMap::new();
    let mut day_model_tallies: BTreeMap<Instant, BTreeMap<String, TokenTally>> = BTreeMap::new();
    let mut day_model_costs: BTreeMap<Instant, BTreeMap<String, TokenCost>> = BTreeMap::new();
    let mut day_tally: BTreeMap<Instant, TokenTally> = BTreeMap::new();
    let mut lookup = ModelPriceLookup::new(prices);
    let mut counted = TokenCountSum::default();
    let mut ordered: Vec<(String, Instant)> = buckets
        .keys()
        .filter_map(|key| calendar.slot_date(key).map(|start| (key.clone(), start)))
        .collect();
    ordered.sort_by_key(|item| item.1);
    for (key, start) in ordered {
        let Some(models_source) = buckets.get(&key) else {
            continue;
        };
        let mut models = models_source.clone();
        let mut slot_timings = timings.get(&key).cloned().unwrap_or_default();
        let day = calendar.start_of_day(start);
        let mut tokens = 0i64;
        let mut cost = 0.0;
        let mut unpriced_tokens = 0i64;
        let mut model_costs: BTreeMap<String, f64> = BTreeMap::new();
        let model_names_list: Vec<String> = models.keys().cloned().collect();
        for model in model_names_list {
            let Some(tally) = models.get(&model).cloned() else {
                continue;
            };
            let count = if tally.has_valid_subsets() {
                tally.checked_total()
            } else {
                None
            };
            if !counted.add(count) {
                models.remove(&model);
                slot_timings.remove(&model);
                continue;
            }
            let Some(total) = count else {
                models.remove(&model);
                slot_timings.remove(&model);
                continue;
            };
            tokens = tokens.saturating_add(total);
            let day_model_count = day_models
                .entry(day)
                .or_default()
                .entry(model.clone())
                .or_insert(0);
            *day_model_count = day_model_count.saturating_add(total);
            let day_model_tally = day_model_tallies
                .entry(day)
                .or_default()
                .entry(model.clone())
                .or_default();
            *day_model_tally = day_model_tally.clone() + tally.clone();
            let day_sign = day_tally.entry(day).or_default();
            *day_sign = day_sign.clone() + tally.clone();
            if let Some(price) = lookup.price(&model, vendor) {
                let money = tally.cost_breakdown(&price);
                cost += money.total();
                let entry_cost = model_costs.entry(model.clone()).or_insert(0.0);
                *entry_cost += money.total();
                let day_cost_entry = day_model_costs
                    .entry(day)
                    .or_default()
                    .entry(model.clone())
                    .or_default();
                *day_cost_entry = *day_cost_entry + money;
                if let Some(name) = price.name {
                    names.insert(model.clone(), name);
                }
            } else {
                unpriced.insert(model.clone());
                unpriced_tokens = unpriced_tokens.saturating_add(total);
            }
        }
        if models.is_empty() && slot_timings.is_empty() {
            continue;
        }
        let mut slot = LedgerSlot::new(start, tokens, cost);
        slot.unpriced_tokens = unpriced_tokens;
        slot.models = models;
        slot.timings = slot_timings;
        slot.model_costs = model_costs;
        slots.push(slot);
        let day_token_entry = day_tokens.entry(day).or_insert(0);
        *day_token_entry = day_token_entry.saturating_add(tokens);
        *day_cost.entry(day).or_insert(0.0) += cost;
        let day_unp = day_unpriced.entry(day).or_insert(0);
        *day_unp = day_unp.saturating_add(unpriced_tokens);
    }
    let mut by_date: BTreeMap<Instant, LedgerDay> = BTreeMap::new();
    for (day, tokens) in &day_tokens {
        let mut ledger_day = LedgerDay::new(
            *day,
            *tokens,
            day_cost.get(day).copied().unwrap_or(0.0),
            day_unpriced.get(day).copied().unwrap_or(0),
            day_models.get(day).cloned().unwrap_or_default(),
        );
        ledger_day.tally = day_tally.get(day).cloned().unwrap_or_default();
        ledger_day.model_tallies = day_model_tallies.get(day).cloned().unwrap_or_default();
        ledger_day.model_costs = day_model_costs.get(day).cloned().unwrap_or_default();
        by_date.insert(*day, ledger_day);
    }
    let (Some(&earliest), Some(&latest)) = (by_date.keys().next(), by_date.keys().next_back())
    else {
        let mut empty = UsageLedger::empty();
        empty.has_partial_counts = counted.is_partial;
        return empty;
    };
    let mut days: Vec<LedgerDay> = Vec::new();
    let mut cursor = earliest;
    while cursor <= latest {
        if let Some(day) = by_date.get(&cursor) {
            days.push(day.clone());
        } else {
            days.push(LedgerDay::new(cursor, 0, 0.0, 0, BTreeMap::new()));
        }
        let Some(next) = calendar.add_one_day(cursor) else {
            break;
        };
        if next <= cursor {
            break;
        }
        cursor = next;
    }
    let mut ledger = UsageLedger::empty();
    ledger.has_partial_counts = counted.is_partial;
    ledger.days = days;
    ledger.earliest = Some(earliest);
    ledger.unpriced_models = unpriced.into_iter().collect();
    ledger.model_names = names;
    ledger.slots = slots;
    ledger
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    fn instant(text: &str) -> Instant {
        DateTime::parse_from_rfc3339(text)
            .unwrap()
            .with_timezone(&Utc)
    }

    #[derive(Clone)]
    struct TestFile {
        data: Vec<u8>,
        modified: Instant,
        identity: u64,
    }

    type TestFileMap = Arc<Mutex<BTreeMap<PathBuf, TestFile>>>;

    #[derive(Clone, Default)]
    struct TestFiles {
        files: TestFileMap,
        next_identity: Arc<std::sync::atomic::AtomicU64>,
        full_reads: Arc<AtomicUsize>,
        range_reads: Arc<AtomicUsize>,
        length_reads: Arc<AtomicUsize>,
    }
    impl TestFiles {
        fn write(&self, path: &str, bytes: &[u8], at: Instant) {
            let identity = self
                .next_identity
                .fetch_add(1, Ordering::SeqCst)
                .saturating_add(1);
            self.files.lock().unwrap().insert(
                PathBuf::from(path),
                TestFile {
                    data: bytes.to_vec(),
                    modified: at,
                    identity,
                },
            );
        }
        fn write_text(&self, path: &str, text: &str, at: Instant) {
            self.write(path, text.as_bytes(), at);
        }
        fn append(&self, path: &str, bytes: &[u8], at: Instant) {
            let key = PathBuf::from(path);
            let mut files = self.files.lock().unwrap();
            if let Some(file) = files.get_mut(&key) {
                file.data.extend_from_slice(bytes);
                file.modified = at;
            } else {
                drop(files);
                self.write(path, bytes, at);
            }
        }
        fn append_text(&self, path: &str, text: &str, at: Instant) {
            self.append(path, text.as_bytes(), at);
        }
        fn remove(&self, path: &str) {
            self.files.lock().unwrap().remove(Path::new(path));
        }
        fn remove_prefix(&self, path: &str) {
            self.files
                .lock()
                .unwrap()
                .retain(|key, _| !key.starts_with(Path::new(path)));
        }
        fn full_reads(&self) -> usize {
            self.full_reads.load(Ordering::SeqCst)
        }
        fn range_reads(&self) -> usize {
            self.range_reads.load(Ordering::SeqCst)
        }
        fn length_reads(&self) -> usize {
            self.length_reads.load(Ordering::SeqCst)
        }
    }
    impl Files for TestFiles {
        fn read(&self, path: &Path) -> Option<Vec<u8>> {
            self.full_reads.fetch_add(1, Ordering::SeqCst);
            self.files
                .lock()
                .unwrap()
                .get(path)
                .map(|file| file.data.clone())
        }
        fn length(&self, path: &Path) -> Option<u64> {
            self.length_reads.fetch_add(1, Ordering::SeqCst);
            self.files
                .lock()
                .unwrap()
                .get(path)
                .and_then(|file| u64::try_from(file.data.len()).ok())
        }
        fn identity(&self, path: &Path) -> Option<u64> {
            self.files
                .lock()
                .unwrap()
                .get(path)
                .map(|file| file.identity)
        }
        fn read_range(&self, path: &Path, offset: u64, limit: usize) -> Option<Vec<u8>> {
            self.range_reads.fetch_add(1, Ordering::SeqCst);
            let files = self.files.lock().unwrap();
            let file = files.get(path)?;
            let start = usize::try_from(offset).ok()?;
            let tail = file.data.get(start..)?;
            let end = limit.min(tail.len());
            Some(tail.get(..end).unwrap_or(tail).to_vec())
        }
        fn modified(&self, path: &Path) -> Option<Instant> {
            self.files
                .lock()
                .unwrap()
                .get(path)
                .map(|file| file.modified)
        }
        fn exists(&self, path: &Path) -> bool {
            self.files
                .lock()
                .unwrap()
                .keys()
                .any(|key| key.starts_with(path))
        }
        fn list(&self, path: &Path) -> Vec<PathBuf> {
            let mut children = BTreeSet::new();
            for key in self.files.lock().unwrap().keys() {
                if let Ok(relative) = key.strip_prefix(path) {
                    if let Some(first) = relative.components().next() {
                        children.insert(path.join(first.as_os_str()));
                    }
                }
            }
            children.into_iter().collect()
        }
    }

    #[derive(Clone, Default)]
    struct TestStorage {
        data: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
        metadata: Arc<Mutex<BTreeMap<String, (u64, Instant)>>>,
        writes: Arc<AtomicUsize>,
    }
    impl TestStorage {
        fn load(&self, name: &str) -> Option<Vec<u8>> {
            Storage::load(self, name)
        }
        fn save(&self, name: &str, bytes: Option<Vec<u8>>) -> bool {
            Storage::save(self, name, bytes)
        }
        fn write_count(&self) -> usize {
            self.writes.load(Ordering::SeqCst)
        }
        fn set(&self, name: &str, bytes: &[u8]) {
            self.data
                .lock()
                .unwrap()
                .insert(name.to_owned(), bytes.to_vec());
        }
        fn set_metadata(&self, name: &str, size: u64, modified: Instant) {
            self.metadata
                .lock()
                .unwrap()
                .insert(name.to_owned(), (size, modified));
        }
    }
    impl Storage for TestStorage {
        fn metadata(&self, name: &str) -> Option<(u64, Instant)> {
            self.metadata.lock().unwrap().get(name).copied()
        }
        fn load(&self, name: &str) -> Option<Vec<u8>> {
            self.data.lock().unwrap().get(name).cloned()
        }
        fn save(&self, name: &str, bytes: Option<Vec<u8>>) -> bool {
            self.writes.fetch_add(1, Ordering::SeqCst);
            let mut data = self.data.lock().unwrap();
            match bytes {
                Some(value) => {
                    data.insert(name.to_owned(), value);
                }
                None => {
                    data.remove(name);
                }
            }
            true
        }
    }

    fn sample(name: &str) -> Value {
        match name {
            "simple.json" => serde_json::from_str(include_str!(
                "../../../parity/samples/engine-03/simple.json"
            ))
            .unwrap(),
            "complex.json" => serde_json::from_str(include_str!(
                "../../../parity/samples/engine-03/complex.json"
            ))
            .unwrap(),
            "legacy-json.json" => serde_json::from_str(include_str!(
                "../../../parity/samples/engine-03/legacy-json.json"
            ))
            .unwrap(),
            "damaged.json" => serde_json::from_str(include_str!(
                "../../../parity/samples/engine-03/damaged.json"
            ))
            .unwrap(),
            "binary-swift.json" => serde_json::from_str(include_str!(
                "../../../parity/samples/engine-03/binary-swift.json"
            ))
            .unwrap(),
            "reverse.json" => serde_json::from_str(include_str!(
                "../../../parity/samples/engine-03/reverse.json"
            ))
            .unwrap(),
            _ => json!({}),
        }
    }

    fn base64_decode(text: &str) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD
            .decode(text)
            .unwrap()
    }
    fn base64_encode(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn parity_ledger_samples() {
        // TranscriptCacheCodecTests.roundTrip / partialRoundTrip / sameAsJSON / damaged
        for name in [
            "simple.json",
            "complex.json",
            "legacy-json.json",
            "damaged.json",
            "binary-swift.json",
            "reverse.json",
        ] {
            let value = sample(name);
            let input = value.get("input").unwrap();
            let expected = value.get("expected").unwrap();
            let binary = input.get("binary").and_then(Value::as_bool) == Some(true);
            let disk = input.get("disk").unwrap();
            let mut cache = if binary {
                let bytes = base64_decode(disk.get("base64").unwrap().as_str().unwrap());
                TranscriptCacheCodec::decode(&bytes)
            } else {
                let json = disk.get("json").unwrap();
                serde_json::from_value::<FileCache>(json.clone()).ok()
            };
            if expected.get("valid").and_then(Value::as_bool) == Some(false) {
                assert!(cache.is_none(), "{name}: expected invalid");
                assert_eq!(expected.get("json"), None);
                continue;
            }
            assert!(cache.is_some(), "{name}: expected valid");
            let cache_value = cache.take().unwrap();
            let encoded = TranscriptCacheCodec::encode(&cache_value);
            if let Some(base64) = expected.get("base64").and_then(Value::as_str) {
                assert_eq!(base64_encode(&encoded), base64, "{name}: bytes");
            }
            let restored = TranscriptCacheCodec::decode(&encoded).unwrap();
            assert_eq!(
                serde_json::to_value(&restored).unwrap(),
                expected.get("json").unwrap().clone(),
                "{name}: restored JSON"
            );
            if binary {
                assert_eq!(cache_value, restored, "{name}: cache roundtrip");
            } else if let Some(base64) = input.get("expectedRust").and_then(Value::as_str) {
                let _ = base64;
            }
        }
    }

    #[test]
    fn reverse_sample_encodes_its_declared_bytes() {
        let value = sample("reverse.json");
        let input = value.get("input").unwrap();
        let expected = value.get("expected").unwrap();
        let json = input.get("disk").and_then(|disk| disk.get("json"));
        let Some(json) = json else { return };
        let cache: FileCache = serde_json::from_value(json.clone()).unwrap();
        let bytes = TranscriptCacheCodec::encode(&cache);
        assert_eq!(
            base64_encode(&bytes),
            input["disk"]["base64"].as_str().unwrap()
        );
        let restored = TranscriptCacheCodec::decode(&bytes).unwrap();
        assert_eq!(
            serde_json::to_value(&restored).unwrap(),
            expected.get("json").unwrap().clone()
        );
    }

    #[test]
    fn cache_write_pricing() {
        // CacheWritePricingTests.hourAndFiveMinutes
        let price = ModelPrice {
            input: 5.0,
            output: 25.0,
            cache_read: Some(0.5),
            cache_write: Some(6.25),
            name: None,
            tiers: None,
        };
        let tally = TokenTally {
            cache_write: 1_000_000,
            cache_write1h: 800_000,
            ..Default::default()
        };
        assert!((tally.cost_breakdown(&price).cache_write - (1.25 + 8.0)).abs() < 0.000_001);
        assert_eq!(tally.total(), 1_000_000);
        // clamped
        let clamped = TokenTally {
            cache_write: 100,
            cache_write1h: 500,
            ..Default::default()
        };
        assert!(
            (clamped.cost_breakdown(&price).cache_write - 100.0 * 10.0 / 1_000_000.0).abs()
                < 0.000_001
        );
        // parsed
        let line = r#"{"type":"assistant","timestamp":"2026-09-20T10:00:00Z","message":{"id":"a","model":"claude-test","usage":{"input_tokens":3,"cache_creation_input_tokens":1000,"cache_read_input_tokens":0,"output_tokens":5,"cache_creation":{"ephemeral_5m_input_tokens":200,"ephemeral_1h_input_tokens":800}}}}"#;
        let reader = UsageLedgerReader::new("/home/user");
        let scanned = reader.parse_claude_code(line.as_bytes());
        let mut sum = TokenTally::default();
        for models in scanned.all_days().values() {
            for tally in models.values() {
                sum = sum + tally.clone();
            }
        }
        assert_eq!(
            sum,
            TokenTally {
                input: 3,
                cache_write: 1000,
                output: 5,
                cache_write1h: 800,
                cache_read: 0,
                replies_without_cache_fields: 0,
                context_bands: BTreeMap::new(),
            }
        );
        // cacheFieldsAbsent
        let silent = r#"{"type":"assistant","timestamp":"2026-09-20T10:00:00Z","message":{"id":"a","model":"glm","usage":{"input_tokens":30,"output_tokens":5}}}"#;
        let zero = r#"{"type":"assistant","timestamp":"2026-09-20T10:01:00Z","message":{"id":"b","model":"claude-test","usage":{"input_tokens":30,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"output_tokens":5}}}"#;
        let scanned = reader.parse_claude_code(format!("{silent}\n{zero}").as_bytes());
        let mut by_model: BTreeMap<String, TokenTally> = BTreeMap::new();
        for models in scanned.all_days().values() {
            for (model, tally) in models {
                let old = by_model.get(model).cloned().unwrap_or_default();
                by_model.insert(model.clone(), old + tally.clone());
            }
        }
        assert!(by_model.get("glm").unwrap().reports_no_cache());
        assert!(!by_model.get("claude-test").unwrap().reports_no_cache());
        // oldShape
        let old: TokenTally =
            serde_json::from_str(r#"{"input":1,"cacheWrite":2,"cacheRead":3,"output":4}"#).unwrap();
        assert_eq!(
            old,
            TokenTally {
                input: 1,
                cache_write: 2,
                cache_read: 3,
                output: 4,
                ..Default::default()
            }
        );
    }

    #[test]
    fn disjoint_context_bands() {
        // ArchiveOverflowTests.disjointBands
        let mut tally = TokenTally {
            input: 12,
            replies_without_cache_fields: 2,
            context_bands: BTreeMap::from([
                (
                    128_000,
                    TokenTally {
                        input: 7,
                        replies_without_cache_fields: 1,
                        ..Default::default()
                    },
                ),
                (
                    200_000,
                    TokenTally {
                        input: 5,
                        replies_without_cache_fields: 1,
                        ..Default::default()
                    },
                ),
            ]),
            ..Default::default()
        };
        assert!(tally.has_valid_subsets());
        tally.replies_without_cache_fields = 1;
        assert!(!tally.has_valid_subsets());
        tally.replies_without_cache_fields = 2;
        tally.input = 11;
        assert!(!tally.has_valid_subsets());
    }

    fn claude_line(kind: &str, time: &str, id: Option<&str>, output: i64) -> String {
        match (kind, id) {
            ("assistant", Some(id)) => format!(
                r#"{{"type":"assistant","message":{{"id":"{id}","model":"claude-test","usage":{{"input_tokens":10,"cache_read_input_tokens":90,"output_tokens":{output}}}}},"timestamp":"{time}"}}"#
            ),
            _ => format!(
                r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","content":"{{\"type\":\"user\",\"timestamp\":\"2000-01-01T00:00:00Z\"}}"}}]}},"timestamp":"{time}"}}"#
            ),
        }
    }

    #[test]
    fn reply_timing_parsing_and_bounds() {
        // ReplyTimingTests.claudeCodeReply
        let lines = [
            claude_line("user", "2026-09-20T10:00:00.000Z", None, 0),
            claude_line("assistant", "2026-09-20T10:00:04.000Z", Some("a"), 12),
            claude_line("assistant", "2026-09-20T10:00:10.000Z", Some("a"), 500),
            claude_line("user", "2026-09-20T10:00:09.000Z", None, 0),
            claude_line("assistant", "2026-09-20T10:00:20.000Z", Some("b"), 300),
            claude_line("user", "2026-09-20T10:00:21.000Z", None, 0),
            claude_line("assistant", "2026-09-20T10:00:23.000Z", Some("c"), 40),
        ];
        let reader = UsageLedgerReader::new("/home/user");
        let scanned = reader.parse_claude_code(lines.join("\n").as_bytes());
        let output: i64 = scanned
            .all_days()
            .values()
            .flat_map(|models| models.values())
            .map(|tally| tally.output)
            .sum();
        assert_eq!(output, 500 + 300 + 40);
        let mut timing = ReplyTiming::default();
        for models in scanned.all_timings().values() {
            for value in models.values() {
                timing = timing.add(value);
            }
        }
        assert_eq!(timing.replies, 2);
        assert_eq!(timing.output_tokens, 800);
        assert!((timing.seconds - 20.0).abs() < 0.001);
        assert_eq!(timing.first_token_turns, 0);

        // ReplyTimingTests.claudeCodeFirstToken
        let opening = |time: &str, id: &str, field: Option<&str>, ms: i64, output: i64| {
            let extra = field
                .map(|field| format!(r#","{field}":{ms}"#))
                .unwrap_or_default();
            format!(
                r#"{{"type":"assistant","message":{{"id":"{id}","model":"claude-test","usage":{{"input_tokens":10,"output_tokens":{output}}}}},"timestamp":"{time}"{extra}}}"#
            )
        };
        let lines = [
            claude_line("user", "2026-09-20T10:00:00.000Z", None, 0),
            opening(
                "2026-09-20T10:00:05.500Z",
                "a",
                Some("thinkingDurationMs"),
                4_000,
                20,
            ),
            claude_line("assistant", "2026-09-20T10:00:10.000Z", Some("a"), 500),
            claude_line("user", "2026-09-20T10:00:11.000Z", None, 0),
            opening(
                "2026-09-20T10:00:14.000Z",
                "b",
                Some("toolInputStreamMs"),
                2_000,
                50,
            ),
            claude_line("user", "2026-09-20T10:00:15.000Z", None, 0),
            opening("2026-09-20T10:00:18.000Z", "c", None, 0, 300),
            claude_line("user", "2026-09-20T10:00:19.000Z", None, 0),
            opening(
                "2026-09-20T10:00:20.000Z",
                "d",
                Some("thinkingDurationMs"),
                9_000,
                10,
            ),
        ];
        let scanned = reader.parse_claude_code(lines.join("\n").as_bytes());
        let mut timing = ReplyTiming::default();
        for models in scanned.all_timings().values() {
            for value in models.values() {
                timing = timing.add(value);
            }
        }
        assert_eq!(timing.first_token_turns, 2);
        assert!((timing.first_token_seconds - 2.5).abs() < 0.001);
        assert_eq!(timing.replies, 2);

        // ReplyTimingTests.codexReply
        let line = |time: &str, payload: &str, kind: &str| {
            format!(r#"{{"timestamp":"{time}","type":"{kind}","payload":{payload}}}"#)
        };
        let lines = [
            line(
                "2026-09-20T10:00:00.000Z",
                r#"{"model":"gpt-test"}"#,
                "turn_context",
            ),
            line(
                "2026-09-20T10:00:00.000Z",
                r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"hi"}]}"#,
                "response_item",
            ),
            line(
                "2026-09-20T10:00:03.000Z",
                r#"{"type":"reasoning"}"#,
                "response_item",
            ),
            line(
                "2026-09-20T10:00:05.000Z",
                r#"{"type":"function_call","name":"shell"}"#,
                "response_item",
            ),
            line(
                "2026-09-20T10:00:30.000Z",
                r#"{"type":"function_call_output","output":"x"}"#,
                "response_item",
            ),
            line(
                "2026-09-20T10:00:30.001Z",
                r#"{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":900,"output_tokens":400}}}"#,
                "event_msg",
            ),
            line(
                "2026-09-20T10:00:34.000Z",
                r#"{"type":"message","role":"assistant","content":[]}"#,
                "response_item",
            ),
            line(
                "2026-09-20T10:00:34.001Z",
                r#"{"type":"token_count","info":{"total_token_usage":{"input_tokens":2000,"cached_input_tokens":1900,"output_tokens":600}}}"#,
                "event_msg",
            ),
            line(
                "2026-09-20T10:00:34.002Z",
                r#"{"type":"task_complete","duration_ms":34000,"time_to_first_token_ms":2500}"#,
                "event_msg",
            ),
        ];
        let files = TestFiles::default();
        let at = instant("2026-09-20T10:00:00Z");
        files.write_text("/tmp/codex.jsonl", &lines.join("\n"), at);
        let scanned = reader.parse_file(&files, Path::new("/tmp/codex.jsonl"), ProviderId::Codex);
        let mut timing = ReplyTiming::default();
        for models in scanned.timings.values() {
            for value in models.values() {
                timing = timing.add(value);
            }
        }
        assert_eq!(timing.replies, 2);
        assert_eq!(timing.output_tokens, 600);
        assert!((timing.seconds - 9.0).abs() < 0.001);
        assert_eq!(timing.first_token_turns, 1);
        assert_eq!(timing.first_token_seconds, 2.5);

        // ReplyTimingTests.bounds
        let start = instant("2026-09-20T10:00:00Z");
        assert!(ReplyTiming::output(99, start, start + TimeDelta::seconds(1)).is_none());
        assert!(ReplyTiming::output(500, start, start).is_none());
        assert!(ReplyTiming::output(500, start, start + TimeDelta::seconds(601)).is_none());
        assert!(ReplyTiming::first_token(0.0).is_none());
        assert!(ReplyTiming::first_token(121.0).is_none());
    }

    #[test]
    fn output_speeds_need_five_and_last_day() {
        // ReplyTimingTests.perModel
        let now = instant("2026-09-20T12:00:00Z");
        let mut slot1 = LedgerSlot::new(now - TimeDelta::days(2), 1, 0.0);
        slot1
            .timings
            .insert("fast".into(), ReplyTiming::new(100_000, 10.0, 50, 0.0, 0));
        let mut slot2 = LedgerSlot::new(now - TimeDelta::hours(1), 1, 0.0);
        slot2
            .timings
            .insert("fast".into(), ReplyTiming::new(1_000, 10.0, 5, 0.0, 0));
        slot2
            .timings
            .insert("rare".into(), ReplyTiming::new(5_000, 10.0, 4, 0.0, 0));
        slot2
            .timings
            .insert("codex".into(), ReplyTiming::new(600, 20.0, 6, 15.0, 5));
        let ledger = UsageLedger {
            days: vec![],
            earliest: None,
            unpriced_models: vec![],
            model_names: BTreeMap::from([("fast".to_owned(), "Fast".to_owned())]),
            slots: vec![slot1, slot2],
            ..UsageLedger::empty()
        };
        let speeds = ledger.output_speeds_by_model(now - TimeDelta::days(1));
        assert_eq!(
            speeds
                .iter()
                .map(|speed| speed.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Fast", "codex"]
        );
        assert_eq!(speeds[0].tokens_per_second, Some(100.0));
        assert_eq!(speeds[0].first_token, None);
        assert_eq!(speeds[1].tokens_per_second, Some(30.0));
        assert_eq!(speeds[1].first_token, Some(3.0));
        assert!(ledger.output_speeds_by_model(now).is_empty());
    }

    #[test]
    fn session_titles_and_links() {
        // SessionTitleTests.titlesAreCutToOneLine / envelopesAreRefused
        assert_eq!(
            UsageLedgerReader::title("  Fix the ring  ").as_deref(),
            Some("Fix the ring")
        );
        assert_eq!(
            UsageLedgerReader::title("Fix the ring\nand the card").as_deref(),
            Some("Fix the ring and the card")
        );
        let long = "长".repeat(200);
        let cut = UsageLedgerReader::title(&long).unwrap();
        assert_eq!(cut.chars().count(), 70);
        assert!(cut.ends_with('…'));
        assert_eq!(
            UsageLedgerReader::title("<command-name>/init</command-name>"),
            None
        );
        assert_eq!(
            UsageLedgerReader::title("Caveat: The messages below were generated…"),
            None
        );
        assert_eq!(UsageLedgerReader::title("   "), None);
        assert_eq!(UsageLedgerReader::title(""), None);

        // SessionTitleTests.bodiesComeInTwoShapes
        assert_eq!(
            UsageLedgerReader::text(Some(&json!("plain"))).as_deref(),
            Some("plain")
        );
        assert_eq!(
            UsageLedgerReader::text(Some(&json!([{"type":"text","text":"rich"}]))).as_deref(),
            Some("rich")
        );
        assert_eq!(
            UsageLedgerReader::text(Some(
                &json!([{"type":"tool_result"},{"type":"text","text":"after"}])
            ))
            .as_deref(),
            Some("after")
        );
        assert_eq!(
            UsageLedgerReader::text(Some(&json!([{"type":"tool_result"}]))),
            None
        );
        assert_eq!(UsageLedgerReader::text(None), None);

        // SessionTitleTests.folderNamesAreTheLastResort
        let claude = UsageLedgerReader::project(
            Path::new("/Users/me/.claude/projects/-Users-me-Code-Pulse/abc.jsonl"),
            ProviderId::ClaudeCode,
        )
        .unwrap();
        assert_eq!(claude.name, "Pulse");
        assert_eq!(
            UsageLedgerReader::project(
                Path::new("/Users/me/.codex/sessions/2026/09/14/rollout-x.jsonl"),
                ProviderId::Codex,
            ),
            None
        );

        // SessionTitleTests parser cases
        let opening = r#"{"type":"user","cwd":"/Users/me/Code/Pulse","message":{"role":"user","content":"fix the ring"}}"#;
        let reader = UsageLedgerReader::new("/home/user");
        let scanned = reader.parse_claude_code(
            format!(
                "{opening}\n{}",
                r#"{"type":"custom-title","customTitle":"Renamed by hand"}"#
            )
            .as_bytes(),
        );
        assert_eq!(scanned.title.as_deref(), Some("Renamed by hand"));
        assert_eq!(scanned.cwd.as_deref(), Some("/Users/me/Code/Pulse"));
        let scanned = reader.parse_claude_code(
            format!(
                "{opening}\n{}\n{}",
                r#"{"customTitle":"First name"}"#, r#"{"customTitle":"Second name"}"#
            )
            .as_bytes(),
        );
        assert_eq!(scanned.title.as_deref(), Some("Second name"));
        let scanned = reader.parse_claude_code(
            format!(
                "{opening}\n{}\n{}",
                r#"{"customTitle":"A real name"}"#, r#"{"customTitle":""}"#
            )
            .as_bytes(),
        );
        assert_eq!(scanned.title.as_deref(), Some("A real name"));
        let scanned = reader.parse_claude_code(
            format!(
                "{}\n{opening}",
                r#"{"type":"custom-title","customTitle":"Chosen first"}"#
            )
            .as_bytes(),
        );
        assert_eq!(scanned.title.as_deref(), Some("Chosen first"));
        let scanned = reader.parse_claude_code(
            format!("{opening}\n{}\n{}", r#"{"type":"assistant","timestamp":"2026-09-14T10:00:00Z","message":{"id":"m1","model":"claude-sonnet-4-5","usage":{"input_tokens":100,"output_tokens":10}}}"#, r#"{"customTitle":"Renamed"}"#).as_bytes(),
        );
        assert_eq!(scanned.title.as_deref(), Some("Renamed"));
        let mut sum = TokenTally::default();
        for models in scanned.all_days().values() {
            for tally in models.values() {
                sum = sum + tally.clone();
            }
        }
        assert_eq!(sum.input, 100);
        assert_eq!(sum.output, 10);
        assert_eq!(sum.total(), 110);

        // SpendDataQualityTests.linkOnlyFirstLine / linkOnlyMessage / markdownLinks
        assert_eq!(
            UsageLedgerReader::title(
                "[https://example.com/a/b/c](https://example.com/a/b/c)\ncheck the proxy rules"
            )
            .as_deref(),
            Some("check the proxy rules")
        );
        assert_eq!(
            UsageLedgerReader::title(
                "[https://example.com/a/b/c]\n\ncheck the proxy rules\nand the logs"
            )
            .as_deref(),
            Some("check the proxy rules")
        );
        assert_eq!(
            UsageLedgerReader::title("https://example.com/a/b/c\n帮我检查一下规则").as_deref(),
            Some("帮我检查一下规则")
        );
        assert_eq!(
            UsageLedgerReader::title("<https://example.com/a>\nread this").as_deref(),
            Some("read this")
        );
        assert_eq!(
            UsageLedgerReader::title("read\nhttps://example.com/a").as_deref(),
            Some("read https://example.com/a")
        );
        assert_eq!(
            UsageLedgerReader::title(
                "https://gist.example.org/someone/0123456789abcdef0123456789abcdef"
            )
            .as_deref(),
            Some("gist.example.org/someone/…")
        );
        assert_eq!(
            UsageLedgerReader::title("[https://gist.example.org/someone/0123456789abcdef](https://gist.example.org/someone/0123456789abcdef)").as_deref(),
            Some("gist.example.org/someone/…")
        );
        assert_eq!(
            UsageLedgerReader::title("[https://example.com/docs?q=1#top]").as_deref(),
            Some("example.com/docs")
        );
        assert_eq!(
            UsageLedgerReader::title("https://example.com/docs/").as_deref(),
            Some("example.com/docs")
        );
        assert_eq!(
            UsageLedgerReader::title("https://example.com").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            UsageLedgerReader::title("  https://example.com/a/b \n https://example.com/c ")
                .as_deref(),
            Some("example.com/a/…")
        );
        assert_eq!(
            UsageLedgerReader::title("see [the docs](https://example.com/docs) for  details")
                .as_deref(),
            Some("see the docs for details")
        );
        assert_eq!(
            UsageLedgerReader::title("open [https://example.com/x] now").as_deref(),
            Some("open https://example.com/x now")
        );
        assert_eq!(
            UsageLedgerReader::title("fix\t\tthe   ring\r\nand the card").as_deref(),
            Some("fix the ring and the card")
        );
        assert_eq!(
            UsageLedgerReader::title("[](https://example.com/x)").as_deref(),
            Some("example.com/x")
        );
        assert_eq!(
            UsageLedgerReader::title("<command-name>/init</command-name>"),
            None
        );
        let long = format!("[{}](https://example.com)", "word ".repeat(40));
        let cut = UsageLedgerReader::title(&long).unwrap();
        assert_eq!(cut.chars().count(), 70);
        assert!(cut.ends_with('…'));
    }

    #[test]
    fn codex_titles_review_and_projects() {
        // SpendDataQualityTests.codexTitlesSkipInjectedContext
        let title = |text: &str| {
            UsageLedgerReader::codex_title(Some(&json!([{"type":"input_text","text":text}])))
        };
        assert_eq!(
            title(
                "# AGENTS.md instructions for /Users/me/Code/Pulse\n\n<INSTRUCTIONS>\nBe brief.\n</INSTRUCTIONS>"
            ),
            None
        );
        assert_eq!(
            title("<environment_context>\n  <cwd>/Users/me</cwd>\n</environment_context>"),
            None
        );
        assert_eq!(
            title("<user_instructions>be brief</user_instructions>"),
            None
        );
        assert_eq!(
            title("<turn_aborted>The user interrupted</turn_aborted>"),
            None
        );
        assert_eq!(title("<recommended_plugins> Here are some"), None);
        assert_eq!(
            title(
                "The following is the Codex agent history whose request action you are assessing."
            ),
            None
        );
        assert_eq!(
            title("# Files mentioned by the user:\n## a.png: /tmp/a.png"),
            None
        );
        assert_eq!(title("fix the ring").as_deref(), Some("fix the ring"));
        assert_eq!(title("# Context from my IDE setup:\n\n## Active file: a.swift\n\n## Open tabs:\n- a.swift\n\n## My request for Codex:\nfix the ring").as_deref(), Some("fix the ring"));
        assert_eq!(
            title("# Context from my IDE setup:\n\n## Open tabs:\n- a.swift"),
            None
        );
        assert_eq!(
            UsageLedgerReader::codex_title(Some(&json!([
                {"type":"input_text","text":"# AGENTS.md instructions for /x"},
                {"type":"input_text","text":"something else"}
            ]))),
            None
        );

        // SpendDataQualityTests.codexRolloutTitle
        let message = |role: &str, text: &str| {
            json!({
                "timestamp":"2026-09-20T10:00:00Z","type":"response_item",
                "payload":{"type":"message","role":role,"content":[{"type":"input_text","text":text}]}
            })
        };
        let header = r#"{"timestamp":"2026-09-20T10:00:00Z","type":"session_meta","payload":{"id":"s1","cwd":"/work/api"}}"#;
        let count = r#"{"timestamp":"2026-09-20T10:00:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"output_tokens":10},"last_token_usage":{"input_tokens":100,"output_tokens":10}}}}"#;
        let files = TestFiles::default();
        let at = instant("2026-09-20T10:00:00Z");
        let real = [
            header.to_owned(),
            message("developer", "<permissions instructions>").to_string(),
            message("user", "# AGENTS.md instructions for /work/api\n\n<INSTRUCTIONS>\nBe brief.\n</INSTRUCTIONS>").to_string(),
            message("user", "<environment_context>\n<cwd>/work/api</cwd>\n</environment_context>").to_string(),
            message("user", "add a retry to the client").to_string(),
            message("user", "and a test").to_string(),
            count.to_owned(),
        ];
        files.write_text("/root/real.jsonl", &real.join("\n"), at);
        let only = [
            header.to_owned(),
            message("user", "# AGENTS.md instructions for /work/api").to_string(),
            message("user", "<environment_context></environment_context>").to_string(),
            count.to_owned(),
        ];
        files.write_text("/root/only-context.jsonl", &only.join("\n"), at);
        let reader = UsageLedgerReader::new("/root");
        assert_eq!(
            reader
                .parse_file(&files, Path::new("/root/real.jsonl"), ProviderId::Codex)
                .title
                .as_deref(),
            Some("add a retry to the client")
        );
        assert_eq!(
            reader
                .parse_file(
                    &files,
                    Path::new("/root/only-context.jsonl"),
                    ProviderId::Codex
                )
                .title,
            None
        );

        // SpendDataQualityTests.theGroupingRule
        assert_eq!(
            UsageLedgerReader::session_file("/h/.claude/projects/-p/abc/subagents/agent-1.jsonl"),
            "/h/.claude/projects/-p/abc.jsonl"
        );
        assert_eq!(
            UsageLedgerReader::session_file(
                "/h/.claude/projects/-p/abc/subagents/workflows/agent-1.jsonl"
            ),
            "/h/.claude/projects/-p/abc.jsonl"
        );
        assert_eq!(
            UsageLedgerReader::session_file("/h/.claude/projects/-p/abc.jsonl"),
            "/h/.claude/projects/-p/abc.jsonl"
        );
        assert_eq!(
            UsageLedgerReader::session_file("/h/.claude/projects/-p/subagents-notes.jsonl"),
            "/h/.claude/projects/-p/subagents-notes.jsonl"
        );

        // SpendDataQualityTests.scratchFolders
        for path in [
            "/Users/me/Documents/Codex/2026-10-04/https-gist-githubusercontent-com-me-fe4d",
            "/Users/me/Documents/Codex/2026-10-04/make-a-poster/assets",
            "/Users/me/Documents/deepseek-harness/default-workspace",
            "/Users/me/.dsh/deepseek-harness/default-workspace/",
        ] {
            assert!(UsageProject::is_scratch_directory(path), "{path}");
            assert_eq!(UsageProject::new(Some(path)), None, "{path}");
        }
        for path in [
            "/Users/me/Documents/Codex",
            "/Users/me/Documents/Codex/2026-10-04",
            "/Users/me/Documents/Codex/notes/slug",
            "/Users/me/Documents/Codex/2026-1-04/slug",
            "/Users/me/Documents/Codex/20261004xx/slug",
            "/Users/me/Code/Codex/2026-10-04/slug",
            "/Users/me/Documents/deepseek-harness",
            "/Users/me/Documents/deepseek-harness/my-project",
            "/Users/me/Code/default-workspace",
        ] {
            assert!(!UsageProject::is_scratch_directory(path), "{path}");
            assert!(UsageProject::new(Some(path)).is_some(), "{path}");
        }

        // SpendDataQualityTests.codexReviewSessionIsMarked
        let review_opening =
            "The following is the Codex agent history whose request action you are assessing.";
        assert!(UsageLedgerReader::is_codex_review(Some(
            &json!([{"type":"input_text","text":review_opening}])
        )));
        assert!(!UsageLedgerReader::is_codex_review(Some(
            &json!([{"type":"input_text","text":"fix the ring"}])
        )));
        assert!(!UsageLedgerReader::is_codex_review(Some(&json!(
            "# AGENTS.md instructions for /x"
        ))));
        let scratch = "/Users/me/Documents/Codex/2026-10-04/some-prompt";
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let now = instant("2026-09-20T12:00:00Z");
        let codex_message = |text: &str| message("user", text).to_string();
        let lines = [
            format!(
                r#"{{"timestamp":"2026-09-20T10:00:00Z","type":"session_meta","payload":{{"id":"r1","cwd":"{scratch}"}}}}"#
            ),
            r#"{"timestamp":"2026-09-20T10:00:00Z","type":"turn_context","payload":{"model":"m"}}"#
                .into(),
            codex_message("# AGENTS.md instructions for /work/api"),
            codex_message(review_opening),
            codex_message("fix the ring"),
            count.into(),
        ];
        files.write_text(
            "/root/.codex/sessions/2026/09/20/rollout-2026-09-20T10-00-00-r1.jsonl",
            &lines.join("\n"),
            now,
        );
        let lines2 = [
            r#"{"timestamp":"2026-09-20T11:00:00Z","type":"session_meta","payload":{"id":"n1","cwd":"/work/api"}}"#.into(),
            r#"{"timestamp":"2026-09-20T11:00:00Z","type":"turn_context","payload":{"model":"m"}}"#.into(),
            codex_message("add a retry"),
            count.replace("10:00:00", "11:00:00"),
        ];
        files.write_text(
            "/root/.codex/sessions/2026/09/20/rollout-2026-09-20T11-00-00-n1.jsonl",
            &lines2.join("\n"),
            now,
        );
        for _pass in 0..2 {
            let mut reader = UsageLedgerReader::new("/root");
            let ledger = reader.ledger(
                ProviderId::Codex,
                true,
                &PriceTable::new(),
                &files,
                &storage,
                now,
            );
            let review = ledger
                .sessions
                .iter()
                .find(|session| session.name.ends_with("r1"))
                .unwrap();
            assert!(review.is_review);
            assert_eq!(review.title, None);
            assert_eq!(review.project, None);
            let ordinary = ledger
                .sessions
                .iter()
                .find(|session| session.name.ends_with("n1"))
                .unwrap();
            assert!(!ordinary.is_review);
            assert_eq!(ordinary.title.as_deref(), Some("add a retry"));
        }
        assert!(
            storage
                .load(&FileCache::file_name(ProviderId::Codex))
                .is_some()
        );
    }

    #[test]
    fn project_identity_rules() {
        // ProjectIdentityTests.fallbackFolders / labels / remoteWorkspaceName / agentWorktree
        let first = UsageLedgerReader::project(
            Path::new("/logs/-work-client-a-api/a.jsonl"),
            ProviderId::ClaudeCode,
        )
        .unwrap();
        let second = UsageLedgerReader::project(
            Path::new("/logs/-work-client-b-api/b.jsonl"),
            ProviderId::ClaudeCode,
        )
        .unwrap();
        assert_eq!(first.name, "api");
        assert_eq!(first.path(), None);
        assert_ne!(first.identity, second.identity);
        assert_ne!(
            first,
            UsageProject::new(Some("/work/client-a/api")).unwrap()
        );
        assert_eq!(UsageProject::new(Some(" \n")), None);
        assert_ne!(
            UsageProject::new(Some("/Work/API")),
            UsageProject::new(Some("/work/api"))
        );
        let a = UsageProject::new(Some("/client-a/service/api")).unwrap();
        let b = UsageProject::new(Some("/client-b/service/api")).unwrap();
        assert_eq!(
            UsageProject::display_name(&a, &[a.clone(), b.clone()]),
            "client-a/service/api"
        );
        assert_eq!(
            UsageProject::display_name(&b, &[a.clone(), b.clone()]),
            "client-b/service/api"
        );
        assert_eq!(
            UsageProject::display_name(&a, std::slice::from_ref(&a)),
            "api"
        );
        let one =
            UsageProject::new(Some("vscode-remote://ssh-remote%2Bhost-a/home/me/proj")).unwrap();
        let two =
            UsageProject::new(Some("vscode-remote://ssh-remote%2Bhost-b/home/me/proj")).unwrap();
        assert_eq!(one.name, "proj");
        assert_eq!(
            one.identity,
            ProjectIdentity::Label {
                _0: "vscode-remote://ssh-remote%2Bhost-a/home/me/proj".into()
            }
        );
        assert_ne!(one, two);
        // What tools on Windows write down, in every spelling they use.
        let on_windows = |path: &str| UsageProject::recorded(path, true);
        let pulse = on_windows(r"C:\Users\me\Pulse").unwrap();
        assert_eq!(pulse.name, "Pulse");
        assert_eq!(pulse.path(), Some("C:/Users/me/Pulse"));
        for path in [
            "c:/Users/me/Pulse/",
            "/c:/Users/me/Pulse",
            r"C:\Users\me\Pulse\.claude\worktrees\agent-a\Sources",
        ] {
            assert_eq!(on_windows(path).as_ref(), Some(&pulse), "{path}");
        }
        assert_eq!(
            on_windows(r"C:\Users\me\Documents\Codex\2026-10-04\slug"),
            None
        );
        assert_eq!(
            on_windows(r"\\host\share\api").unwrap().path(),
            Some("//host/share/api")
        );
        assert_eq!(on_windows(r"team\api").unwrap().name, r"team\api");
        assert_eq!(
            on_windows("/work/api"),
            UsageProject::new(Some("/work/api"))
        );
        let worktree = UsageProject::new(Some(
            "/Users/me/Pulse/.claude/worktrees/agent-a4734cf379be4c74a/Sources",
        ))
        .unwrap();
        let repository = UsageProject::new(Some("/Users/me/Pulse")).unwrap();
        assert_eq!(worktree, repository);
        assert_eq!(worktree.name, "Pulse");
        assert_eq!(
            UsageProject::new(Some("/.claude/worktrees/x"))
                .unwrap()
                .name,
            "x"
        );
        assert_eq!(
            UsageProject::new(Some("/Users/me/claude/worktrees/x"))
                .unwrap()
                .name,
            "x"
        );
        let cached = r#"{"identity":{"directory":{"_0":"/Users/me/Pulse/.claude/worktrees/agent-x"}},"name":"agent-x"}"#;
        let decoded: UsageProject = serde_json::from_str(cached).unwrap();
        assert_eq!(decoded, repository);
    }

    fn day_for(tally: TokenTally, date: Instant, unclassified: i64) -> LedgerDay {
        let mut day = LedgerDay::new(date, tally.total() + unclassified, 0.0, 0, BTreeMap::new());
        day.tally = tally;
        day
    }

    fn ledger_with_days(days: Vec<LedgerDay>) -> UsageLedger {
        let earliest = days.first().map(|day| day.date);
        UsageLedger {
            days,
            earliest,
            ..UsageLedger::empty()
        }
    }

    fn model_day(
        date: Instant,
        tallies: BTreeMap<String, TokenTally>,
        untallied: BTreeMap<String, i64>,
        unclassified: BTreeMap<String, i64>,
    ) -> LedgerDay {
        let mut models: BTreeMap<String, i64> = tallies
            .iter()
            .map(|(raw, tally)| (raw.clone(), tally.total()))
            .collect();
        for (raw, tokens) in &untallied {
            let old = models.get(raw).copied().unwrap_or(0);
            models.insert(raw.clone(), old + tokens);
        }
        for (raw, tokens) in &unclassified {
            let old = models.get(raw).copied().unwrap_or(0);
            models.insert(raw.clone(), old + tokens);
        }
        let tokens = models.values().sum();
        let mut day = LedgerDay::new(date, tokens, 0.0, 0, models);
        day.model_tallies = tallies;
        day.model_unclassified_tokens = unclassified;
        day
    }

    #[test]
    fn cache_hit_rate_rules() {
        // CacheHitRateTests
        let calendar = LedgerCalendar::utc();
        let now = instant("2026-09-20T12:00:00Z");
        let start = instant("2026-09-19T00:00:00Z");
        let at = |offset: i64| start + TimeDelta::days(offset);
        let day = |offset: i64, tally: TokenTally, unclassified: i64| {
            day_for(tally, at(offset), unclassified)
        };
        let rate = ledger_with_days(vec![
            day(
                0,
                TokenTally {
                    input: 100,
                    cache_write: 100,
                    cache_read: 600,
                    output: 5_000,
                    ..Default::default()
                },
                0,
            ),
            day(
                1,
                TokenTally {
                    input: 50,
                    cache_write: 50,
                    cache_read: 100,
                    ..Default::default()
                },
                0,
            ),
        ])
        .cache_hit_rate(31, now, calendar)
        .unwrap();
        assert!((rate - 0.7).abs() < 0.0001);
        let rate = ledger_with_days(vec![day(
            0,
            TokenTally {
                input: 250,
                cache_read: 750,
                output: 40,
                ..Default::default()
            },
            0,
        )])
        .cache_hit_rate(31, now, calendar)
        .unwrap();
        assert!((rate - 0.75).abs() < 0.0001);
        let rate = ledger_with_days(vec![
            day(
                0,
                TokenTally {
                    input: 1_000,
                    ..Default::default()
                },
                0,
            ),
            day(
                1,
                TokenTally {
                    input: 10,
                    cache_read: 90,
                    ..Default::default()
                },
                0,
            ),
        ])
        .cache_hit_rate(1, now, calendar)
        .unwrap();
        assert!((rate - 0.9).abs() < 0.0001);
        let stale = ledger_with_days(vec![
            day(
                -10,
                TokenTally {
                    input: 10,
                    cache_read: 90,
                    ..Default::default()
                },
                0,
            ),
            day(
                -9,
                TokenTally {
                    input: 10,
                    cache_read: 90,
                    ..Default::default()
                },
                0,
            ),
        ]);
        assert_eq!(stale.total_over_last(7, now, calendar).0, 0);
        assert_eq!(stale.cache_hit_rate(7, now, calendar), None);
        assert_eq!(stale.recent(7, now, calendar).len(), 7);
        assert_eq!(stale.total_over_last(31, now, calendar).0, 200);
        assert_eq!(
            ledger_with_days(vec![day(
                1,
                TokenTally {
                    input: 1,
                    ..Default::default()
                },
                0
            )])
            .recent(31, now, calendar)
            .len(),
            1
        );
        let silent = TokenTally {
            input: 900,
            replies_without_cache_fields: 3,
            ..Default::default()
        };
        let cached = TokenTally {
            input: 10,
            cache_read: 90,
            ..Default::default()
        };
        let mut mixed = LedgerDay::new(
            at(1),
            1_000,
            0.0,
            0,
            BTreeMap::from([("gateway".into(), 900), ("claude".into(), 100)]),
        );
        mixed.tally = silent.clone() + cached.clone();
        mixed.model_tallies = BTreeMap::from([
            ("gateway".into(), silent.clone()),
            ("claude".into(), cached.clone()),
        ]);
        let rate = ledger_with_days(vec![mixed.clone()])
            .cache_hit_rate(31, now, calendar)
            .unwrap();
        assert!((rate - 0.9).abs() < 0.0001);
        assert_eq!(
            ledger_with_days(vec![mixed])
                .cache_hit_rates_by_model(31, now, calendar)
                .iter()
                .map(|rate| rate.name.as_str())
                .collect::<Vec<_>>(),
            vec!["claude"]
        );
        let mut only = day(1, silent, 0);
        only.model_tallies = BTreeMap::from([(
            "gateway".into(),
            TokenTally {
                input: 900,
                replies_without_cache_fields: 3,
                ..Default::default()
            },
        )]);
        assert_eq!(
            ledger_with_days(vec![only]).cache_hit_rate(31, now, calendar),
            None
        );
        assert_eq!(
            ledger_with_days(vec![day(
                0,
                TokenTally {
                    input: 10,
                    cache_read: 90,
                    ..Default::default()
                },
                500
            )])
            .cache_hit_rate(31, now, calendar),
            None
        );
        let mut partial = ledger_with_days(vec![day(
            0,
            TokenTally {
                input: 10,
                cache_read: 90,
                ..Default::default()
            },
            0,
        )]);
        partial.has_partial_counts = true;
        assert_eq!(partial.cache_hit_rate(31, now, calendar), None);
        assert_eq!(
            ledger_with_days(vec![day(
                0,
                TokenTally {
                    output: 100,
                    ..Default::default()
                },
                0
            )])
            .cache_hit_rate(31, now, calendar),
            None
        );
        assert_eq!(UsageLedger::empty().cache_hit_rate(31, now, calendar), None);
        let added = UsageLedger::adding(
            &[
                ledger_with_days(vec![day(
                    1,
                    TokenTally {
                        input: 10,
                        cache_read: 30,
                        ..Default::default()
                    },
                    0,
                )]),
                ledger_with_days(vec![day(
                    1,
                    TokenTally {
                        input: 30,
                        cache_read: 30,
                        ..Default::default()
                    },
                    0,
                )]),
            ],
            calendar,
        );
        assert_eq!(
            added.days.first().unwrap().tally,
            TokenTally {
                input: 40,
                cache_read: 60,
                ..Default::default()
            }
        );
        assert!((added.cache_hit_rate(31, now, calendar).unwrap() - 0.6).abs() < 0.0001);

        let model_day_helper = |offset: i64,
                                tallies: &[(&str, TokenTally)],
                                untallied: &[(&str, i64)],
                                unclassified: &[(&str, i64)]| {
            model_day(
                at(offset),
                tallies
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.clone()))
                    .collect(),
                untallied
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), *v))
                    .collect(),
                unclassified
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), *v))
                    .collect(),
            )
        };
        let rates = ledger_with_days(vec![
            model_day_helper(
                0,
                &[
                    (
                        "opus",
                        TokenTally {
                            input: 10,
                            cache_write: 10,
                            cache_read: 80,
                            output: 999,
                            ..Default::default()
                        },
                    ),
                    (
                        "haiku",
                        TokenTally {
                            input: 30,
                            cache_read: 10,
                            ..Default::default()
                        },
                    ),
                ],
                &[],
                &[],
            ),
            model_day_helper(
                1,
                &[(
                    "opus",
                    TokenTally {
                        input: 50,
                        cache_read: 50,
                        ..Default::default()
                    },
                )],
                &[],
                &[],
            ),
        ])
        .cache_hit_rates_by_model(31, now, calendar);
        assert_eq!(
            rates.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            vec!["opus", "haiku"]
        );
        assert_eq!(
            rates.iter().map(|r| r.input_tokens).collect::<Vec<_>>(),
            vec![200, 40]
        );
        assert!((rates[0].rate - 0.65).abs() < 0.0001);
        assert!((rates[1].rate - 0.25).abs() < 0.0001);
        let mut grouped = ledger_with_days(vec![model_day_helper(
            0,
            &[
                (
                    "claude-opus-5-20260101",
                    TokenTally {
                        input: 10,
                        cache_read: 30,
                        ..Default::default()
                    },
                ),
                (
                    "claude-opus-5",
                    TokenTally {
                        input: 10,
                        cache_read: 50,
                        ..Default::default()
                    },
                ),
            ],
            &[],
            &[],
        )]);
        grouped.model_names = BTreeMap::from([
            ("claude-opus-5-20260101".into(), "Claude Opus 5".into()),
            ("claude-opus-5".into(), "Claude Opus 5".into()),
        ]);
        let rates = grouped.cache_hit_rates_by_model(31, now, calendar);
        assert_eq!(rates.len(), 1);
        assert_eq!(rates[0].name, "Claude Opus 5");
        assert!((rates[0].rate - 0.8).abs() < 0.0001);
        let rates = ledger_with_days(vec![
            model_day_helper(
                0,
                &[
                    (
                        "opus",
                        TokenTally {
                            input: 10,
                            cache_read: 90,
                            ..Default::default()
                        },
                    ),
                    (
                        "sonnet",
                        TokenTally {
                            input: 10,
                            cache_read: 90,
                            ..Default::default()
                        },
                    ),
                ],
                &[],
                &[],
            ),
            model_day_helper(
                1,
                &[(
                    "opus",
                    TokenTally {
                        input: 10,
                        cache_read: 90,
                        ..Default::default()
                    },
                )],
                &[("sonnet", 40)],
                &[],
            ),
            model_day_helper(
                2,
                &[(
                    "gpt",
                    TokenTally {
                        input: 5,
                        cache_read: 5,
                        ..Default::default()
                    },
                )],
                &[],
                &[("gpt", 20)],
            ),
        ])
        .cache_hit_rates_by_model(31, now, calendar);
        assert_eq!(
            rates.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            vec!["opus"]
        );
        let mut partial = ledger_with_days(vec![model_day_helper(
            0,
            &[(
                "opus",
                TokenTally {
                    input: 10,
                    cache_read: 90,
                    ..Default::default()
                },
            )],
            &[],
            &[],
        )]);
        partial.has_partial_counts = true;
        assert!(
            partial
                .cache_hit_rates_by_model(31, now, calendar)
                .is_empty()
        );
    }

    #[test]
    fn slot_dates_roundtrip_without_dst() {
        // SlotDatesTests.fields / otherShapes / quarter-hour roundtrips (fixed zones)
        let fields = SlotDates::fields("2026-10-14 16:15").unwrap();
        assert_eq!(
            (
                fields.year,
                fields.month,
                fields.day,
                fields.hour,
                fields.minute
            ),
            (2026, 10, 14, 16, 15)
        );
        let calendar = LedgerCalendar::fixed(3600);
        for key in [
            "",
            "2026-10-14",
            "2026-10-14 16:15:00",
            "2026-1-14 16:15",
            "2026-10-14T16:15",
            "abcd-ef-gh ij:kl",
            "2026-13-40 25:61",
        ] {
            assert_eq!(SlotDates::date(key, calendar), None, "{key}");
            assert!(SlotDates::fields(key).is_none() || key == "2026-13-40 25:61");
        }
        assert!(SlotDates::fields("2026-13-40 25:61").is_some());
        assert_eq!(SlotDates::date("2026-13-40 25:61", calendar), None);
        for offset in [0, 8 * 3600, -5 * 3600, 5 * 3600 + 1800, -3 * 3600 - 1800] {
            let calendar = LedgerCalendar::fixed(offset);
            let mut instant_value = instant("2024-12-31T00:00:00Z");
            let end = instant("2026-12-31T00:00:00Z");
            while instant_value < end {
                let key = calendar.slot_key(instant_value);
                assert_eq!(
                    calendar.slot_date(&key),
                    Some(instant_value),
                    "{offset} {key}"
                );
                instant_value += TimeDelta::minutes(15);
            }
            let mut day = calendar.start_of_day(instant("2025-01-01T12:00:00Z"));
            for _ in 0..730 {
                let key = calendar.slot_key(day);
                assert!(key.ends_with(" 00:00"));
                assert_eq!(calendar.slot_date(&key), Some(day));
                day += TimeDelta::days(1);
            }
        }
    }

    fn claude_count_line(id: Option<&str>, time: &str, usage: &str) -> String {
        let id_field = id.map(|id| format!(r#""id":"{id}","#)).unwrap_or_default();
        format!(
            r#"{{"type":"assistant","timestamp":"{time}","message":{{{id_field}"model":"claude-test","usage":{{{usage}}}}}}}"#
        )
    }

    fn codex_count_line(
        time: &str,
        input: &str,
        cached: Option<&str>,
        cache_write: Option<&str>,
        output: &str,
        total_tokens: Option<&str>,
        last: Option<&str>,
    ) -> String {
        let mut fields = vec![
            format!(r#""input_tokens":{input}"#),
            format!(r#""output_tokens":{output}"#),
        ];
        if let Some(cached) = cached {
            fields.push(format!(r#""cached_input_tokens":{cached}"#));
        }
        if let Some(cache_write) = cache_write {
            fields.push(format!(r#""cache_write_input_tokens":{cache_write}"#));
        }
        if let Some(total) = total_tokens {
            fields.push(format!(r#""total_tokens":{total}"#));
        }
        let mut info = format!(r#"{{"total_token_usage":{{{}}}}}"#, fields.join(","));
        if let Some(last) = last {
            info = format!(
                r#"{{"total_token_usage":{{{}}},"last_token_usage":{{{last}}}}}"#,
                fields.join(",")
            );
        }
        format!(
            r#"{{"timestamp":"{time}","type":"event_msg","payload":{{"type":"token_count","info":{info}}}}}"#
        )
    }

    const CODEX_MODEL_LINE: &str = r#"{"timestamp":"2026-09-20T10:00:00Z","type":"turn_context","payload":{"model":"gpt-test"}}"#;

    fn scanned_claude(lines: &[String]) -> Scanned {
        UsageLedgerReader::new("/home/user").parse_claude_code(lines.join("\n").as_bytes())
    }

    fn scanned_codex(lines: &[String]) -> Scanned {
        let files = TestFiles::default();
        let at = instant("2026-09-20T10:00:00Z");
        files.write_text("/root/rollout.jsonl", &lines.join("\n"), at);
        UsageLedgerReader::new("/root").parse_file(
            &files,
            Path::new("/root/rollout.jsonl"),
            ProviderId::Codex,
        )
    }

    fn scanned_total(scanned: &Scanned) -> i64 {
        let mut sum = TokenTally::default();
        for models in scanned.all_days().values() {
            for tally in models.values() {
                sum = sum + tally.clone();
            }
        }
        sum.total()
    }

    #[test]
    fn ledger_count_validation() {
        // LedgerCountValidationTests.claudeRejectsInvalidCounts
        let invalid = [
            r#""input_tokens":true,"output_tokens":2"#,
            r#""input_tokens":1.5,"output_tokens":2"#,
            r#""input_tokens":-4,"output_tokens":2"#,
            r#""input_tokens":9223372036854775808,"output_tokens":2"#,
            r#""input_tokens":1e30,"output_tokens":2"#,
            r#""input_tokens":"nope","output_tokens":2"#,
        ];
        let mut lines = vec![claude_count_line(
            Some("good-1"),
            "2026-09-20T10:00:00Z",
            r#""input_tokens":10,"output_tokens":5"#,
        )];
        lines.push(r#"{"type":"assistant","message":{"usage":"#.to_owned());
        for (index, usage) in invalid.iter().enumerate() {
            lines.push(claude_count_line(
                Some(&format!("bad-{index}")),
                "2026-09-20T10:00:00Z",
                usage,
            ));
        }
        lines.push(claude_count_line(
            Some("good-2"),
            "2026-09-20T10:05:00Z",
            r#""input_tokens":20,"output_tokens":3"#,
        ));
        let scanned = scanned_claude(&lines);
        let mut tally = TokenTally::default();
        for models in scanned.all_days().values() {
            for value in models.values() {
                tally = tally + value.clone();
            }
        }
        assert_eq!(
            tally,
            TokenTally {
                input: 30,
                output: 8,
                replies_without_cache_fields: 2,
                ..Default::default()
            }
        );
        assert_eq!(scanned.replies.len(), 2);

        // LedgerCountValidationTests.claudeMissingVersusInvalidFields
        let lines = vec![
            claude_count_line(
                Some("missing-cache"),
                "2026-09-20T10:00:00Z",
                r#""input_tokens":100"#,
            ),
            claude_count_line(
                Some("reported-zero"),
                "2026-09-20T10:01:00Z",
                r#""input_tokens":50,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"output_tokens":5"#,
            ),
            claude_count_line(
                Some("bad-cache-read"),
                "2026-09-20T10:02:00Z",
                r#""input_tokens":999,"cache_read_input_tokens":true"#,
            ),
            claude_count_line(
                Some("bad-one-hour"),
                "2026-09-20T10:03:00Z",
                r#""input_tokens":888,"cache_creation":{"ephemeral_1h_input_tokens":1.5}"#,
            ),
            claude_count_line(
                Some("missing-output"),
                "2026-09-20T10:04:00Z",
                r#""input_tokens":7"#,
            ),
        ];
        let scanned = scanned_claude(&lines);
        let mut tally = TokenTally::default();
        for models in scanned.all_days().values() {
            for value in models.values() {
                tally = tally + value.clone();
            }
        }
        assert_eq!(tally.input, 157);
        assert_eq!(tally.output, 5);
        assert_eq!(tally.cache_read, 0);
        assert_eq!(tally.cache_write, 0);
        assert_eq!(tally.replies_without_cache_fields, 2);
        assert_eq!(scanned.replies.get("bad-cache-read"), None);
        assert_eq!(scanned.replies.get("bad-one-hour"), None);

        // LedgerCountValidationTests.claudeOverflowIsBounded
        let lines = vec![
            claude_count_line(
                None,
                "2026-09-20T10:00:00Z",
                r#""input_tokens":9223372036854775807,"output_tokens":1"#,
            ),
            claude_count_line(
                None,
                "2026-09-20T10:00:00Z",
                r#""input_tokens":9223372036854775807,"cache_creation_input_tokens":1"#,
            ),
            claude_count_line(
                None,
                "2026-09-20T10:00:00Z",
                r#""input_tokens":5000000000000000000"#,
            ),
            claude_count_line(
                None,
                "2026-09-20T10:00:00Z",
                r#""input_tokens":5000000000000000000"#,
            ),
            claude_count_line(None, "2026-09-20T10:00:00Z", r#""input_tokens":1"#),
        ];
        assert_eq!(
            scanned_total(&scanned_claude(&lines)),
            5_000_000_000_000_000_001
        );

        // LedgerCountValidationTests.codexRejectsInvalidCounts
        let lines = vec![
            CODEX_MODEL_LINE.to_owned(),
            codex_count_line(
                "2026-09-20T10:00:00Z",
                "100",
                Some("20"),
                None,
                "10",
                Some("110"),
                None,
            ),
            r#"{"timestamp":"2026-09-20T10:01:00Z","payload":{"type":"token_count","info":"#
                .to_owned(),
            codex_count_line(
                "2026-09-20T10:01:00Z",
                "true",
                Some("0"),
                None,
                "10",
                None,
                None,
            ),
            codex_count_line(
                "2026-09-20T10:01:00Z",
                "100.5",
                Some("0"),
                None,
                "10",
                None,
                None,
            ),
            codex_count_line(
                "2026-09-20T10:01:00Z",
                "200",
                Some("40"),
                None,
                "-1",
                None,
                None,
            ),
            codex_count_line(
                "2026-09-20T10:01:00Z",
                "200",
                Some("40"),
                None,
                "20",
                Some("true"),
                None,
            ),
            codex_count_line(
                "2026-09-20T10:01:00Z",
                "200",
                Some("40"),
                None,
                "20",
                None,
                Some(r#""input_tokens":1.5"#),
            ),
            codex_count_line(
                "2026-09-20T10:01:00Z",
                "200",
                Some("40"),
                None,
                "20",
                None,
                None,
            ),
            codex_count_line(
                "2026-09-20T10:05:00Z",
                "300",
                Some("60"),
                None,
                "30",
                Some("330"),
                None,
            ),
        ];
        let scanned = scanned_codex(&lines);
        let mut tally = TokenTally::default();
        for models in scanned.all_days().values() {
            for value in models.values() {
                tally = tally + value.clone();
            }
        }
        assert_eq!(
            tally,
            TokenTally {
                input: 240,
                cache_read: 60,
                output: 30,
                ..Default::default()
            }
        );
        assert_eq!(scanned.running_totals.len(), 3);

        // LedgerCountValidationTests.codexPartialCounts
        let lines = vec![
            CODEX_MODEL_LINE.to_owned(),
            codex_count_line(
                "2026-09-20T10:00:00Z",
                "100",
                Some("0"),
                None,
                "5",
                None,
                None,
            ),
            codex_count_line(
                "2026-09-20T10:01:00Z",
                "null",
                None,
                None,
                "null",
                None,
                None,
            ),
            codex_count_line("2026-09-20T10:02:00Z", "null", None, None, "6", None, None),
            codex_count_line(
                "2026-09-20T10:03:00Z",
                "101",
                Some("0"),
                None,
                "7",
                None,
                None,
            ),
        ];
        assert_eq!(scanned_total(&scanned_codex(&lines)), 108);

        // LedgerCountValidationTests.codexOverflowIsBounded
        let overflowing = vec![
            CODEX_MODEL_LINE.to_owned(),
            codex_count_line(
                "2026-09-20T10:00:00Z",
                "9223372036854775807",
                Some("0"),
                None,
                "1",
                None,
                None,
            ),
            codex_count_line(
                "2026-09-20T10:05:00Z",
                "100",
                Some("0"),
                None,
                "10",
                Some("110"),
                None,
            ),
        ];
        assert_eq!(scanned_total(&scanned_codex(&overflowing)), 110);
        let accumulating = vec![
            CODEX_MODEL_LINE.to_owned(),
            codex_count_line(
                "2026-09-20T10:00:00Z",
                "5000000000000000000",
                Some("0"),
                None,
                "0",
                None,
                None,
            ),
            codex_count_line(
                "2026-09-20T10:05:00Z",
                "5000000000000000000",
                Some("0"),
                None,
                "4500000000000000000",
                None,
                None,
            ),
            codex_count_line(
                "2026-09-20T10:10:00Z",
                "5000000000000000000",
                Some("0"),
                None,
                "4500000000000000001",
                None,
                None,
            ),
        ];
        assert_eq!(
            scanned_total(&scanned_codex(&accumulating)),
            5_000_000_000_000_000_001
        );

        // LedgerCountValidationTests.codexForkDifference
        let lines = vec![
            r#"{"timestamp":"2026-09-20T10:00:00Z","type":"session_meta","payload":{"id":"child","forked_from_id":"parent"}}"#.to_owned(),
            CODEX_MODEL_LINE.to_owned(),
            codex_count_line(
                "2026-09-20T10:00:00Z",
                "0",
                Some("0"),
                None,
                "0",
                None,
                Some(r#""input_tokens":9223372036854775807,"output_tokens":0"#),
            ),
            codex_count_line("2026-09-20T10:05:00Z", "1", Some("0"), None, "0", None, None),
        ];
        assert_eq!(scanned_total(&scanned_codex(&lines)), 1);
    }

    #[test]
    fn merged_overflow_and_legacy_cache() {
        // LedgerCountValidationTests.mergedOverflow
        let now = instant("2026-09-20T10:00:00Z");
        for mode in ["within-file", "replies", "across-files"] {
            let files = TestFiles::default();
            let storage = TestStorage::default();
            let logs = "/root/.claude/projects/test";
            let mut lines = Vec::new();
            for (index, value) in [i64::MAX - 1, 10, 1].iter().enumerate() {
                let id = if mode == "replies" {
                    Some(format!("r{index}"))
                } else {
                    None
                };
                let line = claude_count_line(
                    id.as_deref(),
                    "2026-09-20T10:00:00Z",
                    &format!("\"input_tokens\":{value}"),
                );
                if mode == "across-files" {
                    files.write_text(&format!("{logs}/{index}.jsonl"), &line, now);
                } else {
                    lines.push(line);
                }
            }
            if !lines.is_empty() {
                files.write_text(&format!("{logs}/log.jsonl"), &lines.join("\n"), now);
            }
            for pass in 0..4 {
                if pass == 2 {
                    files.remove_prefix(logs);
                }
                let mut reader = UsageLedgerReader::new("/root");
                let ledger = reader.ledger(
                    ProviderId::ClaudeCode,
                    false,
                    &PriceTable::new(),
                    &files,
                    &storage,
                    now,
                );
                assert_eq!(ledger.all_time().0, i64::MAX, "{mode} pass {pass}");
                assert!(ledger.has_partial_counts, "{mode} pass {pass}");
                assert!(ledger.sessions.is_empty(), "{mode} pass {pass}");
                if pass == 1 {
                    assert_eq!(reader.parsed_bytes(), 0, "{mode}");
                }
            }
        }

        // LedgerCountValidationTests.legacyCache
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let now = instant("2026-09-20T10:00:00Z");
        let logs = "/root/.claude/projects/test";
        files.write_text(
            &format!("{logs}/live.jsonl"),
            &(claude_count_line(None, "2026-09-20T10:00:00Z", r#""input_tokens":11"#) + "\n"),
            now,
        );
        files.write_text(
            &format!("{logs}/gone.jsonl"),
            &(claude_count_line(None, "2026-09-20T10:00:00Z", r#""input_tokens":22"#) + "\n"),
            now,
        );
        let mut reader = UsageLedgerReader::new("/root");
        let first = reader.ledger(
            ProviderId::ClaudeCode,
            false,
            &PriceTable::new(),
            &files,
            &storage,
            now,
        );
        assert_eq!(first.all_time().0, 33);
        let mut old = FileCache::load(ProviderId::ClaudeCode, &storage);
        for (key, entry) in old.files.iter_mut() {
            let days = if key.ends_with("live.jsonl") {
                BTreeMap::new()
            } else {
                entry.days.clone()
            };
            *entry = FileEntry {
                stamp: entry.stamp,
                days,
                title: None,
                cwd: None,
                is_review: None,
                timings: None,
                replies: None,
                running_totals: None,
                checked_counts: None,
            };
        }
        assert!(old.save(ProviderId::ClaudeCode, &storage, None));
        files.remove(&format!("{logs}/gone.jsonl"));
        let mut restored_reader = UsageLedgerReader::new("/root");
        let restored = restored_reader.ledger(
            ProviderId::ClaudeCode,
            false,
            &PriceTable::new(),
            &files,
            &storage,
            now,
        );
        assert_eq!(restored.all_time().0, 33);
        assert!(!restored.has_partial_counts);
        assert_eq!(restored.sessions.len(), 2);
        let current = FileCache::load(ProviderId::ClaudeCode, &storage);
        assert_eq!(current.files.len(), 1);
        assert_eq!(
            current.files.values().next().unwrap().checked_counts,
            Some(true)
        );
        let mut reader = UsageLedgerReader::new("/root");
        assert_eq!(
            reader
                .ledger(
                    ProviderId::ClaudeCode,
                    false,
                    &PriceTable::new(),
                    &files,
                    &storage,
                    now,
                )
                .all_time()
                .0,
            33
        );
    }

    #[test]
    fn ledger_cache_writes_and_codec_migration() {
        // LedgerCacheWriteTests.changedFilesOnly
        let now = instant("2026-09-20T10:00:00Z");
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let log_path = "/root/.claude/projects/fixture/s.jsonl";
        let row = r#"{"type":"assistant","timestamp":"2026-09-20T10:00:00Z","message":{"id":"one","model":"priced","usage":{"input_tokens":100,"output_tokens":10}}}"#;
        files.write_text(log_path, &format!("{row}\n"), now);
        let mut reader = UsageLedgerReader::new("/root");
        let first = reader.ledger(
            ProviderId::ClaudeCode,
            false,
            &PriceTable::new(),
            &files,
            &storage,
            now,
        );
        assert_eq!(first.all_time().0, 110);
        assert_eq!(first.all_time().1, 0.0);
        let writes_after_first = storage.write_count();
        let prices = PriceTable::from([(
            "priced".to_owned(),
            ModelPrice {
                input: 1.0,
                output: 2.0,
                cache_read: None,
                cache_write: None,
                name: None,
                tiers: None,
            },
        )]);
        let repriced = reader.ledger(
            ProviderId::ClaudeCode,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(1),
        );
        assert_eq!(repriced.all_time().0, 110);
        assert!((repriced.all_time().1 - 0.00012).abs() < 0.00000001);
        assert_eq!(storage.write_count(), writes_after_first);
        let two = format!("{row}\n{}\n", row.replace("\"one\"", "\"two\""));
        files.write_text(log_path, &two, now + TimeDelta::seconds(2));
        let changed = reader.ledger(
            ProviderId::ClaudeCode,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(2),
        );
        assert_eq!(changed.all_time().0, 220);
        assert!(storage.write_count() > writes_after_first);
        let mut restored_reader = UsageLedgerReader::new("/root");
        let restored = restored_reader.ledger(
            ProviderId::ClaudeCode,
            false,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(2),
        );
        assert_eq!(restored.all_time().0, 220);
        files.remove(log_path);
        let removed = reader.ledger(
            ProviderId::ClaudeCode,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(3),
        );
        assert_eq!(removed.all_time().0, 220);
        assert!(
            storage
                .load(&FileCache::file_name(ProviderId::ClaudeCode))
                .is_some()
        );
        assert!(
            FileCache::load(ProviderId::ClaudeCode, &storage)
                .files
                .is_empty()
        );
        assert!(
            TranscriptArchive::load(ProviderId::ClaudeCode, &storage)
                .unwrap()
                .files
                .keys()
                .any(|key| key.ends_with("/fixture/s.jsonl"))
        );

        // TranscriptCacheCodecTests.migratesFromJSON
        let complex = sample("complex.json");
        let cache: FileCache =
            serde_json::from_value(complex["input"]["disk"]["json"].clone()).unwrap();
        let migration_storage = TestStorage::default();
        migration_storage.set(
            &FileCache::json_file_name(ProviderId::Codex),
            &serde_json::to_vec(&cache).unwrap(),
        );
        let migrated = FileCache::load(ProviderId::Codex, &migration_storage);
        assert!(migrated.is_from_json);
        assert_eq!(migrated.files, cache.files);
        assert!(migrated.save(ProviderId::Codex, &migration_storage, None));
        assert!(
            migration_storage
                .load(&FileCache::file_name(ProviderId::Codex))
                .is_some()
        );
        assert!(
            migration_storage
                .load(&FileCache::json_file_name(ProviderId::Codex))
                .is_none()
        );
        let reread = FileCache::load(ProviderId::Codex, &migration_storage);
        assert!(!reread.is_from_json);
        assert_eq!(reread.files, cache.files);

        // TranscriptCacheCodecTests.scanMigrates
        let scan_files = TestFiles::default();
        let scan_storage = TestStorage::default();
        let now = instant("2026-09-20T10:00:00Z");
        scan_files.write_text(
            "/root/.claude/projects/fixture/s.jsonl",
            r#"{"type":"assistant","timestamp":"2026-09-20T10:00:00Z","message":{"id":"one","model":"m","usage":{"input_tokens":100,"output_tokens":10}}}"#,
            now,
        );
        let mut scan_reader = UsageLedgerReader::new("/root");
        let first = scan_reader.ledger(
            ProviderId::ClaudeCode,
            false,
            &PriceTable::new(),
            &scan_files,
            &scan_storage,
            now,
        );
        let bin_name = FileCache::file_name(ProviderId::ClaudeCode);
        let json_name = FileCache::json_file_name(ProviderId::ClaudeCode);
        let written = FileCache::load(ProviderId::ClaudeCode, &scan_storage);
        scan_storage.set(&json_name, &serde_json::to_vec(&written).unwrap());
        scan_storage.save(&bin_name, None);
        let mut scan_reader = UsageLedgerReader::new("/root");
        let again = scan_reader.ledger(
            ProviderId::ClaudeCode,
            false,
            &PriceTable::new(),
            &scan_files,
            &scan_storage,
            now,
        );
        assert_eq!(again.all_time().0, first.all_time().0);
        assert!(scan_storage.load(&bin_name).is_some());
        assert!(scan_storage.load(&json_name).is_none());
        assert_eq!(
            FileCache::load(ProviderId::ClaudeCode, &scan_storage).files,
            written.files
        );
    }

    #[test]
    fn append_log_and_delta_cache() {
        // DiskIOTests.append
        for provider in [ProviderId::Codex, ProviderId::ClaudeCode] {
            let root = "/root";
            let folder = if provider == ProviderId::Codex {
                format!("{root}/.codex/sessions")
            } else {
                format!("{root}/.claude/projects/p")
            };
            let log = format!("{folder}/rollout-a.jsonl");
            let files = TestFiles::default();
            let storage = TestStorage::default();
            let now = instant("2026-09-20T10:00:00Z");
            let padding = (0..300)
                .map(|_| " ".repeat(999))
                .collect::<Vec<_>>()
                .join("\n")
                + "\n";
            let event = |total: i64| {
                if provider == ProviderId::Codex {
                    format!(
                        r#"{{"timestamp":"2026-09-20T10:00:04Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{total}}}}}}}}}"#
                    )
                } else {
                    format!(
                        r#"{{"timestamp":"2026-09-20T10:00:04Z","type":"assistant","message":{{"id":"one","model":"m","usage":{{"output_tokens":{total}}}}}}}"#
                    )
                }
            };
            let start = if provider == ProviderId::Codex {
                format!(
                    "{padding}{}\n{}\n",
                    r#"{"type":"turn_context","payload":{"model":"m"}}"#,
                    event(100)
                )
            } else {
                format!("{padding}{}\n", event(100))
            };
            files.write_text(&log, &start, now);
            let mut reader = UsageLedgerReader::new(root);
            let first = reader.ledger(provider, false, &PriceTable::new(), &files, &storage, now);
            assert_eq!(first.all_time().0, 100, "{provider:?}");
            let added = format!("{}\n", event(125));
            files.append_text(&log, &added, now + TimeDelta::seconds(1));
            let grown = reader.ledger(
                provider,
                true,
                &PriceTable::new(),
                &files,
                &storage,
                now + TimeDelta::seconds(1),
            );
            assert_eq!(grown.all_time().0, 125, "{provider:?}");
            assert_eq!(reader.parsed_bytes(), added.len(), "{provider:?}");
            let mut cold = UsageLedgerReader::new(root);
            let cold_ledger = cold.ledger(
                provider,
                false,
                &PriceTable::new(),
                &files,
                &TestStorage::default(),
                now + TimeDelta::seconds(1),
            );
            assert!(cold_ledger == grown, "{provider:?}");
            let partial = &event(156)[..event(156).len() - 1];
            files.append_text(&log, partial, now + TimeDelta::seconds(2));
            let _ = reader.ledger(
                provider,
                true,
                &PriceTable::new(),
                &files,
                &storage,
                now + TimeDelta::seconds(2),
            );
            files.append_text(&log, "}\n", now + TimeDelta::seconds(3));
            let completed = reader.ledger(
                provider,
                true,
                &PriceTable::new(),
                &files,
                &storage,
                now + TimeDelta::seconds(3),
            );
            assert_eq!(completed.all_time().0, 156, "{provider:?}");
            assert!(reader.parsed_bytes() > padding.len(), "{provider:?}");
            files.write_text(
                &log,
                &format!("{start}{padding}"),
                now + TimeDelta::seconds(4),
            );
            let replacement = reader.ledger(
                provider,
                true,
                &PriceTable::new(),
                &files,
                &storage,
                now + TimeDelta::seconds(4),
            );
            assert_eq!(replacement.all_time().0, 100, "{provider:?}");
            assert!(reader.parsed_bytes() > padding.len(), "{provider:?}");
        }

        // DiskIOTests.delta
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let now = instant("2026-09-20T10:00:00Z");
        let logs = "/root/.claude/projects/p";
        let row = r#"{"type":"assistant","timestamp":"2026-09-20T10:00:00Z","message":{"id":"one","model":"m","usage":{"input_tokens":10}}}"#;
        let large = row.replace("one", &"a".repeat(1_100_000));
        files.write_text(&format!("{logs}/big.jsonl"), &large, now);
        let mut reader = UsageLedgerReader::new("/root");
        let first = reader.ledger(
            ProviderId::ClaudeCode,
            false,
            &PriceTable::new(),
            &files,
            &storage,
            now,
        );
        assert_eq!(first.all_time().0, 10);
        let base = FileCache::file_name(ProviderId::ClaudeCode);
        let delta = FileCache::delta_file_name(ProviderId::ClaudeCode);
        let original = storage.load(&base).unwrap();
        assert!(original.len() > 1_048_576);
        let small = format!("{logs}/small.jsonl");
        files.write_text(&small, row, now + TimeDelta::seconds(1));
        let updated = reader.ledger(
            ProviderId::ClaudeCode,
            true,
            &PriceTable::new(),
            &files,
            &storage,
            now + TimeDelta::seconds(1),
        );
        assert_eq!(updated.all_time().0, 20);
        assert_eq!(storage.load(&base).unwrap(), original);
        assert!(storage.load(&delta).unwrap().len() < 1024);
        let mut reopened = UsageLedgerReader::new("/root");
        let reopened_ledger = reopened.ledger(
            ProviderId::ClaudeCode,
            false,
            &PriceTable::new(),
            &files,
            &storage,
            now + TimeDelta::seconds(1),
        );
        assert_eq!(reopened_ledger.all_time().0, 20);
        assert_eq!(reopened.parsed_bytes(), 0);
        storage.save(&delta, Some(b"torn".to_vec()));
        let torn = reopened.ledger(
            ProviderId::ClaudeCode,
            true,
            &PriceTable::new(),
            &files,
            &storage,
            now + TimeDelta::seconds(2),
        );
        assert_eq!(torn.all_time().0, 20);
        assert_eq!(reopened.parsed_bytes(), row.len());
        files.remove(&small);
        let removed = reopened.ledger(
            ProviderId::ClaudeCode,
            true,
            &PriceTable::new(),
            &files,
            &storage,
            now + TimeDelta::seconds(3),
        );
        assert_eq!(removed.all_time().0, 20);
        assert!(storage.load(&delta).is_none());
        assert_eq!(
            FileCache::load(ProviderId::ClaudeCode, &storage)
                .files
                .len(),
            1
        );
    }

    #[test]
    fn subagent_and_resumed_sessions() {
        // SpendDataQualityTests.subagentsFoldIntoTheirParent
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let now = instant("2026-09-20T12:00:00Z");
        let project = "/root/.claude/projects/-Users-me-Code-Pulse";
        let uuid = "c71d6cd6-71fd-4ffa-9896-1ed30f025090";
        let reply = |id: &str, time: &str, input: i64, output: i64, sidechain: bool| {
            format!(
                r#"{{"type":"assistant","isSidechain":{sidechain},"timestamp":"2026-09-20T{time}:00Z","message":{{"id":"{id}","model":"m","usage":{{"input_tokens":{input},"output_tokens":{output}}}}}}}"#
            )
        };
        files.write_text(
            &format!("{project}/{uuid}.jsonl"),
            &format!(
                "{}\n{}",
                r#"{"type":"user","cwd":"/Users/me/Code/Pulse","message":{"role":"user","content":"fix the ring"}}"#,
                reply("p1", "10:00", 100, 10, false)
            ),
            now,
        );
        files.write_text(
            &format!("{project}/{uuid}/subagents/agent-a1.jsonl"),
            &format!(
                "{}\n{}\n{}",
                r#"{"type":"user","isSidechain":true,"cwd":"/Users/me/Code/Pulse","message":{"role":"user","content":"explore the card"}}"#,
                reply("a1", "10:20", 200, 20, true),
                reply("p1", "10:00", 100, 10, true)
            ),
            now,
        );
        files.write_text(
            &format!("{project}/{uuid}/subagents/agent-b1.jsonl"),
            &reply("b1", "11:05", 300, 30, true),
            now,
        );
        files.write_text(
            &format!("{project}/other.jsonl"),
            &format!(
                "{}\n{}",
                r#"{"type":"user","cwd":"/Users/me/Code/Pulse","message":{"role":"user","content":"second chat"}}"#,
                reply("o1", "12:00", 5, 5, false)
            ),
            now,
        );
        for _pass in 0..2 {
            let mut reader = UsageLedgerReader::new("/root");
            let ledger = reader.ledger(
                ProviderId::ClaudeCode,
                false,
                &PriceTable::new(),
                &files,
                &storage,
                now,
            );
            assert_eq!(ledger.all_time().0, 110 + 220 + 330 + 10);
            assert_eq!(ledger.sessions.len(), 2);
            let merged = ledger
                .sessions
                .iter()
                .find(|session| session.name == uuid)
                .unwrap();
            assert!(merged.id.ends_with(&format!("/{uuid}.jsonl")));
            assert_eq!(merged.title.as_deref(), Some("fix the ring"));
            assert_eq!(merged.project.as_ref().unwrap().name, "Pulse");
            assert_eq!(merged.tokens, 110 + 220 + 330);
            assert_eq!(merged.slots.len(), 3);
            assert_eq!(
                merged.slots.iter().map(|slot| slot.tokens).sum::<i64>(),
                merged.tokens
            );
            let span = seconds_between(merged.start, merged.end);
            assert!((span - 3600.0).abs() < 0.001);
            assert_eq!(
                ledger
                    .sessions
                    .iter()
                    .find(|session| session.name == "other")
                    .unwrap()
                    .tokens,
                10
            );
        }

        // SpendDataQualityTests.subagentsWithoutAParent
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let project = "/root/.claude/projects/-Users-me-Code-Pulse";
        let uuid = "11111111-2222-3333-4444-555555555555";
        files.write_text(
            &format!("{project}/{uuid}/subagents/agent-a.jsonl"),
            &reply("a", "10:00", 10, 1, true),
            now,
        );
        files.write_text(
            &format!("{project}/{uuid}/subagents/agent-b.jsonl"),
            &reply("b", "10:30", 20, 2, true),
            now,
        );
        let mut reader = UsageLedgerReader::new("/root");
        let ledger = reader.ledger(
            ProviderId::ClaudeCode,
            false,
            &PriceTable::new(),
            &files,
            &storage,
            now,
        );
        assert_eq!(ledger.sessions.len(), 1);
        assert_eq!(ledger.sessions[0].tokens, 33);
        assert_eq!(ledger.sessions[0].name, uuid);
        assert_eq!(ledger.sessions[0].project.as_ref().unwrap().name, "Pulse");

        // ReplyTimingTests.resumedCopiesCountOnce
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let now = instant("2026-09-21T12:00:00Z");
        let folder = "/root/.claude/projects/-Users-me-Code-Pulse";
        let history = [
            claude_line("user", "2026-09-20T10:00:00.000Z", None, 0),
            claude_line("assistant", "2026-09-20T10:00:10.000Z", Some("a"), 500),
        ];
        files.write_text(
            &format!("{folder}/original.jsonl"),
            &history.join("\n"),
            now,
        );
        let resumed = [
            history[0].clone(),
            history[1].clone(),
            claude_line("user", "2026-09-21T09:00:00.000Z", None, 0),
            claude_line("assistant", "2026-09-21T09:00:05.000Z", Some("b"), 300),
        ];
        files.write_text(&format!("{folder}/resumed.jsonl"), &resumed.join("\n"), now);
        let mut reader = UsageLedgerReader::new("/root");
        let ledger = reader.ledger(
            ProviderId::ClaudeCode,
            true,
            &PriceTable::new(),
            &files,
            &storage,
            now,
        );
        let output: i64 = ledger.days.iter().map(|day| day.tally.output).sum();
        assert_eq!(output, 800);
        let sessions: BTreeMap<String, i64> = ledger
            .sessions
            .iter()
            .map(|session| (session.name.clone(), session.tokens))
            .collect();
        assert_eq!(sessions.get("original"), Some(&600));
        assert_eq!(sessions.get("resumed"), Some(&400));
    }

    #[test]
    fn ledger_pricing_spend_and_models() {
        // ModelListCostTests.perModel + ledger span methods
        let calendar = LedgerCalendar::utc();
        let now = instant("2026-12-20T12:00:00Z");
        let key = UsageLedgerReader::slot_key(now - TimeDelta::hours(1), calendar);
        let price = ModelPrice {
            input: 1.0,
            output: 2.0,
            cache_read: None,
            cache_write: None,
            name: Some("Priced".into()),
            tiers: None,
        };
        let buckets = BTreeMap::from([(
            key,
            BTreeMap::from([
                (
                    "priced-a".to_owned(),
                    TokenTally {
                        input: 1_000_000,
                        output: 1_000_000,
                        ..Default::default()
                    },
                ),
                (
                    "mystery".to_owned(),
                    TokenTally {
                        input: 500,
                        ..Default::default()
                    },
                ),
            ]),
        )]);
        let prices = PriceTable::from([("priced-a".to_owned(), price)]);
        let ledger =
            UsageLedgerReader::price(&buckets, &prices, calendar, None, &SlotTimings::new());
        assert_eq!(ledger.all_time().0, 2_000_500);
        assert!((ledger.all_time().1 - 3.0).abs() < 1e-9);
        assert_eq!(ledger.all_time().2, 500);
        assert_eq!(ledger.unpriced_models, vec!["mystery"]);
        assert_eq!(
            ledger.model_names.get("priced-a").map(String::as_str),
            Some("Priced")
        );
        assert_eq!(ledger.days.len(), 1);
        assert_eq!(ledger.slots.len(), 1);
        assert_eq!(ledger.slots[0].model_costs.get("priced-a"), Some(&3.0));
        assert_eq!(UsageLedger::shown_cost(3.0, 2_000_500, 500), Some(3.0));
        assert_eq!(UsageLedger::shown_cost(0.0, 500, 500), None);
        assert_eq!(ledger.spend(now - TimeDelta::hours(2)).0, 2_000_500);
        assert_eq!(ledger.spend(now).0, 0);
        assert_eq!(ledger.tokens(now - TimeDelta::hours(2), now), 2_000_500.0);
        assert!((ledger.cost(now - TimeDelta::hours(2), now) - 3.0).abs() < 1e-9);
        assert!(
            (ledger
                .cost_models(now - TimeDelta::hours(2), now, |model| model == "priced-a")
                .unwrap()
                - 3.0)
                .abs()
                < 1e-9
        );

        // Scoped detail returns nil when a slot with work lost its model detail.
        let mut bare = LedgerSlot::new(now - TimeDelta::hours(1), 10, 1.0);
        bare.unpriced_tokens = 0;
        let bare_ledger = UsageLedger {
            slots: vec![bare],
            ..UsageLedger::empty()
        };
        assert_eq!(
            bare_ledger.cost_models(now - TimeDelta::hours(2), now, |_| true),
            None
        );
        let mut unpriced_slot = LedgerSlot::new(now - TimeDelta::hours(1), 10, 1.0);
        unpriced_slot.unpriced_tokens = 10;
        let unpriced_ledger = UsageLedger {
            slots: vec![unpriced_slot],
            ..UsageLedger::empty()
        };
        assert_eq!(
            unpriced_ledger.cost_models(now - TimeDelta::hours(2), now, |_| true),
            Some(0.0)
        );

        // Session pricing coverage: unknown, mixed and published zero prices.
        let prices = PriceTable::from([
            (
                "paid".to_owned(),
                ModelPrice {
                    input: 1000.0,
                    output: 1000.0,
                    cache_read: None,
                    cache_write: None,
                    name: None,
                    tiers: None,
                },
            ),
            (
                "free".to_owned(),
                ModelPrice {
                    input: 0.0,
                    output: 0.0,
                    cache_read: None,
                    cache_write: None,
                    name: None,
                    tiers: None,
                },
            ),
        ]);
        let now = instant("2026-09-20T12:00:00Z");
        for provider in [ProviderId::ClaudeCode, ProviderId::Codex] {
            let files = TestFiles::default();
            let storage = TestStorage::default();
            let folder = if provider == ProviderId::ClaudeCode {
                "/root/.claude/projects/fixture"
            } else {
                "/root/.codex/sessions"
            };
            let lines = if provider == ProviderId::ClaudeCode {
                vec![
                    r#"{"type":"assistant","timestamp":"2026-09-19T10:00:00Z","cwd":"/work/api","message":{"id":"m1","model":"unknown","usage":{"input_tokens":90}}}"#.to_owned(),
                    r#"{"type":"assistant","timestamp":"2026-09-20T10:00:00Z","cwd":"/work/api","message":{"id":"m2","model":"paid","usage":{"input_tokens":10}}}"#.to_owned(),
                ]
            } else {
                vec![
                    r#"{"payload":{"cwd":"/work/api","model":"unknown"}}"#.to_owned(),
                    r#"{"timestamp":"2026-09-19T10:00:00Z","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":90,"output_tokens":0}}}}"#.to_owned(),
                    r#"{"payload":{"model":"paid"}}"#.to_owned(),
                    r#"{"timestamp":"2026-09-20T10:00:00Z","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":100,"output_tokens":0}}}}"#.to_owned(),
                ]
            };
            files.write_text(&format!("{folder}/session.jsonl"), &lines.join("\n"), now);
            let mut reader = UsageLedgerReader::new("/root");
            let ledger = reader.ledger(provider, false, &prices, &files, &storage, now);
            let session = ledger.sessions.first().unwrap();
            assert_eq!(session.tokens, 100);
            assert_eq!(session.unpriced_tokens, 90);
            assert_eq!(
                session
                    .slots
                    .iter()
                    .map(|slot| slot.unpriced_tokens)
                    .sum::<i64>(),
                90
            );
            assert!((ledger.all_time().1 - 0.01).abs() < 1e-9);
        }
    }

    fn archive_prices() -> PriceTable {
        PriceTable::from([
            (
                "claude-test".to_owned(),
                ModelPrice {
                    input: 3.0,
                    output: 15.0,
                    cache_read: Some(0.3),
                    cache_write: Some(3.75),
                    name: Some("Claude Test".into()),
                    tiers: None,
                },
            ),
            (
                "gpt-5".to_owned(),
                ModelPrice {
                    input: 1.25,
                    output: 10.0,
                    cache_read: Some(0.125),
                    cache_write: None,
                    name: Some("GPT-5".into()),
                    tiers: None,
                },
            ),
        ])
    }

    fn archive_user(time: &str, text: &str) -> String {
        format!(
            r#"{{"type":"user","timestamp":"{time}","cwd":"/work/pulse","message":{{"role":"user","content":"{text}"}}}}"#
        )
    }

    fn archive_reply(id: &str, time: &str, input: i64, output: i64) -> String {
        json!({
            "type": "assistant",
            "timestamp": time,
            "message": {
                "id": id,
                "model": "claude-test",
                "usage": {
                    "input_tokens": input,
                    "cache_read_input_tokens": 2000,
                    "cache_creation_input_tokens": 500,
                    "cache_creation": {"ephemeral_1h_input_tokens": 200},
                    "output_tokens": output
                }
            }
        })
        .to_string()
    }

    fn archive_codex_count(time: &str, input: i64, output: i64, last: (i64, i64)) -> String {
        format!(
            r#"{{"timestamp":"2026-01-02T{time}Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{input},"cached_input_tokens":0,"output_tokens":{output},"total_tokens":{}}},"last_token_usage":{{"input_tokens":{},"cached_input_tokens":0,"output_tokens":{},"total_tokens":{}}}}}}}}}"#,
            input + output,
            last.0,
            last.1,
            last.0 + last.1
        )
    }

    const ARCHIVE_CODEX_MODEL: &str =
        r#"{"timestamp":"2026-01-02T09:00:00Z","type":"turn_context","payload":{"model":"gpt-5"}}"#;

    #[test]
    fn an_archive_held_by_another_program_is_not_an_empty_one() {
        struct Held;
        impl Storage for Held {
            fn load(&self, _: &str) -> Option<Vec<u8>> {
                None
            }
            fn save(&self, _: &str, _: Option<Vec<u8>>) -> bool {
                false
            }
            fn metadata(&self, _: &str) -> Option<(u64, Instant)> {
                Some((9, Instant::default()))
            }
        }
        assert!(TranscriptArchive::load(ProviderId::Codex, &Held).is_none());
    }

    #[test]
    fn archive_keeps_deleted_claude_and_codex_work() {
        // UsageArchiveTests.claudeCodeTranscriptDeleted
        let prices = archive_prices();
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let now = instant("2026-09-02T12:00:00Z");
        let project = "/root/.claude/projects/-work-pulse";
        let original = format!("{project}/a.jsonl");
        let resumed = format!("{project}/b.jsonl");
        let opening = vec![
            archive_user("2026-09-01T10:00:00Z", "Fix the build"),
            archive_reply("m1", "2026-09-01T10:00:40Z", 100, 300),
            archive_user("2026-09-01T10:20:00Z", "And the tests"),
            archive_reply("m2", "2026-09-01T10:21:00Z", 50, 150),
        ];
        files.write_text(&original, &opening.join("\n"), now);
        let mut resumed_lines = opening.clone();
        resumed_lines.push(archive_user("2026-09-02T09:00:00Z", "Ship it"));
        resumed_lines.push(archive_reply("m3", "2026-09-02T09:00:30Z", 100, 300));
        files.write_text(&resumed, &resumed_lines.join("\n"), now);
        let mut reader = UsageLedgerReader::new("/root");
        let before = reader.ledger(ProviderId::ClaudeCode, true, &prices, &files, &storage, now);
        let replies = (100 + 2000 + 500 + 300) * 2 + (50 + 2000 + 500 + 150);
        assert_eq!(before.all_time().0, replies);
        assert!(before.all_time().1 > 0.0);
        assert_eq!(before.sessions.len(), 2);
        assert!(before.slots.iter().any(|slot| !slot.timings.is_empty()));
        files.remove(&original);
        let after = reader.ledger(ProviderId::ClaudeCode, true, &prices, &files, &storage, now);
        assert!(after == before);
        assert_eq!(
            after
                .sessions
                .iter()
                .find(|session| session.id.ends_with("/-work-pulse/a.jsonl"))
                .unwrap()
                .title
                .as_deref(),
            Some("Fix the build")
        );
        let mut reopened = UsageLedgerReader::new("/root");
        let reopened_ledger = reopened.ledger(
            ProviderId::ClaudeCode,
            false,
            &prices,
            &files,
            &storage,
            now,
        );
        assert!(reopened_ledger == before);
        files.remove(&resumed);
        let both_gone = reader.ledger(ProviderId::ClaudeCode, true, &prices, &files, &storage, now);
        assert_eq!(both_gone.days, before.days);
        assert_eq!(both_gone.slots, before.slots);
        assert_eq!(both_gone.sessions.len(), 2);
        files.write_text(
            &resumed,
            &resumed_lines.join("\n"),
            now + TimeDelta::seconds(1),
        );
        let copy_back = reader.ledger(
            ProviderId::ClaudeCode,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(1),
        );
        assert_eq!(copy_back.days, before.days);
        files.write_text(&original, &opening.join("\n"), now + TimeDelta::seconds(2));
        let restored = reader.ledger(
            ProviderId::ClaudeCode,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(2),
        );
        assert_eq!(restored.days, before.days);

        // UsageArchiveTests.codexParentDeletedAndRolloutMoved
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let now = instant("2026-01-02T12:00:00Z");
        let parent = "/root/.codex/sessions/2026/01/02/rollout-parent.jsonl";
        files.write_text(
            parent,
            &[
                r#"{"timestamp":"2026-01-02T09:00:00Z","type":"session_meta","payload":{"id":"parent"}}"#.to_owned(),
                ARCHIVE_CODEX_MODEL.to_owned(),
                archive_codex_count("09:00:00", 1000, 100, (1000, 100)),
                archive_codex_count("09:05:00", 2000, 200, (1000, 100)),
            ]
            .join("\n"),
            now,
        );
        let fork = "/root/.codex/sessions/2026/01/02/rollout-child.jsonl";
        files.write_text(
            fork,
            &[
                r#"{"timestamp":"2026-01-02T09:10:00Z","type":"session_meta","payload":{"id":"child","forked_from_id":"parent"}}"#.to_owned(),
                ARCHIVE_CODEX_MODEL.to_owned(),
                archive_codex_count("09:10:00", 1000, 100, (0, 0)),
                r#"{"timestamp":"2026-01-02T09:10:00Z","type":"event_msg","payload":{"type":"task_started","turn_id":"019f8f06-dfd5-7cd2-a871-b31a926f92b7"}}"#.to_owned(),
                archive_codex_count("09:10:00", 2000, 200, (1000, 100)),
                archive_codex_count("09:10:00", 2500, 250, (500, 50)),
            ]
            .join("\n"),
            now,
        );
        let mut reader = UsageLedgerReader::new("/root");
        let before = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(before.all_time().0, 2200 + 550);
        files.remove(parent);
        let deleted = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(deleted.days, before.days);
        assert_eq!(deleted.all_time().0, 2200 + 550);
        let moved = "/root/.codex/archived_sessions/rollout-child.jsonl";
        let contents = files.read(Path::new(fork)).unwrap();
        files.remove(fork);
        files.write_text(
            moved,
            &String::from_utf8(contents).unwrap(),
            now + TimeDelta::seconds(1),
        );
        let after_move = reader.ledger(
            ProviderId::Codex,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(1),
        );
        assert_eq!(after_move.days, before.days);
        assert_eq!(after_move.all_time().0, 2200 + 550);
    }

    #[test]
    fn codex_rollout_copies_are_counted_once() {
        let prices = archive_prices();
        // UsageArchiveTests.codexRolloutInBothFolders
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let now = instant("2026-01-02T12:00:00Z");
        let name = "rollout-2026-01-02T09-00-00-019f8f06-dfd5-7cd2-a871-b31a926f92b7.jsonl";
        let live = format!("/root/.codex/sessions/2026/01/02/{name}");
        let archived = format!("/root/.codex/archived_sessions/{name}");
        let opening = [
            r#"{"timestamp":"2026-01-02T09:00:00Z","type":"session_meta","payload":{"id":"019f8f06-dfd5-7cd2-a871-b31a926f92b7"}}"#.to_owned(),
            ARCHIVE_CODEX_MODEL.to_owned(),
            archive_codex_count("09:00:00", 1000, 100, (1000, 100)),
            archive_codex_count("09:05:00", 2000, 200, (1000, 100)),
        ];
        files.write_text(&live, &opening.join("\n"), now);
        files.write_text(&archived, &opening.join("\n"), now);
        let mut reader = UsageLedgerReader::new("/root");
        let same = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(same.all_time().0, 2200);
        assert_eq!(same.sessions.len(), 1);
        let mut grown_lines = opening.to_vec();
        grown_lines.push(archive_codex_count("09:20:00", 2500, 250, (500, 50)));
        files.write_text(&live, &grown_lines.join("\n"), now + TimeDelta::seconds(1));
        let grown = reader.ledger(
            ProviderId::Codex,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(1),
        );
        assert_eq!(grown.all_time().0, 2750);
        assert_eq!(grown.sessions.len(), 1);
        files.remove(&archived);
        let one_left = reader.ledger(
            ProviderId::Codex,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(2),
        );
        assert_eq!(one_left.days, grown.days);
        assert!(
            TranscriptArchive::load(ProviderId::Codex, &storage)
                .unwrap()
                .files
                .is_empty()
        );

        // UsageArchiveTests.codexRolloutCopiesKeptOnce
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let live = "/root/.codex/sessions/2026/01/02/rollout-a.jsonl";
        files.write_text(
            live,
            &[
                r#"{"timestamp":"2026-01-02T09:00:00Z","type":"session_meta","payload":{"id":"a"}}"#.to_owned(),
                ARCHIVE_CODEX_MODEL.to_owned(),
                archive_codex_count("09:00:00", 1000, 100, (1000, 100)),
                archive_codex_count("09:05:00", 2000, 200, (1000, 100)),
            ]
            .join("\n"),
            now,
        );
        let mut reader = UsageLedgerReader::new("/root");
        let before = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(before.all_time().0, 2200);
        let mut old = FileCache::load(ProviderId::Codex, &storage);
        let (path, entry) = old.files.iter().next().unwrap();
        old.files.insert(
            path.replace("/sessions/2026/01/02/", "/archived_sessions/"),
            entry.clone(),
        );
        assert!(old.save(ProviderId::Codex, &storage, None));
        files.remove(live);
        let gone = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(gone.days, before.days);
        assert_eq!(gone.sessions.len(), 1);
        let mut archive = TranscriptArchive::load(ProviderId::Codex, &storage).unwrap();
        assert_eq!(archive.files.len(), 1);
        let (kept_path, kept) = archive
            .files
            .iter()
            .next()
            .map(|(k, v)| (k.clone(), v.clone()))
            .unwrap();
        archive.files.insert(
            kept_path.replace("/sessions/2026/01/02/", "/archived_sessions/"),
            kept,
        );
        assert!(archive.save(ProviderId::Codex, &storage));
        let twice = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(twice.days, before.days);
        assert_eq!(twice.sessions.len(), 1);

        // UsageArchiveTests.foreignEntriesAreNotKept
        let files = TestFiles::default();
        let storage = TestStorage::default();
        files.write_text(
            "/other/.claude/projects/p/s.jsonl",
            &[
                archive_user("2026-09-01T10:00:00Z", "Hi"),
                archive_reply("x1", "2026-09-01T10:00:40Z", 100, 300),
            ]
            .join("\n"),
            now,
        );
        let mut other = UsageLedgerReader::new("/other");
        let _ = other.ledger(
            ProviderId::ClaudeCode,
            false,
            &prices,
            &files,
            &storage,
            now,
        );
        let mut mine = UsageLedgerReader::new("/root");
        let mine_ledger = mine.ledger(
            ProviderId::ClaudeCode,
            false,
            &prices,
            &files,
            &storage,
            now,
        );
        assert_eq!(mine_ledger.all_time().0, 0);
        assert!(
            TranscriptArchive::load(ProviderId::ClaudeCode, &storage)
                .unwrap()
                .files
                .is_empty()
        );
    }

    fn zstd(payload: &[u8]) -> Vec<u8> {
        zstd::stream::encode_all(payload, 1).unwrap()
    }

    #[test]
    fn codex_archived_rollout_file() {
        let prices = archive_prices();
        let rollout_lines = |id: &str| -> Vec<String> {
            vec![
                format!(r#"{{"timestamp":"2026-01-02T09:00:00Z","type":"session_meta","payload":{{"id":"{id}"}}}}"#),
                r#"{"timestamp":"2026-01-02T09:00:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Tidy the parser"}]}}"#.to_owned(),
                ARCHIVE_CODEX_MODEL.to_owned(),
                archive_codex_count("09:00:00", 1000, 100, (1000, 100)),
                archive_codex_count("09:05:00", 2000, 200, (1000, 100)),
            ]
        };
        let name = "rollout-2026-01-02T09-00-00-019f8f06-dfd5-7cd2-a871-b31a926f92b7.jsonl";
        let now = instant("2026-01-02T12:00:00Z");
        let plain_home = TestFiles::default();
        let plain_storage = TestStorage::default();
        plain_home.write_text(
            &format!("/plain/.codex/sessions/2026/01/02/{name}"),
            &rollout_lines("019f8f06-dfd5-7cd2-a871-b31a926f92b7").join("\n"),
            now,
        );
        let mut plain_reader = UsageLedgerReader::new("/plain");
        let expected = plain_reader.ledger(
            ProviderId::Codex,
            true,
            &prices,
            &plain_home,
            &plain_storage,
            now,
        );
        assert_eq!(expected.all_time().0, 2200);

        let files = TestFiles::default();
        let storage = TestStorage::default();
        let packed = zstd(
            (rollout_lines("019f8f06-dfd5-7cd2-a871-b31a926f92b7").join("\n") + "\n").as_bytes(),
        );
        files.write(
            &format!("/root/.codex/sessions/2026/01/02/{name}.zst"),
            &packed,
            now,
        );
        let other = zstd((rollout_lines("other").join("\n") + "\n").as_bytes());
        files.write(
            "/root/.codex/archived_sessions/rollout-other.jsonl.zst",
            &other,
            now,
        );
        let mut reader = UsageLedgerReader::new("/root");
        let ledger = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(ledger.all_time().0, 4400);
        assert!(reader.notes(ProviderId::Codex).is_empty());
        let session = ledger
            .sessions
            .iter()
            .find(|session| session.id.ends_with(".zst") && session.id.contains("/sessions/"))
            .unwrap();
        let plain_session = expected.sessions.first().unwrap();
        assert_eq!(session.name, plain_session.name);
        assert_eq!(session.title, plain_session.title);
        assert_eq!(session.tokens, plain_session.tokens);

        // UsageArchiveTests / CodexArchivedRolloutTests.corruptArchive
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let plain = format!("/root/.codex/sessions/2026/01/02/{name}");
        files.write_text(
            &plain,
            &rollout_lines("019f8f06-dfd5-7cd2-a871-b31a926f92b7").join("\n"),
            now,
        );
        files.write_text(
            "/root/.codex/sessions/2026/01/02/rollout-other.jsonl",
            &rollout_lines("other").join("\n"),
            now,
        );
        let mut reader = UsageLedgerReader::new("/root");
        let before = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(before.all_time().0, 4400);
        let archive_path = format!("/root/.codex/archived_sessions/{name}.zst");
        let whole_payload = rollout_lines("019f8f06-dfd5-7cd2-a871-b31a926f92b7").join("\n") + "\n";
        let whole = zstd(whole_payload.as_bytes());
        let broken: Vec<Vec<u8>> = vec![
            whole[..whole.len() - 20].to_vec(),
            [compression::MAGIC, b"not a zstd frame"].concat(),
            b"{\"plain\":\"text\"}\n".to_vec(),
        ];
        files.remove(&plain);
        for bad in broken {
            files.write(&archive_path, &bad, now + TimeDelta::seconds(1));
            let after = reader.ledger(
                ProviderId::Codex,
                true,
                &prices,
                &files,
                &storage,
                now + TimeDelta::seconds(1),
            );
            assert_eq!(after.days, before.days);
            assert_eq!(after.all_time().0, 4400);
            let notes = reader.notes(ProviderId::Codex);
            assert_eq!(notes.len(), 1);
            assert!(notes[0].starts_with(&format!("{name}.zst: ")));
            assert_eq!(
                TranscriptArchive::load(ProviderId::Codex, &storage)
                    .unwrap()
                    .files
                    .len(),
                1
            );
        }
        files.write(&archive_path, &whole, now + TimeDelta::seconds(2));
        let repaired = reader.ledger(
            ProviderId::Codex,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(2),
        );
        assert_eq!(repaired.all_time().0, 4400);
        assert_eq!(repaired.days, before.days);
        assert!(reader.notes(ProviderId::Codex).is_empty());
        assert!(
            TranscriptArchive::load(ProviderId::Codex, &storage)
                .unwrap()
                .files
                .is_empty()
        );

        // Plain and archive of one rollout: count once, prefer the plain copy,
        // and keep the work when the plain copy is deleted.
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let plain = format!("/root/.codex/sessions/2026/01/02/{name}");
        files.write_text(&plain, &whole_payload, now);
        files.write(
            &format!("/root/.codex/archived_sessions/{name}.zst"),
            &whole,
            now,
        );
        let mut reader = UsageLedgerReader::new("/root");
        let both = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(both.all_time().0, 2200);
        assert_eq!(both.sessions.len(), 1);
        assert!(both.sessions[0].id.ends_with(".jsonl"));
        let mut grown_lines = rollout_lines("019f8f06-dfd5-7cd2-a871-b31a926f92b7");
        grown_lines.push(archive_codex_count("09:20:00", 2500, 250, (500, 50)));
        let grown_text = grown_lines.join("\n") + "\n";
        files.write_text(&plain, &grown_text, now + TimeDelta::seconds(1));
        let grown = reader.ledger(
            ProviderId::Codex,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(1),
        );
        assert_eq!(grown.all_time().0, 2750);
        files.write(
            &format!("/root/.codex/archived_sessions/{name}.zst"),
            &zstd(grown_text.as_bytes()),
            now + TimeDelta::seconds(2),
        );
        files.remove(&plain);
        let archived = reader.ledger(
            ProviderId::Codex,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(2),
        );
        assert_eq!(archived.days, grown.days);
        assert_eq!(archived.sessions.len(), 1);
        assert!(archived.sessions[0].id.ends_with(".zst"));
        assert_eq!(archived.sessions[0].name, grown.sessions[0].name);
        assert!(
            TranscriptArchive::load(ProviderId::Codex, &storage)
                .unwrap()
                .files
                .is_empty()
        );
    }

    #[test]
    fn codex_kept_history_put_back_and_fork_of_archive() {
        let prices = archive_prices();
        let now = instant("2026-01-02T12:00:00Z");
        let lines = [
            r#"{"timestamp":"2026-01-02T09:00:00Z","type":"session_meta","payload":{"id":"019f8f06-dfd5-7cd2-a871-b31a926f92b7"}}"#.to_owned(),
            ARCHIVE_CODEX_MODEL.to_owned(),
            archive_codex_count("09:00:00", 1000, 100, (1000, 100)),
            archive_codex_count("09:05:00", 2000, 200, (1000, 100)),
        ];
        let name = "rollout-2026-01-02T09-00-00-019f8f06-dfd5-7cd2-a871-b31a926f92b7.jsonl";
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let plain = format!("/root/.codex/sessions/2026/01/02/{name}");
        files.write_text(&plain, &lines.join("\n"), now);
        let mut reader = UsageLedgerReader::new("/root");
        let before = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        files.remove(&plain);
        let _ = reader.ledger(
            ProviderId::Codex,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(1),
        );
        assert_eq!(
            TranscriptArchive::load(ProviderId::Codex, &storage)
                .unwrap()
                .files
                .len(),
            1
        );
        files.write(
            &format!("{plain}.zst"),
            &zstd((lines.join("\n") + "\n").as_bytes()),
            now + TimeDelta::seconds(2),
        );
        let back = reader.ledger(
            ProviderId::Codex,
            true,
            &prices,
            &files,
            &storage,
            now + TimeDelta::seconds(2),
        );
        assert_eq!(back.days, before.days);
        assert_eq!(back.all_time().0, 2200);
        assert!(
            TranscriptArchive::load(ProviderId::Codex, &storage)
                .unwrap()
                .files
                .is_empty()
        );

        // CodexArchivedRolloutTests.forkOfArchivedParent
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let parent_lines = [
            r#"{"timestamp":"2026-01-02T09:00:00Z","type":"session_meta","payload":{"id":"parent"}}"#.to_owned(),
            ARCHIVE_CODEX_MODEL.to_owned(),
            archive_codex_count("09:00:00", 1000, 100, (1000, 100)),
            archive_codex_count("09:05:00", 2000, 200, (1000, 100)),
        ];
        files.write(
            "/root/.codex/archived_sessions/rollout-2026-01-02T09-00-00-parent.jsonl.zst",
            &zstd((parent_lines.join("\n") + "\n").as_bytes()),
            now,
        );
        let fork_lines = [
            r#"{"timestamp":"2026-01-02T09:10:00Z","type":"session_meta","payload":{"id":"child","forked_from_id":"parent"}}"#.to_owned(),
            ARCHIVE_CODEX_MODEL.to_owned(),
            archive_codex_count("09:10:00", 1000, 100, (1000, 100)),
            archive_codex_count("09:10:00", 2000, 200, (1000, 100)),
            archive_codex_count("09:15:00", 2500, 250, (500, 50)),
        ];
        files.write_text(
            "/root/.codex/sessions/2026/01/02/rollout-2026-01-02T09-10-00-child.jsonl",
            &fork_lines.join("\n"),
            now,
        );
        let mut reader = UsageLedgerReader::new("/root");
        let ledger = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(ledger.all_time().0, 2200 + 550);
    }

    #[test]
    fn bundled_zstd_and_fixtures() {
        // BundledZstdTests.cliFrames / cliArchiveCounts
        let compressed = include_bytes!(
            "../../../../Tests/PulseTests/Fixtures/codex-rollout-two-frames.jsonl.zst"
        );
        assert!(compressed.starts_with(compression::MAGIC));
        let decoded =
            compression::decode(compressed, compression::LIMIT, MAX_COMPRESSED_BYTES).unwrap();
        assert!(decoded.complete);
        assert_eq!(decoded.bytes.len(), 32_239);
        let digest = Sha256::digest(&decoded.bytes);
        let hex = digest
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        assert_eq!(
            hex,
            "dec1296acb73c2ef16f4854eca0089f0dba603226acb67328fd1315e0f3a869c"
        );
        assert_eq!(
            decoded
                .bytes
                .split(|byte| *byte == b'\n')
                .filter(|line| !line.is_empty())
                .count(),
            123
        );
        let clipped = &compressed[..compressed.len() - 4];
        let torn = compression::decode(clipped, compression::LIMIT, MAX_COMPRESSED_BYTES).unwrap();
        assert!(!torn.complete);
        assert!(decoded.bytes.starts_with(&torn.bytes));
        let name = "rollout-2026-03-04T10-00-00-019f9a10-5c2e-7d41-b0aa-3e6f1c2d8e47.jsonl.zst";
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let now = instant("2026-03-04T12:00:00Z");
        files.write(
            &format!("/root/.codex/archived_sessions/{name}"),
            compressed,
            now,
        );
        let prices = archive_prices();
        // The bundled fixture was made by Anthropic? It uses gpt-5.5-like
        // rows; with no price table every token is still counted.
        let mut reader = UsageLedgerReader::new("/root");
        let ledger = reader.ledger(ProviderId::Codex, true, &prices, &files, &storage, now);
        assert_eq!(ledger.all_time().0, 66_000);
        assert!(reader.notes(ProviderId::Codex).is_empty());
    }

    #[test]
    fn codec_damaged_and_empty_roundtrip() {
        // TranscriptCacheCodecTests.roundTrip / partialRoundTrip / damaged
        let complex = sample("complex.json");
        let cache: FileCache =
            serde_json::from_value(complex["input"]["disk"]["json"].clone()).unwrap();
        let bytes = TranscriptCacheCodec::encode(&cache);
        assert_eq!(TranscriptCacheCodec::decode(&bytes).unwrap(), cache);
        let empty = FileCache::default();
        assert_eq!(
            TranscriptCacheCodec::decode(&TranscriptCacheCodec::encode(&empty)).unwrap(),
            empty
        );
        let cuts = [0, 3, 4, 5, 9, bytes.len() / 2, bytes.len() - 1];
        for cut in cuts {
            assert!(
                TranscriptCacheCodec::decode(&bytes[..cut]).is_none(),
                "cut {cut}"
            );
        }
        let mut wrong_magic = bytes.clone();
        wrong_magic[0] = 0x58;
        assert!(TranscriptCacheCodec::decode(&wrong_magic).is_none());
        let mut extra = bytes.clone();
        extra.push(0);
        assert!(TranscriptCacheCodec::decode(&extra).is_none());
        let mut partial = cache.clone();
        if let Some(entry) = partial
            .files
            .get_mut("/home/user/.claude/projects/p/s.jsonl")
        {
            entry.checked_counts = Some(false);
        }
        assert_eq!(partial.files.len(), 3);
        let partial_bytes = TranscriptCacheCodec::encode(&partial);
        assert_eq!(partial_bytes.get(4), Some(&2));
        assert_eq!(
            TranscriptCacheCodec::decode(&partial_bytes).unwrap(),
            partial
        );
        assert!(TranscriptCacheCodec::decode(&partial_bytes[..partial_bytes.len() - 1]).is_none());
    }

    #[test]
    fn codex_fork_standalone_and_context_band() {
        // SpendReadingTests.codexForks (alone)
        let lines = vec![
            r#"{"timestamp":"2026-01-02T09:10:00Z","type":"session_meta","payload":{"id":"child","forked_from_id":"parent"}}"#.to_owned(),
            r#"{"timestamp":"2026-01-02T09:00:00Z","type":"turn_context","payload":{"model":"gpt-5"}}"#.to_owned(),
            codex_count_line("2026-09-20T10:00:00Z", "1000", Some("0"), None, "100", Some("1100"), Some(r#""input_tokens":0,"output_tokens":0"#)),
            r#"{"timestamp":"2026-01-02T09:10:00Z","type":"event_msg","payload":{"type":"task_started","turn_id":"rollout-4"}}"#.to_owned(),
            {
                let mut line: Value = serde_json::from_str(&codex_count_line(
                    "2026-09-20T10:00:00Z",
                    "2000",
                    Some("0"),
                    None,
                    "200",
                    Some("2200"),
                    Some(r#""input_tokens":1000,"output_tokens":100"#),
                ))
                .unwrap();
                line["timestamp"] = json!("2026-01-02T09:10:00Z");
                line.to_string()
            },
            r#"{"timestamp":"2026-01-02T09:10:00Z","type":"event_msg","payload":{"type":"task_started","turn_id":"019f8f37-eb69-7e62-8fa8-e3d19fec5ade"}}"#.to_owned(),
            {
                let mut line: Value = serde_json::from_str(&codex_count_line(
                    "2026-09-20T10:00:00Z",
                    "2500",
                    Some("0"),
                    None,
                    "250",
                    Some("2750"),
                    Some(r#""input_tokens":500,"output_tokens":50"#),
                ))
                .unwrap();
                line["timestamp"] = json!("2026-01-02T09:10:00Z");
                line.to_string()
            },
        ];
        // The first reading uses an older day; all three readings are on the
        // fork's own timeline when timestamps are aligned.
        let scanned = scanned_codex(&lines);
        assert_eq!(scanned_total(&scanned), 550);

        // ContextTierPricingTests.codexBand
        let lines = vec![
            r#"{"timestamp":"2026-01-02T09:00:00Z","type":"turn_context","payload":{"model":"gpt-5.5"}}"#.to_owned(),
            r#"{"timestamp":"2026-01-02T09:00:00Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":300000,"cached_input_tokens":0,"output_tokens":10,"total_tokens":300010},"last_token_usage":{"input_tokens":300000,"cached_input_tokens":0,"output_tokens":10,"total_tokens":300010}}}}"#.to_owned(),
        ];
        let scanned = scanned_codex(&lines);
        let mut tally = TokenTally::default();
        for models in scanned.all_days().values() {
            for value in models.values() {
                tally = tally + value.clone();
            }
        }
        assert_eq!(
            tally.context_bands.keys().copied().collect::<Vec<_>>(),
            vec![272_000]
        );
        assert_eq!(tally.context_bands.get(&272_000).unwrap().total(), 300_010);
    }

    #[test]
    fn pricing_partial_slots_and_overflow() {
        let calendar = LedgerCalendar::utc();
        let base = instant("2026-09-20T10:00:00Z");
        let key = calendar.slot_key(base);
        let buckets: Buckets = BTreeMap::from([(
            key.clone(),
            BTreeMap::from([
                (
                    "a".to_owned(),
                    TokenTally {
                        input: i64::MAX - 1,
                        ..Default::default()
                    },
                ),
                (
                    "b".to_owned(),
                    TokenTally {
                        input: 10,
                        ..Default::default()
                    },
                ),
                (
                    "bad".to_owned(),
                    TokenTally {
                        input: 20,
                        context_bands: BTreeMap::from([(
                            128_000,
                            TokenTally {
                                input: 30,
                                ..Default::default()
                            },
                        )]),
                        ..Default::default()
                    },
                ),
            ]),
        )]);
        let ledger = UsageLedgerReader::price(
            &buckets,
            &PriceTable::new(),
            calendar,
            None,
            &SlotTimings::new(),
        );
        assert!(ledger.has_partial_counts);
        assert_eq!(ledger.all_time().0, i64::MAX - 1);
        assert_eq!(ledger.days[0].tokens, i64::MAX - 1);
        assert_eq!(ledger.slots[0].tokens, i64::MAX - 1);
        assert_eq!(ledger.days[0].models.len(), 1);
        assert_eq!(ledger.slots[0].models.len(), 1);

        // Slots straddling a boundary count the fraction inside.
        let mut first = LedgerSlot::new(base, 100, 10.0);
        first.tokens = 100;
        let second = LedgerSlot::new(base + TimeDelta::seconds(900), 50, 5.0);
        let ledger = UsageLedger {
            days: vec![],
            earliest: None,
            unpriced_models: vec![],
            model_names: BTreeMap::new(),
            slots: vec![first, second],
            ..UsageLedger::empty()
        };
        assert_eq!(ledger.spend(base + TimeDelta::seconds(450)), (50, 5.0));
        assert!(
            (ledger.cost(
                base + TimeDelta::seconds(450),
                base + TimeDelta::seconds(1800)
            ) - 10.0)
                .abs()
                < 1e-9
        );
        assert!(
            (ledger.tokens(
                base + TimeDelta::seconds(450),
                base + TimeDelta::seconds(1800)
            ) - 100.0)
                .abs()
                < 1e-9
        );
        assert_eq!(ledger.today(base, calendar), None);
        let today_ledger = UsageLedger {
            days: vec![LedgerDay::new(
                calendar.start_of_day(base),
                1,
                0.0,
                0,
                BTreeMap::new(),
            )],
            earliest: Some(calendar.start_of_day(base)),
            ..UsageLedger::empty()
        };
        assert_eq!(
            today_ledger.today(base, calendar).map(|day| day.tokens),
            Some(1)
        );
    }

    #[test]
    fn compressed_line_ceiling_and_large_decoded_stream() {
        let now = instant("2026-03-04T12:00:00Z");
        let name = "rollout-2026-03-04T10-00-00-019f9a10-5c2e-7d41-b0aa-3e6f1c2d8e47.jsonl";
        // 520 lines with 128 KiB of spaces between the readings: ~65 MiB
        // decoded, above the old 64 MiB whole-stream ceiling.
        let rollout = [
            r#"{"timestamp":"2026-01-02T09:00:00Z","type":"session_meta","payload":{"id":"x"}}"#
                .to_owned(),
            ARCHIVE_CODEX_MODEL.to_owned(),
            archive_codex_count("09:00:00", 1000, 100, (1000, 100)),
            archive_codex_count("09:05:00", 2000, 200, (1000, 100)),
        ];
        let padding = " ".repeat(128 * 1024 - 1);
        let mut payload = rollout.first().unwrap().clone();
        payload.push('\n');
        for _ in 0..520 {
            payload.push_str(&padding);
            payload.push('\n');
        }
        for line in rollout.iter().skip(1) {
            payload.push_str(line);
            payload.push('\n');
        }
        let files = TestFiles::default();
        let storage = TestStorage::default();
        files.write(
            &format!("/root/.codex/archived_sessions/{name}.zst"),
            &zstd(payload.as_bytes()),
            now,
        );
        let mut reader = UsageLedgerReader::new("/root");
        let ledger = reader.ledger(
            ProviderId::Codex,
            true,
            &archive_prices(),
            &files,
            &storage,
            now,
        );
        assert_eq!(ledger.all_time().0, 2200);
        assert!(reader.notes(ProviderId::Codex).is_empty());

        // A single line past the 64 MiB line ceiling stops the archive.
        let endless = format!(
            "{}\n{}",
            rollout.first().unwrap(),
            "x".repeat(MAX_COMPRESSED_LINE + 1024)
        );
        let files = TestFiles::default();
        let storage = TestStorage::default();
        files.write(
            &format!("/root/.codex/archived_sessions/{name}.zst"),
            &zstd(endless.as_bytes()),
            now,
        );
        let mut reader = UsageLedgerReader::new("/root");
        let ledger = reader.ledger(
            ProviderId::Codex,
            true,
            &archive_prices(),
            &files,
            &storage,
            now,
        );
        assert_eq!(ledger.all_time().0, 0);
        let notes = reader.notes(ProviderId::Codex);
        assert_eq!(notes.len(), 1);
        assert!(notes[0].contains("ceiling"));
    }

    #[test]
    fn slot_dates_dst_matrix() {
        // SlotDatesTests.matchesTheFormatter / midnights in zones with DST,
        // including half-hour and midnight changes.
        let zones = [
            "America/New_York",
            "Europe/Berlin",
            "Australia/Lord_Howe",
            "America/Santiago",
            "America/Havana",
            "Asia/Shanghai",
        ];
        for name in zones {
            let zone: Tz = name.parse().unwrap();
            let clock =
                pulse_platform::replay::FixedClock::in_zone(instant("2025-01-01T00:00:00Z"), zone);
            let calendar = LedgerCalendar::from_clock(&clock);
            let mut at = instant("2024-12-31T00:00:00Z");
            let end = at + TimeDelta::seconds(2 * 366 * 86_400);
            while at < end {
                let key = calendar.slot_key(at);
                let fields = SlotDates::fields(&key).unwrap();
                let local = NaiveDate::from_ymd_opt(fields.year, fields.month, fields.day)
                    .unwrap()
                    .and_time(NaiveTime::from_hms_opt(fields.hour, fields.minute, 0).unwrap());
                let expected = zone
                    .from_local_datetime(&local)
                    .latest()
                    .map(|value| value.to_utc());
                assert_eq!(calendar.slot_date(&key), expected, "{name} {key}");
                assert_eq!(SlotDates::date(&key, calendar), expected, "{name} {key}");
                at += TimeDelta::seconds(900);
            }
            let mut day = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
            for _ in 0..730 {
                let key = format!("{} 00:00", day.format("%Y-%m-%d"));
                let local = day.and_hms_opt(0, 0, 0).unwrap();
                let expected = zone
                    .from_local_datetime(&local)
                    .latest()
                    .map(|value| value.to_utc());
                assert_eq!(calendar.slot_date(&key), expected, "{name} {key}");
                day = day.succ_opt().unwrap();
            }
        }
        let new_york: Tz = "America/New_York".parse().unwrap();
        let calendar = LedgerCalendar::in_zone(new_york);
        let spring = calendar.start_of_day(instant("2026-03-08T12:00:00Z"));
        let next = calendar.add_one_day(spring).unwrap();
        assert!((seconds_between(spring, next) - 23.0 * 3600.0).abs() < 0.01);
        let fall = calendar.start_of_day(instant("2026-11-01T12:00:00Z"));
        let next = calendar.add_one_day(fall).unwrap();
        assert!((seconds_between(fall, next) - 25.0 * 3600.0).abs() < 0.01);
        let santiago: Tz = "America/Santiago".parse().unwrap();
        let calendar = LedgerCalendar::in_zone(santiago);
        let skipped_midnight = calendar.start_of_day(instant("2026-09-06T12:00:00Z"));
        assert_eq!(
            skipped_midnight
                .with_timezone(&santiago)
                .format("%Y-%m-%d %H:%M")
                .to_string(),
            "2026-09-06 01:00"
        );
    }

    #[test]
    fn title_uses_extended_grapheme_clusters() {
        // SessionTitleTests.titlesAreCutToOneLine: Swift String.count/prefix
        // count extended grapheme clusters, not Unicode scalars.
        let family = "👨‍👩‍👧‍👦";
        let seventy = family.repeat(70);
        assert_eq!(
            UsageLedgerReader::title(&seventy).as_deref(),
            Some(seventy.as_str())
        );
        let seventy_one = family.repeat(71);
        let cut = UsageLedgerReader::title(&seventy_one).unwrap();
        assert_eq!(cut.graphemes(true).count(), 70);
        assert_eq!(
            cut.graphemes(true).take(69).collect::<String>(),
            family.repeat(69)
        );
        assert!(cut.ends_with('…'));
        let combining = format!("{}x", "e\u{0301}".repeat(70));
        let cut = UsageLedgerReader::title(&combining).unwrap();
        assert_eq!(cut.graphemes(true).count(), 70);
        assert_eq!(
            cut.graphemes(true).take(69).collect::<String>(),
            "e\u{0301}".repeat(69)
        );
    }

    #[test]
    fn file_range_reads_identity_replacement_and_storage_metadata() {
        // Files::length/read_range: a plain scan does not read the whole file.
        // Files::identity: replacing a file (even with the same head/tail)
        // reparses it from the start instead of resuming as an append.
        let now = instant("2026-09-20T12:00:00Z");
        let files = TestFiles::default();
        let storage = TestStorage::default();
        let log = "/root/.claude/projects/p/big.jsonl";
        let row = |id: &str, input: i64| {
            format!(
                r#"{{"type":"assistant","timestamp":"2026-09-20T10:00:00Z","message":{{"id":"{id}","model":"m","usage":{{"input_tokens":{input}}}}}}}"#
            )
        };
        let padding = " ".repeat(999);
        let mut old_lines = vec![row("m1", 100)];
        old_lines.extend((0..300).map(|_| padding.clone()));
        let old = format!("{}\n", old_lines.join("\n"));
        assert!(old.len() > 256 * 1024);
        files.write_text(log, &old, now);
        let mut reader = UsageLedgerReader::new("/root");
        let first = reader.ledger(
            ProviderId::ClaudeCode,
            false,
            &PriceTable::new(),
            &files,
            &storage,
            now,
        );
        assert_eq!(first.all_time().0, 100);
        assert_eq!(files.full_reads(), 0);
        assert!(files.range_reads() > 0);
        assert!(files.length_reads() > 0);

        let mut new_lines = vec![row("m1", 100)];
        for index in 0..300 {
            if index == 100 {
                let middle = row("middle", 250);
                new_lines.push(format!("{middle}{}", " ".repeat(999 - middle.len())));
            } else {
                new_lines.push(padding.clone());
            }
        }
        let replaced_prefix = format!("{}\n", new_lines.join("\n"));
        assert_eq!(replaced_prefix.len(), old.len());
        let replaced = format!("{replaced_prefix}{}\n", row("last", 300));
        files.write_text(log, &replaced, now + TimeDelta::seconds(1));
        let second = reader.ledger(
            ProviderId::ClaudeCode,
            true,
            &PriceTable::new(),
            &files,
            &storage,
            now + TimeDelta::seconds(1),
        );
        assert_eq!(second.all_time().0, 650);
        assert_eq!(files.full_reads(), 0);

        // Storage::metadata: metadata is the stamp when available, even if
        // bytes are rewritten; a changed metadata stamp differs.
        let storage = TestStorage::default();
        storage.set("ledger", b"abcd");
        let content = content_stamp(&storage, "ledger").unwrap();
        assert!(matches!(content, ContentStamp::Content { .. }));
        storage.set_metadata("ledger", 4, now);
        let first_meta = content_stamp(&storage, "ledger").unwrap();
        assert_eq!(
            first_meta,
            ContentStamp::Metadata {
                size: 4,
                modified: now
            }
        );
        storage.set("ledger", b"wxyz");
        assert_eq!(content_stamp(&storage, "ledger"), Some(first_meta.clone()));
        storage.set_metadata("ledger", 4, now + TimeDelta::seconds(1));
        assert_ne!(content_stamp(&storage, "ledger"), Some(first_meta));
    }
}

#[cfg(test)]
mod moved_folder_tests {
    use super::*;

    #[test]
    fn transcripts_follow_a_tool_that_was_moved() {
        let home = Path::new("/users/张 伟");
        let none = HashMap::new();
        assert_eq!(
            load_calendar_cache_roots(ProviderId::ClaudeCode, home, &none),
            [home.join(".claude/projects")]
        );
        let moved = HashMap::from([(ProviderId::Codex, PathBuf::from("/d/codex"))]);
        assert_eq!(
            load_calendar_cache_roots(ProviderId::Codex, home, &moved),
            [
                PathBuf::from("/d/codex/sessions"),
                PathBuf::from("/d/codex/archived_sessions")
            ]
        );
    }
}
