//! What a rate-limit window is worth, estimated from reported percentage and
//! the local ledger's spending over the same stretch.
use crate::{Instant, ProviderId, ProviderUsage, TokenTally, UsageWindow};
use chrono::TimeDelta;
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub struct BudgetEstimate {
    pub full: f64,
    pub remaining: f64,
    pub spent: f64,
}

/// Which models a scoped limit draws on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelFilter {
    pub prefixes: Vec<String>,
    pub excluded_prefixes: Vec<String>,
    pub excluded_words: Vec<String>,
    pub word: Option<String>,
}

impl ModelFilter {
    pub fn accepts(&self, model: &str) -> bool {
        let id = model.to_lowercase();
        if !self.prefixes.is_empty() && !self.prefixes.iter().any(|p| id.starts_with(p)) {
            return false;
        }
        if self.excluded_prefixes.iter().any(|p| id.starts_with(p)) {
            return false;
        }
        if self.excluded_words.iter().any(|w| id.contains(w)) {
            return false;
        }
        if let Some(word) = &self.word {
            if !id.contains(word) {
                return false;
            }
        }
        true
    }
}

/// One quarter-hour of ledger work, mirroring `UsageLedger.Slot` for the
/// fields the estimate reads.
#[derive(Clone, Debug, PartialEq)]
pub struct BudgetSlot {
    pub start: Instant,
    pub tokens: i64,
    pub cost: f64,
    pub unpriced_tokens: i64,
    pub models: BTreeMap<String, TokenTally>,
    pub model_costs: BTreeMap<String, f64>,
}

impl BudgetSlot {
    pub fn new(start: Instant, tokens: i64, cost: f64) -> Self {
        Self {
            start,
            tokens,
            cost,
            unpriced_tokens: 0,
            models: BTreeMap::new(),
            model_costs: BTreeMap::new(),
        }
    }
}

/// The ledger view the estimate needs. A full `UsageLedger` can implement it
/// without copying slots.
pub trait BudgetLedger {
    fn slots(&self) -> &[BudgetSlot];

    fn cost_between(&self, start: Instant, end: Instant) -> f64 {
        let quarter = 15. * 60.;
        self.slots()
            .iter()
            .filter_map(|slot| {
                let overlap = seconds(
                    (slot.start + TimeDelta::seconds(900)).min(end) - slot.start.max(start),
                );
                (overlap > 0.).then(|| slot.cost * (overlap / quarter).min(1.))
            })
            .sum()
    }

    fn cost_for_models(
        &self,
        start: Instant,
        end: Instant,
        includes: &dyn Fn(&str) -> bool,
    ) -> Option<f64> {
        let quarter = 15. * 60.;
        let mut total = 0.;
        for slot in self.slots() {
            let overlap =
                seconds((slot.start + TimeDelta::seconds(900)).min(end) - slot.start.max(start));
            if overlap <= 0. {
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
                .map(|(_, cost)| *cost)
                .sum();
            total += money * (overlap / quarter).min(1.);
        }
        Some(total)
    }
}

impl BudgetLedger for [BudgetSlot] {
    fn slots(&self) -> &[BudgetSlot] {
        self
    }
}

impl BudgetLedger for Vec<BudgetSlot> {
    fn slots(&self) -> &[BudgetSlot] {
        self
    }
}

fn seconds(d: TimeDelta) -> f64 {
    d.num_milliseconds() as f64 / 1000.
}

pub struct BudgetEstimator;

impl BudgetEstimator {
    pub const MINIMUM_USED: f64 = 0.05;
    pub const MINIMUM_SPEND: f64 = 0.20;

    pub fn model_filter(
        window: &UsageWindow,
        provider: ProviderId,
        siblings: &[UsageWindow],
    ) -> Option<ModelFilter> {
        if provider != ProviderId::Antigravity || window.scope.is_none() {
            return None;
        }
        let id = window.id.to_lowercase();
        if id.contains("argon") {
            return Some(ModelFilter {
                word: Some("argon".into()),
                ..ModelFilter::default()
            });
        }
        if id.starts_with("gemini") {
            let separate_argon = siblings
                .iter()
                .any(|s| s.id.to_lowercase().contains("argon"));
            return Some(ModelFilter {
                prefixes: vec!["gemini".into()],
                excluded_words: if separate_argon {
                    vec!["argon".into()]
                } else {
                    vec![]
                },
                ..ModelFilter::default()
            });
        }
        if id.starts_with("3p") {
            return Some(ModelFilter {
                excluded_prefixes: vec!["gemini".into()],
                ..ModelFilter::default()
            });
        }
        None
    }

