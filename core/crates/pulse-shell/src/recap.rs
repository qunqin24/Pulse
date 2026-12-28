//! The usage recap: a day, a week, a month or a year as a few cards, from the
//! records Token spend reads. Swift's `Recap*`; every figure and sentence is decided here
//! and the window only draws. See `Docs/recap.md`.
mod cards;
pub mod data;
pub mod deck;
mod format;
pub mod periods;
#[cfg(test)]
mod tests;
pub mod year_story;

pub use cards::Card;

use crate::words::Words;
use chrono::{NaiveDate, Weekday};
use data::{Kind, Recap};
use deck::Deck;
use format::Format;
use pulse_engine::{
    money::{DisplayCurrency, Money, Rates},
    recap_notice::RecapPeriod,
};
use serde::Serialize;

/// A month's price in dollars: past anything sold, and low enough that a
/// stray extra digit is refused.
const MOST: f64 = 10_000.;

/// What was typed in the price field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Price {
    None,
    Amount(f64),
    Refused,
}

pub fn price_typed(typed: &str) -> Price {
    let text = typed.trim();
    if text.is_empty() {
        return Price::None;
    }
    let text = text.strip_prefix('$').map_or(text, str::trim);
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let fraction = |part: &str| digits(part) && part.len() <= 2;
    let plain = || match text.split_once(['.', ',']) {
        Some((whole, part)) => (digits(whole) && fraction(part)).then(|| format!("{whole}.{part}")),
        None => digits(text).then(|| text.to_owned()),
    };
    // "1,200.50"
    let grouped = || {
        let (whole, part) = text
            .split_once('.')
            .map_or((text, None), |(w, p)| (w, Some(p)));
        let mut groups = whole.split(',');
        let first = groups.next()?;
        let rest: Vec<&str> = groups.collect();
        let valid = digits(first)
            && first.len() <= 3
            && !rest.is_empty()
            && rest.iter().all(|group| digits(group) && group.len() == 3)
            && part.is_none_or(fraction);
        valid.then(|| {
            let whole = whole.replace(',', "");
            part.map_or(whole.clone(), |part| format!("{whole}.{part}"))
        })
    };
    match plain()
        .or_else(grouped)
        .and_then(|text| text.parse::<f64>().ok())
    {
        Some(0.) => Price::None,
        Some(value) if value <= MOST => Price::Amount(value),
        _ => Price::Refused,
    }
}

/// The saved price, if it is one.
pub fn price_kept(amount: Option<f64>) -> Option<f64> {
    amount.filter(|amount| *amount > 0. && *amount <= MOST)
}

