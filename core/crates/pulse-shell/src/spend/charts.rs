//! The shapes of the page: bars, the calendar and lines. Heights and places
//! are shares, which the window multiplies by the room it has.
use super::{ACTIVITY_VIEWS, Activity, Bar, Block, Cell, Chart, Place, Point, Told, Trend};
use crate::{dates, options::ChoiceView};
use pulse_model::Instant;
use pulse_spend::{ModelSpendSummary, TokenActivity, activity::ActivityDay};
use std::collections::BTreeMap;

fn height(tokens: i64, peak: i64) -> f64 {
    tokens.max(0) as f64 / peak.max(1) as f64
}

/// The lowest and the highest figure of a line, with a tenth of the distance
/// either side, or from zero up. Swift's `TrendLine.range`.
fn range(values: impl Iterator<Item = f64> + Clone, from_zero: bool) -> (f64, f64) {
    let low = values.clone().reduce(f64::min).unwrap_or(0.);
    let high = values.reduce(f64::max).unwrap_or(1.);
    if from_zero {
        return (0., (high * 1.1).max(f64::MIN_POSITIVE));
    }
    let pad = if high > low {
        (high - low) * 0.1
    } else {
        (high.abs() * 0.1).max(0.01)
    };
    (low - pad, high + pad)
}

