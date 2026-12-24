use chrono::TimeDelta;
use pulse_model::*;

const NOW: Instant = Instant::UNIX_EPOCH;
fn window(f: f64) -> UsageWindow {
    UsageWindow::new("w", Kind::FiveHour, f, 18000, None)
}

#[test]
fn provider_and_account_roundtrip() {
    assert_eq!(ProviderId::ALL.len(), 87);
    for id in ProviderId::ALL {
        let raw = id.raw();
        assert_eq!(serde_json::to_value(id).unwrap(), raw);
        assert_eq!(raw.parse::<ProviderId>().unwrap(), *id);
        for suffix in ["", "#work", "#x#y"] {
            let s = format!("{raw}{suffix}");
            assert_eq!(s.parse::<AccountKey>().unwrap().id(), s);
        }
    }
}
// UsageWindowTests.smallestNonZeroReadingShows, almostFullIsNotFull, remainingIsHeldOffBothEnds
#[test]
fn figures() {
    for (f, n) in [
        (0., 0),
        (0.0003, 1),
        (0.004, 1),
        (0.996, 99),
        (1., 100),
        (1.4, 100),
    ] {
        assert_eq!(window(f).percent_value(false), n);
        assert_eq!(UsageWindow::percent_for(f, false), n);
    }
    for (f, n) in [(0.996, 1), (0.004, 99), (0., 100), (1., 0)] {
        assert_eq!(window(f).percent_value(true), n)
    }
}
// UsageWindowTests.elapsedNeedsAStatedLength, clockCanShowTimeRemaining, remainingClockNeedsAStatedLength
#[test]
fn clock() {
    use WindowClockDirection::*;
    let mut w = window(0.5);
    assert!(w.elapsed_fraction(NOW).is_none());
    assert!(w.window_clock_fraction(Remaining, NOW).is_none());
    for (s, e, r) in [(9000, 0.5, 0.5), (18000, 0., 1.), (-60, 1., 0.)] {
        w.resets_at = Some(NOW + TimeDelta::seconds(s));
        assert_eq!(w.elapsed_fraction(NOW), Some(e));
        assert_eq!(w.window_clock_fraction(Elapsed, NOW), Some(e));
        assert_eq!(w.window_clock_fraction(Remaining, NOW), Some(r));
    }
    w.reports_length = false;
    assert!(w.elapsed_fraction(NOW).is_none());
    assert!(w.window_clock_fraction(Remaining, NOW).is_none());
}
// SecondWindowTests: singleWindow, nextFullest, followsThePin, staysInsideTheModelGroup,
// groupBeatsFullness, fallsBackOutsideTheGroup, unscopedWindowsPair, tiesAreStable, ties.
#[test]
fn pairs() {
    let check = |rows: &[(&str, f64, &str)],
                 pin: Option<&str>,
                 first: Option<&str>,
                 second: Option<&str>| {
        let mut u = ProviderUsage::new(
            AccountKey::primary(ProviderId::ClaudeCode),
            State::Live,
            Some(NOW),
        );
        for &(id, f, scope) in rows {
            u.windows.push(UsageWindow {
                id: id.into(),
                scope: (!scope.is_empty()).then(|| scope.into()),
                ..window(f)
            });
        }
        assert_eq!(u.headline_window(pin).map(|w| w.id.as_str()), first);
        assert_eq!(u.second_window(pin).map(|w| w.id.as_str()), second);
    };
    check(&[], None, None, None);
    check(&[("only", 0.4, "")], None, Some("only"), None);
    let rows = [
        ("5h", 0.82, ""),
        ("weekly", 0.34, ""),
        ("monthly", 0.61, ""),
    ];
    check(&rows, None, Some("5h"), Some("monthly"));
    check(&rows[..2], Some("weekly"), Some("weekly"), Some("5h"));
    check(
        &[
            ("gemini-5h", 0., "Gemini"),
            ("gemini-weekly", 0.01, "Gemini"),
            ("3p-5h", 0., "Claude and GPT"),
            ("3p-weekly", 0., "Claude and GPT"),
        ],
        None,
        Some("gemini-weekly"),
        Some("gemini-5h"),
    );
    check(
        &[
            ("a-5h", 0.9, "A"),
            ("a-weekly", 0.1, "A"),
            ("b-weekly", 0.6, "B"),
        ],
        None,
        Some("a-5h"),
        Some("a-weekly"),
    );
    check(
        &[("solo", 0.8, "A"), ("other", 0.3, "B")],
        None,
        Some("solo"),
        Some("other"),
    );
    check(
        &[
            ("5h", 0.14, ""),
            ("weekly", 0.08, ""),
            ("weekly-scoped", 0., "Fable"),
        ],
        None,
        Some("5h"),
        Some("weekly"),
    );
    check(
        &[("first", 0.5, ""), ("second", 0., ""), ("third", 0., "")],
        None,
        Some("first"),
        Some("second"),
    );
    check(
        &[("a", 0.5, ""), ("b", 0.5, "")],
        None,
        Some("a"),
        Some("b"),
    );
}
// ExhaustionVerdictTests, BalanceRingSpentTests
#[test]
fn exhaustion() {
    let mut w = window(1.);
    assert!(w.is_spent());
    w.reports_exhaustion = true;
    assert_eq!(w.percent_value(false), 100);
    assert!(!w.is_spent());
    w.is_exhausted = true;
    assert!(w.is_spent());
    for kind in [Kind::Balance, Kind::TopUp] {
        assert!(!UsageWindow { kind, ..window(1.) }.is_spent());
    }
}
// DurationOverflowTests.length
#[test]
fn lengths() {
    assert_eq!(UsageWindow::length(5, 3600), Some(18000));
    assert_eq!(UsageWindow::length(i64::MAX, 86400), None);
    assert_eq!(UsageWindow::length(11 * 366, 86400), None);
    assert_eq!(UsageWindow::length(0, 60), None);
}
// QoderParsingTests, V2EXParsingTests
#[test]
fn turnover() {
    let mut w = window(0.);
    w.kind = Kind::Credits;
    w.resets_at = Some(NOW);
    assert!(!w.has_turned_over(0.9, Some(NOW)));
    assert!(w.has_turned_over(0.9, Some(NOW - TimeDelta::days(1))));
    w.kind = Kind::SharedCredits;
    assert!(!w.has_turned_over(0.9, None));
    w.kind = Kind::TopUp;
    assert!(!w.has_turned_over(0.9, None));
}
// ProductShareTests.splitGoesWithItsWeek
#[test]
fn weekly_share() {
    let mut u = ProviderUsage::new(
        AccountKey::primary(ProviderId::ClaudeCode),
        State::Live,
        Some(NOW),
    );
    u.windows = vec![
        UsageWindow::new("session", Kind::FiveHour, 0., 18000, None),
        UsageWindow::new("week", Kind::Weekly, 0., 604800, Some(NOW)),
    ];
    u.product_share = ProductShare::new(
        vec![ProductRow {
            name: "Claude Code".into(),
            percent: 94.,
        }],
        None,
    );
    assert!(
        u.current(NOW - TimeDelta::minutes(1))
            .unwrap()
            .product_share
            .is_some()
    );
    let current = u.current(NOW).unwrap();
    assert!(current.product_share.is_none());
    assert_eq!(
        current
            .windows
            .iter()
            .map(|w| w.id.as_str())
            .collect::<Vec<_>>(),
        ["session"]
    );
}
