//! What each card draws: texts ready to set, shares for bars and tones by
//! name. The window places them as the Mac's card views do.
use super::{
    data::{self, Kind, Mark, Persona, first_top, weekday_index},
    deck::{CardKind, Change, Deck, Segment, mark, marked},
    format::{Figure, percent, percent_figure},
};
use crate::spend;
use chrono::{Datelike, Days, NaiveDate};
use pulse_spend::SpendAgent;
use serde::Serialize;

/// One line of a list: a model, a tool, a project, a week, a tile.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub name: String,
    pub text: String,
    pub note: String,
    pub fraction: f64,
    /// A colour or a role the window knows by name.
    pub tone: String,
    pub icon: String,
    /// Shown in the icon's place for a name with no mark.
    pub letter: String,
    /// One per day or month of a tool's strip.
    pub marks: Vec<String>,
}

/// One bar, dot, segment or axis label.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Bar {
    pub label: String,
    /// None is a point with no figure, drawn as such and never as zero.
    pub fraction: Option<f64>,
    pub tone: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Block {
    pub title: String,
    pub note: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Chart {
    pub title: String,
    pub note: String,
    pub bars: Vec<Bar>,
    pub axis: Vec<Bar>,
}

/// A figure under a label.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Tile {
    pub tone: String,
    pub label: String,
    pub value: String,
    pub unit: String,
    pub note: String,
}

