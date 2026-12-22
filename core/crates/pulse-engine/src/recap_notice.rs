//! When Pulse says a monthly recap is ready, and what period it is about.
use crate::Instant;
use chrono::{Datelike, FixedOffset};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RecapPeriod {
    Day { year: i32, month: u32, day: u32 },
    Week { year: i32, month: u32, day: u32 },
    Month { year: i32, month: u32 },
    Year(i32),
}

impl RecapPeriod {
    pub fn key(self) -> String {
        match self {
            Self::Day { year, month, day } => format!("{year:04}-{month:02}-{day:02}"),
            Self::Week { year, month, day } => format!("week-{year:04}-{month:02}-{day:02}"),
            Self::Month { year, month } => format!("{year:04}-{month:02}"),
            Self::Year(year) => format!("{year:04}"),
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        if let Some(rest) = key.strip_prefix("week-") {
            let mut parts = rest.split('-');
            let year = parts.next()?.parse().ok()?;
            let month = parts.next()?.parse().ok()?;
            let day = parts.next()?.parse().ok()?;
            if parts.next().is_some() {
                return None;
            }
            return valid_day(year, month, day).then_some(Self::Week { year, month, day });
        }
        let parts: Vec<&str> = key.split('-').collect();
        match parts.as_slice() {
            [year] => {
                let year = year.parse().ok()?;
                Some(Self::Year(year))
            }
            [year, month] => {
                let year = year.parse().ok()?;
                let month = month.parse().ok()?;
                (1..=12)
                    .contains(&month)
                    .then_some(Self::Month { year, month })
            }
            [year, month, day] => {
                let year = year.parse().ok()?;
                let month = month.parse().ok()?;
                let day = day.parse().ok()?;
                valid_day(year, month, day).then_some(Self::Day { year, month, day })
            }
            _ => None,
        }
    }

    pub fn year(self) -> i32 {
        match self {
            Self::Day { year, .. }
            | Self::Week { year, .. }
            | Self::Month { year, .. }
            | Self::Year(year) => year,
        }
    }
}

fn valid_day(year: i32, month: u32, day: u32) -> bool {
    chrono::NaiveDate::from_ymd_opt(year, month, day).is_some()
}

pub struct RecapNoticeRule;

impl RecapNoticeRule {
    pub const WINDOW_DAYS: u32 = 3;
    pub const IDENTIFIER_PREFIX: &'static str = "recap-ready-";

    /// The month a notification may be about today, or nil outside the window.
    pub fn candidate(now: Instant, offset: FixedOffset) -> Option<RecapPeriod> {
        let local = now.with_timezone(&offset);
        if local.day() > Self::WINDOW_DAYS {
            return None;
        }
        let (year, month) = (local.year(), local.month());
        let (year, month) = if month == 1 {
            (year - 1, 12)
        } else {
            (year, month - 1)
        };
        Some(RecapPeriod::Month { year, month })
    }

    /// The month to announce now, or nil for nothing to say.
    pub fn due(
        now: Instant,
        announced: Option<RecapPeriod>,
        mut tokens: impl FnMut(RecapPeriod) -> Option<i64>,
        offset: FixedOffset,
    ) -> Option<RecapPeriod> {
        let month = Self::candidate(now, offset)?;
        if announced == Some(month) {
            return None;
        }
        let counted = tokens(month)?;
        (counted > 0).then_some(month)
    }

    pub fn identifier(period: RecapPeriod) -> String {
        format!("{}{}", Self::IDENTIFIER_PREFIX, period.key())
    }

    pub fn period_from_identifier(identifier: &str) -> Option<RecapPeriod> {
        let key = identifier.strip_prefix(Self::IDENTIFIER_PREFIX)?;
        RecapPeriod::from_key(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    // RecapWindowTests: original values.
    fn at(year: i32, month: u32, day: u32, hour: u32) -> Instant {
        let offset = FixedOffset::east_opt(0).unwrap();
        offset
            .with_ymd_and_hms(year, month, day, hour, 0, 0)
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).unwrap()
    }

    fn month(year: i32, month: u32) -> RecapPeriod {
        RecapPeriod::Month { year, month }
    }

    // RecapWindowTests.announcesOnTheFirst
    #[test]
    fn announces_on_the_first() {
        let due = RecapNoticeRule::due(at(2026, 10, 1, 9), None, |_| Some(1_000), utc());
        assert_eq!(due, Some(month(2026, 9)));
    }

    // RecapWindowTests.onlyOncePerMonth
    #[test]
    fn only_once_per_month() {
        for day in 1..=3 {
            let due = RecapNoticeRule::due(
                at(2026, 10, day, 12),
                Some(month(2026, 9)),
                |_| Some(1_000),
                utc(),
            );
            assert_eq!(due, None);
        }
        let next = RecapNoticeRule::due(
            at(2026, 11, 2, 12),
            Some(month(2026, 9)),
            |_| Some(1_000),
            utc(),
        );
        assert_eq!(next, Some(month(2026, 10)));
    }

    // RecapWindowTests.onlyWithRecords
    #[test]
    fn only_with_records() {
        let now = at(2026, 10, 1, 12);
        assert_eq!(RecapNoticeRule::due(now, None, |_| Some(0), utc()), None);
        assert_eq!(RecapNoticeRule::due(now, None, |_| None, utc()), None);
    }

    // RecapWindowTests.onlyInTheWindow
    #[test]
    fn only_in_the_window() {
        let due = |month: u32, day: u32| {
            RecapNoticeRule::due(at(2026, month, day, 12), None, |_| Some(1), utc())
        };
        assert_eq!(due(10, 3), Some(month(2026, 9)));
        assert_eq!(due(10, 4), None);
        assert_eq!(due(10, 15), None);
        assert_eq!(due(1, 2), Some(month(2025, 12)));
    }

    // RecapWindowTests.asksAboutLastMonth
    #[test]
    fn asks_about_last_month() {
        let mut asked = Vec::new();
        let _ = RecapNoticeRule::due(
            at(2026, 10, 2, 12),
            None,
            |period| {
                asked.push(period);
                Some(1)
            },
            utc(),
        );
        assert_eq!(asked, vec![month(2026, 9)]);
        asked.clear();
        let _ = RecapNoticeRule::due(
            at(2026, 10, 20, 12),
            None,
            |period| {
                asked.push(period);
                Some(1)
            },
            utc(),
        );
        assert!(asked.is_empty());
    }

    // RecapWindowTests.identifierRoundTrip
    #[test]
    fn identifier_round_trip() {
        let identifier = RecapNoticeRule::identifier(month(2026, 9));
        assert_eq!(identifier, "recap-ready-2026-09");
        assert_eq!(
            RecapNoticeRule::period_from_identifier(&identifier),
            Some(month(2026, 9))
        );
        assert_eq!(
            RecapNoticeRule::period_from_identifier("acct|window|spent"),
            None
        );
        assert_eq!(
            RecapNoticeRule::period_from_identifier("recap-ready-never"),
            None
        );
    }

    #[test]
    fn period_keys() {
        assert_eq!(month(2026, 9).key(), "2026-09");
        assert_eq!(RecapPeriod::from_key("2026-09"), Some(month(2026, 9)));
        assert_eq!(RecapPeriod::Year(2026).key(), "2026");
        assert_eq!(RecapPeriod::from_key("2026"), Some(RecapPeriod::Year(2026)));
        assert_eq!(RecapPeriod::from_key("soon"), None);
    }
}
