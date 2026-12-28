//! Which cards a recap gets and the sentences they share: Swift's
//! `RecapDeck.swift`, `RecapCopy.swift` and `RecapScoreData.swift`.
use super::{
    data::{self, Kind, Recap},
    format::{Figure, Format},
};
use chrono::{Datelike, NaiveDate};
use pulse_engine::recap_notice::RecapPeriod;
use serde::Serialize;

/// A saving below this is not worth a sentence.
const MINIMUM_SAVINGS: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Poster,
    Opener,
    Calendar,
    YearCalendar,
    Months,
    Timetable,
    Payback,
    Scorecard,
}

impl CardKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Poster => "poster",
            Self::Opener => "opener",
            Self::Calendar => "calendar",
            Self::YearCalendar => "yearCalendar",
            Self::Months => "months",
            Self::Timetable => "timetable",
            Self::Payback => "payback",
            Self::Scorecard => "scorecard",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Payback {
    /// What the work would have cost at API prices.
    pub used: f64,
    pub price: f64,
    /// Months of subscription the period covers, by days while it runs and
    /// from the first record.
    pub months: f64,
}

impl Payback {
    pub fn paid(self) -> f64 {
        self.price * self.months
    }

    pub fn multiple(self) -> f64 {
        self.used / self.paid()
    }
}

fn paid_months(recap: &Recap) -> f64 {
    let whole = match data::kind(recap.period) {
        // Each day seen is its own month's share of the price.
        Kind::Day | Kind::Week => {
            return recap
                .observed()
                .map(|day| 1. / f64::from(data::days_in_month(day.date)))
                .sum();
        }
        Kind::Year => 12.,
        Kind::Month => 1.,
    };
    if !recap.in_progress && recap.records_begin.is_none() {
        return whole;
    }
    match data::bounds(recap.period).map(|(start, end)| (end - start).num_days()) {
        Some(total) if total > 0 => {
            whole * (recap.observed_days() as i64).min(total) as f64 / total as f64
        }
        _ => whole,
    }
}

/// Needs a priced period and a price. Unpriced work leaves the card, which
/// then says that the money is a floor.
pub fn payback(recap: &Recap, price: Option<f64>) -> Option<Payback> {
    let used = recap.cost.filter(|cost| *cost > 0.)?;
    let price = price.filter(|price| *price > 0.)?;
    let months = paid_months(recap);
    (recap.tokens > 0 && months > 0.).then_some(Payback {
        used,
        price,
        months,
    })
}

pub fn cards(recap: &Recap, has_payback: bool) -> Vec<CardKind> {
    if recap.is_empty() {
        return Vec::new();
    }
    let worked = recap.days.iter().any(|day| day.tokens > 0);
    let mut cards = vec![CardKind::Poster];
    if !recap.agents.is_empty() {
        cards.push(CardKind::Opener);
    }
    match data::kind(recap.period) {
        // No calendar: a day is one cell and a week one row, which the
        // poster's strip and the scorecard's bars already draw.
        Kind::Day | Kind::Week => {}
        Kind::Month => {
            if worked {
                cards.push(CardKind::Calendar);
            }
        }
        Kind::Year => {
            if worked {
                cards.push(CardKind::YearCalendar);
            }
            if recap.months.len() == 12 && recap.months.iter().any(|month| month.tokens > 0) {
                cards.push(CardKind::Months);
            }
        }
    }
    if recap.peak_hour.is_some()
        && recap
            .hours
            .as_ref()
            .is_some_and(|hours| hours.len() == 24 && hours.iter().any(|n| *n > 0))
    {
        cards.push(CardKind::Timetable);
    }
    if has_payback {
        cards.push(CardKind::Payback);
    }
    cards.push(CardKind::Scorecard);
    cards
}

/// A piece of a sentence, set apart or not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Segment {
    pub text: String,
    pub strong: bool,
}

