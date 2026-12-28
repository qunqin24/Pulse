//! The facts the animated year in review is drawn from: Swift's
//! `YearStory.swift`, whose pages (`Sources/Pulse/YearRecap`) take this JSON.
//! Facts, never sentences. What is not known is left out, and the page that
//! needs it is not shown. A day is its index in the year, 0 for January 1.
use super::data::{Persona, Recap, instants, stretches};
use chrono::{Datelike, Days, Months, NaiveDate, TimeDelta};
use pulse_engine::{
    TokenTally,
    recap_notice::RecapPeriod,
    usage_ledger::{LedgerCalendar, LedgerSession, adding_tokens},
};
use pulse_model::Instant;
use pulse_spend::{
    Bounds, Ledgers, SpendAgent, SpendSummary,
    summary::{ProjectId, SpendSession},
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// The heaviest models and projects a page lists.
const LISTED: usize = 5;
const MOST_MILESTONES: usize = 7;
/// The day Pulse was published, Swift's `FirstOpening.published`.
const PUBLISHED: i64 = 1_787_997_600;
/// New Year's Eve of the lunar calendar as a day of the year, from 2020 on.
const LUNAR_EVES: [usize; 41] = [
    23, 41, 30, 20, 39, 27, 46, 35, 24, 42, 32, 21, 40, 29, 48, 37, 26, 44, 33, 22, 41, 30, 20, 39,
    28, 46, 35, 24, 43, 31, 21, 40, 30, 48, 37, 26, 44, 33, 22, 41, 31,
];

/// The year that can be played on a day: from December 1 the one that is
/// ending, and to January 30 the one that has just ended.
pub fn offered(today: NaiveDate) -> Option<i32> {
    match (today.month(), today.day()) {
        (12, _) => Some(today.year()),
        (1, ..=30) => Some(today.year() - 1),
        _ => None,
    }
}

/// A heavy day and the tokens of each of its hours.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Busy {
    pub at: usize,
    pub hours: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Parts {
    pub read: i64,
    pub write: i64,
    pub fresh: i64,
    pub output: i64,
}

/// The year before, and how the average day compares (0.4 = +40%).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Before {
    pub tokens: i64,
    pub days: i64,
    pub change: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Best {
    pub at: usize,
    pub tokens: i64,
    pub sessions: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hour: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_share: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Night {
    /// The day it ended on, and the minute after the midnight its evening
    /// began with, past 1440 the next morning.
    pub at: usize,
    pub minute: i64,
    pub from: i64,
    pub tokens: i64,
    pub sessions: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Late {
    pub nights: usize,
    /// The latest first, four at most.
    pub top: Vec<Night>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Model {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<&'static str>,
    pub tokens: i64,
    pub days: usize,
    pub months: Vec<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tool {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<&'static str>,
    pub tokens: i64,
    pub days: usize,
    pub months: Vec<i64>,
    /// The first day it was used in the year.
    pub first: usize,
}

/// The model that did most of a month.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Leader {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<&'static str>,
    pub tokens: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Project {
    pub name: String,
    pub tokens: i64,
    pub sessions: i64,
    pub days: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MilestoneKind {
    First,
    Tokens,
    Model,
    Tool,
    Sessions,
    Longest,
}

/// A day something happened for the first time or was reached.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Milestone {
    pub kind: MilestoneKind,
    pub at: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// The first month (0–11) a model led.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub month: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum HolidayName {
    LunarNewYearsEve,
    NewYearsDay,
    Christmas,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Holiday {
    pub name: HolidayName,
    pub at: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YearStory {
    pub year: i32,
    /// Days in the year, and the days of it covered: fewer while it runs.
    pub length: i64,
    pub until: usize,
    /// The day the records begin, 0 when they are older than the year.
    pub begin: usize,
    pub tokens: i64,
    pub days: Vec<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<Before>,
    /// None when they do not add up to the total.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<Parts>,
    pub sessions: usize,
    /// Sessions on an ordinary active day.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usual_sessions: Option<usize>,
    pub streak: usize,
    pub best: Best,
    /// The heaviest days since Pulse was published, ten at most.
    pub busiest: Vec<Busy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hours: Option<Vec<i64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub persona: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub late: Option<Late>,
    pub models: Vec<Model>,
    pub model_count: usize,
    /// Of each month, out of every model and not only the listed ones.
    pub leaders: Vec<Option<Leader>>,
    pub tools: Vec<Tool>,
    /// Days on which two tools or more were used.
    pub together: usize,
    pub projects: Vec<Project>,
    pub project_count: usize,
    pub project_tokens: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost: Option<f64>,
    /// Some of the work has no price, so the money is a floor.
    pub cost_is_partial: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_hit: Option<f64>,
    /// What the subscription cost over the same days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paid: Option<f64>,
    pub milestones: Vec<Milestone>,
    pub holidays: Vec<Holiday>,
}

/// A year's place in the calendar, for the figures above.
struct Year<'a> {
    recap: &'a Recap,
    calendar: LedgerCalendar,
}

impl Year<'_> {
    fn date(&self, at: Instant) -> NaiveDate {
        self.calendar.local(at).date()
    }

    fn index(&self, date: NaiveDate) -> usize {
        usize::try_from((date - self.recap.start).num_days()).unwrap_or_default()
    }

    fn has(&self, date: NaiveDate) -> bool {
        date >= self.recap.start && self.index(date) < self.recap.elapsed_days
    }

    /// The days of the year a session has work on: its quarter-hours', else
    /// the days its records name.
    fn days_of(&self, session: &LedgerSession) -> BTreeSet<usize> {
        let slots = session.slots.iter().map(|slot| (slot.start, slot.tokens));
        let days = session.days.iter().map(|day| (day.date, day.tokens));
        let worked: Vec<_> = if session.slots.is_empty() {
            days.collect()
        } else {
            slots.collect()
        };
        worked
            .into_iter()
            .filter(|(_, tokens)| *tokens > 0)
            .map(|(at, _)| self.date(at))
            .filter(|date| self.has(*date))
            .map(|date| self.index(date))
            .collect()
    }
}

/// A conversation of the year: its part of the year, and all of its records.
struct Talk<'a> {
    row: &'a SpendSession,
    whole: &'a LedgerSession,
}

impl Talk<'_> {
    fn project(&self) -> Option<ProjectId> {
        let project = self.row.session.project.as_ref()?;
        Some(ProjectId::new(project, self.row.agent))
    }
}

/// The first of the greatest.
fn first_top<T>(items: impl IntoIterator<Item = T>, key: impl Fn(&T) -> i64) -> Option<T> {
    let mut best: Option<T> = None;
    for item in items {
        if best.as_ref().is_none_or(|held| key(&item) > key(held)) {
            best = Some(item);
        }
    }
    best
}

impl YearStory {
    /// None for a year without usage.
    #[allow(clippy::too_many_lines)]
    pub fn build(
        recap: &Recap,
        ledgers: &Ledgers,
        paid: Option<f64>,
        language: &str,
        now: Instant,
        calendar: LedgerCalendar,
    ) -> Option<Self> {
        let RecapPeriod::Year(year) = recap.period else {
            return None;
        };
        let best = recap.busiest_day.as_ref().filter(|_| !recap.is_empty())?;
        let place = Year { recap, calendar };
        let summed = |from: NaiveDate, days: usize, sources: &Ledgers| {
            let bounds = Bounds {
                from: calendar.day(from),
                until: from
                    .checked_add_days(Days::new(days as u64))
                    .and_then(|until| calendar.day(until)),
            };
            SpendSummary::of(sources, bounds, now, calendar, &BTreeSet::new())
        };

        // The ledgers the year is made of, as the recap counts them.
        let sources: Ledgers = ledgers
            .iter()
            .filter(|(agent, ledger)| {
                ledger.origin.supports_token_spend()
                    && recap.agents.iter().any(|row| row.agent == **agent)
            })
            .map(|(agent, ledger)| (*agent, ledger.clone()))
            .collect();
        let summary = summed(recap.start, recap.elapsed_days, &sources);

        // Models, by the name they are shown under.
        let mut model_months: BTreeMap<&str, [i64; 12]> = BTreeMap::new();
        let mut model_days: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
        let mut tally = TokenTally::default();
        for ledger in sources.values() {
            for day in ledger.days.iter().filter(|day| day.tokens > 0) {
                let date = place.date(day.date);
                if !place.has(date) {
                    continue;
                }
                tally = tally + day.tally.clone();
                for (raw, tokens) in day.models.iter().filter(|(_, tokens)| **tokens > 0) {
                    let name = ledger.model_names.get(raw).unwrap_or(raw).as_str();
                    let months = model_months.entry(name).or_default();
                    if let Some(month) = months.get_mut(date.month0() as usize) {
                        *month = adding_tokens(*month, *tokens);
                    }
                    model_days
                        .entry(name)
                        .or_default()
                        .insert(place.index(date));
                }
            }
        }
        let models: Vec<Model> = recap
            .models
            .iter()
            .map(|model| Model {
                name: model.name.clone(),
                mark: Some(crate::spend::mark(&model.name)).filter(|mark| *mark != "line-cpu"),
                tokens: model.tokens,
                days: model_days.get(model.name.as_str()).map_or(0, BTreeSet::len),
                months: model_months
                    .get(model.name.as_str())
                    .copied()
                    .unwrap_or_default()
                    .to_vec(),
                cost: model.cost,
            })
            .collect();
        // The heavier of the year where two did the same.
        let leaders = (0..12)
            .map(|month| {
                let of = |model: &Model| model.months.get(month).copied().unwrap_or_default();
                first_top(&models, |model| of(model))
                    .filter(|model| of(model) > 0)
                    .map(|model| Leader {
                        name: model.name.clone(),
                        mark: model.mark,
                        tokens: of(model),
                    })
            })
            .collect();

        let tools: Vec<Tool> = recap
            .agents
            .iter()
            .map(|row| {
                let mut months = vec![0; 12];
                for day in sources.get(&row.agent).iter().flat_map(|own| &own.days) {
                    let date = place.date(day.date);
                    if let Some(month) = months
                        .get_mut(date.month0() as usize)
                        .filter(|_| place.has(date))
                    {
                        *month = adding_tokens(*month, day.tokens);
                    }
                }
                Tool {
                    name: row.agent.name().into(),
                    mark: row.agent.icon(),
                    tokens: row.tokens,
                    days: row.active_dates.len(),
                    months,
                    first: row
                        .active_dates
                        .first()
                        .map_or(0, |date| place.index(*date)),
                }
            })
            .collect();
        let mut tools_by_day: BTreeMap<NaiveDate, usize> = BTreeMap::new();
        for date in recap.agents.iter().flat_map(|row| &row.active_dates) {
            *tools_by_day.entry(*date).or_default() += 1;
        }

        // Sessions and projects by the days they have work on. The summary
        // leaves the quarter-hours out of its rows.
        let whole: BTreeMap<(SpendAgent, &str), &LedgerSession> = sources
            .iter()
            .flat_map(|(agent, ledger)| {
                let own = ledger.sessions.iter();
                own.map(move |session| ((*agent, session.id.as_str()), session))
            })
            .collect();
        let talks: Vec<Talk> = summary
            .sessions
            .iter()
            .map(|row| Talk {
                row,
                whole: whole
                    .get(&(row.agent, row.session.id.as_str()))
                    .copied()
                    .unwrap_or(&row.session),
            })
            .collect();
        let mut sessions_by_day: BTreeMap<usize, usize> = BTreeMap::new();
        let mut project_days: BTreeMap<ProjectId, BTreeSet<usize>> = BTreeMap::new();
        for talk in &talks {
            let worked = place.days_of(talk.whole);
            for day in &worked {
                *sessions_by_day.entry(*day).or_default() += 1;
            }
            if let Some(project) = talk.project() {
                project_days.entry(project).or_default().extend(worked);
            }
        }
        let used: Vec<_> = summary
            .projects
            .iter()
            .filter(|project| project.tokens > 0)
            .collect();
        let names: BTreeMap<&ProjectId, &str> = used
            .iter()
            .map(|project| (&project.id, project.name.as_str()))
            .collect();
        let mut counts: Vec<usize> = recap
            .days
            .iter()
            .enumerate()
            .filter(|(_, day)| day.tokens > 0)
            .filter_map(|(at, _)| sessions_by_day.get(&at).copied())
            .collect();
        counts.sort_unstable();

        // The busiest day, summed up on its own by the same rules.
        let best_day = summed(best.date, 1, &sources);
        let best_hour = first_top(&best_day.hours, |(_, tokens)| **tokens)
            .filter(|_| !best_day.has_aggregate_timing)
            .map(|(hour, _)| *hour);
        let best_model = best_day.models.first();

        let since = chrono::DateTime::from_timestamp(PUBLISHED, 0).map(|at| place.date(at));
        let mut heavy: Vec<_> = recap
            .days
            .iter()
            .filter(|day| day.tokens > 0 && since.is_none_or(|since| day.date >= since))
            .collect();
        heavy.sort_by_key(|day| (std::cmp::Reverse(day.tokens), day.date));
        let busiest = heavy
            .into_iter()
            .take(10)
            .filter_map(|day| {
                let one = summed(day.date, 1, &sources);
                (!one.has_aggregate_timing).then(|| Busy {
                    at: place.index(day.date),
                    hours: (0..24)
                        .map(|hour| one.hours.get(&hour).copied().unwrap_or_default())
                        .collect(),
                })
            })
            .collect();

        Some(Self {
            year,
            length: recap
                .start
                .checked_add_months(Months::new(12))
                .map_or(365, |end| (end - recap.start).num_days()),
            until: recap.elapsed_days,
            begin: recap.records_begin.map_or(0, |date| place.index(date)),
            tokens: recap.tokens,
            days: recap.days.iter().map(|day| day.tokens).collect(),
            before: before(recap),
            parts: (tally.checked_total() == Some(recap.tokens)).then_some(Parts {
                read: tally.cache_read,
                write: tally.cache_write,
                fresh: tally.input,
                output: tally.output,
            }),
            sessions: recap.sessions,
            usual_sessions: counts.get(counts.len() / 2).copied(),
            streak: recap.longest_streak,
            best: Best {
                at: place.index(best.date),
                tokens: best.tokens,
                sessions: best_day.sessions.len(),
                hour: best_hour,
                cost: best.cost,
                model: best_model.map(|model| model.name.clone()),
                model_share: best_model.map(|model| model.share),
                project: best_day
                    .projects
                    .iter()
                    .find(|project| project.tokens > 0)
                    .and_then(|project| names.get(&project.id))
                    .map(|name| (*name).to_owned()),
            },
            busiest,
            hours: recap.hours.clone(),
            persona: recap.persona.map(|persona| match persona {
                Persona::NightOwl => "nightOwl",
                Persona::EarlyBird => "earlyBird",
                Persona::DayShift => "dayShift",
                Persona::AllDay => "allDay",
            }),
            late: late(&place, &sources, &talks),
            model_count: models.len(),
            leaders,
            together: tools_by_day.values().filter(|count| **count > 1).count(),
            projects: used
                .iter()
                .take(LISTED)
                .map(|project| Project {
                    name: project.name.clone(),
                    tokens: project.tokens,
                    sessions: project.sessions,
                    days: project_days.get(&project.id).map_or(0, BTreeSet::len),
                })
                .collect(),
            project_count: used.len(),
            project_tokens: used
                .iter()
                .fold(0, |sum, project| adding_tokens(sum, project.tokens)),
            cost: recap.cost,
            cost_is_partial: recap.unpriced_tokens > 0,
            saved: recap.cache_savings,
            cache_hit: recap.cache_hit_rate,
            paid,
            milestones: milestones(&place, &models, &model_days, &tools, &talks, &names),
            holidays: holidays(year, language)
                .into_iter()
                .filter(|holiday| recap.days.get(holiday.at).is_some_and(|day| day.tokens > 0))
                .collect(),
            tools,
            models: models.into_iter().take(LISTED).collect(),
        })
    }
}

/// By the average day, so that a year that started in June is not half a year.
fn before(recap: &Recap) -> Option<Before> {
    let tokens = recap.previous_tokens.filter(|tokens| *tokens > 0)?;
    let days = recap.previous_days.filter(|days| *days > 0)?;
    let observed = recap.observed_days();
    let average = tokens as f64 / days as f64;
    (observed > 0).then_some(Before {
        tokens,
        days,
        change: recap.tokens as f64 / observed as f64 / average - 1.,
    })
}

fn late(place: &Year, sources: &Ledgers, talks: &[Talk]) -> Option<Late> {
    place.recap.hours.as_ref()?;
    let worked = sources
        .values()
        .flat_map(|ledger| instants(ledger, |at| place.has(place.date(at))))
        .collect();
    let mut latest = stretches(worked, place.calendar);
    // One that went on past noon is not told as a night.
    latest.retain(|stretch| stretch.end_minute < 36 * 60);
    latest.sort_by_key(|stretch| std::cmp::Reverse(stretch.end_minute));
    latest.truncate(4);
    let top: Vec<Night> = latest
        .into_iter()
        .map(|stretch| {
            let inside = |start: Instant, tokens: i64| {
                tokens > 0
                    && start + TimeDelta::minutes(15) > stretch.first
                    && start <= stretch.last
            };
            Night {
                at: place.index(place.date(stretch.last)),
                minute: stretch.end_minute,
                from: stretch.end_minute - (stretch.last - stretch.first).num_minutes(),
                tokens: sources
                    .values()
                    .filter(|ledger| !ledger.has_aggregate_timing)
                    .flat_map(|ledger| &ledger.slots)
                    .filter(|slot| inside(slot.start, slot.tokens))
                    .fold(0, |sum, slot| adding_tokens(sum, slot.tokens)),
                sessions: talks
                    .iter()
                    .filter(|talk| {
                        let mut slots = talk.whole.slots.iter();
                        slots.any(|slot| inside(slot.start, slot.tokens))
                    })
                    .count(),
            }
        })
        .collect();
    (!top.is_empty()).then_some(Late {
        nights: place.recap.late_nights,
        top,
    })
}

/// Round amounts a year can pass: 1, 2 and 5 of each power of ten.
fn rounds(limit: i64, least: i64) -> Vec<i64> {
    let mut result = Vec::new();
    let mut power = least;
    while power <= limit && power < i64::MAX / 10 {
        result.extend([1, 2, 5].map(|n| n * power).iter().filter(|n| **n <= limit));
        power *= 10;
    }
    result
}

/// Candidates in the order of what a year is remembered by; the first seven on
/// days of their own are kept.
fn milestones(
    place: &Year,
    models: &[Model],
    model_days: &BTreeMap<&str, BTreeSet<usize>>,
    tools: &[Tool],
    talks: &[Talk],
    names: &BTreeMap<&ProjectId, &str>,
) -> Vec<Milestone> {
    let recap = place.recap;
    let Some(first) = recap.days.iter().position(|day| day.tokens > 0) else {
        return Vec::new();
    };
    let stop = |kind, at| Milestone {
        kind,
        at,
        name: None,
        count: None,
        month: None,
    };
    let project = |talk: &Talk| {
        let name = names.get(&talk.project()?)?;
        Some((*name).to_owned())
    };
    let mut sum = 0;
    let running: Vec<i64> = recap
        .days
        .iter()
        .map(|day| {
            sum = adding_tokens(sum, day.tokens);
            sum
        })
        .collect();
    let amount = |goal: i64| {
        let at = running.iter().position(|sum| *sum >= goal)?;
        Some(Milestone {
            count: Some(goal),
            ..stop(MilestoneKind::Tokens, at)
        })
    };
    let begun = |talk: &Talk| place.date(talk.row.session.start);
    let mut started: Vec<&Talk> = talks.iter().filter(|talk| place.has(begun(talk))).collect();
    started.sort_by_key(|talk| talk.row.session.start);

    let mut wanted = vec![Milestone {
        name: started
            .first()
            .filter(|talk| place.index(begun(talk)) == first)
            .and_then(|talk| project(talk)),
        ..stop(MilestoneKind::First, first)
    }];
    let goals = rounds(recap.tokens, 1_000_000);
    let mut goals = goals.into_iter().rev().take(9);
    wanted.extend(goals.next().and_then(amount));
    // One that was not there from the start. The first weeks of the records
    // say nothing about when anything began.
    let settled = first + 14;
    for model in models.iter().take(3) {
        let leads = (0..12).find(|month| {
            let of = |model: &Model| model.months.get(*month).copied().unwrap_or_default();
            of(model) > 0 && models.iter().all(|other| of(other) <= of(model))
        });
        let day = model_days
            .get(model.name.as_str())
            .and_then(BTreeSet::first)
            .filter(|day| **day >= settled);
        if let (Some(month), Some(day)) = (leads, day) {
            wanted.push(Milestone {
                name: Some(model.name.clone()),
                month: Some(month),
                ..stop(MilestoneKind::Model, *day)
            });
        }
    }
    for tool in tools.iter().take(3).filter(|tool| tool.first >= settled) {
        wanted.push(Milestone {
            name: Some(tool.name.clone()),
            ..stop(MilestoneKind::Tool, tool.first)
        });
    }
    if let Some(largest) = first_top(talks, |talk| talk.row.session.tokens) {
        if let Some(at) = place.days_of(largest.whole).last() {
            wanted.push(Milestone {
                name: project(largest),
                count: Some(largest.row.session.tokens),
                ..stop(MilestoneKind::Longest, *at)
            });
        }
    }
    let count = rounds(started.len() as i64, 100).pop();
    if let Some((count, talk)) =
        count.and_then(|count| Some((count, started.get(usize::try_from(count - 1).ok()?)?)))
    {
        wanted.push(Milestone {
            count: Some(count),
            ..stop(MilestoneKind::Sessions, place.index(begun(talk)))
        });
    }
    wanted.extend(goals.filter_map(amount));

    let mut taken = BTreeSet::new();
    let mut kept: Vec<Milestone> = wanted
        .into_iter()
        .filter(|stop| taken.insert(stop.at))
        .take(MOST_MILESTONES)
        .collect();
    kept.sort_by_key(|stop| stop.at);
    kept
}

/// The lunar New Year's Eve only where it is a holiday, which the reader's
/// language decides.
fn holidays(year: i32, language: &str) -> Vec<Holiday> {
    let day = |month, day| {
        let first = NaiveDate::from_ymd_opt(year, 1, 1)?;
        let date = NaiveDate::from_ymd_opt(year, month, day)?;
        usize::try_from((date - first).num_days()).ok()
    };
    let eve = usize::try_from(year - 2020)
        .ok()
        .and_then(|at| LUNAR_EVES.get(at))
        .filter(|_| matches!(language, "zh-Hans" | "zh-Hant" | "ko"));
    [
        (HolidayName::LunarNewYearsEve, eve.copied()),
        (HolidayName::NewYearsDay, Some(0)),
        (HolidayName::Christmas, day(12, 25)),
    ]
    .into_iter()
    .filter_map(|(name, at)| Some(Holiday { name, at: at? }))
    .collect()
}

#[cfg(test)]
#[path = "year_story_tests.rs"]
mod tests;
