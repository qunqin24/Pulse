//! What every agent's ledger comes to over a stretch of days: Swift's
//! `SpendSummary.swift`. Only adding up happens here, so the Token spend page
//! and a recap can stand on the same figures.
use crate::{SpendAgent, model_summary::accounts_for_all};
use chrono::Datelike;
use pulse_engine::{
    Instant, TokenTally,
    usage_ledger::{
        LedgerCalendar, LedgerSession, ProjectIdentity, TokenCountSum, UsageLedger, UsageProject,
        adding_tokens,
    },
};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// One ledger for each agent, walked in the order the Mac adds them up.
pub type Ledgers = BTreeMap<SpendAgent, Arc<UsageLedger>>;

/// The days that count. `from` is the first moment of the first one, `until`
/// the first moment after the last. None on a side leaves it open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bounds {
    pub from: Option<Instant>,
    pub until: Option<Instant>,
}

impl Bounds {
    pub const ALL: Self = Self {
        from: None,
        until: None,
    };

    /// So many calendar days, today included.
    pub fn last(days: i64, now: Instant, calendar: LedgerCalendar) -> Self {
        Self {
            from: calendar.add_days(calendar.start_of_day(now), 1 - days),
            until: None,
        }
    }

    pub fn contain(self, at: Instant) -> bool {
        self.from.is_none_or(|from| at >= from) && self.until.is_none_or(|until| at < until)
    }