/// A sentence whose `%@` value is set apart, wherever the translation put it.
pub fn marked(text: &str) -> Vec<Segment> {
    let mut parts = Vec::new();
    let mut held = String::new();
    let mut strong = false;
    for letter in text.chars() {
        if letter == '\u{E000}' || letter == '\u{E001}' {
            if !held.is_empty() {
                parts.push(Segment {
                    text: std::mem::take(&mut held),
                    strong,
                });
            }
            strong = letter == '\u{E000}';
        } else {
            held.push(letter);
        }
    }
    if !held.is_empty() {
        parts.push(Segment { text: held, strong });
    }
    parts
}

pub fn mark(value: &str) -> String {
    format!("\u{E000}{value}\u{E001}")
}

/// "↑ 38%" and what it is against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub value: String,
    pub versus: String,
}

impl Change {
    pub fn text(&self) -> String {
        format!("{} {}", self.value, self.versus)
    }
}

pub struct Deck<'a> {
    pub recap: &'a Recap,
    pub format: &'a Format<'a>,
    pub payback: Option<Payback>,
    pub cards: Vec<CardKind>,
    pub hides_projects: bool,
}

impl<'a> Deck<'a> {
    pub fn new(
        recap: &'a Recap,
        format: &'a Format<'a>,
        price: Option<f64>,
        hides_projects: bool,
    ) -> Self {
        let payback = payback(recap, price);
        Self {
            recap,
            format,
            payback,
            cards: cards(recap, payback.is_some()),
            hides_projects,
        }
    }

    pub fn kind(&self) -> Kind {
        data::kind(self.recap.period)
    }

    pub fn is_year(&self) -> bool {
        self.kind() == Kind::Year
    }

    /// The period's own last day, not the last it has had so far.
    fn period_last_day(&self) -> NaiveDate {
        data::bounds(self.recap.period)
            .and_then(|(_, end)| end.pred_opt())
            .unwrap_or(self.recap.start)
    }

    /// "01 / 05" for a numbered card: every one but the poster.
    pub fn page(&self, card: CardKind) -> Option<(usize, usize)> {
        let stories: Vec<_> = self
            .cards
            .iter()
            .filter(|card| **card != CardKind::Poster)
            .collect();
        let at = stories.iter().position(|story| **story == card)?;
        Some((at + 1, stories.len()))
    }

    pub fn project_name(&self, index: usize, name: &str) -> String {
        if self.hides_projects {
            self.format.fill("Project %@", &[&(index + 1).to_string()])
        } else {
            name.into()
        }
    }

    pub fn cost_is_floor(&self) -> bool {
        self.recap.cost.is_some() && self.recap.unpriced_tokens > 0
    }

    pub fn cache_savings(&self) -> Option<f64> {
        self.recap
            .cache_savings
            .filter(|saved| *saved >= MINIMUM_SAVINGS)
    }

    /// "September", "2026年", a day's date, or a week's first and last. The
    /// sentences that name a day or a week are keys of their own, since "In
    /// Oct 18" is not how a language says it.
    pub fn period_name(&self) -> String {
        match self.recap.period {
            RecapPeriod::Day { .. } => self.format.day(self.recap.start),
            RecapPeriod::Week { .. } => {
                self.format
                    .week(self.recap.start, self.period_last_day(), false)
            }
            RecapPeriod::Year(year) => self.format.year_name(year),
            _ => self.format.month_name(self.recap.start.month()),
        }
    }

    /// The running head.
    pub fn period_label(&self) -> String {
        match self.recap.period {
            RecapPeriod::Day { .. } => self
                .format
                .day_with_weekday(self.recap.start)
                .to_uppercase(),
            RecapPeriod::Week { .. } => self
                .format
                .week(self.recap.start, self.period_last_day(), true)
                .to_uppercase(),
            RecapPeriod::Year(year) => year.to_string(),
            RecapPeriod::Month { .. } => self.format.month_year(self.recap.start).to_uppercase(),
        }
    }

    fn previous_name(&self) -> String {
        match self.recap.period {
            RecapPeriod::Year(year) => self.format.year_name(year - 1),
            _ => self
                .format
                .month_name((self.recap.start.month() + 10) % 12 + 1),
        }
    }

    fn next_name(&self) -> String {
        match self.recap.period {
            RecapPeriod::Year(year) => self.format.year_name(year + 1),
            _ => self.format.month_name(self.recap.start.month() % 12 + 1),
        }
    }