    pub fn model_filters(usage: &ProviderUsage) -> BTreeMap<String, ModelFilter> {
        let mut filters = BTreeMap::new();
        for window in &usage.windows {
            if let Some(filter) = Self::model_filter(window, usage.provider(), &usage.windows) {
                filters.insert(window.id.clone(), filter);
            }
        }
        filters
    }

    pub fn estimate(
        for_window: &UsageWindow,
        ledger: &dyn BudgetLedger,
        observed_at: Option<Instant>,
        models: Option<&ModelFilter>,
        now: Instant,
    ) -> Option<BudgetEstimate> {
        let window = for_window;
        if window.window_seconds <= 0
            || !window.reports_length
            || window.scope.is_some() && models.is_none()
            || window.used_fraction < Self::MINIMUM_USED
        {
            return None;
        }
        let resets = window.resets_at?;
        let opened = resets - TimeDelta::seconds(window.window_seconds);
        let read = observed_at.map_or(now, |at| at.min(now));
        if !(opened < read && read < resets) {
            return None;
        }
        let first_logged = ledger.slots().first()?.start;
        if first_logged > opened {
            return None;
        }
        let counted = match models {
            Some(filter) => ledger.cost_for_models(opened, read, &|m| filter.accepts(m)),
            None => Some(ledger.cost_between(opened, read)),
        }?;
        if counted < Self::MINIMUM_SPEND {
            return None;
        }
        let full = counted / window.used_fraction;
        let remaining = if full - counted > 0. {
            full - counted
        } else {
            0.
        };
        Some(BudgetEstimate {
            full,
            remaining,
            spent: counted,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::cloned_ref_to_slice_refs)]
    use super::*;
    use crate::{AccountKey, Kind, UsageWindow};
    use chrono::TimeDelta;

    // BudgetEstimateTests and ScopedBudgetEstimateTests, original values.
    fn at(seconds: i64) -> Instant {
        Instant::from_timestamp(1_790_000_000 + seconds, 0).unwrap()
    }
    fn opened() -> Instant {
        Instant::from_timestamp(1_790_000_100, 0).unwrap()
    }
    const QUARTER: i64 = 15 * 60;

    fn ledger(slots: &[(i64, f64)]) -> Vec<BudgetSlot> {
        slots
            .iter()
            .map(|(offset, cost)| BudgetSlot::new(at(*offset), 1, *cost))
            .collect()
    }

    fn window(used: f64) -> UsageWindow {
        UsageWindow {
            resets_at: Some(opened() + TimeDelta::seconds(5 * 3600)),
            ..UsageWindow::new("test.five", Kind::FiveHour, used, 5 * 3600, None)
        }
    }

    // BudgetEstimateTests.openingQuarterCounts
    #[test]
    fn opening_quarter_counts() {
        let l = ledger(&[(0, 9.), (QUARTER, 1.)]);
        let e = BudgetEstimator::estimate(
            &window(0.1),
            &l,
            Some(opened() + TimeDelta::seconds(3600)),
            None,
            opened() + TimeDelta::seconds(3600),
        )
        .unwrap();
        assert!((e.spent - 9.).abs() < 1e-9);
        assert!((e.full - 90.).abs() < 1e-9);
    }

    // BudgetEstimateTests.spendStopsAtTheReading
    #[test]
    fn spend_stops_at_the_reading() {
        let l = ledger(&[(0, 0.), (QUARTER, 5.), (4 * QUARTER, 50.)]);
        let read = opened() + TimeDelta::seconds(2 * QUARTER);
        let e = BudgetEstimator::estimate(
            &window(0.1),
            &l,
            Some(read),
            None,
            read + TimeDelta::seconds(3600),
        )
        .unwrap();
        assert!((e.spent - 5.).abs() < 1e-9);
    }

    // BudgetEstimateTests.withheld
    #[test]
    fn withheld() {
        let l = ledger(&[(0, 1.), (QUARTER, 5.)]);
        let later = opened() + TimeDelta::seconds(3600);
        assert!(BudgetEstimator::estimate(&window(0.04), &l, Some(later), None, later).is_none());
        assert!(BudgetEstimator::estimate(&window(0.05), &l, Some(later), None, later).is_some());
        assert!(
            BudgetEstimator::estimate(
                &window(0.1),
                &l,
                Some(opened() - TimeDelta::seconds(60)),
                None,
                later
            )
            .is_none()
        );
    }

    // BudgetEstimateTests.unstatedLength
    #[test]
    fn unstated_length() {
        let l = ledger(&[(0, 1.), (QUARTER, 5.)]);
        let later = opened() + TimeDelta::seconds(3600);
        let mut w = window(0.5);
        assert!(BudgetEstimator::estimate(&w, &l, Some(later), None, later).is_some());
        w.reports_length = false;
        assert!(BudgetEstimator::estimate(&w, &l, Some(later), None, later).is_none());
    }

    fn slot(offset: i64, costs: &[(&str, f64)], detail: bool) -> BudgetSlot {
        let start = at(offset * QUARTER);
        let mut slot = BudgetSlot::new(start, 100, costs.iter().map(|(_, c)| *c).sum());
        if detail {
            for (m, c) in costs {
                slot.models.insert(
                    (*m).into(),
                    TokenTally {
                        input: 100,
                        ..TokenTally::default()
                    },
                );
                slot.model_costs.insert((*m).into(), *c);
            }
        }
        slot
    }

    fn scoped_window(id: &str, scope: Option<&str>, used: f64) -> UsageWindow {
        UsageWindow {
            scope: scope.map(str::to_owned),
            resets_at: Some(at(5 * 3600)),
            ..UsageWindow::new(id, Kind::FiveHour, used, 5 * 3600, None)
        }
    }

    // ScopedBudgetEstimateTests.groupsOwnMoney
    #[test]
    fn groups_own_money() {
        let l = vec![
            slot(
                0,
                &[("gemini-4-hydrogen", 2.), ("claude-sonnet-5", 8.)],
                true,
            ),
            slot(1, &[("gemini-4-neon", 1.), ("gpt-5.6-sol", 3.)], true),
        ];
        let gemini = scoped_window("gemini-5h", Some("Gemini"), 0.3);
        let third = scoped_window("3p-5h", Some("Claude and GPT"), 0.5);
        let usage = ProviderUsage {
            windows: vec![gemini.clone(), third.clone()],
            ..ProviderUsage::new(
                AccountKey::primary(ProviderId::Antigravity),
                crate::State::Live,
                Some(at(4 * QUARTER)),
            )
        };
        let filters = BudgetEstimator::model_filters(&usage);
        let read = at(4 * QUARTER);
        let g = BudgetEstimator::estimate(&gemini, &l, Some(read), filters.get("gemini-5h"), read)
            .unwrap();
        assert!((g.spent - 3.).abs() < 1e-9);
        assert!((g.full - 10.).abs() < 1e-9);
        let t =
            BudgetEstimator::estimate(&third, &l, Some(read), filters.get("3p-5h"), read).unwrap();
        assert!((t.spent - 11.).abs() < 1e-9);
    }

    // ScopedBudgetEstimateTests.withheld
    #[test]
    fn scoped_withheld() {
        let gemini = scoped_window("gemini-5h", Some("Gemini"), 0.3);
        let l = vec![slot(0, &[("gemini-4-hydrogen", 5.)], true)];
        let read = at(4 * QUARTER);
        assert!(BudgetEstimator::estimate(&gemini, &l, Some(read), None, read).is_none());
        let filter = BudgetEstimator::model_filter(
            &gemini,
            ProviderId::Antigravity,
            std::slice::from_ref(&gemini),
        )
        .unwrap();
        let old = vec![slot(0, &[("gemini-4-hydrogen", 5.)], false)];
        assert!(
            BudgetEstimator::estimate(&gemini, &old, Some(read), Some(&filter), read).is_none()
        );
        assert!(
            BudgetEstimator::model_filter(
                &gemini,
                ProviderId::ClaudeCode,
                std::slice::from_ref(&gemini)
            )
            .is_none()
        );
    }

    // ScopedBudgetEstimateTests.argon
    #[test]
    fn argon() {
        let gemini = scoped_window("gemini-weekly", Some("Gemini"), 0.3);
        let argon = scoped_window("gemini-argon-wtu-weekly", Some("Gemini 4 Argon"), 0.3);
        let apart = BudgetEstimator::model_filter(
            &gemini,
            ProviderId::Antigravity,
            &[gemini.clone(), argon.clone()],
        )
        .unwrap();
        assert!(apart.accepts("gemini-4-hydrogen"));
        assert!(!apart.accepts("gemini-4-argon-trial"));
        let argon_filter = BudgetEstimator::model_filter(
            &argon,
            ProviderId::Antigravity,
            &[gemini.clone(), argon.clone()],
        )
        .unwrap();
        assert!(argon_filter.accepts("gemini-4-argon-trial"));
        let folded =
            BudgetEstimator::model_filter(&gemini, ProviderId::Antigravity, &[gemini.clone()])
                .unwrap();
        assert!(folded.accepts("gemini-4-argon-trial"));
        let third = scoped_window("3p-weekly", Some("Claude and GPT"), 0.3);
        let third_filter =
            BudgetEstimator::model_filter(&third, ProviderId::Antigravity, &[]).unwrap();
        assert!(third_filter.accepts("claude-opus-5"));
        assert!(!third_filter.accepts("Gemini-4-Neon"));
    }
}
