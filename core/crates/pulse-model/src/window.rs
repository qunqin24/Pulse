use super::{Instant, date, optional_date};
use chrono::{NaiveDate, TimeDelta};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "case")]
pub enum Kind {
    FiveHour,
    Weekly,
    Spend,
    Balance,
    Daily,
    Messages,
    Monthly,
    TopUp,
    Credits,
    SharedCredits,
    PlanCredits,
    DedicatedCredits,
    RewardCredits,
    Other { seconds: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Estimate {
    PlanPrice,
    SinceTopUp,
    YourBudget,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct BalanceDenominator {
    pub amount: f64,
    pub currency: String,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Amounts {
    pub used: f64,
    pub remaining: Option<f64>,
    pub limit: f64,
    pub currency: Option<String>,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Expiry {
    pub amount: f64,
    #[serde(serialize_with = "date")]
    pub at: Instant,
    pub covers_remainder: Option<bool>,
    pub lots: Option<usize>,
    pub total_amount: Option<f64>,
}
impl Expiry {
    pub fn soonest(
        parts: &[(f64, Instant)],
        now: Instant,
        day: impl Fn(Instant) -> NaiveDate,
    ) -> Option<Self> {
        let ahead = parts.iter().copied().filter(|(a, t)| *a > 0. && *t > now);
        let at = ahead.clone().map(|(_, t)| t).min()?;
        let mut days = BTreeSet::new();
        let mut amount = 0.;
        let mut total = 0.;
        for (a, t) in ahead {
            days.insert(day(t));
            if day(t) == day(at) {
                amount += a
            }
            total += a;
        }
        let multiple = days.len() > 1;
        Some(Self {
            amount,
            at,
            covers_remainder: None,
            lots: multiple.then_some(days.len()),
            total_amount: multiple.then_some(total),
        })
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum WindowClockDirection {
    #[default]
    Elapsed,
    Remaining,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageWindow {
    pub id: String,
    #[serde(rename = "cycleID")]
    pub cycle_id: Option<String>,
    pub kind: Kind,
    pub scope: Option<String>,
    pub used_fraction: f64,
    pub window_seconds: i64,
    #[serde(serialize_with = "optional_date")]
    pub resets_at: Option<Instant>,
    pub reports_length: bool,
    pub balance_denominator: Option<BalanceDenominator>,
    pub estimate: Option<Estimate>,
    pub next_expiry: Option<Expiry>,
    pub amounts: Option<Amounts>,
    pub label: Option<String>,
    pub is_exhausted: bool,
    pub reports_exhaustion: bool,
}
impl UsageWindow {
    pub const LONGEST_LENGTH: i64 = 10 * 366 * 86400;
    pub fn length(count: i64, unit: i64) -> Option<i64> {
        let s = count.checked_mul(unit)?;
        (count > 0 && unit > 0 && s <= Self::LONGEST_LENGTH).then_some(s)
    }
    pub fn new(
        id: impl Into<String>,
        kind: Kind,
        used_fraction: f64,
        window_seconds: i64,
        resets_at: Option<Instant>,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            used_fraction,
            window_seconds,
            resets_at,
            scope: None,
            cycle_id: None,
            reports_length: true,
            balance_denominator: None,
            estimate: None,
            next_expiry: None,
            amounts: None,
            label: None,
            is_exhausted: false,
            reports_exhaustion: false,
        }
    }
    pub fn has_turned_over(&self, fraction: f64, previous: Option<Instant>) -> bool {
        let moved = self
            .resets_at
            .zip(previous)
            .is_some_and(|(a, b)| a - b > TimeDelta::seconds(60));
        match self.kind {
            Kind::Balance | Kind::TopUp => false,
            Kind::Credits
            | Kind::SharedCredits
            | Kind::PlanCredits
            | Kind::DedicatedCredits
            | Kind::RewardCredits => moved,
            _ => moved || fraction - self.used_fraction >= 0.4,
        }
    }
    pub fn is_estimated(&self) -> bool {
        self.estimate.is_some()
    }
    pub fn full_means_spent(&self) -> bool {
        !self.reports_exhaustion && !matches!(self.kind, Kind::Balance | Kind::TopUp)
    }
    pub fn is_spent(&self) -> bool {
        self.is_exhausted || (self.full_means_spent() && self.used_fraction >= 1.)
    }
    pub fn elapsed_fraction(&self, now: Instant) -> Option<f64> {
        if !self.reports_length || self.window_seconds <= 0 {
            return None;
        }
        Some(
            (1. - (self.resets_at? - now).as_seconds_f64() / self.window_seconds as f64)
                .clamp(0., 1.),
        )
    }
    pub fn window_clock_fraction(
        &self,
        direction: WindowClockDirection,
        now: Instant,
    ) -> Option<f64> {
        let elapsed = self.elapsed_fraction(now)?;
        Some(if direction == WindowClockDirection::Remaining {
            1. - elapsed
        } else {
            elapsed
        })
    }
    pub fn remaining_fraction(&self) -> f64 {
        (1. - self.used_fraction).clamp(0., 1.)
    }
    pub fn percent_value(&self, remaining: bool) -> u8 {
        figure(if remaining {
            self.remaining_fraction()
        } else {
            self.used_fraction
        })
    }
    pub fn percent_for(used: f64, remaining: bool) -> u8 {
        if !used.is_finite() {
            return 0;
        }
        figure(if remaining { 1. - used } else { used })
    }
}
fn figure(fraction: f64) -> u8 {
    if !fraction.is_finite() || fraction <= 0. {
        0
    } else if fraction >= 1. {
        100
    } else {
        (fraction * 100.).round().clamp(1., 99.) as u8
    }
}