    pub fn worked_through(&self) -> String {
        let key = match self.kind() {
            Kind::Day => "On %@, you and AI worked through",
            Kind::Week => "Over %@, you and AI worked through",
            Kind::Month | Kind::Year => "In %@, you and AI worked through",
        };
        self.format.fill(key, &[&self.period_name()])
    }

    /// The opener's first line.
    pub fn opener_line(&self) -> String {
        let key = match self.kind() {
            Kind::Day => "On %@,",
            Kind::Week => "Over %@,",
            Kind::Month | Kind::Year => "In %@,",
        };
        self.format.fill(key, &[&self.period_name()])
    }

    pub fn closing(&self) -> String {
        let running = self.recap.in_progress;
        match self.kind() {
            Kind::Day => {
                return self.format.say(if running {
                    "Check back when the day is over"
                } else {
                    "See you tomorrow"
                });
            }
            Kind::Week => {
                return self.format.say(if running {
                    "Check back when the week is over"
                } else {
                    "See you next week"
                });
            }
            Kind::Month | Kind::Year => {}
        }
        if running {
            self.format
                .fill("Check back when %@ is over", &[&self.period_name()])
        } else {
            self.format.fill("See you in %@", &[&self.next_name()])
        }
    }

    pub fn active_days_line(&self) -> Vec<Segment> {
        let active = mark(&self.recap.active_days.to_string());
        let observed = self.recap.observed_days();
        marked(&if observed == 1 {
            self.format.fill("Active %@ of 1 day", &[&active])
        } else {
            self.format
                .fill("Active %@ of %@ days", &[&active, &observed.to_string()])
        })
    }

    /// Daily averages, so that periods of different length compare. A day
    /// still running has none: the ledgers count by day and not by the hour of
    /// one, so every morning would read as a fall.
    pub fn change(&self) -> Option<Change> {
        let recap = self.recap;
        let previous = recap.previous_tokens.filter(|tokens| *tokens > 0)?;
        if recap.elapsed_days == 0 || (self.kind() == Kind::Day && recap.in_progress) {
            return None;
        }
        let days = recap
            .previous_days
            .unwrap_or(recap.elapsed_days as i64)
            .max(1);
        let ratio =
            (recap.tokens as f64 / recap.elapsed_days as f64) / (previous as f64 / days as f64);
        let delta = ((ratio - 1.) * 100.).round();
        if !delta.is_finite() {
            return None;
        }
        let arrow = if delta > 0. {
            "↑"
        } else if delta < 0. {
            "↓"
        } else {
            "→"
        };
        let versus = match self.kind() {
            Kind::Day => self.format.say("vs the day before"),
            Kind::Week => self.format.say(if recap.in_progress {
                "vs the same days last week"
            } else if days == recap.elapsed_days as i64 {
                "vs the week before"
            } else {
                "per day vs the week before"
            }),
            Kind::Month | Kind::Year => {
                let key = if recap.in_progress {
                    "vs same period in %@"
                } else {
                    "per day vs %@"
                };
                self.format.fill(key, &[&self.previous_name()])
            }
        };
        Some(Change {
            value: format!("{arrow} {}%", delta.abs()),
            versus,
        })
    }

    /// None for a day, where it is the total.
    pub fn tokens_per_day(&self) -> Option<i64> {
        if self.kind() == Kind::Day {
            return None;
        }
        let days = self.recap.observed_days() as i64;
        (days > 0).then(|| self.recap.tokens / days)
    }

    /// Money by day, or by month for a year, for the small lines. A break
    /// where work had no price; empty with fewer than two points.
    pub fn cost_series(&self) -> Vec<Option<f64>> {
        let recap = self.recap;
        let series: Vec<(i64, Option<f64>)> = if self.is_year() {
            recap
                .months
                .iter()
                .enumerate()
                .filter(|(index, _)| !recap.is_month_unrecorded(*index))
                .map(|(_, month)| (month.tokens, month.cost))
                .collect()
        } else {
            recap.observed().map(|day| (day.tokens, day.cost)).collect()
        };
        let points: Vec<Option<f64>> = series
            .into_iter()
            .map(|(tokens, cost)| if tokens > 0 { cost } else { Some(0.) })
            .collect();
        let enough = points.iter().flatten().count() > 1
            && points.iter().any(|point| point.unwrap_or(0.) > 0.);
        if enough { points } else { Vec::new() }
    }

