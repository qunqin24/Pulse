use crate::{Instant, ModelPrice};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUsageRecord {
    #[serde(serialize_with = "millis")]
    pub timestamp: Instant,
    pub model: String,
    pub tally: TokenTally,
    #[serde(rename = "sessionID")]
    pub session_id: Option<String>,
    pub session_name: Option<String>,
    pub title: Option<String>,
    pub project: Option<String>,
    #[serde(rename = "deduplicationID")]
    pub deduplication_id: Option<String>,
    pub provider: Option<String>,
    pub unclassified_tokens: i64,
    pub is_aggregate: bool,
    pub is_partial: bool,
}
fn millis<S: serde::Serializer>(at: &Instant, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenCost {
    pub input: f64,
    pub cache_write: f64,
    pub cache_read: f64,
    pub output: f64,
}
impl TokenCost {
    pub fn total(self) -> f64 {
        self.input + self.cache_write + self.cache_read + self.output
    }
}
impl std::ops::Add for TokenCost {
    type Output = Self;
    fn add(self, r: Self) -> Self {
        Self {
            input: self.input + r.input,
            cache_write: self.cache_write + r.cache_write,
            cache_read: self.cache_read + r.cache_read,
            output: self.output + r.output,
        }
    }
}
fn zero(n: &i64) -> bool {
    *n == 0
}
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TokenTally {
    #[serde(skip_serializing_if = "zero")]
    pub input: i64,
    #[serde(skip_serializing_if = "zero")]
    pub cache_write: i64,
    #[serde(skip_serializing_if = "zero")]
    pub cache_read: i64,
    #[serde(skip_serializing_if = "zero")]
    pub output: i64,
    #[serde(skip_serializing_if = "zero")]
    pub cache_write1h: i64,
    #[serde(skip_serializing_if = "zero")]
    pub replies_without_cache_fields: i64,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub context_bands: BTreeMap<i64, TokenTally>,
}
impl TokenTally {
    pub fn request(mut self, context: i64) -> Self {
        if let Some(band) = [272000, 256000, 200000, 128000]
            .into_iter()
            .find(|b| context > *b)
        {
            self.context_bands.clear();
            self.context_bands.insert(band, self.clone());
        }
        self
    }
    pub fn checked_sum(values: &[i64]) -> Option<i64> {
        values
            .iter()
            .try_fold(0i64, |a, &b| if b < 0 { None } else { a.checked_add(b) })
    }
    pub fn checked_total(&self) -> Option<i64> {
        Self::checked_sum(&[self.input, self.cache_write, self.cache_read, self.output])
    }
    pub fn total(&self) -> i64 {
        self.checked_total().unwrap_or(i64::MAX)
    }
    pub fn fresh(&self) -> i64 {
        self.input.saturating_add(self.cache_write)
    }
    pub fn reports_no_cache(&self) -> bool {
        self.replies_without_cache_fields > 0 && self.cache_read == 0 && self.cache_write == 0
    }
    pub fn accounts_for(&self, tokens: i64, unclassified: i64) -> bool {
        self.checked_total()
            .and_then(|n| Self::checked_sum(&[n, unclassified]))
            == Some(tokens)
    }
    pub fn checked_add(&self, r: &Self) -> Option<Self> {
        let sum = |a, b| Self::checked_sum(&[a, b]);
        let mut result = Self {
            input: sum(self.input, r.input)?,
            cache_write: sum(self.cache_write, r.cache_write)?,
            cache_read: sum(self.cache_read, r.cache_read)?,
            output: sum(self.output, r.output)?,
            cache_write1h: sum(self.cache_write1h, r.cache_write1h)?,
            replies_without_cache_fields: sum(
                self.replies_without_cache_fields,
                r.replies_without_cache_fields,
            )?,
            context_bands: self.context_bands.clone(),
        };
        for (band, t) in &r.context_bands {
            let merged = match result.context_bands.get(band) {
                Some(old) => old.checked_add(t)?,
                None => t.clone(),
            };
            result.context_bands.insert(*band, merged);
        }
        result.checked_total()?;
        Some(result)
    }
    pub fn has_valid_subsets(&self) -> bool {
        if self.cache_write1h < 0
            || self.cache_write1h > self.cache_write
            || self.replies_without_cache_fields < 0
        {
            return false;
        }
        if self.context_bands.is_empty() {
            return true;
        }
        let mut s = Self::default();
        for t in self.context_bands.values() {
            if !t.context_bands.is_empty() || t.cache_write1h > t.cache_write {
                return false;
            }
            let Some(next) = s.checked_add(t) else {
                return false;
            };
            s = next;
        }
        s.input <= self.input
            && s.cache_read <= self.cache_read
            && s.cache_write <= self.cache_write
            && s.output <= self.output
            && s.cache_write1h <= self.cache_write1h
            && s.replies_without_cache_fields <= self.replies_without_cache_fields
    }
    fn flat(&self, p: &ModelPrice) -> TokenCost {
        let hour = self.cache_write1h.max(0).min(self.cache_write);
        TokenCost {
            input: self.input as f64 * p.input / 1e6,
            output: self.output as f64 * p.output / 1e6,
            cache_read: self.cache_read as f64 * p.cache_read.unwrap_or(p.input) / 1e6,
            cache_write: ((self.cache_write - hour) as f64 * p.cache_write.unwrap_or(p.input)
                + hour as f64 * p.input * 2.)
                / 1e6,
        }
    }
    pub fn cost_breakdown(&self, p: &ModelPrice) -> TokenCost {
        let mut rest = self.clone();
        let mut cost = TokenCost::default();
        for (&band, t) in &self.context_bands {
            let Some(tier) = p.tier(band) else {
                continue;
            };
            let sub = |a: i64, b| a.saturating_sub(b).max(0);
            rest.input = sub(rest.input, t.input);
            rest.output = sub(rest.output, t.output);
            rest.cache_read = sub(rest.cache_read, t.cache_read);
            rest.cache_write = sub(rest.cache_write, t.cache_write);
            rest.cache_write1h = sub(rest.cache_write1h, t.cache_write1h);
            cost = cost + t.flat(&tier.price());
        }
        cost + rest.flat(p)
    }
    pub fn cost(&self, p: &ModelPrice) -> f64 {
        self.cost_breakdown(p).total()
    }
}
impl std::ops::Add for TokenTally {
    type Output = Self;
    fn add(self, r: Self) -> Self {
        self.checked_add(&r).unwrap_or(self)
    }
}
