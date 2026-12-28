//! Numbers, hours and dates as the recap cards print them: Swift's
//! `RecapFormat.swift` and `RecapWords.swift`.
use crate::{dates, history, money, words::Words};
use chrono::{Datelike, NaiveDate};
use pulse_engine::{money::Money, usage_report::format_amount};
use serde::Serialize;

/// A number and its unit, which the cards set in two sizes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Figure {
    pub number: String,
    pub unit: String,
}

impl Figure {
    pub fn new(number: impl Into<String>, unit: impl Into<String>) -> Self {
        Self {
            number: number.into(),
            unit: unit.into(),
        }
    }

    pub fn text(&self) -> String {
        format!("{}{}", self.number, self.unit)
    }
}

/// "4764" → "4,764".
pub fn grouped(digits: &str) -> String {
    let (whole, rest) = digits.split_at(digits.find('.').unwrap_or(digits.len()));
    if whole.len() <= 3 {
        return digits.into();
    }
    let mut text = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text + rest
}

/// An amount with its thousands set apart, as the Mac writes money.
fn grouped_amount(text: &str) -> String {
    let start = text
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(text.len());
    let (sign, rest) = text.split_at(start);
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let (number, after) = rest.split_at(end);
    format!("{sign}{}{after}", grouped(number))
}

/// "41%", and "<1%" for a share that is there but would round to nothing.
pub fn percent(share: f64) -> String {
    let rounded = (share * 100.).round() as i64;
    if rounded == 0 && share > 0. {
        "<1%".into()
    } else {
        format!("{rounded}%")
    }
}

/// The same with the sign apart.
pub fn percent_figure(share: f64) -> Figure {
    let text = percent(share);
    Figure::new(text.trim_end_matches('%'), "%")
}

/// "6.7" under ten, "42" from ten up, "<0.1" rather than "0.0".
pub fn multiple(value: f64) -> String {
    if value > 0. && value < 0.05 {
        "<0.1".into()
    } else if value < 10. {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    }
}

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub struct Format<'a> {
    pub words: &'a Words,
    pub money: Money,
    pub clock24: bool,
}