    /// The streak still going while the period runs, else the longest.
    pub fn streak(&self) -> Option<(usize, bool)> {
        let recap = self.recap;
        let going = recap.in_progress && recap.current_streak > 0;
        // A run inside one day is that day.
        (self.kind() != Kind::Day && recap.longest_streak > 0).then_some(if going {
            (recap.current_streak, true)
        } else {
            (recap.longest_streak, false)
        })
    }

    pub fn total(&self) -> Figure {
        self.format.tokens(self.recap.tokens)
    }

    fn records_line(&self) -> Option<String> {
        self.recap.records_begin.map(|begin| {
            self.format.fill(
                "Records on this PC begin on %@; days before it are not counted.",
                &[&self.format.day(begin)],
            )
        })
    }

    /// The notes of a card that shows no money.
    pub fn notes(&self) -> Vec<String> {
        let recap = self.recap;
        let mut lines = Vec::new();
        if recap.in_progress {
            lines.push(self.format.say("Figures are to date."));
        }
        lines.extend(self.records_line());
        if recap.partial {
            lines.push(
                self.format
                    .say("Some tools' counts may be missing, so the total is a floor."),
            );
        }
        lines
    }

    fn share_of_tokens(&self, part: i64) -> String {
        super::format::percent(part as f64 / self.recap.tokens as f64)
    }

    pub fn hours_note(&self) -> Option<String> {
        let recap = self.recap;
        (recap.untimed_tokens > 0 && recap.hours.is_some() && recap.tokens > 0).then(|| {
            self.format.fill(
                "%@ of the tokens came from tools that record no time of day and are not in the hours.",
                &[&self.share_of_tokens(recap.untimed_tokens)],
            )
        })
    }

    /// Where the figures come from and what they leave out.
    pub fn provenance(&self) -> Vec<String> {
        let recap = self.recap;
        let mut lines = vec![self.format.say(if recap.cost.is_some() {
            "Counted from this PC's local records · money estimated at API prices"
        } else {
            "Counted from this PC's local records"
        })];
        if recap.in_progress {
            lines.push(self.format.say("Figures are to date."));
        }
        lines.extend(self.records_line());
        if self.cost_is_floor() {
            lines.push(
                self.format
                    .say("Some work had no published price, so the money is a floor."),
            );
        }
        if recap.partial {
            lines.push(
                self.format
                    .say("Some tools' counts may be missing, so the total is a floor."),
            );
        }
        if recap.cache_unmeasured_tokens > 0 && recap.tokens > 0 {
            lines.push(self.format.fill(
                "The cache hit rate leaves out %@ of the tokens, whose counts are incomplete.",
                &[&self.share_of_tokens(recap.cache_unmeasured_tokens)],
            ));
        }
        lines
    }

    /// "NO. 2026·10", "NO. 2026·10·18", "NO. 2026·09·28–10·04".
    pub fn stamp(&self) -> String {
        match self.recap.period {
            RecapPeriod::Day { year, month, day } => {
                format!("NO. {year}·{month:02}·{day:02}")
            }
            RecapPeriod::Week { year, month, day } => {
                let last = self.period_last_day();
                let tail = if last.month() == month {
                    format!("{:02}", last.day())
                } else {
                    format!("{:02}·{:02}", last.month(), last.day())
                };
                format!("NO. {year}·{month:02}·{day:02}–{tail}")
            }
            RecapPeriod::Year(year) => format!("NO. {year}"),
            _ => format!(
                "NO. {}·{:02}",
                self.recap.start.year(),
                self.recap.start.month()
            ),
        }
    }

    pub fn sessions_per_active_day(&self) -> Option<i64> {
        let recap = self.recap;
        (recap.active_days > 0 && recap.sessions > 0)
            .then(|| (recap.sessions as f64 / recap.active_days as f64).round() as i64)
            .filter(|average| *average > 0)
    }
}
