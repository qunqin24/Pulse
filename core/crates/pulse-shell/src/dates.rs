//! Days and months as each of the six languages writes them.
use chrono::{Datelike, NaiveDate};

const ENGLISH: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const RUSSIAN: [&str; 12] = [
    "январь",
    "февраль",
    "март",
    "апрель",
    "май",
    "июнь",
    "июль",
    "август",
    "сентябрь",
    "октябрь",
    "ноябрь",
    "декабрь",
];
const RUSSIAN_SHORT: [&str; 12] = [
    "янв.",
    "февр.",
    "мар.",
    "апр.",
    "мая",
    "июн.",
    "июл.",
    "авг.",
    "сент.",
    "окт.",
    "нояб.",
    "дек.",
];

fn named(names: [&'static str; 12], date: NaiveDate) -> &'static str {
    names.get(date.month0() as usize).copied().unwrap_or("")
}

fn english_short(date: NaiveDate) -> &'static str {
    named(ENGLISH, date).get(..3).unwrap_or("")
}

/// "Dec", "12月".
pub fn month(language: &str, date: NaiveDate) -> String {
    match language {
        "zh-Hans" | "zh-Hant" | "ja" => format!("{}月", date.month()),
        "ko" => format!("{}월", date.month()),
        // On its own the month is not in the genitive.
        "ru" if date.month() == 5 => "май".into(),
        "ru" => named(RUSSIAN_SHORT, date).into(),
        _ => english_short(date).into(),
    }
}

/// "Dec 24", "12月24日".
pub fn day(language: &str, date: NaiveDate) -> String {
    let (month, day) = (date.month(), date.day());
    match language {
        "zh-Hans" | "zh-Hant" | "ja" => format!("{month}月{day}日"),
        "ko" => format!("{month}월 {day}일"),
        "ru" => format!("{day} {}", named(RUSSIAN_SHORT, date)),
        _ => format!("{} {day}", english_short(date)),
    }
}

/// "Dec 24, 2026", "2026年12月24日".
pub fn full(language: &str, date: NaiveDate) -> String {
    let (year, day) = (date.year(), day(language, date));
    match language {
        "zh-Hans" | "zh-Hant" | "ja" => format!("{year}年{day}"),
        "ko" => format!("{year}년 {day}"),
        "ru" => format!("{day} {year} г."),
        _ => format!("{day}, {year}"),
    }
}

/// "December 2026", "2026年12月".
pub fn month_of_year(language: &str, date: NaiveDate) -> String {
    let (year, month) = (date.year(), date.month());
    match language {
        "zh-Hans" | "zh-Hant" | "ja" => format!("{year}年{month}月"),
        "ko" => format!("{year}년 {month}월"),
        "ru" => format!("{} {year} г.", named(RUSSIAN, date)),
        _ => format!("{} {year}", named(ENGLISH, date)),
    }
}

/// "Dec 14 – Dec 20, 2026", with the year once where it is the same.
pub fn span(language: &str, first: NaiveDate, last: NaiveDate) -> String {
    if first == last {
        return full(language, first);
    }
    let one_year = first.year() == last.year();
    let year_first = matches!(language, "zh-Hans" | "zh-Hant" | "ja" | "ko");
    let before = if one_year && !year_first {
        day(language, first)
    } else {
        full(language, first)
    };
    let after = if one_year && year_first {
        day(language, last)
    } else {
        full(language, last)
    };
    format!("{before} – {after}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_language_writes_a_date_its_own_way() {
        let at = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
        let written = |language| {
            [
                month(language, at(5, 1)),
                day(language, at(5, 4)),
                full(language, at(5, 4)),
                month_of_year(language, at(5, 1)),
                span(language, at(5, 4), at(5, 10)),
            ]
        };
        assert_eq!(
            written("en"),
            [
                "May",
                "May 4",
                "May 4, 2026",
                "May 2026",
                "May 4 – May 10, 2026"
            ]
        );
        assert_eq!(
            written("zh-Hans"),
            [
                "5月",
                "5月4日",
                "2026年5月4日",
                "2026年5月",
                "2026年5月4日 – 5月10日"
            ]
        );
        assert_eq!(
            written("ko"),
            [
                "5월",
                "5월 4일",
                "2026년 5월 4일",
                "2026년 5월",
                "2026년 5월 4일 – 5월 10일"
            ]
        );
        assert_eq!(
            written("ru"),
            [
                "май",
                "4 мая",
                "4 мая 2026 г.",
                "май 2026 г.",
                "4 мая – 10 мая 2026 г."
            ]
        );
        let new_year = NaiveDate::from_ymd_opt(2027, 1, 3).unwrap();
        assert_eq!(
            span("en", at(12, 28), new_year),
            "Dec 28, 2026 – Jan 3, 2027"
        );
        assert_eq!(span("ja", at(12, 28), at(12, 28)), "2026年12月28日");
    }
}