    /// Every day in the bounds, quiet ones too: a chart of only the days with
    /// work on them reads as a busier stretch than it was.
    pub(crate) fn days(
        self,
        worked: impl Iterator<Item = Instant> + Clone,
        today: Instant,
        calendar: LedgerCalendar,
    ) -> Vec<Instant> {
        let first = self.from.or_else(|| worked.clone().min()).unwrap_or(today);
        let last = self
            .until
            .and_then(|until| calendar.add_days(until, -1))
            .unwrap_or_else(|| worked.max().unwrap_or(today).max(today));
        // Bounds that end where they start hold no days, rather than one before.
        let mut cursor = if self.until.is_none() {
            first.min(last)
        } else {
            first
        };
        let mut days = Vec::new();
        while cursor <= last {
            days.push(cursor);
            // The day's start again: where the clocks change at midnight, a day
            // later is one o'clock, and would stay so.
            match calendar
                .add_one_day(cursor)
                .map(|at| calendar.start_of_day(at))
            {
                Some(next) if next > cursor => cursor = next,
                _ => break,
            }
        }
        days
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentSpend {
    pub agent: SpendAgent,
    pub tokens: i64,
    pub cost: f64,
    pub unpriced_tokens: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelSpend {
    pub name: String,
    pub tokens: i64,
    /// By name, so that they stay where they are between reads.
    pub agents: Vec<SpendAgent>,
    pub share: f64,
    /// None when no part of it had a price.
    pub cost: Option<f64>,
    pub unpriced_tokens: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpendDay {
    pub date: Instant,
    pub tokens: i64,
    pub cost: f64,
    pub tally: TokenTally,
    pub unpriced_tokens: i64,
    pub unclassified_tokens: i64,
    /// A source's kinds did not add up on this day.
    pub has_invalid_categories: bool,
}

impl SpendDay {
    pub fn new(date: Instant, tokens: i64, cost: f64) -> Self {
        Self {
            date,
            tokens,
            cost,
            tally: TokenTally::default(),
            unpriced_tokens: 0,
            unclassified_tokens: 0,
            has_invalid_categories: false,
        }
    }

    pub fn has_token_breakdown(&self) -> bool {
        !self.has_invalid_categories
            && self
                .tally
                .accounts_for(self.tokens, self.unclassified_tokens)
    }

    /// None when the kinds are not known, which is not the same as zero.
    pub fn classified_tally(&self) -> Option<&TokenTally> {
        let known = !(self.tokens > 0 && self.unclassified_tokens == self.tokens);
        (self.has_token_breakdown() && known).then_some(&self.tally)
    }

    /// None when nothing of the day had a price.
    pub fn estimated_cost(&self) -> Option<f64> {
        (!(self.tokens > 0 && self.unpriced_tokens == self.tokens)).then_some(self.cost)
    }
}

/// A conversation, with only the part of its counts that is inside the bounds.
#[derive(Clone, Debug, PartialEq)]
pub struct SpendSession {
    pub agent: SpendAgent,
    /// Its `slots` and `days` are left out: they are not the bounds' part.
    pub session: LedgerSession,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProjectId {
    identity: String,
    /// A label alone cannot prove that two agents mean the same project.
    agent: Option<SpendAgent>,
}

impl ProjectId {
    pub fn new(project: &UsageProject, agent: SpendAgent) -> Self {
        let (identity, agent) = match &project.identity {
            ProjectIdentity::Directory { _0 } => (format!("directory {_0}"), None),
            ProjectIdentity::Label { _0 } => (format!("label {_0}"), Some(agent)),
            ProjectIdentity::Source { _0 } => (format!("source {_0}"), None),
        };
        Self { identity, agent }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectSpend {
    pub id: ProjectId,
    pub name: String,
    pub tokens: i64,
    pub cost: f64,
    pub unpriced_tokens: i64,
    pub sessions: i64,
    pub last_used: Instant,
}

impl ProjectSpend {
    pub fn estimated_cost(&self) -> Option<f64> {
        (!(self.tokens > 0 && self.unpriced_tokens == self.tokens)).then_some(self.cost)
    }
}

/// The columns of the day tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayColumn {
    Date,
    Fresh,
    CacheRead,
    Output,
    Unclassified,
    Total,
    Cost,
}

impl DayColumn {
    pub const ALL: [Self; 7] = [
        Self::Date,
        Self::Fresh,
        Self::CacheRead,
        Self::Output,
        Self::Unclassified,
        Self::Total,
        Self::Cost,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Date => "date",
            Self::Fresh => "fresh",
            Self::CacheRead => "cacheRead",
            Self::Output => "output",
            Self::Unclassified => "unclassified",
            Self::Total => "total",
            Self::Cost => "cost",
        }
    }
}

/// What a table shows for one day. None is a blank cell.
pub trait DayFigures {
    fn date(&self) -> Instant;
    fn count(&self, column: DayColumn) -> Option<i64>;
    fn money(&self) -> Option<f64>;
    /// Tokens that `money` leaves out, having no price.
    fn unpriced(&self) -> i64;
}

impl DayFigures for SpendDay {
    fn date(&self) -> Instant {
        self.date
    }
    fn count(&self, column: DayColumn) -> Option<i64> {
        match column {
            DayColumn::Fresh => self.classified_tally().map(TokenTally::fresh),
            DayColumn::CacheRead => self.classified_tally().map(|tally| tally.cache_read),
            DayColumn::Output => self.classified_tally().map(|tally| tally.output),
            DayColumn::Unclassified => self
                .has_token_breakdown()
                .then_some(self.unclassified_tokens),
            DayColumn::Total => Some(self.tokens),
            DayColumn::Date | DayColumn::Cost => None,
        }
    }
    fn money(&self) -> Option<f64> {
        self.estimated_cost()
    }
    fn unpriced(&self) -> i64 {
        self.unpriced_tokens
    }
}

/// What the table leaves blank comes last, whichever way it is sorted. Equal
/// figures are ordered by date, in the same direction.
pub fn sorted<D: DayFigures + Clone>(
    days: &[D],
    column: DayColumn,
    ascending: bool,
    cache_unreported: bool,
) -> Vec<D> {
    let way = |order: Ordering| if ascending { order } else { order.reverse() };
    let blanks_last = |left: bool, right: bool| match (left, right) {
        (true, false) => Some(Ordering::Greater),
        (false, true) => Some(Ordering::Less),
        (true, true) => Some(Ordering::Equal),
        (false, false) => None,
    };
    let count = |day: &D| {
        day.count(column)
            .filter(|n| !(column == DayColumn::CacheRead && cache_unreported && *n == 0))
    };
    let mut rows = days.to_vec();
    rows.sort_by(|a, b| {
        let order = match column {
            DayColumn::Date => Ordering::Equal,
            DayColumn::Cost => {
                let (left, right) = (a.money(), b.money());
                blanks_last(left.is_none(), right.is_none()).unwrap_or_else(|| {
                    way(left
                        .unwrap_or_default()
                        .total_cmp(&right.unwrap_or_default()))
                })
            }
            // Whole numbers, as large neighbours are equal once they are floats.
            _ => {
                let (left, right) = (count(a), count(b));
                blanks_last(left.is_none(), right.is_none())
                    .unwrap_or_else(|| way(left.cmp(&right)))
            }
        };
        order.then_with(|| way(a.date().cmp(&b.date())))
    });
    rows
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpendSummary {
    pub tokens: i64,
    pub cost: f64,
    pub tally: TokenTally,
    pub unclassified_tokens: i64,
    pub has_token_breakdown: bool,
    pub unpriced_tokens: i64,
    /// Heaviest first, as are the models and projects.
    pub agents: Vec<AgentSpend>,
    pub models: Vec<ModelSpend>,
    /// Every day in the bounds, oldest first.
    pub days: Vec<SpendDay>,
    /// Oldest first, from the padded days.
    pub months: Vec<SpendDay>,
    /// The latest first.
    pub sessions: Vec<SpendSession>,
    pub projects: Vec<ProjectSpend>,
    pub unpriced_models: Vec<String>,
    /// Some records are totals of a longer stretch, so the hours are not whole.
    pub has_aggregate_timing: bool,
    pub has_partial_counts: bool,
    pub uses_custom_prices: bool,
    /// Tokens by the hour of the day. Empty when they cannot be known.
    pub hours: BTreeMap<u32, i64>,
    /// Over the whole history, whatever the bounds.
    pub current_streak: i64,
    pub longest_streak: i64,
}

#[derive(Default)]
struct DaySum {
    tokens: i64,
    cost: f64,
    tally: TokenTally,
    unpriced: i64,
    unclassified: i64,
    invalid: bool,
}

#[derive(Default)]
struct ModelSum {
    tokens: i64,
    cost: Option<f64>,
    unpriced: i64,
    agents: BTreeSet<SpendAgent>,
}

struct ProjectSum {
    project: UsageProject,
    tokens: i64,
    cost: f64,
    unpriced: i64,
    sessions: i64,
    last_used: Instant,
}

struct Part {
    tokens: i64,
    cost: f64,
    unpriced: i64,
    last: Instant,
}

/// A conversation is counted by what falls inside the bounds, not by when it
/// ended: one that ran past midnight belongs to both days.
fn part(
    session: &LedgerSession,
    bounds: Bounds,
    skipped: &BTreeSet<Instant>,
    calendar: LedgerCalendar,
) -> Option<Part> {
    let whole = Part {
        tokens: session.tokens,
        cost: session.cost,
        unpriced: session.unpriced_tokens,
        last: session.end,
    };
    if bounds == Bounds::ALL && skipped.is_empty() {
        return Some(whole);
    }
    let inside = |at: Instant| {
        bounds.contain(at) && (skipped.is_empty() || !skipped.contains(&calendar.start_of_day(at)))
    };
    if session.slots.is_empty() && session.days.is_empty() {
        return (skipped.is_empty() && inside(session.end)).then_some(whole);
    }
    let mut tokens = TokenCountSum::default();
    let mut held: Option<Part> = None;
    let mut include = |at: Instant, count: i64, cost: f64, unpriced: i64| {
        if !inside(at) || !tokens.add(Some(count)) {
            return;
        }
        let part = held.get_or_insert(Part {
            tokens: 0,
            cost: 0.,
            unpriced: 0,
            last: at,
        });
        part.tokens = tokens.total;
        part.cost += cost;
        part.unpriced = adding_tokens(part.unpriced, unpriced);
        part.last = part.last.max(at);
    };
    if session.slots.is_empty() {
        for day in &session.days {
            include(day.date, day.tokens, day.cost, day.unpriced_tokens);
        }
    } else {
        for slot in &session.slots {
            include(slot.start, slot.tokens, slot.cost, slot.unpriced_tokens);
        }
    }
    held
}

/// The run of days ending today, and the longest there was. Today is not over,
/// so a run that reached yesterday still counts.
pub fn streaks(worked: &BTreeSet<Instant>, today: Instant, calendar: LedgerCalendar) -> (i64, i64) {
    let before = |at: Instant| {
        calendar
            .add_days(at, -1)
            .map(|at| calendar.start_of_day(at))
    };
    let mut current = 0;
    let mut cursor = if worked.contains(&today) {
        Some(today)
    } else {
        before(today)
    };
    while let Some(at) = cursor.filter(|at| worked.contains(at)) {
        current += 1;
        cursor = before(at);
    }
    let (mut longest, mut run, mut last) = (0, 0, None);
    for &day in worked {
        run = if last.is_some() && before(day) == last {
            run + 1
        } else {
            1
        };
        longest = longest.max(run);
        last = Some(day);
    }
    (current, longest)
}

impl SpendSummary {
    pub fn is_empty(&self) -> bool {
        self.tokens == 0 && self.cost == 0.
    }

    pub fn active_days(&self) -> usize {
        self.days.iter().filter(|day| day.tokens > 0).count()
    }

    /// The first of equals.
    pub fn busiest_day(&self) -> Option<&SpendDay> {
        self.days.iter().rev().max_by_key(|day| day.tokens)
    }

    pub fn active_hours(&self) -> usize {
        self.hours.values().filter(|tokens| **tokens > 0).count()
    }

    pub fn peak_hour(&self) -> Option<u32> {
        self.hours
            .iter()
            .rev()
            .max_by_key(|(_, tokens)| **tokens)
            .map(|(hour, _)| *hour)
    }

    /// Every token has an hour of the day.
    pub fn hours_are_complete(&self) -> bool {
        self.hours
            .values()
            .try_fold(0i64, |sum, n| sum.checked_add(*n))
            == Some(self.tokens)
    }

    /// The name of a conversation's project as the project list has it.
    pub fn project_name<'a>(&'a self, row: &'a SpendSession) -> Option<&'a str> {
        let project = row.session.project.as_ref()?;
        let id = ProjectId::new(project, row.agent);
        Some(
            self.projects
                .iter()
                .find(|held| held.id == id)
                .map_or(project.name.as_str(), |held| held.name.as_str()),
        )
    }

    /// `custom` holds the ids of the models whose price the user set.
    #[allow(clippy::too_many_lines)]
    pub fn of(
        ledgers: &Ledgers,
        bounds: Bounds,
        now: Instant,
        calendar: LedgerCalendar,
        custom: &BTreeSet<String>,
    ) -> Self {
        let today = calendar.start_of_day(now);
        let mut summary = Self::default();
        let mut days: BTreeMap<Instant, DaySum> = BTreeMap::new();
        let mut models: BTreeMap<&str, ModelSum> = BTreeMap::new();
        let mut projects: BTreeMap<ProjectId, ProjectSum> = BTreeMap::new();
        let mut unpriced: BTreeSet<&str> = BTreeSet::new();
        let mut worked: BTreeSet<Instant> = BTreeSet::new();
        let mut categories_complete = true;
        let mut partial = false;

        // The model's own page visits the same agents and days in the same
        // order. A day that no longer fits is left out with its money, hours
        // and conversations.
        let mut counted = TokenCountSum::default();
        let mut timed = TokenCountSum::default();
        let mut in_sessions = TokenCountSum::default();
        let mut modeled = TokenCountSum::default();
        for (&agent, ledger) in ledgers {
            // A provider's own statistics have no money and no kinds.
            if !ledger.origin.supports_token_spend() {
                continue;
            }
            worked.extend(
                ledger
                    .days
                    .iter()
                    .filter(|day| day.tokens > 0)
                    .map(|day| calendar.start_of_day(day.date)),
            );
            let mut window = ledger
                .days
                .iter()
                .filter(|day| bounds.contain(day.date))
                .peekable();
            if window.peek().is_none() {
                continue;
            }

            let mut own = AgentSpend {
                agent,
                tokens: 0,
                cost: 0.,
                unpriced_tokens: 0,
            };
            let mut skipped = BTreeSet::new();
            for day in window {
                if !counted.add(Some(day.tokens)) {
                    skipped.insert(day.date);
                    continue;
                }
                let sum = days.entry(day.date).or_default();
                own.tokens += day.tokens;
                own.cost += day.cost;
                if (0..=day.tokens).contains(&day.unpriced_tokens) {
                    own.unpriced_tokens += day.unpriced_tokens;
                    sum.unpriced += day.unpriced_tokens;
                } else {
                    partial = true;
                }
                sum.tokens += day.tokens;
                sum.cost += day.cost;
                sum.tally = sum.tally.clone() + day.tally.clone();
                summary.tally = summary.tally.clone() + day.tally.clone();

                // What the source itself left without a kind, never the
                // difference to the total. Checked day by day, before the
                // faults of two agents can cancel out.
                let unknown = day
                    .model_unclassified_tokens
                    .values()
                    .try_fold(0i64, |sum, n| TokenTally::checked_sum(&[sum, *n]))
                    .filter(|unknown| *unknown <= day.tokens);
                if let Some(unknown) = unknown {
                    if !day.tally.accounts_for(day.tokens, unknown) {
                        categories_complete = false;
                        sum.invalid = true;
                    }
                    sum.unclassified += unknown;
                    summary.unclassified_tokens += unknown;
                } else {
                    categories_complete = false;
                    sum.invalid = true;
                }

                for (id, &tokens) in &day.models {
                    if !modeled.add(Some(tokens)) {
                        continue;
                    }
                    let model = models
                        .entry(ledger.model_names.get(id).unwrap_or(id))
                        .or_default();
                    model.tokens += tokens;
                    model.agents.insert(agent);
                    summary.uses_custom_prices |= custom.contains(id);
                    // The same rule as the model's page: only a split that
                    // accounts for every token has money.
                    let unclassified = day.model_unclassified_tokens.get(id).copied();
                    let money = day.model_costs.get(id).filter(|_| {
                        accounts_for_all(day.model_tallies.get(id), unclassified, tokens)
                    });
                    if let Some(money) = money {
                        *model.cost.get_or_insert(0.) += money.total();
                        model.unpriced += unclassified.unwrap_or_default();
                    } else {
                        model.unpriced += tokens;
                    }
                }
            }

            for slot in ledger
                .slots
                .iter()
                .filter(|slot| bounds.contain(slot.start))
            {
                if !skipped.is_empty() && skipped.contains(&calendar.start_of_day(slot.start)) {
                    continue;
                }
                if slot.tokens > 0 && timed.add(Some(slot.tokens)) {
                    *summary.hours.entry(calendar.hour(slot.start)).or_insert(0) += slot.tokens;
                }
            }

            for session in &ledger.sessions {
                let Some(part) = part(session, bounds, &skipped, calendar)
                    .filter(|part| in_sessions.add(Some(part.tokens)))
                else {
                    continue;
                };
                if let Some(project) = &session.project {
                    let sum = projects
                        .entry(ProjectId::new(project, agent))
                        .or_insert_with(|| ProjectSum {
                            project: project.clone(),
                            tokens: 0,
                            cost: 0.,
                            unpriced: 0,
                            sessions: 0,
                            last_used: part.last,
                        });
                    sum.project = project.clone();
                    sum.tokens += part.tokens;
                    sum.cost += part.cost;
                    sum.unpriced = adding_tokens(sum.unpriced, part.unpriced);
                    sum.sessions += 1;
                    sum.last_used = sum.last_used.max(part.last);
                }
                summary.sessions.push(SpendSession {
                    agent,
                    session: LedgerSession {
                        id: session.id.clone(),
                        name: session.name.clone(),
                        title: session.title.clone(),
                        is_review: session.is_review,
                        project: session.project.clone(),
                        start: session.start,
                        end: session.end,
                        tokens: part.tokens,
                        cost: part.cost,
                        unpriced_tokens: part.unpriced,
                        slots: Vec::new(),
                        days: Vec::new(),
                    },
                });
            }

            if own.tokens <= 0 && own.cost <= 0. {
                continue;
            }
            // Only a ledger that counted here says anything about the figures.
            summary.has_aggregate_timing |= ledger.has_aggregate_timing;
            partial |= ledger.has_partial_counts;
            summary.cost += own.cost;
            summary.unpriced_tokens += own.unpriced_tokens;
            unpriced.extend(ledger.unpriced_models.iter().map(String::as_str));
            summary.agents.push(own);
        }

        summary
            .agents
            .sort_by_key(|own| std::cmp::Reverse(own.tokens));
        summary.tokens = counted.total;
        summary.models = models
            .into_iter()
            .map(|(name, sum)| {
                let mut agents: Vec<_> = sum.agents.into_iter().collect();
                agents.sort_by_key(|agent| agent.name());
                ModelSpend {
                    name: name.to_owned(),
                    tokens: sum.tokens,
                    agents,
                    share: if modeled.total > 0 {
                        sum.tokens as f64 / modeled.total as f64
                    } else {
                        0.
                    },
                    cost: sum.cost,
                    unpriced_tokens: sum.unpriced.min(sum.tokens),
                }
            })
            .collect();
        summary
            .models
            .sort_by_key(|model| std::cmp::Reverse(model.tokens));
        (summary.current_streak, summary.longest_streak) = streaks(&worked, today, calendar);

        summary.days = bounds
            .days(days.keys().copied(), today, calendar)
            .into_iter()
            .map(|date| {
                let sum = days.remove(&date).unwrap_or_default();
                SpendDay {
                    date,
                    tokens: sum.tokens,
                    cost: sum.cost,
                    tally: sum.tally,
                    unpriced_tokens: sum.unpriced,
                    unclassified_tokens: sum.unclassified,
                    has_invalid_categories: sum.invalid,
                }
            })
            .collect();
        summary.months = months(&summary.days, calendar);

        summary
            .sessions
            .sort_by_key(|row| std::cmp::Reverse(row.session.end));
        summary.projects = named(projects);
        summary.has_token_breakdown = categories_complete
            && summary
                .tally
                .accounts_for(summary.tokens, summary.unclassified_tokens);
        if timed.is_partial {
            summary.hours.clear();
        }
        summary.unpriced_models = unpriced.into_iter().map(str::to_owned).collect();
        summary.has_partial_counts = partial
            || counted.is_partial
            || modeled.is_partial
            || in_sessions.is_partial
            || timed.is_partial;
        summary
    }
}

/// From the padded days, so that a month without work is still a row.
fn months(days: &[SpendDay], calendar: LedgerCalendar) -> Vec<SpendDay> {
    let mut months: Vec<SpendDay> = Vec::new();
    for day in days {
        let start = calendar
            .local(day.date)
            .date()
            .with_day(1)
            .and_then(|first| calendar.day(first))
            .unwrap_or(day.date);
        if months.last().is_none_or(|month| month.date != start) {
            months.push(SpendDay::new(start, 0, 0.));
        }
        if let Some(month) = months.last_mut() {
            month.tokens += day.tokens;
            month.cost += day.cost;
            month.unpriced_tokens += day.unpriced_tokens;
        }
    }
    months
}

fn named(projects: BTreeMap<ProjectId, ProjectSum>) -> Vec<ProjectSpend> {
    let mut known: Vec<UsageProject> = Vec::new();
    let mut uses: BTreeMap<String, usize> = BTreeMap::new();
    for sum in projects.values() {
        if !known.contains(&sum.project) {
            known.push(sum.project.clone());
        }
        *uses.entry(sum.project.name.clone()).or_default() += 1;
    }
    let mut rows: Vec<_> = projects
        .into_iter()
        .map(|(id, sum)| {
            let mut name = UsageProject::display_name(&sum.project, &known);
            let own = usize::from(sum.project.name == name);
            if let Some(agent) = id.agent {
                if uses.get(&name).copied().unwrap_or_default() > own {
                    name = format!("{name} · {}", agent.name());
                }
            }
            ProjectSpend {
                id,
                name,
                tokens: sum.tokens,
                cost: sum.cost,
                unpriced_tokens: sum.unpriced,
                sessions: sum.sessions,
                last_used: sum.last_used,
            }
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.tokens));
    rows
}

#[cfg(test)]
#[path = "summary_tests.rs"]
mod tests;
