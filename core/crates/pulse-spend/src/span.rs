//! The spans of the Token spend page: Swift's `SpendSpan`.
use crate::Bounds;
use chrono::{Datelike, Months, NaiveDate, TimeDelta};
use pulse_engine::{Instant, usage_ledger::LedgerCalendar};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpendSpan {
    Today,
    #[default]
    Week,
    Month,
    Quarter,
    ThisMonth,
    LastMonth,
    ThisYear,
    All,
    Custom,
}

/// The first and the last day of a range the user chose, both counted.
pub type Days = (NaiveDate, NaiveDate);

impl SpendSpan {
    pub const ALL: [Self; 9] = [
        Self::Today,
        Self::Week,
        Self::Month,
        Self::Quarter,
        Self::ThisMonth,
        Self::LastMonth,
        Self::ThisYear,
        Self::All,
        Self::Custom,
    ];

    /// Swift's raw value, which is what the settings keep.
    pub const fn id(self) -> &'static str {
        match self {
            Self::Today => "today",
            Self::Week => "week",
            Self::Month => "month",
            Self::Quarter => "quarter",
            Self::ThisMonth => "thisMonth",
            Self::LastMonth => "lastMonth",
            Self::ThisYear => "thisYear",
            Self::All => "all",
            Self::Custom => "custom",
        }
    }

    pub fn with_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|span| span.id() == id)
    }

    /// Set for the spans that end today and are so many days long.
    pub const fn rolling_days(self) -> Option<i64> {
        match self {
            Self::Today => Some(1),
            Self::Week => Some(7),
            Self::Month => Some(30),
            Self::Quarter => Some(90),
            _ => None,
        }
    }

    pub fn bounds(self, custom: Days, now: Instant, calendar: LedgerCalendar) -> Bounds {
        if let Some(days) = self.rolling_days() {
            return Bounds::last(days, now, calendar);
        }
        let today = calendar.local(now).date();
        let month = today.with_day(1).unwrap_or(today);
        let from = |date: NaiveDate| calendar.day(date);
        match self {
            Self::ThisMonth => Bounds {
                from: from(month),
                until: None,
            },
            // A month that is over, so it stops before this one.
            Self::LastMonth => Bounds {
                from: month.checked_sub_months(Months::new(1)).and_then(from),
                until: from(month),
            },
            Self::ThisYear => Bounds {
                from: month.with_month(1).and_then(from),
                until: None,
            },
            Self::Custom => Bounds {
                from: from(custom.0),
                until: from(custom.1 + TimeDelta::days(1)),
            },
            _ => Bounds::ALL,
        }
    }

    /// Drawn by the hour rather than by the day.
    pub fn is_one_day(self, custom: Days) -> bool {
        self == Self::Today || (self == Self::Custom && custom.0 == custom.1)
    }
}

/// The days a chosen range starts out with: the last seven.
pub fn usual_days(today: NaiveDate) -> Days {
    (today - TimeDelta::days(6), today)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Ledgers, ModelSpendSummary, SpendAgent, SpendSummary};
    use pulse_engine::usage_ledger::{LedgerDay, UsageLedger};
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::Arc,
    };

    fn date(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn day(text: &str) -> Instant {
        LedgerCalendar::utc().day(date(text)).unwrap()
    }

    fn bounds(span: SpendSpan, custom: (&str, &str), now: Instant) -> Bounds {
        span.bounds((date(custom.0), date(custom.1)), now, LedgerCalendar::utc())
    }

    const NONE: (&str, &str) = ("2026-01-01", "2026-01-01");

    #[test]
    fn rolling_spans_end_today_and_periods_start_at_their_own_first_day() {
        let now = day("2026-03-15") + TimeDelta::hours(13);
        for (span, from, until) in [
            (SpendSpan::Today, Some("2026-03-15"), None),
            (SpendSpan::Week, Some("2026-03-09"), None),
            (SpendSpan::Month, Some("2026-02-14"), None),
            (SpendSpan::ThisMonth, Some("2026-03-01"), None),
            (SpendSpan::LastMonth, Some("2026-02-01"), Some("2026-03-01")),
            (SpendSpan::ThisYear, Some("2026-01-01"), None),
            (SpendSpan::All, None, None),
        ] {
            let found = bounds(span, NONE, now);
            assert_eq!(found.from, from.map(day), "{}", span.id());
            assert_eq!(found.until, until.map(day), "{}", span.id());
        }
    }

    #[test]
    fn last_month_in_january_is_december() {
        let found = bounds(SpendSpan::LastMonth, NONE, day("2026-01-10"));
        assert_eq!(found.from, Some(day("2025-12-01")));
        assert_eq!(found.until, Some(day("2026-01-01")));
    }

    #[test]
    fn a_chosen_range_counts_both_its_ends_and_one_day_is_drawn_by_the_hour() {
        let range = ("2026-02-03", "2026-02-10");
        let found = bounds(SpendSpan::Custom, range, day("2026-03-15"));
        assert_eq!(found.from, Some(day("2026-02-03")));
        assert_eq!(found.until, Some(day("2026-02-11")));
        let days = (date(range.0), date(range.1));
        assert!(!SpendSpan::Custom.is_one_day(days));
        assert!(SpendSpan::Custom.is_one_day((days.0, days.0)));
        assert!(SpendSpan::Today.is_one_day(days));
        assert!(!SpendSpan::ThisMonth.is_one_day(days));
    }

    #[test]
    fn a_summary_of_last_month_counts_nothing_after_it() {
        let ledger = UsageLedger {
            days: [("2026-01-31", 1), ("2026-02-10", 10), ("2026-03-02", 100)]
                .map(|(date, tokens)| {
                    let models = BTreeMap::from([("m".into(), tokens)]);
                    LedgerDay::new(day(date), tokens, 0., tokens, models)
                })
                .into(),
            earliest: Some(day("2026-01-31")),
            ..UsageLedger::empty()
        };
        let ledgers = Ledgers::from([(SpendAgent::Codex, Arc::new(ledger))]);
        let now = day("2026-03-15");
        let bounds = bounds(SpendSpan::LastMonth, NONE, now);
        let calendar = LedgerCalendar::utc();
        let none = BTreeSet::new();
        let summary = SpendSummary::of(&ledgers, bounds, now, calendar, &none);
        assert_eq!((summary.tokens, summary.days.len()), (10, 28));
        let model = ModelSpendSummary::of(&ledgers, "m", bounds, now, calendar, &none);
        assert_eq!((model.tokens, model.days.len()), (10, 28));
    }

    #[test]
    fn every_span_is_found_by_its_id() {
        for span in SpendSpan::ALL {
            assert_eq!(SpendSpan::with_id(span.id()), Some(span));
        }
        assert_eq!(SpendSpan::with_id("fortnight"), None);
        assert_eq!(SpendSpan::default(), SpendSpan::Week);
    }
}
