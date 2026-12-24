//! An extension's figures that are not limits, in the program's own words and
//! units (issue #80), on the card and on its page in the settings window.
use crate::{detail::CurvePoint, view::Teller};
use pulse_model::UsageMetric;
use serde::Serialize;

/// A series is a limit row's height on the card, so only the first few are
/// drawn there; the settings window draws every one.
const ON_CARD: usize = 2;

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricView {
    pub label: String,
    pub value: String,
    /// The series as a curve's lines, across and up, 0 to 1. Empty for none.
    pub line: Vec<Vec<[f64; 2]>>,
    pub spoken: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricsView {
    pub title: String,
    pub rows: Vec<MetricSeries>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricSeries {
    pub label: String,
    pub value: String,
    /// Empty for a figure without a series.
    pub points: Vec<CurvePoint>,
    pub from: String,
    pub until: String,
    pub spoken: String,
}

/// Two places, or two significant digits for a figure too small for them, so
/// that it does not read as a zero the program never said.
fn number(figure: f64, language: &str) -> String {
    let places = if figure != 0. && figure.abs() < 0.01 {
        (1. - figure.abs().log10().floor()).clamp(2., 20.) as usize
    } else {
        2
    };
    let written = format!("{:.places$}", figure.abs());
    let (whole, part) = written.split_once('.').unwrap_or((&written, ""));
    let part = part.trim_end_matches('0');
    let (group, point) = if language == "ru" {
        ('\u{a0}', ',')
    } else {
        (',', '.')
    };
    let mut text = String::new();
    if figure < 0. && written.bytes().any(|c| (b'1'..=b'9').contains(&c)) {
        text.push('-');
    }
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            text.push(group);
        }
        text.push(digit);
    }
    if !part.is_empty() {
        text.push(point);
        text.push_str(part);
    }
    text
}

impl Teller<'_> {
    fn figure(&self, metric: &UsageMetric, value: f64) -> String {
        let number = number(value, self.words.language);
        match metric.unit.as_deref() {
            None => number,
            Some("%") => number + "%",
            Some(unit) => format!("{number} {unit}"),
        }
    }

    /// Placed by time, so that a gap in the program's points reads as one, and
    /// between the series' own lowest and highest.
    fn series(&self, metric: &UsageMetric) -> Vec<(f64, f64)> {
        let (Some(first), Some(last)) = (metric.history.first(), metric.history.last()) else {
            return Vec::new();
        };
        let length = (last.at - first.at).num_milliseconds() as f64;
        if !metric.has_trend() || length <= 0. {
            return Vec::new();
        }
        let values = metric.history.iter().map(|point| point.value);
        let low = values.clone().fold(f64::INFINITY, f64::min);
        let high = values.fold(f64::NEG_INFINITY, f64::max);
        metric
            .history
            .iter()
            .map(|point| {
                let along = (point.at - first.at).num_milliseconds() as f64 / length;
                let up = if high > low {
                    (point.value - low) / (high - low)
                } else {
                    0.5
                };
                (along.clamp(0., 1.), up)
            })
            .collect()
    }

    fn told_metric(&self, metric: &UsageMetric) -> String {
        let value = self.figure(metric, metric.value);
        let values = metric.history.iter().map(|point| point.value);
        if !metric.has_trend() {
            return value;
        }
        let low = values.clone().fold(f64::INFINITY, f64::min);
        let high = values.fold(f64::NEG_INFINITY, f64::max);
        self.words.fill(
            "%@. Lowest %@, highest %@.",
            &[
                &value,
                &self.figure(metric, low),
                &self.figure(metric, high),
            ],
        )
    }

    pub fn card_metrics(&self, metrics: &[UsageMetric]) -> Vec<MetricView> {
        let mut drawn = 0;
        metrics
            .iter()
            .map(|metric| {
                let mut line = Vec::new();
                if metric.has_trend() && drawn < ON_CARD {
                    drawn += 1;
                    line.push(self.series(metric).into_iter().map(|p| p.into()).collect());
                }
                MetricView {
                    label: metric.label.clone(),
                    value: self.figure(metric, metric.value),
                    line,
                    spoken: self.told_metric(metric),
                }
            })
            .collect()
    }

    pub fn metrics(&self, metrics: &[UsageMetric]) -> Option<MetricsView> {
        let rows: Vec<MetricSeries> = metrics
            .iter()
            .map(|metric| {
                let points: Vec<CurvePoint> = self
                    .series(metric)
                    .into_iter()
                    .zip(&metric.history)
                    .map(|((x, y), point)| CurvePoint {
                        x,
                        y,
                        at: self.moment(point.at),
                        value: self.figure(metric, point.value),
                    })
                    .collect();
                let end = |point: Option<&CurvePoint>| {
                    point.map(|point| point.at.clone()).unwrap_or_default()
                };
                MetricSeries {
                    label: metric.label.clone(),
                    value: self.figure(metric, metric.value),
                    from: end(points.first()),
                    until: end(points.last()),
                    points,
                    spoken: self.told_metric(metric),
                }
            })
            .collect();
        (!rows.is_empty()).then(|| MetricsView {
            title: self.words.say("Metrics"),
            rows,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_are_written_as_the_mac_writes_them() {
        for (figure, written) in [
            (0., "0"),
            (320., "320"),
            (99.2, "99.2"),
            (87.456, "87.46"),
            (1_234_567.5, "1,234,567.5"),
            (0.000_123_4, "0.00012"),
            (-4.5, "-4.5"),
        ] {
            assert_eq!(number(figure, "en"), written);
        }
        assert_eq!(number(1_234.5, "ru"), "1\u{a0}234,5");
    }
}