impl Format<'_> {
    pub fn say(&self, key: &str) -> String {
        self.words.say(key)
    }

    pub fn fill(&self, key: &str, values: &[&str]) -> String {
        self.words.fill(key, values)
    }

    fn language(&self) -> &'static str {
        self.words.language
    }

    pub fn tokens(&self, count: i64) -> Figure {
        let text = history::tokens(count, self.language());
        let at = text
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(text.len());
        let (number, unit) = text.split_at(at);
        Figure::new(grouped(number), unit)
    }

    /// An estimate in US dollars, in the chosen currency.
    pub fn money(&self, usd: f64) -> String {
        grouped_amount(&money::estimate(&self.money, usd, 10.))
    }

    /// The currency estimates are shown in, and what a dollar is worth in it.
    pub fn currency(&self) -> (f64, &'static str) {
        self.money.converted(1.)
    }

    /// An amount already in the shown currency, rounded as `money` rounds.
    pub fn shown_money(&self, amount: f64) -> String {
        let code = self.currency().1;
        let cents = Money::has_cents(code);
        let places = if cents && amount.abs() < 10. { 2 } else { 0 };
        grouped_amount(&format_amount(amount, code, places))
    }

    /// A ruler label: whole units unless the step is under one.
    pub fn axis_money(&self, amount: f64, step: f64) -> String {
        let code = self.currency().1;
        let places = if step < 1. && Money::has_cents(code) {
            2
        } else {
            0
        };
        grouped_amount(&format_amount(amount, code, places))
    }

    fn twelve_hour(&self) -> bool {
        self.language() == "en" && !self.clock24
    }

    /// ("23:00", "") or ("11", "PM").
    pub fn hour(&self, hour: u32) -> Figure {
        if !self.twelve_hour() {
            return Figure::new(format!("{hour:02}:00"), "");
        }
        let twelve = if hour % 12 == 0 { 12 } else { hour % 12 };
        Figure::new(twelve.to_string(), if hour % 24 < 12 { "AM" } else { "PM" })
    }

    /// The same on one line.
    pub fn hour_label(&self, hour: u32) -> String {
        let figure = self.hour(hour);
        if figure.unit.is_empty() {
            figure.number
        } else {
            format!("{} {}", figure.number, figure.unit)
        }
    }

    /// Minutes after a midnight as a time of day.
    pub fn clock_time(&self, minutes: i64) -> String {
        let wrapped = minutes.rem_euclid(1440);
        let (hour, minute) = (wrapped / 60, wrapped % 60);
        if !self.twelve_hour() {
            return format!("{hour:02}:{minute:02}");
        }
        let twelve = if hour % 12 == 0 { 12 } else { hour % 12 };
        let half = if hour < 12 { "AM" } else { "PM" };
        format!("{twelve}:{minute:02} {half}")
    }

    /// "September", "九月", "9月", "9월".
    pub fn month_name(&self, month: u32) -> String {
        let Some(date) = NaiveDate::from_ymd_opt(2026, month, 1) else {
            return month.to_string();
        };
        match self.language() {
            "zh-Hans" => {
                const NAMES: [&str; 12] = [
                    "一月",
                    "二月",
                    "三月",
                    "四月",
                    "五月",
                    "六月",
                    "七月",
                    "八月",
                    "九月",
                    "十月",
                    "十一月",
                    "十二月",
                ];
                NAMES
                    .get(date.month0() as usize)
                    .copied()
                    .unwrap_or("")
                    .into()
            }
            "zh-Hant" | "ja" | "ko" => dates::month(self.language(), date),
            // The month and year with the year taken off.
            language => {
                let text = dates::month_of_year(language, date);
                text.split(' ').next().unwrap_or_default().into()
            }
        }
    }

    pub fn short_month(&self, month: u32) -> String {
        NaiveDate::from_ymd_opt(2026, month, 1)
            .map_or_else(String::new, |date| dates::month(self.language(), date))
    }

    /// The short name of a weekday, Monday = 0.
    pub fn weekday_name(&self, index: usize) -> String {
        let names: [&str; 7] = match self.language() {
            "zh-Hans" => ["周一", "周二", "周三", "周四", "周五", "周六", "周日"],
            "zh-Hant" => ["週一", "週二", "週三", "週四", "週五", "週六", "週日"],
            "ja" => ["月", "火", "水", "木", "金", "土", "日"],
            "ko" => ["월", "화", "수", "목", "금", "토", "일"],
            "ru" => ["пн", "вт", "ср", "чт", "пт", "сб", "вс"],
            _ => WEEKDAYS,
        };
        names.get(index).copied().unwrap_or("").into()
    }

    /// The column headings of a calendar, Monday first: one character where
    /// the language has one.
    pub fn weekday_headings(&self) -> Vec<String> {
        match self.language() {
            "zh-Hans" | "zh-Hant" => ["一", "二", "三", "四", "五", "六", "日"]
                .map(String::from)
                .into(),
            _ => (0..7).map(|index| self.weekday_name(index)).collect(),
        }
    }

    /// "2026", "2026年", "2026년".
    pub fn year_name(&self, year: i32) -> String {
        match self.language() {
            "zh-Hans" | "zh-Hant" | "ja" => format!("{year}年"),
            "ko" => format!("{year}년"),
            _ => year.to_string(),
        }
    }

    /// "Sun, Oct 18, 2026".
    pub fn day_with_weekday(&self, date: NaiveDate) -> String {
        dates::day_with_weekday(self.language(), date)
    }

    /// "Oct 12 – 18", with the year where it stands alone.
    pub fn week(&self, first: NaiveDate, last: NaiveDate, with_year: bool) -> String {
        dates::week(self.language(), first, last, with_year)
    }

    pub fn month_year(&self, date: NaiveDate) -> String {
        dates::month_of_year(self.language(), date)
    }

    pub fn day(&self, date: NaiveDate) -> String {
        dates::day(self.language(), date)
    }

    /// "Sep 17 · Thu".
    pub fn day_and_weekday(&self, date: NaiveDate) -> String {
        format!(
            "{} · {}",
            self.day(date),
            self.weekday_name(super::data::weekday_index(date))
        )
    }

    /// "9/21".
    pub fn short_day(&self, date: NaiveDate) -> String {
        let (month, day) = (date.month(), date.day());
        match self.language() {
            "ko" => format!("{month}. {day}."),
            "ru" => format!("{day:02}.{month:02}"),
            _ => format!("{month}/{day}"),
        }
    }

    pub fn day_range(&self, first: NaiveDate, last: NaiveDate) -> String {
        if first == last {
            self.short_day(first)
        } else {
            format!("{}–{}", self.short_day(first), self.short_day(last))
        }
    }

    /// Names joined as the language lists them.
    pub fn list(&self, names: &[&str]) -> String {
        let Some((last, rest)) = names.split_last() else {
            return String::new();
        };
        if rest.is_empty() {
            return (*last).into();
        }
        let (comma, and) = match self.language() {
            "zh-Hans" => ("、", "和"),
            "zh-Hant" => ("、", "和"),
            "ja" => ("、", "、"),
            "ko" => (", ", " 및 "),
            "ru" => (", ", " и "),
            _ if rest.len() > 1 => (", ", ", and "),
            _ => (", ", " and "),
        };
        format!("{}{and}{last}", rest.join(comma))
    }

    // ---- counts, each with a sentence of its own for one

    fn counted(&self, count: usize, one: &str, many: &str) -> String {
        if count == 1 {
            self.say(one)
        } else {
            self.fill(many, &[&count.to_string()])
        }
    }

    pub fn days(&self, count: usize) -> String {
        self.counted(count, "1 day", "%@ days")
    }

    pub fn days_unit(&self, count: usize) -> String {
        self.say(if count == 1 { "day" } else { "days" })
    }

    pub fn sessions(&self, count: i64) -> String {
        self.counted(count.max(0) as usize, "1 session", "%@ sessions")
    }

    pub fn agents(&self, count: usize) -> String {
        self.counted(count, "1 agent", "%@ agents")
    }

    pub fn active_days(&self, count: usize) -> String {
        self.counted(count, "1 active day", "%@ active days")
    }

    pub fn tools_unit(&self, count: usize) -> String {
        self.say(if count == 1 { "tool" } else { "tools" })
    }

    pub fn nights_past_midnight(&self, count: usize) -> String {
        self.counted(
            count,
            "One night ran past midnight",
            "%@ nights ran past midnight",
        )
    }
}
