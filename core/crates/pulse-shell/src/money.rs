//! How an estimate is written in the currency the user chose: the upper half
//! of Swift's `Money.swift`, and the rate field of `CurrencySettingsGroup`.
//! What a provider reports itself is never converted, and does not come here.
use pulse_engine::{money::Money, usage_report::format_amount};

/// The highest rate a user can type.
const MAXIMUM_RATE: f64 = 100_000.;

/// An estimate in US dollars, written in the chosen currency: two places below
/// `whole_from` (in that currency), whole units from there, and always whole
/// for yen and won. Dollars stay dollars while there is no rate.
pub fn estimate(money: &Money, usd: f64, whole_from: f64) -> String {
    let (amount, code) = money.converted(usd);
    let cents = Money::has_cents(code);
    let (unit, places) = if cents { (0.01, 2) } else { (1., 0) };
    if amount > 0. && amount < unit {
        // Too small to show is still not free.
        return format!("< {}", format_amount(unit, code, places));
    }
    let places = if amount.abs() < whole_from { places } else { 0 };
    format_amount(amount, code, places)
}

/// The same with every digit that counts, up to fifteen.
pub fn exact(money: &Money, usd: f64) -> String {
    let (amount, code) = money.converted(usd);
    if amount == 0. || !amount.is_finite() {
        return estimate(money, 0., f64::INFINITY);
    }
    let rounded = format!("{amount:.14e}").parse().unwrap_or(amount);
    let places = format!("{rounded}")
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    format_amount(rounded, code, places)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RateEntry {
    Blank,
    Rate(f64),
    Refused,
}

/// The field is read whole: a sign, a letter or a stray separator refuses it.
pub fn rate_entry(typed: &str) -> RateEntry {
    let text = typed.trim();
    if text.is_empty() {
        return RateEntry::Blank;
    }
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let plain = |text: &str| match text.split_once(['.', ',']) {
        Some((whole, fraction)) => {
            (digits(whole) && digits(fraction)).then(|| format!("{whole}.{fraction}"))
        }
        None => digits(text).then(|| text.to_owned()),
    };
    // "1,339.81": a comma before every three digits.
    let grouped = |text: &str| {
        let (whole, fraction) = text.split_once('.').unwrap_or((text, "0"));
        let mut groups = whole.split(',');
        let first = groups.next().is_some_and(|g| digits(g) && g.len() <= 3);
        (first
            && whole.contains(',')
            && digits(fraction)
            && groups.all(|g| digits(g) && g.len() == 3))
        .then(|| format!("{}.{fraction}", whole.replace(',', "")))
    };
    plain(text)
        .or_else(|| grouped(text))
        .and_then(|number| number.parse::<f64>().ok())
        .filter(|rate| rate.is_finite() && *rate > 0. && *rate <= MAXIMUM_RATE)
        .map_or(RateEntry::Refused, RateEntry::Rate)
}

/// A figure for a field: at most four places, nothing grouped.
pub fn plain(value: f64) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_engine::money::DisplayCurrency;

    fn money(currency: DisplayCurrency, rate: Option<f64>) -> Money {
        Money {
            currency,
            rates: rate
                .map(|rate| (currency.code().to_owned(), rate))
                .into_iter()
                .collect(),
            ..Money::default()
        }
    }

    // MoneyTests.noRateStaysInDollars, convertsAtTheRate, wholeUnits, wholeFrom
    #[test]
    fn an_estimate_is_written_in_the_chosen_currency() {
        let dollars = Money::default();
        assert_eq!(estimate(&dollars, 58.171, 100.), "$58.17");
        assert_eq!(estimate(&dollars, 218.6, 100.), "$219");
        assert_eq!(estimate(&dollars, 1_234.5, 1_000.), "$1,234");
        assert_eq!(estimate(&dollars, 0.004, 100.), "< $0.01");
        assert_eq!(estimate(&dollars, 0., 100.), "$0.00");

        let unknown = money(DisplayCurrency::Cny, None);
        assert_eq!(estimate(&unknown, 12.5, 1_000.), "$12.50");

        let yuan = money(DisplayCurrency::Cny, Some(7.));
        assert_eq!(estimate(&yuan, 10., 1_000.), "¥70.00");
        assert_eq!(estimate(&yuan, 20., 100.), "¥140");
        assert_eq!(estimate(&yuan, 10., 100.), "¥70.00");

        let yen = money(DisplayCurrency::Jpy, Some(150.));
        assert_eq!(estimate(&yen, 1.234, 1_000.), "¥185");
        assert_eq!(estimate(&yen, 0.001, 1_000.), "< ¥1");
        let prefixed = money(DisplayCurrency::Twd, Some(30.));
        assert_eq!(estimate(&prefixed, 1., 1_000.), "NT$30.00");
    }

    // MoneyTests.exactEstimate
    #[test]
    fn an_exact_estimate_keeps_every_digit() {
        let yuan = money(DisplayCurrency::Cny, Some(7.));
        assert_eq!(exact(&yuan, 1e-7), "¥0.0000007");
        assert_eq!(exact(&yuan, 0.), "¥0.00");
        assert_eq!(exact(&Money::default(), 1_234.567_891), "$1,234.567891");
        assert_eq!(exact(&Money::default(), 0.1 + 0.2), "$0.3");
    }

    // MoneyTests.typedRates
    #[test]
    fn a_typed_rate_is_read_whole() {
        for (typed, entry) in [
            ("7.12", RateEntry::Rate(7.12)),
            (" 7,12 ", RateEntry::Rate(7.12)),
            ("1,339.81", RateEntry::Rate(1339.81)),
            ("1339", RateEntry::Rate(1339.)),
            ("", RateEntry::Blank),
            ("-7.12", RateEntry::Refused),
            ("7.1.2", RateEntry::Refused),
            ("7 CNY", RateEntry::Refused),
            ("¥7", RateEntry::Refused),
            ("0", RateEntry::Refused),
            ("inf", RateEntry::Refused),
            ("9999999", RateEntry::Refused),
            ("1,23,456", RateEntry::Refused),
        ] {
            assert_eq!(rate_entry(typed), entry, "{typed}");
        }
        assert_eq!(plain(7.), "7");
        assert_eq!(plain(6.706494), "6.7065");
        assert_eq!(plain(1000.), "1000");
    }
}