impl Told<'_> {
    /// None for a single day, which is no trend.
    pub(super) fn day_chart(
        &self,
        days: impl Iterator<Item = (Instant, i64)> + Clone,
    ) -> Option<Chart> {
        let peak = days.clone().map(|(_, tokens)| tokens).max()?;
        let bars: Vec<Bar> = days
            .clone()
            .map(|(date, tokens)| Bar {
                title: self.full_day(date),
                value: self.tokens(tokens),
                height: height(tokens, peak),
            })
            .collect();
        if bars.len() < 2 {
            return None;
        }
        let ends = [days.clone().next(), days.last()];
        Some(Chart {
            label: self.say("Tokens per day"),
            bars,
            marks: ends
                .into_iter()
                .flatten()
                .map(|(date, _)| self.day(date))
                .collect(),
            full: false,
        })
    }

    pub(super) fn hour_chart(&self, hours: &BTreeMap<u32, i64>) -> Chart {
        let peak = hours.values().copied().max().unwrap_or(0);
        Chart {
            label: self.say("Tokens per hour"),
            bars: (0..24)
                .map(|hour| {
                    let tokens = hours.get(&hour).copied().unwrap_or(0);
                    Bar {
                        title: self.hour(hour),
                        value: self.tokens(tokens),
                        height: height(tokens, peak),
                    }
                })
                .collect(),
            marks: [0, 12, 23].map(|hour| self.hour(hour)).into(),
            full: true,
        }
    }

    pub(super) fn hours(&self, hours: Option<&BTreeMap<u32, i64>>) -> Block {
        let mut block = self.block("hours", "By hour");
        match hours {
            Some(hours) => block.chart = Some(self.hour_chart(hours)),
            None => block.message = Some(self.say("Hourly detail unavailable.")),
        }
        block
    }

    /// Swift's `TokenActivitySection`. None without a single record.
    pub(super) fn activity(&self, activity: &TokenActivity) -> Option<Block> {
        if activity.is_empty() {
            return None;
        }
        let view = super::chosen_activity(self.saved);
        let language = self.language();
        let mut drawn = Activity {
            view: view.into(),
            choices: ACTIVITY_VIEWS
                .iter()
                .map(|(id, name)| ChoiceView {
                    id: (*id).into(),
                    name: self.say(name),
                })
                .collect(),
            text: self.fill(
                "%@ tokens in the last 12 months",
                &[&self.short(activity.total)],
            ),
            summary: self.fill(
                "%@ over the last 12 months, %@ active days",
                &[
                    &self.exact_tokens(activity.total),
                    &activity.active_days.to_string(),
                ],
            ),
            columns: activity.weeks.len(),
            days: Vec::new(),
            weeks: Vec::new(),
            line: Vec::new(),
            months: activity
                .month_marks()
                .into_iter()
                .map(|mark| Place {
                    name: dates::month(language, mark.date),
                    at: mark.position,
                })
                .collect(),
            less: self.say("Less"),
            more: self.say("More"),
        };
        match view {
            "weekly" => {
                let peak = activity.weeks.iter().map(|week| week.tokens()).max();
                drawn.weeks = activity
                    .weeks
                    .iter()
                    .map(|week| {
                        let (first, last) = week.range()?;
                        Some(Bar {
                            title: dates::span(language, first, last),
                            value: self.tokens(week.tokens()),
                            height: height(week.tokens(), peak.unwrap_or(0)),
                        })
                    })
                    .collect();
            }
            "cumulative" => {
                let points = activity.points();
                let whole = points.last().map_or(1, |point| point.running);
                let columns = activity.weeks.len().max(1) as f64;
                drawn.line = points
                    .iter()
                    .map(|point| Point {
                        x: point.position / columns,
                        y: 1. - height(point.running, whole),
                        title: self.fill("Total through %@", &[&dates::full(language, point.date)]),
                        value: self.tokens(point.running),
                    })
                    .collect();
            }
            _ => {
                for week in &activity.weeks {
                    for (day, date) in week.days.iter().zip(week.start.iter_days()) {
                        drawn.days.push(match day {
                            ActivityDay::Outside => cell(-2),
                            ActivityDay::Unrecorded => cell(-1),
                            ActivityDay::Tokens(tokens) => Cell {
                                step: activity.step(*tokens) as i8,
                                title: dates::full(language, date),
                                value: self.tokens(*tokens),
                            },
                        });
                    }
                }
            }
        }
        let mut block = self.block("activity", "Token activity");
        block.activity = Some(drawn);
        if activity.has_partial_counts {
            block.notes.push(self.line("Counts may be incomplete."));
        }
        Some(block)
    }

    /// One line of a model's trends. A point without enough behind it is left
    /// out, never drawn as zero.
    fn trend(
        &self,
        (title, tint, from_zero): (&str, &'static str, bool),
        figure: Option<String>,
        model: &ModelSpendSummary,
        value: impl Fn(&pulse_spend::model_summary::TrendPoint) -> Option<f64>,
        say: impl Fn(f64) -> String,
    ) -> Trend {
        let measured: Vec<(usize, Instant, f64)> = model
            .trend
            .iter()
            .enumerate()
            .filter_map(|(index, point)| Some((index, point.start, value(point)?)))
            .collect();
        let (low, high) = range(measured.iter().map(|(_, _, value)| *value), from_zero);
        let distance = high - low;
        let last = model.trend.len().saturating_sub(1);
        let hourly = model.trend_is_hourly;
        let end = |at: Option<Instant>| {
            at.map_or_else(String::new, |at| {
                if hourly {
                    self.teller.time(at)
                } else {
                    self.day(at)
                }
            })
        };
        Trend {
            title: self.say(title),
            figure: figure.unwrap_or_default(),
            tint,
            points: measured
                .iter()
                .map(|(index, start, value)| Point {
                    x: if last > 0 {
                        *index as f64 / last as f64
                    } else {
                        0.5
                    },
                    y: if distance > 0. {
                        1. - (value - low) / distance
                    } else {
                        0.5
                    },
                    title: if hourly {
                        format!("{} {}", self.day(*start), self.teller.time(*start))
                    } else {
                        self.full_day(*start)
                    },
                    value: say(*value),
                })
                .collect(),
            message: measured
                .is_empty()
                .then(|| self.say("Not enough data in this span.")),
            first: end(model.trend.first().map(|point| point.start)),
            last: end(model.trend.last().map(|point| point.start)),
        }
    }

    pub(super) fn trends(&self, model: &ModelSpendSummary) -> Block {
        let average = |text: Option<String>| Some(self.fill("Average %@", &[&text?]));
        let speed = |value: f64| format!("{value:.0} tok/s");
        let seconds = |value: f64| self.fill("%@ s", &[&format!("{value:.1}")]);
        let percent = |value: f64| {
            let text = format!("{:.1}", value * 100.);
            format!("{}%", text.trim_end_matches(".0"))
        };
        let mut block = self.block("trends", "Trends");
        block.trends = vec![
            self.trend(
                ("Tokens/s", "orange", false),
                average(model.average_speed.map(speed)),
                model,
                |point| point.tokens_per_second,
                speed,
            ),
            self.trend(
                ("First token", "purple", false),
                average(model.average_first_token.map(seconds)),
                model,
                |point| point.first_token,
                seconds,
            ),
            self.trend(
                ("Cache hit rate", "teal", false),
                average(
                    model
                        .cache_hit_rate
                        .map(|rate| format!("{}%", (rate * 100.).round())),
                ),
                model,
                |point| point.cache_hit_rate,
                percent,
            ),
            self.trend(
                ("Usage", "blue", true),
                Some(self.tokens(model.tokens)),
                model,
                |point| point.tokens.map(|tokens| tokens as f64),
                |value| self.tokens(value as i64),
            ),
        ];
        block
    }
}

fn cell(step: i8) -> Cell {
    Cell {
        step,
        title: String::new(),
        value: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ModelTrendChartsTests: the range of a line.
    #[test]
    fn a_line_uses_the_range_of_its_own_figures() {
        let close = |(low, high): (f64, f64), wanted: (f64, f64)| {
            assert!((low - wanted.0).abs() < 1e-9 && (high - wanted.1).abs() < 1e-9);
        };
        let range = |values: &[f64], from_zero| range(values.iter().copied(), from_zero);
        close(range(&[80., 110.], false), (77., 113.));
        close(range(&[50.], false), (45., 55.));
        close(range(&[0., 0.], false), (-0.01, 0.01));
        close(range(&[10., 100.], true), (0., 110.));
        assert!(range(&[0.], true).1 > 0.);
    }
}