/// One square of a calendar.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Cell {
    /// 0 for a place with no day.
    pub day: u32,
    /// "blank", "before" (the records), "quiet" or "used".
    pub kind: String,
    /// The step of the colour, 0 to 4.
    pub heat: u32,
    pub busiest: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Grid {
    pub title: String,
    pub note: String,
    pub headings: Vec<String>,
    pub cells: Vec<Cell>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Money {
    pub label: String,
    pub value: String,
    pub line: Vec<Option<f64>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rhythm {
    pub title: String,
    pub peak: String,
    /// 24 shares of the busiest hour; "lit" marks the busiest four.
    pub hours: Vec<Bar>,
    pub persona: String,
    pub line: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Cache {
    pub title: String,
    pub value: String,
    pub saved: Vec<Segment>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Busiest {
    pub title: String,
    pub day: String,
    pub figure: Figure,
    pub cost: String,
    pub bars: Vec<Bar>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Poster {
    pub label: String,
    pub persona: String,
    /// "nightOwl" draws a moon, the others a sun.
    pub persona_kind: String,
    pub kicker: String,
    pub total: Figure,
    pub change: Option<Change>,
    pub summary: String,
    pub money: Option<Money>,
    pub payback: Option<Tile>,
    pub paid_share: f64,
    pub calendar: Option<Grid>,
    /// A week's seven days in its own order: a heading and a cell for each.
    pub week: Option<Grid>,
    pub months: Option<Chart>,
    pub rhythm: Option<Rhythm>,
    pub models: Option<Block>,
    pub agents: Option<Block>,
    pub cache: Option<Cache>,
    pub streak: Option<Tile>,
    pub busiest: Option<Busiest>,
    pub projects: Option<Block>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Opener {
    pub big: String,
    /// The year, or for a day or a week the year and month.
    pub year: String,
    /// A day's, else "".
    pub weekday: String,
    pub line: String,
    pub headline: String,
    pub lead: Option<Row>,
    pub tiles: Vec<Row>,
    pub summary: Tile,
    pub roster: Block,
    pub more: Option<Row>,
    pub turn: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hero {
    pub line: String,
    pub total: Figure,
    pub change: String,
    pub tokens: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Active {
    pub label: String,
    pub number: String,
    pub total: String,
    pub segments: usize,
    pub filled: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Chain {
    pub label: String,
    pub number: String,
    pub unit: String,
    pub days: Vec<bool>,
    pub first: String,
    pub last: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Tiles {
    pub active: Active,
    pub streak: Option<Chain>,
    pub busiest: Option<Tile>,
}

/// Weekdays against the weekend. The window writes `name` in a wide part of
/// the bar and `text` in a narrow one.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Split {
    pub title: String,
    pub note: String,
    pub parts: Vec<Row>,
    pub left: String,
    pub right: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Calendar {
    pub hero: Hero,
    pub grid: Grid,
    pub tiles: Tiles,
    pub weeks: Option<Block>,
    pub split: Option<Split>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct YearCalendar {
    pub hero: Hero,
    pub title: String,
    pub note: String,
    /// Each with the month's name as its title and no headings.
    pub months: Vec<Grid>,
    pub tiles: Tiles,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Months {
    pub title: String,
    pub name: String,
    pub rows: Vec<Row>,
    pub split: Option<Split>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timetable {
    pub peak: Figure,
    pub persona: String,
    pub line: String,
    /// The dial and the bars: 24 shares of the busiest hour.
    pub hours: Vec<f64>,
    pub peak_hour: u32,
    pub stats: Vec<Tile>,
    pub quarters: Option<Block>,
    pub bars: Chart,
    pub week: Option<Chart>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Payback {
    pub line: String,
    pub cost: String,
    pub label: String,
    pub multiple: String,
    pub ratio: String,
    pub paid: Row,
    pub used: Row,
    pub segments: Vec<Bar>,
    pub ticks: Vec<Bar>,
    pub tiles: Vec<Tile>,
    pub cache: Option<Block>,
    pub models: Option<Block>,
    pub daily: Option<Chart>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ScoreCell {
    pub figure: Figure,
    /// The unit is a word, set lighter than a sign or a myriad.
    pub word: bool,
    pub label: String,
    /// "pips", "note", "hours", "meter" or "".
    pub picture: String,
    pub bars: Vec<Bar>,
    pub note: String,
    pub meter: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scorecard {
    pub headline: Vec<Vec<Segment>>,
    pub total: Figure,
    pub total_label: String,
    pub change: String,
    pub money: Option<Money>,
    pub cells: Vec<ScoreCell>,
    pub strip: Option<Chart>,
    pub tools: Option<Block>,
    pub model: Option<Row>,
    pub persona: Option<Row>,
    pub notes: Vec<String>,
    pub closing: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub id: String,
    /// The name the picture is saved under.
    pub file: String,
    /// "2 / 6" under the card in the window.
    pub caption: String,
    /// "01 / 05" on the card.
    pub page: String,
    pub stamp: String,
    pub footnotes: Vec<String>,
    pub poster: Option<Box<Poster>>,
    pub opener: Option<Box<Opener>>,
    pub calendar: Option<Box<Calendar>>,
    pub year_calendar: Option<Box<YearCalendar>>,
    pub months: Option<Box<Months>>,
    pub timetable: Option<Box<Timetable>>,
    pub payback: Option<Box<Payback>>,
    pub scorecard: Option<Box<Scorecard>>,
}

fn row(name: impl Into<String>, text: impl Into<String>) -> Row {
    Row {
        name: name.into(),
        text: text.into(),
        ..Row::default()
    }
}

fn bar(fraction: f64, tone: &str) -> Bar {
    Bar {
        label: String::new(),
        fraction: Some(fraction),
        tone: tone.into(),
    }
}

fn label(text: impl Into<String>) -> Bar {
    Bar {
        label: text.into(),
        ..Bar::default()
    }
}

fn of(part: i64, top: i64) -> f64 {
    if top > 0 {
        (part as f64 / top as f64).clamp(0., 1.)
    } else {
        0.
    }
}

/// The colour step of a day: the last is for the busiest only.
pub fn heat(tokens: i64, maximum: i64) -> u32 {
    if maximum <= 0 {
        0
    } else if tokens >= maximum {
        4
    } else {
        ((of(tokens, maximum) * 4.) as u32).min(3)
    }
}

fn icon(agent: SpendAgent) -> String {
    agent.icon().unwrap_or_default().into()
}

fn letter(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "•".into(), |c| c.to_uppercase().collect())
}

fn tool(agent: SpendAgent) -> Row {
    Row {
        icon: icon(agent),
        letter: letter(agent.name()),
        ..row(agent.name(), "")
    }
}

fn model_row(name: &str, text: String) -> Row {
    let mark = spend::mark(name);
    Row {
        icon: if mark == "line-cpu" {
            String::new()
        } else {
            mark.into()
        },
        letter: letter(name),
        ..row(name, text)
    }
}

fn persona_kind(persona: Persona) -> &'static str {
    match persona {
        Persona::NightOwl => "nightOwl",
        Persona::EarlyBird => "earlyBird",
        Persona::DayShift => "dayShift",
        Persona::AllDay => "allDay",
    }
}

const RANKS: [&str; 5] = ["lime", "ink", "third", "fourth", "fifth"];

impl Deck<'_> {
    fn persona_title(&self) -> String {
        self.recap.persona.map_or_else(String::new, |persona| {
            self.format.say(match persona {
                Persona::NightOwl => "Night owl",
                Persona::EarlyBird => "Early bird",
                Persona::DayShift => "Day shift",
                Persona::AllDay => "Mixed hours",
            })
        })
    }

    fn maximum(&self) -> i64 {
        self.recap
            .days
            .iter()
            .map(|day| day.tokens)
            .max()
            .unwrap_or(0)
    }

    /// The squares of one month, Monday first, in whole weeks. A day the
    /// recap does not hold, still to come, is blank.
    fn month_cells(&self, first: NaiveDate) -> Vec<Cell> {
        let recap = self.recap;
        let maximum = self.maximum();
        let busiest = recap.busiest_day.as_ref().map(|day| day.date);
        let blank = || Cell {
            kind: "blank".into(),
            ..Cell::default()
        };
        let mut cells: Vec<Cell> = (0..weekday_index(first)).map(|_| blank()).collect();
        for number in 1..=data::days_in_month(first) {
            let day = first
                .with_day(number)
                .and_then(|date| recap.days.iter().find(|day| day.date == date));
            cells.push(day.map_or_else(blank, |day| {
                let used = day.tokens > 0;
                Cell {
                    day: number,
                    kind: if recap.is_before_records(day.date) {
                        "before"
                    } else if used {
                        "used"
                    } else {
                        "quiet"
                    }
                    .into(),
                    heat: if used { heat(day.tokens, maximum) } else { 0 },
                    busiest: used && Some(day.date) == busiest,
                    text: if used {
                        self.format.tokens(day.tokens).text()
                    } else {
                        String::new()
                    },
                }
            }));
        }
        while cells.len() % 7 != 0 {
            cells.push(blank());
        }
        cells
    }

    fn months_bars(&self) -> Vec<Bar> {
        let recap = self.recap;
        let maximum = recap.months.iter().map(|m| m.tokens).max().unwrap_or(0);
        let busiest = first_top(recap.months.iter().map(|m| m.tokens));
        recap
            .months
            .iter()
            .enumerate()
            .map(|(index, month)| {
                let unseen = recap.is_month_unrecorded(index);
                Bar {
                    label: self.format.short_month(month.month),
                    fraction: (!unseen).then(|| of(month.tokens, maximum)),
                    tone: if Some(index) == busiest {
                        "best"
                    } else {
                        "rest"
                    }
                    .into(),
                }
            })
            .collect()
    }

    /// A week's days as the poster draws them in a row.
    fn week_grid(&self) -> Grid {
        let recap = self.recap;
        let format = self.format;
        let maximum = self.maximum();
        let busiest = recap.busiest_day.as_ref().map(|day| day.date);
        let names = format.weekday_headings();
        let dates = (0..7).filter_map(|index| recap.start.checked_add_days(Days::new(index)));
        let (headings, cells) = dates
            .map(|date| {
                let day = recap.days.iter().find(|day| day.date == date);
                let tokens = day.map_or(0, |day| day.tokens);
                let kind = match day {
                    // Still to come in a running week: not a quiet day.
                    None => "toCome",
                    Some(_) if recap.is_before_records(date) => "before",
                    Some(_) if tokens > 0 => "used",
                    Some(_) => "quiet",
                };
                let used = kind == "used";
                (
                    names.get(weekday_index(date)).cloned().unwrap_or_default(),
                    Cell {
                        day: date.day(),
                        kind: kind.into(),
                        heat: if used { heat(tokens, maximum) } else { 0 },
                        busiest: used && Some(date) == busiest,
                        text: String::new(),
                    },
                )
            })
            .unzip();
        Grid {
            title: format.say("Every day"),
            note: format.say("Darker days used more"),
            headings,
            cells,
        }
    }

    /// Up to two tools by name and the others together, or three.
    fn leading_tools(&self) -> Vec<(String, f64)> {
        let agents = &self.recap.agents;
        let named = if agents.len() > 3 { 2 } else { agents.len() };
        let mut list: Vec<(String, f64)> = agents
            .iter()
            .take(named)
            .map(|agent| (agent.agent.name().into(), agent.share))
            .collect();
        if agents.len() > 3 {
            let rest = agents.iter().skip(2).map(|agent| agent.share).sum();
            list.push((self.format.say("Other"), rest));
        }
        list
    }

    fn poster(&self) -> Poster {
        let recap = self.recap;
        let format = self.format;
        let kind = data::kind(recap.period);

        // A day is its own one active day: only the sessions are said.
        let mut summary = Vec::new();
        if kind != Kind::Day {
            summary.push(
                self.active_days_line()
                    .into_iter()
                    .map(|part| part.text)
                    .collect::<String>(),
            );
        }
        summary.push(format.sessions(recap.sessions as i64));
        if let Some(per_day) = self.tokens_per_day().filter(|n| *n > 0) {
            summary.push(format.fill("%@ a day on average", &[&format.tokens(per_day).text()]));
        }

        let money = recap.cost.map(|cost| Money {
            label: format.say("Estimated at API prices"),
            value: format.money(cost),
            line: scaled(&self.cost_series()),
        });
        let payback = self.payback.map(|payback| Tile {
            tone: "lime".into(),
            label: format.say("Subscription payback"),
            value: super::format::multiple(payback.multiple()),
            unit: "×".into(),
            note: format.fill(
                "Paid %@ · used %@",
                &[&format.money(payback.paid()), &format.money(payback.used)],
            ),
        });

        let has_hours = recap.hours.is_some() && recap.peak_hour.is_some();
        let every_day = || (format.say("Every day"), format.say("Darker days used more"));
        let calendar = (kind == Kind::Month).then(|| {
            let (title, note) = every_day();
            Grid {
                title,
                note,
                headings: format.weekday_headings(),
                cells: self.month_cells(recap.start),
            }
        });
        let week = (kind == Kind::Week).then(|| self.week_grid());
        let months = (kind == Kind::Year).then(|| Chart {
            title: format.say("Month by month"),
            bars: self.months_bars(),
            ..Chart::default()
        });
        let window = recap.busiest_hours();
        let rhythm = recap.hours.as_ref().filter(|_| has_hours).map(|hours| {
            let top = hours.iter().copied().max().unwrap_or(0);
            Rhythm {
                title: format.say("Rhythm of the day"),
                peak: recap.peak_hour.map_or_else(String::new, |peak| {
                    format.fill("Peak %@", &[&format.hour_label(peak)])
                }),
                hours: hours
                    .iter()
                    .enumerate()
                    .map(|(hour, tokens)| {
                        let lit =
                            window.is_some_and(|(start, _)| (hour as u32 + 24 - start) % 24 < 4);
                        bar(of(*tokens, top), if lit { "lit" } else { "rest" })
                    })
                    .collect(),
                persona: recap.persona.map(persona_kind).unwrap_or_default().into(),
                line: window.map_or_else(String::new, |(start, share)| {
                    format.fill(
                        "%@ of it came between %@ and %@.",
                        &[
                            &percent(share),
                            &format.hour_label(start),
                            &format.hour_label((start + 4) % 24),
                        ],
                    )
                }),
            }
        });

        let models = (!recap.models.is_empty()).then(|| {
            let top = recap
                .models
                .first()
                .map_or(0., |model| model.share)
                .max(0.0001);
            Block {
                title: format.say("Model ranking"),
                note: format.say("By token share"),
                rows: recap
                    .models
                    .iter()
                    .take(5)
                    .enumerate()
                    .map(|(index, model)| Row {
                        note: format!("{:02}", index + 1),
                        fraction: model.share / top,
                        tone: RANKS.get(index).copied().unwrap_or("fifth").into(),
                        ..row(&model.name, percent(model.share))
                    })
                    .collect(),
            }
        });
        let agents = (!recap.agents.is_empty()).then(|| Block {
            title: format.say("By agent"),
            note: format.agents(recap.agents.len()),
            rows: self
                .leading_tools()
                .into_iter()
                .zip(["lime", "ink", "pale"])
                .map(|((name, share), tone)| Row {
                    fraction: share,
                    tone: tone.into(),
                    ..row(name, percent(share))
                })
                .collect(),
        });
        let cache = recap.cache_hit_rate.map(|rate| Cache {
            title: format.say("Cache hit"),
            value: percent(rate),
            saved: self.cache_savings().map_or_else(Vec::new, |saved| {
                marked(&format.fill(
                    "Reading repeated context from the cache took about %@ off the API price",
                    &[&mark(&format.money(saved))],
                ))
            }),
        });
        let streak = self.streak().map(|(days, current)| Tile {
            label: format.say(if current {
                "Current streak"
            } else {
                "Longest streak"
            }),
            value: days.to_string(),
            unit: format.days_unit(days),
            note: if current {
                format.fill(
                    "Still going · longest %@",
                    &[&format.fill("%@ days", &[&recap.longest_streak.to_string()])],
                )
            } else {
                String::new()
            },
            ..Tile::default()
        });
        // A day's busiest day is the day itself.
        let shown = recap.busiest_day.as_ref().filter(|_| kind != Kind::Day);
        let busiest = shown.map(|day| {
            let observed: Vec<_> = recap.observed().collect();
            let at = observed
                .iter()
                .position(|d| d.date == day.date)
                .unwrap_or(0);
            let start = at.saturating_sub(5).min(observed.len().saturating_sub(7));
            let near: Vec<_> = observed.iter().skip(start).take(7).collect();
            let top = near.iter().map(|d| d.tokens).max().unwrap_or(0);
            Busiest {
                title: format.say("Busiest day"),
                day: format.day_and_weekday(day.date),
                figure: format.tokens(day.tokens),
                cost: day.cost.map_or_else(String::new, |cost| format.money(cost)),
                bars: near
                    .iter()
                    .map(|d| {
                        bar(
                            of(d.tokens, top),
                            if d.date == day.date { "lime" } else { "pale" },
                        )
                    })
                    .collect(),
            }
        });
        let projects = (!recap.projects.is_empty()).then(|| Block {
            title: format.say("Top projects"),
            note: String::new(),
            rows: recap
                .projects
                .iter()
                .take(3)
                .enumerate()
                .map(|(index, project)| Row {
                    note: format.sessions(project.sessions),
                    ..row(
                        self.project_name(index, &project.name),
                        percent(project.share),
                    )
                })
                .collect(),
        });

        Poster {
            label: self.period_label(),
            persona: self.persona_title(),
            persona_kind: recap.persona.map(persona_kind).unwrap_or_default().into(),
            kicker: self.worked_through(),
            total: self.total(),
            change: self.change(),
            summary: summary.join("  ·  "),
            money,
            paid_share: self
                .payback
                .map_or(0., |payback| (payback.paid() / payback.used).min(1.)),
            payback,
            calendar,
            week,
            months,
            rhythm,
            models,
            agents,
            cache,
            streak,
            busiest,
            projects,
        }
    }

    fn opener(&self) -> Opener {
        let recap = self.recap;
        let format = self.format;
        let kind = data::kind(recap.period);
        let count = recap.agents.len();
        // In one day "used 1 day" says nothing.
        let is_day = kind == Kind::Day;
        let lead = recap.agents.first().map(|agent| Row {
            note: if is_day {
                format.say("Top tool")
            } else {
                format.fill(
                    "Used %@ · top tool",
                    &[&format.days(agent.active_dates.len())],
                )
            },
            fraction: agent.share,
            text: percent_figure(agent.share).number,
            ..tool(agent.agent)
        });
        let tiles = recap
            .agents
            .iter()
            .take(4)
            .enumerate()
            .skip(1)
            .map(|(index, agent)| Row {
                note: format!("{:02}", index + 1),
                text: percent(agent.share),
                ..tool(agent.agent)
            })
            .collect();
        let rows = recap
            .agents
            .iter()
            .take(5)
            .enumerate()
            .map(|(index, agent)| Row {
                // A day has no count of days: each tool's tokens instead.
                text: if is_day {
                    format.tokens(agent.tokens).text()
                } else {
                    format.days(agent.active_dates.len())
                },
                note: percent(agent.share),
                tone: if index == 0 { "lead" } else { "" }.into(),
                marks: if agent.active_dates.is_empty() {
                    Vec::new()
                } else {
                    recap
                        .marks(agent)
                        .into_iter()
                        .map(|mark| {
                            match mark {
                                Mark::Used => "used",
                                Mark::Other => "other",
                                Mark::QuietWeekend => "weekend",
                                Mark::Quiet => "quiet",
                                Mark::ToCome => "toCome",
                            }
                            .into()
                        })
                        .collect()
                },
                ..tool(agent.agent)
            })
            .collect();
        let rest: Vec<_> = recap.agents.iter().skip(5).collect();
        let more = (!rest.is_empty()).then(|| {
            let names: Vec<&str> = rest.iter().map(|agent| agent.agent.name()).collect();
            row(
                format.fill(
                    "%@ more: %@",
                    &[&rest.len().to_string(), &format.list(&names)],
                ),
                percent(rest.iter().map(|agent| agent.share).sum()),
            )
        });
        let (year_number, month) = (recap.start.year(), recap.start.month());
        let dotted = format!("{year_number}·{month:02}");
        let (big, year) = match kind {
            Kind::Day => (format!("{:02}", recap.start.day()), dotted),
            Kind::Week => {
                let last = recap
                    .start
                    .checked_add_days(Days::new(6))
                    .unwrap_or(recap.start);
                (
                    format!("{:02}–{:02}", recap.start.day(), last.day()),
                    dotted,
                )
            }
            Kind::Month => (format!("{month:02}"), year_number.to_string()),
            Kind::Year => (year_number.to_string(), String::new()),
        };
        Opener {
            big,
            year,
            weekday: if is_day {
                format.weekday_name(weekday_index(recap.start))
            } else {
                String::new()
            },
            line: self.opener_line(),
            headline: if count == 1 {
                format.say("One AI tool coded with you.")
            } else {
                format.fill("%@ AI tools coded with you.", &[&count.to_string()])
            },
            lead,
            tiles,
            summary: Tile {
                tone: "lime".into(),
                label: format.say("In all"),
                value: count.to_string(),
                unit: format.tools_unit(count),
                note: if is_day {
                    format.sessions(recap.sessions as i64)
                } else {
                    format.active_days(recap.active_days)
                },
            },
            roster: Block {
                title: format.say("Worked beside you"),
                note: format.say(match kind {
                    Kind::Year => "Which months · days used · token share",
                    Kind::Day => "Tokens · token share",
                    Kind::Week | Kind::Month => "Which days · days used · token share",
                }),
                rows,
            },
            more,
            turn: format.say("Turn the page to see what you made together"),
        }
    }

    fn hero(&self) -> Hero {
        let format = self.format;
        Hero {
            line: self.worked_through(),
            total: self.total(),
            change: self
                .change()
                .map_or_else(String::new, |change| change.text()),
            tokens: self.recap.cost.map_or_else(
                || "TOKENS".into(),
                |cost| format!("TOKENS · {}", format.money(cost)),
            ),
        }
    }

    fn tiles(&self) -> Tiles {
        let recap = self.recap;
        let format = self.format;
        let observed = recap.observed_days();
        // A month's days are the ring's segments; a year's are too many.
        let (segments, filled) = if self.is_year() {
            let share = recap.active_days as f64 / observed.max(1) as f64;
            let filled = if recap.active_days > 0 {
                ((share * 36.).round() as usize).max(1)
            } else {
                0
            };
            (36, filled)
        } else {
            (observed.max(1), recap.active_days)
        };
        Tiles {
            active: Active {
                label: format.say("Active days"),
                number: recap.active_days.to_string(),
                total: format!("/ {observed}"),
                segments,
                filled,
            },
            streak: recap.streak_chain().map(|chain| Chain {
                label: format.say("Longest streak"),
                number: recap.longest_streak.to_string(),
                unit: format.days_unit(recap.longest_streak),
                days: chain.days,
                first: format.short_day(chain.first),
                last: format.short_day(chain.last),
            }),
            busiest: recap
                .busiest_day
                .as_ref()
                .filter(|day| day.tokens > 0)
                .map(|day| {
                    let figure = format.tokens(day.tokens);
                    let mut note = format.day_and_weekday(day.date);
                    if let Some(cost) = day.cost {
                        note = format!("{note} · {}", format.money(cost));
                    }
                    Tile {
                        tone: "ink".into(),
                        label: format.say("Busiest day"),
                        value: figure.number,
                        unit: figure.unit,
                        note,
                    }
                }),
        }
    }

    fn split(&self) -> Option<Split> {
        let recap = self.recap;
        let format = self.format;
        let (week, end) = recap.work_split()?;
        let total = week.tokens + end.tokens;
        let part = |key: &str, tokens: i64, tone: &str| {
            let share = of(tokens, total);
            (tokens > 0).then(|| Row {
                fraction: share,
                tone: tone.into(),
                ..row(format.fill(key, &[&percent(share)]), percent(share))
            })
        };
        let side = |key: &str, split: data::Split| {
            if split.days > 0 {
                format.fill(key, &[&split.days.to_string(), &split.active.to_string()])
            } else {
                String::new()
            }
        };
        Some(Split {
            title: format.say("Weekdays and weekends"),
            note: (recap.active_days > 0)
                .then(|| total / recap.active_days as i64)
                .map_or_else(String::new, |average| {
                    format.fill(
                        "Average per active day: %@",
                        &[&format.tokens(average).text()],
                    )
                }),
            parts: [
                part("Weekdays %@", week.tokens, "ink"),
                part("Weekends %@", end.tokens, "lime"),
            ]
            .into_iter()
            .flatten()
            .collect(),
            left: side("%@ weekdays, used on %@ of them", week),
            right: side("%@ weekend days, used on %@ of them", end),
        })
    }

    fn calendar(&self) -> Calendar {
        let recap = self.recap;
        let format = self.format;
        let weeks = recap.weeks();
        let best = first_top(weeks.iter().map(|week| week.tokens));
        let top = weeks.iter().map(|week| week.tokens).max().unwrap_or(0);
        let block = (weeks.len() > 1).then(|| Block {
            title: format.say("By week"),
            note: best
                .and_then(|at| weeks.get(at))
                .map_or_else(String::new, |week| {
                    format.fill(
                        "Busiest week: %@",
                        &[&format.day_range(week.first, week.last)],
                    )
                }),
            rows: weeks
                .iter()
                .enumerate()
                .map(|(index, week)| Row {
                    fraction: of(week.tokens, top),
                    tone: if Some(index) == best { "best" } else { "" }.into(),
                    ..row(
                        format.day_range(week.first, week.last),
                        if week.tokens > 0 {
                            format.tokens(week.tokens).text()
                        } else {
                            "—".into()
                        },
                    )
                })
                .collect(),
        });
        Calendar {
            hero: self.hero(),
            grid: Grid {
                title: format.month_year(recap.start),
                note: format.say("Darker days used more · dashed days had none"),
                headings: format.weekday_headings(),
                cells: self.month_cells(recap.start),
            },
            tiles: self.tiles(),
            weeks: block,
            split: self.split(),
        }
    }

    fn year_calendar(&self) -> YearCalendar {
        let recap = self.recap;
        let format = self.format;
        YearCalendar {
            hero: self.hero(),
            title: format.year_name(recap.start.year()),
            note: format.say(if recap.records_begin.is_none() {
                "Darker days used more"
            } else {
                "Darker days used more · dashed days had none"
            }),
            months: (0..12)
                .filter_map(|index| recap.month_start(index))
                .map(|first| Grid {
                    title: format.month_name(first.month()),
                    cells: self.month_cells(first),
                    ..Grid::default()
                })
                .collect(),
            tiles: self.tiles(),
        }
    }

    fn months(&self) -> Months {
        let recap = self.recap;
        let format = self.format;
        let maximum = recap.months.iter().map(|m| m.tokens).max().unwrap_or(0);
        let busiest = first_top(recap.months.iter().map(|m| m.tokens));
        Months {
            title: format.say("Your busiest month"),
            name: busiest
                .and_then(|at| recap.months.get(at))
                .map_or_else(String::new, |month| format.month_name(month.month)),
            rows: recap
                .months
                .iter()
                .enumerate()
                .map(|(index, month)| {
                    let unseen = recap.is_month_unrecorded(index);
                    Row {
                        fraction: of(month.tokens, maximum),
                        tone: if unseen {
                            "toCome"
                        } else if Some(index) == busiest {
                            "best"
                        } else {
                            ""
                        }
                        .into(),
                        ..row(
                            format.short_month(month.month),
                            if unseen {
                                String::new()
                            } else {
                                format.tokens(month.tokens).text()
                            },
                        )
                    }
                })
                .collect(),
            split: self.split(),
        }
    }

    fn timetable(&self) -> Option<Timetable> {
        let recap = self.recap;
        let format = self.format;
        let hours = recap.hours.as_ref()?;
        let peak = recap.peak_hour?;
        let top = hours.iter().copied().max().unwrap_or(0);

        let mut stats = Vec::new();
        let stat = |label: String, value: String, note: String| Tile {
            label,
            value,
            note,
            ..Tile::default()
        };
        if let Some(first) = recap.first_hour() {
            stats.push(stat(
                format.say("Earliest start"),
                format.hour_label(first),
                format.say("The earliest hour after 5 AM with any work"),
            ));
        }
        if let Some(latest) = recap.latest_minute {
            stats.push(stat(
                // A clock time of the next day, beside an earlier start.
                format.say(if latest > 24 * 60 {
                    "Finishes latest, the next day"
                } else {
                    "Finishes latest"
                }),
                format.clock_time(latest),
                if recap.late_nights > 0 {
                    format.nights_past_midnight(recap.late_nights)
                } else {
                    String::new()
                },
            ));
        }
        if let Some((start, share)) = recap.busiest_hours() {
            stats.push(stat(
                format.fill(
                    "%@ to %@",
                    &[
                        &format.hour_label(start),
                        &format.hour_label((start + 4) % 24),
                    ],
                ),
                percent(share),
                format.say("of your usage fell in these hours"),
            ));
        }

        let quarters = recap.quarters().map(|quarters| {
            let names = ["Small hours", "Morning", "Afternoon", "Evening"].map(|n| format.say(n));
            let lead = first_top(quarters.iter().map(|(tokens, _)| *tokens)).unwrap_or(0);
            Block {
                title: format.say("Four parts of the day"),
                note: names
                    .get(lead)
                    .map_or_else(String::new, |name| format.fill("Busiest: %@", &[name])),
                rows: quarters
                    .iter()
                    .zip(&names)
                    .enumerate()
                    .map(|(index, ((_, share), name))| Row {
                        note: format!("{:02}–{:02}", index * 6, index * 6 + 6),
                        fraction: *share,
                        tone: if index == lead { "lead" } else { "" }.into(),
                        ..row(name, percent_figure(*share).number)
                    })
                    .collect(),
            }
        });

        let held = hours.get(peak as usize).copied().unwrap_or(0);
        let bars = Chart {
            title: format.say("24 hours"),
            note: format!(
                "{} · {}",
                format.fill("Peak %@", &[&format.hour_label(peak)]),
                format.tokens(held).text()
            ),
            bars: hours
                .iter()
                .enumerate()
                .map(|(hour, tokens)| Bar {
                    label: if hour % 3 == 0 || hour as u32 == peak {
                        format!("{hour:02}")
                    } else {
                        String::new()
                    },
                    fraction: Some(of(*tokens, top)),
                    tone: if hour as u32 == peak {
                        "best"
                    } else if *tokens > 0 {
                        "lime"
                    } else {
                        "rest"
                    }
                    .into(),
                })
                .collect(),
            axis: Vec::new(),
        };

        let week = match self.kind() {
            // One day is one weekday: nothing to set beside it.
            Kind::Day => None,
            Kind::Week => self.week_days(),
            Kind::Month | Kind::Year => self.weekday_averages(),
        };

        Some(Timetable {
            peak: format.hour(peak),
            persona: self.persona_title(),
            line: format.say("is your busiest hour of the day."),
            hours: hours.iter().map(|tokens| of(*tokens, top)).collect(),
            peak_hour: peak,
            stats,
            quarters,
            bars,
            week,
        })
    }

    /// A week's own seven days in its order, each day's tokens and not an
    /// average of one. A day to come, or before the records, has none.
    fn week_days(&self) -> Option<Chart> {
        let recap = self.recap;
        let format = self.format;
        let dates: Vec<NaiveDate> = (0..7)
            .filter_map(|index| recap.start.checked_add_days(Days::new(index)))
            .collect();
        let tokens: Vec<Option<i64>> = dates
            .iter()
            .map(|date| {
                recap
                    .observed()
                    .find(|day| day.date == *date)
                    .map(|day| day.tokens)
            })
            .collect();
        let best = recap.busiest_day.as_ref()?.date;
        let names = dates
            .iter()
            .map(|date| format.weekday_name(weekday_index(*date)))
            .collect();
        let note = format.fill("Busiest: %@", &[&format.weekday_name(weekday_index(best))]);
        self.weekdays(note, names, &tokens, dates.iter().position(|d| *d == best)?)
    }

    /// Each weekday's bar is its average day.
    fn weekday_averages(&self) -> Option<Chart> {
        let format = self.format;
        let averages = self.recap.weekday_averages();
        let best = first_top(averages.iter().map(|n| n.unwrap_or(0)))?;
        let names = (0..7).map(|index| format.weekday_name(index)).collect();
        let note = format.fill("Busiest on average: %@", &[&format.weekday_name(best)]);
        self.weekdays(note, names, &averages, best)
    }

    fn weekdays(
        &self,
        note: String,
        names: Vec<String>,
        tokens: &[Option<i64>],
        best: usize,
    ) -> Option<Chart> {
        let format = self.format;
        let most = tokens.iter().flatten().copied().max().unwrap_or(0);
        (most > 0).then(|| Chart {
            title: format.say("Seven days of the week"),
            note,
            bars: names
                .into_iter()
                .zip(tokens)
                .enumerate()
                .map(|(index, (label, tokens))| Bar {
                    label,
                    fraction: tokens.filter(|n| *n > 0).map(|n| of(n, most)),
                    tone: if index == best { "best" } else { "lime" }.into(),
                })
                .collect(),
            axis: tokens
                .iter()
                .map(|tokens| {
                    label(
                        tokens
                            .filter(|n| *n > 0)
                            .map_or_else(|| "—".into(), |n| format.tokens(n).text()),
                    )
                })
                .collect(),
        })
    }

    #[allow(clippy::too_many_lines)]
    fn payback_card(&self) -> Option<Payback> {
        let recap = self.recap;
        let format = self.format;
        let payback = self.payback?;
        let (unit, _) = format.currency();
        let scale = Ruler::new(payback.used.max(payback.paid()) * unit);
        let used_length = payback.used * unit / scale.maximum();

        let mut priced: Vec<_> = recap
            .models
            .iter()
            .filter_map(|model| Some((model, model.cost.filter(|cost| *cost > 0.)?)))
            .collect();
        priced.sort_by(|a, b| b.1.total_cmp(&a.1));
        priced.truncate(5);
        const FILLS: [&str; 5] = ["ink", "second", "lime", "fourth", "fifth"];

        // The used bar, split by what the leading models cost.
        let shown: f64 = priced.iter().map(|(_, cost)| cost).sum();
        let rest = (payback.used - shown).max(0.);
        let whole = (shown + rest).max(0.0001);
        let mut segments: Vec<Bar> = priced
            .iter()
            .zip(FILLS)
            .map(|((_, cost), tone)| bar(cost / whole, tone))
            .collect();
        if rest > 0.005 * payback.used {
            segments.push(bar(rest / whole, "remainder"));
        }

        let ticks = (0..=scale.ticks)
            .map(|index| {
                let value = f64::from(index) * scale.step / f64::from(Ruler::SUBDIVISIONS);
                Bar {
                    label: if index % Ruler::SUBDIVISIONS == 0 {
                        format.axis_money(value, scale.step)
                    } else {
                        String::new()
                    },
                    fraction: Some(value / scale.maximum()),
                    tone: String::new(),
                }
            })
            .collect();

        let saved = self.cache_savings();
        let cost = recap.cost.filter(|cost| *cost > 0.);
        let mut tiles = Vec::new();
        if let Some((saved, cost)) = saved.zip(cost) {
            tiles.push(Tile {
                tone: "ink".into(),
                label: format.say("The cache took off the API price"),
                value: format.money(saved),
                unit: String::new(),
                note: if saved >= cost {
                    format.fill(
                        "%@× the estimate",
                        &[&super::format::multiple(saved / cost)],
                    )
                } else {
                    String::new()
                },
            });
        }
        let white = |label: String, value: String, note: String| Tile {
            tone: "white".into(),
            label,
            value,
            unit: String::new(),
            note,
        };
        // A day's dearest day, and its average per day, are the day.
        let is_day = self.kind() == Kind::Day;
        if let Some(day) = recap.costliest_day().filter(|_| !is_day)
            && let Some(cost) = day.cost
        {
            tiles.push(white(
                format.say("Most expensive day"),
                format.money(cost),
                format.day_and_weekday(day.date),
            ));
        }
        if let Some(per_million) = recap.cost_per_million() {
            tiles.push(white(
                format.say("Per million tokens"),
                format.money(per_million),
                recap
                    .cost_per_active_day()
                    .filter(|_| !is_day)
                    .map_or_else(String::new, |day| {
                        format.fill("Average per active day: %@", &[&format.money(day)])
                    }),
            ));
        }

        let cache = saved.zip(cost).map(|(saved, cost)| {
            let without = cost + saved;
            Block {
                title: recap.cache_hit_rate.map_or_else(
                    || format.say("The cache"),
                    |rate| format.fill("Cache hit %@", &[&percent(rate)]),
                ),
                note: format.say("Repeated context is read straight from the cache"),
                rows: vec![
                    Row {
                        fraction: 1.,
                        ..row(format.say("Without the cache"), format.money(without))
                    },
                    Row {
                        fraction: cost / without,
                        tone: "with".into(),
                        ..row(format.say("With the cache"), format.money(cost))
                    },
                ],
            }
        });

        let top = priced.first().map_or(0., |(_, cost)| *cost).max(0.0001);
        let models = (!priced.is_empty()).then(|| Block {
            title: format.say("Where the money went"),
            note: format.say("By model"),
            rows: priced
                .iter()
                .zip(FILLS)
                .map(|((model, cost), tone)| Row {
                    fraction: cost / top,
                    tone: tone.into(),
                    ..model_row(&model.name, format.money(*cost))
                })
                .collect(),
        });

        let daily = recap.cost_bars().map(|bars| {
            let top = bars.iter().flatten().copied().fold(0., f64::max);
            let best = bars.iter().position(|bar| *bar == Some(top));
            let count = bars.len();
            let at = |index: usize, text: String| Bar {
                label: text,
                fraction: Some((index as f64 + 0.5) / count.max(1) as f64),
                tone: String::new(),
            };
            let axis = if self.is_year() {
                [0, 3, 6, 9]
                    .into_iter()
                    .map(|index| at(index, format.short_month(index as u32 + 1)))
                    .collect()
            } else if self.kind() == Kind::Week {
                recap
                    .days
                    .iter()
                    .enumerate()
                    .map(|(index, day)| at(index, format.weekday_name(weekday_index(day.date))))
                    .collect()
            } else {
                let mut held: Vec<usize> = Vec::new();
                for index in [0, 9, 19, count.saturating_sub(1)] {
                    if index < count && held.last().is_none_or(|last| index >= last + 5) {
                        held.push(index);
                    }
                }
                held.into_iter()
                    .map(|index| at(index, (index + 1).to_string()))
                    .collect()
            };
            Chart {
                title: format.say(if self.is_year() {
                    "Spent by month"
                } else {
                    "Spent by day"
                }),
                note: format.active_days(recap.active_days),
                bars: bars
                    .iter()
                    .enumerate()
                    .map(|(index, value)| Bar {
                        label: String::new(),
                        fraction: value.map(|value| value / top),
                        tone: if Some(index) == best {
                            "best"
                        } else if value.unwrap_or(0.) > 0. {
                            "lime"
                        } else {
                            "rest"
                        }
                        .into(),
                    })
                    .collect(),
                axis,
            }
        });

        let mut notes = vec![format.say(
            "Estimated at each model's published API price. The plan price is the one you typed in Pulse.",
        )];
        if recap.in_progress {
            notes
                .push(format.say(
                    "Figures are to date, and the plan price is prorated by the days so far.",
                ));
        } else if matches!(self.kind(), Kind::Day | Kind::Week) {
            // A finished day or week is still a share of a monthly price.
            notes.push(
                format.say(
                    "The plan price is the monthly price prorated by the days of this period.",
                ),
            );
        }
        if let Some(begin) = recap.records_begin {
            notes.push(format.fill(
                "The plan price is counted from %@, when records on this PC begin.",
                &[&format.day(begin)],
            ));
        }
        if self.cost_is_floor() {
            notes.push(format.say("Some work had no published price, so the money is a floor."));
        }

        let (_, code) = format.currency();
        let one = pulse_engine::usage_report::format_amount(1., code, 0);
        Some(Payback {
            line: format.fill(
                "On a plan of %@ a month, you used",
                &[&format.money(payback.price)],
            ),
            cost: format.money(payback.used),
            label: format.say("Payback"),
            multiple: format!("{}×", super::format::multiple(payback.multiple())),
            ratio: format.fill(
                "For every %@ of subscription, you used %@ of API value",
                &[&one, &format.shown_money(payback.multiple())],
            ),
            paid: Row {
                fraction: payback.paid() * unit / scale.maximum(),
                ..row(format.say("You paid"), format.money(payback.paid()))
            },
            used: Row {
                fraction: used_length,
                ..row(format.say("You used"), format.money(payback.used))
            },
            segments,
            ticks,
            tiles,
            cache,
            models,
            daily,
            notes,
        })
    }

    #[allow(clippy::too_many_lines)]
    fn scorecard(&self) -> Scorecard {
        let recap = self.recap;
        let format = self.format;
        let name = self.period_name();
        let plain = |text: String| {
            vec![Segment {
                text,
                strong: false,
            }]
        };
        let kind = self.kind();
        // "That was your Oct 18." is not how a day is talked about, and two
        // lines would have to agree in gender: a day's and a week's headline
        // is one sentence, which a translation may break itself.
        let sentence = |running: &str, over: &str| -> Vec<Vec<Segment>> {
            format
                .say(if recap.in_progress { running } else { over })
                .lines()
                .map(|line| plain(line.to_owned()))
                .collect()
        };
        let headline = match kind {
            Kind::Day => sentence("So far, this is your day.", "That was your day."),
            Kind::Week => sentence("So far, this is your week.", "That was your week."),
            Kind::Month | Kind::Year => vec![
                plain(format.say(if recap.in_progress {
                    "So far, this is"
                } else {
                    "That was"
                })),
                marked(&format.fill("your %@.", &[&mark(&name)])),
            ],
        };
        let total_label = match recap.days.last() {
            Some(_) if recap.in_progress && kind == Kind::Day => {
                format.say("Tokens · so far today")
            }
            Some(day) if recap.in_progress => {
                format.fill("Tokens · to %@", &[&format.day(day.date)])
            }
            _ => format.say("Tokens"),
        };
        let series = self.cost_series();
        let money = recap.cost.map(|cost| Money {
            label: format.say(if series.is_empty() {
                "Estimated at API prices"
            } else if self.is_year() {
                "Estimated at API prices · monthly"
            } else {
                "Estimated at API prices · daily"
            }),
            value: format.money(cost),
            line: scaled(&series),
        });

        let strip = self.strip();
        let slots: Vec<Bar> = strip
            .as_ref()
            .map_or_else(Vec::new, |strip| strip.bars.clone());
        // A day is its one active day, and its average per day is its own count.
        let mut cells = Vec::new();
        if kind != Kind::Day {
            cells.push(ScoreCell {
                figure: Figure::new(
                    recap.active_days.to_string(),
                    format.days_unit(recap.active_days),
                ),
                word: true,
                label: format.say("Active days"),
                picture: if slots.is_empty() { "" } else { "pips" }.into(),
                bars: slots,
                ..ScoreCell::default()
            });
        }
        let per_day = self.sessions_per_active_day().filter(|_| kind != Kind::Day);
        cells.push(ScoreCell {
            figure: Figure::new(super::format::grouped(&recap.sessions.to_string()), ""),
            label: format.say("Sessions"),
            picture: if per_day.is_some() { "note" } else { "" }.into(),
            note: per_day.map_or_else(String::new, |n| {
                format.fill("%@ per active day", &[&n.to_string()])
            }),
            ..ScoreCell::default()
        });
        if let Some((peak, hours)) = recap.peak_hour.zip(recap.hours.as_ref()) {
            let top = hours.iter().copied().max().unwrap_or(0);
            cells.push(ScoreCell {
                figure: format.hour(peak),
                label: format.say("Busiest hour"),
                picture: "hours".into(),
                bars: hours
                    .iter()
                    .enumerate()
                    .map(|(hour, tokens)| {
                        let tone = if hour as u32 == peak {
                            "best"
                        } else if *tokens > 0 {
                            "lime"
                        } else {
                            "rest"
                        };
                        bar(of(*tokens, top), tone)
                    })
                    .collect(),
                ..ScoreCell::default()
            });
        }
        if let Some(rate) = recap.cache_hit_rate {
            cells.push(ScoreCell {
                figure: percent_figure(rate),
                label: format.say("Cache hit"),
                picture: "meter".into(),
                meter: rate.clamp(0., 1.),
                ..ScoreCell::default()
            });
        }

        let count = recap.agents.len();
        let tools = (count > 0).then(|| Block {
            title: format.say("Tools"),
            note: format.say("By token share"),
            rows: self
                .leading_tools()
                .into_iter()
                .zip(["lime", "ink", "grey"])
                .map(|((name, share), tone)| Row {
                    fraction: share,
                    tone: tone.into(),
                    ..row(name, percent(share))
                })
                .collect(),
        });

        let mut notes = Vec::new();
        if self.cost_is_floor() {
            notes.push(format.say("Some work had no published price, so the money is a floor."));
        }
        if recap.partial {
            notes.push(format.say("Some tools' counts may be missing, so the total is a floor."));
        }

        Scorecard {
            headline,
            total: self.total(),
            total_label,
            change: self
                .change()
                .map_or_else(String::new, |change| change.text()),
            money,
            cells,
            strip,
            tools,
            model: recap
                .models
                .first()
                .map(|model| row(&model.name, percent(model.share)))
                .map(|model| Row {
                    note: format.say("Most used"),
                    ..model
                }),
            persona: recap
                .persona
                .map(|_| row(self.persona_title(), format.say("Your type"))),
            notes,
            closing: self.closing(),
        }
    }

    /// Every day of the week or month, or month of the year, as a bar. A day
    /// has no strip: one bar is the total.
    fn strip(&self) -> Option<Chart> {
        let recap = self.recap;
        let format = self.format;
        let slot = |tokens: i64, top: i64, best: bool| {
            if tokens > 0 {
                bar(of(tokens, top), if best { "best" } else { "lime" })
            } else {
                bar(0., "quiet")
            }
        };
        let future = || Bar {
            tone: "future".into(),
            ..Bar::default()
        };
        if self.kind() == Kind::Day {
            return None;
        }
        let busiest_note = || {
            recap
                .busiest_day
                .as_ref()
                .filter(|day| day.tokens > 0)
                .map(|day| (format.day(day.date), format.tokens(day.tokens).text()))
        };
        let (bars, axis, note) = if self.is_year() {
            let top = recap.months.iter().map(|m| m.tokens).max().unwrap_or(0);
            let busiest = first_top(recap.months.iter().map(|m| m.tokens));
            let bars: Vec<Bar> = recap
                .months
                .iter()
                .enumerate()
                .map(|(index, month)| {
                    if recap.is_month_unrecorded(index) {
                        future()
                    } else {
                        slot(month.tokens, top, Some(index) == busiest)
                    }
                })
                .collect();
            let axis = recap
                .months
                .iter()
                .enumerate()
                .map(|(index, month)| Bar {
                    label: format.short_month(month.month),
                    fraction: Some(index as f64),
                    tone: String::new(),
                })
                .collect();
            let note = busiest.and_then(|at| recap.months.get(at)).map(|month| {
                (
                    format.month_name(month.month),
                    format.tokens(month.tokens).text(),
                )
            });
            (bars, axis, note)
        } else {
            let week = self.kind() == Kind::Week;
            let count = if week {
                7
            } else {
                data::days_in_month(recap.start) as usize
            };
            let top = self.maximum();
            let busiest = recap.busiest_day.as_ref();
            let bars: Vec<Bar> = (0..count)
                .map(|index| {
                    let day = recap
                        .start
                        .checked_add_days(Days::new(index as u64))
                        .and_then(|date| recap.days.iter().find(|day| day.date == date))
                        .filter(|day| !recap.is_before_records(day.date));
                    day.map_or_else(future, |day| {
                        slot(day.tokens, top, busiest.is_some_and(|b| b.date == day.date))
                    })
                })
                .collect();
            // A week names every day by its weekday, in its own order.
            let named: Vec<(usize, String)> = if week {
                (0..7)
                    .filter_map(|index| {
                        let date = recap.start.checked_add_days(Days::new(index as u64))?;
                        Some((index, format.weekday_name(weekday_index(date))))
                    })
                    .collect()
            } else {
                [0, 9, 19, count - 1]
                    .into_iter()
                    .map(|index| (index, (index + 1).to_string()))
                    .collect()
            };
            let axis = named
                .into_iter()
                .map(|(index, label)| Bar {
                    label,
                    fraction: Some(index as f64),
                    tone: String::new(),
                })
                .collect();
            (bars, axis, busiest_note())
        };
        bars.iter()
            .any(|bar| matches!(bar.tone.as_str(), "lime" | "best"))
            .then(|| Chart {
                title: if self.is_year() {
                    format.say("Month by month")
                } else {
                    format.fill("Every day of %@", &[&self.period_name()])
                },
                note: note.map_or_else(String::new, |(when, tokens)| {
                    format.fill("Busiest %@ · %@", &[&when, &tokens])
                }),
                bars,
                axis,
            })
    }

    /// Every card of the deck, in order.
    pub fn draw(&self) -> Vec<Card> {
        let total = self.cards.len();
        let key = self.recap.period.key();
        self.cards
            .iter()
            .enumerate()
            .map(|(index, kind)| {
                let page = self.page(*kind);
                let mut card = Card {
                    id: kind.id().into(),
                    file: format!("pulse-recap-{key}-{:02}-{}.png", index + 1, kind.id()),
                    caption: if *kind == CardKind::Poster {
                        self.format.say("Overview")
                    } else {
                        page.map_or_else(
                            || format!("{} / {total}", index + 1),
                            |(number, count)| format!("{number} / {count}"),
                        )
                    },
                    page: page.map_or_else(String::new, |(number, count)| {
                        format!("{number:02} / {count:02}")
                    }),
                    ..Card::default()
                };
                match kind {
                    CardKind::Poster => {
                        card.footnotes = self.provenance();
                        card.footnotes.extend(self.hours_note());
                        card.poster = Some(Box::new(self.poster()));
                    }
                    CardKind::Opener => {
                        card.footnotes = self.notes();
                        card.opener = Some(Box::new(self.opener()));
                    }
                    CardKind::Calendar => {
                        card.footnotes = self.provenance();
                        card.calendar = Some(Box::new(self.calendar()));
                    }
                    CardKind::YearCalendar => {
                        card.footnotes = self.provenance();
                        card.year_calendar = Some(Box::new(self.year_calendar()));
                    }
                    CardKind::Months => {
                        card.footnotes = self.notes();
                        card.months = Some(Box::new(self.months()));
                    }
                    CardKind::Timetable => {
                        card.footnotes = self.notes();
                        card.footnotes.extend(self.hours_note());
                        card.timetable = self.timetable().map(Box::new);
                    }
                    CardKind::Payback => card.payback = self.payback_card().map(Box::new),
                    CardKind::Scorecard => {
                        card.stamp = self.stamp();
                        card.scorecard = Some(Box::new(self.scorecard()));
                    }
                }
                card
            })
            .collect()
    }
}

/// A line's points as shares of its highest.
fn scaled(points: &[Option<f64>]) -> Vec<Option<f64>> {
    let top = points.iter().flatten().copied().fold(0., f64::max);
    points
        .iter()
        .map(|point| point.map(|value| if top > 0. { value / top } else { 0. }))
        .collect()
}

/// The payback card's ruler: it ends just past the larger figure, in steps of
/// 1, 2, 2.5 or 5 times a power of ten with a tick between each pair.
pub struct Ruler {
    pub step: f64,
    pub ticks: u32,
}

impl Ruler {
    pub const SUBDIVISIONS: u32 = 2;

    pub fn new(value: f64) -> Self {
        let target = value.max(0.01) / 4.;
        let magnitude = 10_f64.powf(target.log10().floor());
        let step = [1., 2., 2.5, 5., 10.]
            .into_iter()
            .map(|times| times * magnitude)
            .find(|step| *step >= target)
            .unwrap_or(10. * magnitude);
        Self {
            step,
            ticks: ((value * 1.04 / step).ceil() as u32).max(1) * Self::SUBDIVISIONS,
        }
    }

    pub fn maximum(&self) -> f64 {
        f64::from(self.ticks) * self.step / f64::from(Self::SUBDIVISIONS)
    }
}
