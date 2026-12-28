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

/// "Sun, Oct 18, 2026": a day as the recap's list and window name it, as
/// the Mac's date template writes it in each language.
pub fn day_with_weekday(language: &str, date: NaiveDate) -> String {
    let at = date.weekday().num_days_from_monday() as usize;
    let weekday = |names: [&'static str; 7]| names.get(at).copied().unwrap_or("");
    let full = full(language, date);
    match language {
        "zh-Hans" => {
            let name = weekday(["周一", "周二", "周三", "周四", "周五", "周六", "周日"]);
            format!("{full} {name}")
        }
        "zh-Hant" => {
            let name = weekday(["週一", "週二", "週三", "週四", "週五", "週六", "週日"]);
            format!("{full}{name}")
        }
        "ja" => format!(
            "{full}({})",
            weekday(["月", "火", "水", "木", "金", "土", "日"])
        ),
        "ko" => format!(
            "{full} ({})",
            weekday(["월", "화", "수", "목", "금", "토", "일"])
        ),
        "ru" => format!(
            "{}, {full}",
            weekday(["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"])
        ),
        _ => format!(
            "{}, {full}",
            weekday(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"])
        ),
    }
}

/// "Oct 12 – 18", "10月12日至18日": a week by its first and last day, joined as
/// the Mac's interval formatter joins them. A week over New Year names both
/// years whether or not they were asked for.
pub fn week(language: &str, first: NaiveDate, last: NaiveDate, with_year: bool) -> String {
    let same_year = first.year() == last.year();
    let same_month = same_year && first.month() == last.month();
    let with_year = with_year || !same_year;
    let number = last.day();
    let start = if same_year {
        day(language, first)
    } else {
        full(language, first)
    };
    let end = if same_year {
        day(language, last)
    } else {
        full(language, last)
    };
    let year = first.year();
    match language {
        "zh-Hans" | "zh-Hant" | "ja" | "ko" => {
            let end = match (same_month, language) {
                (false, _) => end,
                (true, "ko") => format!("{number}일"),
                (true, _) => format!("{number}日"),
            };
            // The simplified formatter writes a dash where the years are shown.
            let joint = match language {
                "zh-Hans" if with_year => "\u{2009}–\u{2009}",
                "zh-Hans" | "zh-Hant" => "至",
                "ja" => "～",
                _ => "~",
            };
            let lead = match language {
                _ if !with_year || !same_year => String::new(),
                "ko" => format!("{year}년 "),
                _ => format!("{year}年"),
            };
            format!("{lead}{start}{joint}{end}")
        }
        "ru" => {
            let text = if same_month {
                format!("{}—{end}", first.day())
            } else if same_year {
                format!("{start}\u{2009}—\u{2009}{end}")
            } else {
                // Each with its year, and "г." once at the end.
                let start = start.trim_end_matches(" г.");
                format!("{start}\u{2009}—\u{2009}{end}")
            };
            if with_year && same_year {
                format!("{text} {year} г.")
            } else {
                text
            }
        }
        _ => {
            let end = if same_month { number.to_string() } else { end };
            let text = format!("{start}\u{2009}–\u{2009}{end}");
            if with_year && same_year {
                format!("{text}, {year}")
            } else {
                text
            }
        }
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
    fn a_day_and_a_week_are_named_as_the_mac_names_them() {
        let at = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
        let written = |language| {
            [
                day_with_weekday(language, at(2026, 10, 18)),
                week(language, at(2026, 10, 12), at(2026, 10, 18), false),
                week(language, at(2026, 10, 12), at(2026, 10, 18), true),
                week(language, at(2026, 9, 28), at(2026, 10, 4), true),
                week(language, at(2026, 12, 28), at(2027, 1, 3), false),
            ]
            .map(|text| text.replace('\u{2009}', " "))
        };
        assert_eq!(
            written("en"),
            [
                "Sun, Oct 18, 2026",
                "Oct 12 – 18",
                "Oct 12 – 18, 2026",
                "Sep 28 – Oct 4, 2026",
                "Dec 28, 2026 – Jan 3, 2027"
            ]
        );
        assert_eq!(
            written("zh-Hans"),
            [
                "2026年10月18日 周日",
                "10月12日至18日",
                "2026年10月12日 – 18日",
                "2026年9月28日 – 10月4日",
                "2026年12月28日 – 2027年1月3日"
            ]
        );
        assert_eq!(
            written("zh-Hant"),
            [
                "2026年10月18日週日",
                "10月12日至18日",
                "2026年10月12日至18日",
                "2026年9月28日至10月4日",
                "2026年12月28日至2027年1月3日"
            ]
        );
        assert_eq!(
            written("ja"),
            [
                "2026年10月18日(日)",
                "10月12日～18日",
                "2026年10月12日～18日",
                "2026年9月28日～10月4日",
                "2026年12月28日～2027年1月3日"
            ]
        );
        assert_eq!(
            written("ko"),
            [
                "2026년 10월 18일 (일)",
                "10월 12일~18일",
                "2026년 10월 12일~18일",
                "2026년 9월 28일~10월 4일",
                "2026년 12월 28일~2027년 1월 3일"
            ]
        );
        assert_eq!(
            written("ru"),
            [
                "Вс, 18 окт. 2026 г.",
                "12—18 окт.",
                "12—18 окт. 2026 г.",
                "28 сент. — 4 окт. 2026 г.",
                "28 дек. 2026 — 3 янв. 2027 г."
            ]
        );
    }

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