/// As the field shows it: no grouping, at most two decimals.
pub fn price_text(amount: Option<f64>, language: &str) -> String {
    price_kept(amount).map_or_else(String::new, |amount| {
        let text = format!("{amount:.2}");
        let text = text.trim_end_matches('0').trim_end_matches('.');
        if language == "ru" {
            text.replace('.', ",")
        } else {
            text.to_owned()
        }
    })
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Choice {
    pub id: String,
    pub name: String,
}

/// The window's own texts.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Labels {
    pub period: String,
    pub earlier: String,
    pub later: String,
    pub price: String,
    pub price_note: String,
    pub privacy: String,
    pub hide_projects: String,
    pub save: String,
    pub save_all: String,
    pub copy: String,
    pub share: String,
    pub saved: String,
    pub copied: String,
    pub failed: String,
    pub previous: String,
    pub next: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecapView {
    pub title: String,
    /// "needsReading", "loading", "failed", "empty" or "ready".
    pub state: String,
    pub heading: String,
    pub detail: String,
    /// The words of the one button of a state that has one.
    pub button: String,
    /// How far the first read is, and "2/5".
    pub progress: Option<f64>,
    pub step: String,
    pub labels: Labels,
    pub kinds: Vec<Choice>,
    pub kind: String,
    pub periods: Vec<Choice>,
    pub period: String,
    /// The period before and after, "" where there is none.
    pub earlier: String,
    pub later: String,
    pub price: String,
    pub hides: bool,
    /// Goes up each time the window is asked for.
    pub raised: u32,
    pub cards: Vec<Card>,
}

/// The month as the cards write it.
pub fn month_name(words: &Words, month: u32) -> String {
    Format {
        words,
        money: Money {
            currency: DisplayCurrency::Usd,
            rates: Rates::default(),
            manual: Rates::default(),
        },
        clock24: true,
    }
    .month_name(month)
}

/// The period as the list and the empty state name it.
pub fn period_title(language: &str, period: RecapPeriod) -> String {
    match (period, data::bounds(period)) {
        (RecapPeriod::Day { .. }, Some((start, _))) => {
            crate::dates::day_with_weekday(language, start)
        }
        (RecapPeriod::Week { .. }, Some((start, end))) => {
            crate::dates::week(language, start, end.pred_opt().unwrap_or(start), true)
        }
        (RecapPeriod::Year(year), _) => match language {
            "zh-Hans" | "zh-Hant" | "ja" => format!("{year}年"),
            "ko" => format!("{year}년"),
            _ => year.to_string(),
        },
        (RecapPeriod::Month { .. }, Some((start, _))) => {
            crate::dates::month_of_year(language, start)
        }
        _ => period.key(),
    }
}

/// The title and texts that are the same in every state.
pub fn frame(words: &Words, kind: Kind) -> RecapView {
    let say = |key: &str| words.say(key);
    RecapView {
        title: say(match kind {
            Kind::Day => "Daily Recap",
            Kind::Week => "Weekly Recap",
            Kind::Month => "Monthly Recap",
            Kind::Year => "Yearly Recap",
        }),
        labels: Labels {
            period: say("Period"),
            earlier: say("Earlier"),
            later: say("Later"),
            price: say("Monthly price"),
            price_note: say("Only used to work out payback. Leave it empty to leave payback out."),
            privacy: say("Privacy"),
            hide_projects: say("Hide project names"),
            save: say("Save image"),
            save_all: say("Save all"),
            copy: say("Copy image"),
            share: say("Share image"),
            saved: say("Saved"),
            copied: say("Copied"),
            failed: say("Couldn't make the image."),
            previous: say("Previous page"),
            next: say("Next page"),
        },
        kinds: Kind::ALL
            .iter()
            .map(|kind| Choice {
                id: kind.id().into(),
                name: say(match kind {
                    Kind::Day => "Day",
                    Kind::Week => "Week",
                    Kind::Month => "Month",
                    Kind::Year => "Year",
                }),
            })
            .collect(),
        kind: kind.id().into(),
        ..RecapView::default()
    }
}

/// The list of periods, which is known once the records are read.
pub fn choose(
    view: &mut RecapView,
    language: &str,
    period: RecapPeriod,
    earliest: Option<NaiveDate>,
    today: NaiveDate,
    first_weekday: Weekday,
) {
    let list = periods::listed(period, earliest, today, first_weekday);
    let at = list.iter().position(|known| *known == period);
    // Newest first: the one before is further down.
    view.earlier = at
        .and_then(|at| list.get(at + 1))
        .map_or_else(String::new, |period| period.key());
    view.later = at
        .and_then(|at| at.checked_sub(1))
        .and_then(|at| list.get(at))
        .map_or_else(String::new, |period| period.key());
    view.periods = list
        .iter()
        .map(|period| Choice {
            id: period.key(),
            name: period_title(language, *period),
        })
        .collect();
    view.period = period.key();
}

pub fn draw(
    recap: &Recap,
    words: &Words,
    money: Money,
    clock24: bool,
    price: Option<f64>,
    hides_projects: bool,
) -> Vec<Card> {
    let format = Format {
        words,
        money,
        clock24,
    };
    Deck::new(recap, &format, price_kept(price), hides_projects).draw()
}
