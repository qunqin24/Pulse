//! Swift's `ModelSpendSummaryTests` and `ModelTrendTests`.
use super::*;
use crate::{summary::sorted, test_support::*};
use pulse_engine::{
    PriceTable,
    usage_ledger::{LedgerDay, LedgerOrigin},
};

fn prices() -> PriceTable {
    [
        ("alpha", price("Alpha", [1., 10.], Some([0.1, 1.]))),
        ("alpha-1", price("Alpha", [1., 10.], Some([0.1, 1.]))),
        ("alpha-2", price("Alpha", [1., 10.], Some([0.1, 1.]))),
        ("beta", price("Beta", [2., 20.], Some([0., 0.]))),
        // Each kind at a rate of its own, so that a mix-up shows.
        ("rates", price("Rates", [1., 2.], Some([3., 4.]))),
        ("no-cache", price("No Cache", [5., 6.], None)),
        ("free", price("Free", [0., 0.], Some([0., 0.]))),
        ("cheap", price("Shared", [1., 0.], Some([0., 0.]))),
        ("dear", price("Shared", [100., 0.], Some([0., 0.]))),
    ]
    .map(|(id, price)| (id.to_owned(), price))
    .into()
}

fn read(entries: &[(Instant, &str, TokenTally)]) -> UsageLedger {
    let entries: Vec<_> = entries
        .iter()
        .map(|(at, model, tally)| (*at, *model, tally.clone(), None))
        .collect();
    priced(&entries, &prices(), UTC)
}

fn over(held: &Ledgers, name: &str, days: i64) -> ModelSpendSummary {
    let bounds = Bounds::last(days, now(), UTC);
    ModelSpendSummary::of(held, name, bounds, now(), UTC, &BTreeSet::new())
}

fn one(ledger: UsageLedger, name: &str) -> ModelSpendSummary {
    over(&ledgers([(SpendAgent::OpenCode, ledger)]), name, 7)
}

fn worked(summary: &ModelSpendSummary) -> &ModelDay {
    summary.days.iter().find(|day| day.tokens > 0).unwrap()
}

const MILLION: i64 = 1_000_000;

#[test]
fn two_models_of_one_day_keep_their_own_kinds_hours_and_money() {
    let ledger = read(&[
        (at(0, 10), "alpha", input(100)),
        (at(0, 11), "beta", tally(900, 0, 0, 5)),
    ]);
    let alpha = one(ledger.clone(), "Alpha");
    assert_eq!((alpha.tokens, &alpha.tally), (100, &Some(input(100))));
    assert_eq!(alpha.hours, Some(BTreeMap::from([(10, 100)])));
    let beta = one(ledger, "Beta");
    assert_eq!(
        (beta.tokens, &beta.tally),
        (905, &Some(tally(900, 0, 0, 5)))
    );
    assert_eq!(beta.hours, Some(BTreeMap::from([(11, 905)])));

    let ledger = read(&[
        (at(0, 10), "rates", input(MILLION)),
        (at(0, 11), "no-cache", input(MILLION)),
    ]);
    assert_eq!(
        one(ledger.clone(), "Rates").cost.map(TokenCost::total),
        Some(1.)
    );
    assert_eq!(one(ledger, "No Cache").cost.map(TokenCost::total), Some(5.));
}

#[test]
fn one_name_adds_up_its_ids_over_agents() {
    let held = ledgers([
        (
            SpendAgent::OpenCode,
            read(&[(at(0, 10), "alpha-1", input(100))]),
        ),
        (
            SpendAgent::KimiCli,
            read(&[(at(1, 10), "alpha-2", tally(0, 0, 0, 200))]),
        ),
    ]);
    let summary = over(&held, "Alpha", 7);
    assert_eq!((summary.name.as_str(), summary.tokens), ("Alpha", 300));
    assert_eq!(summary.tally, Some(tally(100, 0, 0, 200)));
    let agents: Vec<_> = summary.agents.iter().map(|own| own.agent).collect();
    assert_eq!(agents, [SpendAgent::KimiCli, SpendAgent::OpenCode]);
    assert_eq!(summary.days.iter().map(|day| day.tokens).sum::<i64>(), 300);
    assert_eq!(
        summary.raw_ids,
        BTreeSet::from(["alpha-1".into(), "alpha-2".into()])
    );
    let page = crate::SpendSummary::of(
        &held,
        Bounds::last(7, now(), UTC),
        now(),
        UTC,
        &BTreeSet::new(),
    );
    assert_eq!(page.models[0].tokens, summary.tokens);
}

#[test]
fn equal_agents_are_ordered_by_name() {
    let ledger = read(&[(at(0, 10), "alpha", input(100))]);
    let held = ledgers([
        (SpendAgent::Codex, ledger.clone()),
        (SpendAgent::ClaudeCode, ledger),
    ]);
    let summary = over(&held, "Alpha", 7);
    let agents: Vec<_> = summary.agents.iter().map(|own| own.agent).collect();
    assert_eq!(agents, [SpendAgent::ClaudeCode, SpendAgent::Codex]);
}

#[test]
fn a_span_has_its_quiet_days_and_all_time_starts_at_the_first_use() {
    let held = ledgers([
        (
            SpendAgent::OpenCode,
            read(&[
                (at(0, 12), "alpha", input(10)),
                (at(6, 12), "alpha", input(20)),
                (at(7, 12), "alpha", input(5)),
                (at(9, 12), "alpha", input(40)),
            ]),
        ),
        (
            SpendAgent::KimiCli,
            read(&[(at(20, 12), "beta", input(999))]),
        ),
    ]);
    let today = over(&held, "Alpha", 1);
    assert_eq!((today.tokens, today.days.len()), (10, 1));
    let week = over(&held, "Alpha", 7);
    assert_eq!(
        (week.tokens, week.days.len(), week.active_days()),
        (30, 7, 2)
    );
    let all = ModelSpendSummary::of(&held, "Alpha", Bounds::ALL, now(), UTC, &BTreeSet::new());
    assert_eq!((all.tokens, all.days.len()), (75, 10));
    assert_eq!(all.days[0].date, at(9, 0));
    // Ids from outside the span count: a price is for the model.
    assert_eq!(today.raw_ids, all.raw_ids);
}

#[test]
fn nothing_in_the_span_is_empty() {
    let ledger = read(&[(at(0, 12), "alpha", input(10))]);
    let none = one(ledger.clone(), "beta");
    assert!(none.is_empty() && none.days.is_empty());
    assert_eq!((none.tally, none.hours), (None, None));
    let statistics = UsageLedger {
        origin: LedgerOrigin::ProviderStatistics,
        ..ledger
    };
    assert!(one(statistics, "Alpha").is_empty());
}

#[test]
fn each_kind_is_paid_at_its_own_rate_and_the_parts_are_the_whole() {
    let all = tally(MILLION, MILLION, MILLION, MILLION);
    let summary = one(read(&[(at(0, 10), "rates", all)]), "Rates");
    let expected = TokenCost {
        input: 1.,
        cache_write: 4.,
        cache_read: 3.,
        output: 2.,
    };
    assert!(summary.cost == Some(expected));
    assert_eq!(summary.unpriced_tokens, 0);
    assert!(worked(&summary).cost == Some(expected));
    assert_eq!(summary.agents[0].cost, Some(10.));

    // Without a rate of its own the cache costs what input does.
    let summary = one(
        read(&[(at(0, 10), "no-cache", tally(0, MILLION, MILLION, 0))]),
        "No Cache",
    );
    assert_eq!(summary.cost.map(TokenCost::total), Some(10.));
}

#[test]
fn two_ids_of_one_name_keep_their_own_rates() {
    let held = ledgers([
        (
            SpendAgent::OpenCode,
            read(&[(at(0, 10), "cheap", input(MILLION))]),
        ),
        (
            SpendAgent::KimiCli,
            read(&[(at(6, 10), "dear", input(MILLION))]),
        ),
    ]);
    assert_eq!(
        over(&held, "Shared", 1).cost.map(TokenCost::total),
        Some(1.)
    );
    let week = over(&held, "Shared", 7);
    assert_eq!(week.cost.map(TokenCost::total), Some(101.));
    let of = |agent| {
        week.agents
            .iter()
            .find(|own| own.agent == agent)
            .unwrap()
            .cost
    };
    assert_eq!(of(SpendAgent::KimiCli), Some(100.));
    assert_eq!(of(SpendAgent::OpenCode), Some(1.));
}

#[test]
fn a_model_without_a_price_has_no_money_and_a_free_one_costs_zero() {
    let none = one(
        read(&[(at(0, 10), "mystery", tally(5, 0, 0, 7))]),
        "mystery",
    );
    assert!(none.cost.is_none() && worked(&none).cost.is_none());
    assert_eq!((none.tokens, none.unpriced_tokens), (12, 12));
    assert_eq!(none.tally, Some(tally(5, 0, 0, 7)));
    assert_eq!(none.hours, Some(BTreeMap::from([(10, 12)])));
    assert_eq!(
        (none.agents[0].cost, none.agents[0].unpriced_tokens),
        (None, 12)
    );

    let free = one(read(&[(at(0, 10), "free", input(MILLION))]), "Free");
    assert!(free.cost == Some(TokenCost::default()));
    assert_eq!((free.unpriced_tokens, free.agents[0].cost), (0, Some(0.)));
}

/// One day of one model, put together by hand.
fn made(tokens: i64, split: Option<TokenTally>, cost: Option<f64>) -> UsageLedger {
    let mut day = LedgerDay::new(today(), tokens, 0., 0, counts(&[("alpha", tokens)]));
    day.model_tallies = split
        .into_iter()
        .map(|split| ("alpha".into(), split))
        .collect();
    day.model_costs = cost
        .into_iter()
        .map(|input| {
            let cost = TokenCost {
                input,
                ..TokenCost::default()
            };
            ("alpha".into(), cost)
        })
        .collect();
    UsageLedger {
        model_names: names(&[("alpha", "Alpha")]),
        ..ledger(vec![day])
    }
}

#[test]
fn part_of_a_price_is_a_subtotal_and_the_rest() {
    let mut ledger = made(MILLION, Some(input(MILLION)), Some(1.));
    ledger.days[0].models.insert("unknown".into(), 2 * MILLION);
    ledger.days[0]
        .model_tallies
        .insert("unknown".into(), input(2 * MILLION));
    ledger.model_names.insert("unknown".into(), "Alpha".into());
    ledger.days[0].tokens = 3 * MILLION;
    let summary = one(ledger, "Alpha");
    assert_eq!(summary.cost.map(TokenCost::total), Some(1.));
    assert_eq!(summary.unpriced_tokens, 2 * MILLION);
    assert_eq!(worked(&summary).unpriced_tokens, 2 * MILLION);
    assert_eq!(summary.agents[0].unpriced_tokens, 2 * MILLION);
}

#[test]
fn what_does_not_add_up_is_counted_and_not_paid() {
    let mut negative = made(500, Some(input(500)), Some(1.));
    negative.days[0].model_unclassified_tokens = counts(&[("alpha", -100)]);
    for (why, ledger) in [
        ("no money kept", made(500, Some(input(500)), None)),
        ("too few kinds", made(500, Some(input(100)), Some(1.))),
        ("no kinds", made(500, None, Some(1.))),
        (
            "too many to count",
            made(500, Some(tally(i64::MAX, 0, 0, 1)), Some(1.)),
        ),
        ("a negative rest", negative),
    ] {
        let kinds_known = why == "no money kept";
        let summary = one(ledger, "Alpha");
        assert_eq!(
            (summary.tokens, summary.unpriced_tokens),
            (500, 500),
            "{why}"
        );
        assert!(summary.cost.is_none(), "{why}");
        assert_eq!(summary.tally.is_some(), kinds_known, "{why}");
        assert_eq!(worked(&summary).tally.is_some(), kinds_known, "{why}");
        assert_eq!(summary.hours, None, "{why}");
    }
}

#[test]
fn hours_are_withheld_unless_every_agent_and_day_adds_up() {
    let with = |mut ledger: UsageLedger, slots: &[(Instant, i64)]| {
        ledger.slots = slots
            .iter()
            .map(|(start, tokens)| {
                let mut slot = slot(*start, *tokens, 0.);
                slot.models = kinds(&[("alpha", input(*tokens))]);
                slot
            })
            .collect();
        ledger
    };
    let hundred = || made(100, Some(input(100)), None);
    // One agent has twice its day, the other has nothing.
    let held = ledgers([
        (SpendAgent::OpenCode, with(hundred(), &[(at(0, 10), 200)])),
        (SpendAgent::KimiCli, with(hundred(), &[])),
    ]);
    let summary = over(&held, "Alpha", 7);
    assert_eq!((summary.tokens, &summary.tally), (200, &Some(input(200))));
    assert_eq!(summary.hours, None);

    // The right sum, with tokens on the wrong day.
    let mut two = hundred();
    let mut yesterday = two.days[0].clone();
    yesterday.date = at(1, 0);
    two.days.push(yesterday);
    assert_eq!(
        one(
            with(two.clone(), &[(at(0, 10), 50), (at(1, 10), 150)]),
            "Alpha"
        )
        .hours,
        None
    );
    let hours = one(with(two, &[(at(0, 10), 100), (at(1, 10), 100)]), "Alpha").hours;
    assert_eq!(hours, Some(BTreeMap::from([(10, 200)])));
}

fn table(days_ago: i64, tokens: i64, split: Option<TokenTally>, cost: Option<f64>) -> ModelDay {
    ModelDay {
        date: at(days_ago, 0),
        tokens,
        tally: split,
        cost: cost.map(|input| TokenCost {
            input,
            ..TokenCost::default()
        }),
        unpriced_tokens: 0,
        unclassified_tokens: 0,
    }
}

fn order(days: &[ModelDay], column: DayColumn, ascending: bool) -> Vec<i64> {
    sorted(days, column, ascending, false)
        .iter()
        .map(|day| day.tokens)
        .collect()
}

#[test]
fn a_missing_figure_sorts_last_and_a_real_zero_as_zero() {
    let days = [
        table(3, 10, Some(input(0)), Some(0.)),
        table(2, 20, Some(input(5)), Some(0.001)),
        table(1, 30, Some(input(5)), Some(100.5)),
        table(0, 40, None, None),
    ];
    assert_eq!(order(&days, DayColumn::Fresh, true), [10, 20, 30, 40]);
    assert_eq!(order(&days, DayColumn::Fresh, false), [30, 20, 10, 40]);
    assert_eq!(order(&days, DayColumn::Cost, true), [10, 20, 30, 40]);
    assert_eq!(order(&days, DayColumn::Cost, false), [30, 20, 10, 40]);
    assert_eq!(order(&days, DayColumn::Date, false), [40, 30, 20, 10]);
    assert_eq!(order(&days, DayColumn::Total, false), [40, 30, 20, 10]);
}

/// So many replies of 500 tokens in 10 seconds each.
fn timed(replies: i64, first_token: Option<f64>) -> Option<ReplyTiming> {
    Some(ReplyTiming {
        output_tokens: 500 * replies,
        seconds: 10. * replies as f64,
        replies,
        first_token_seconds: first_token.unwrap_or_default() * replies as f64,
        first_token_turns: if first_token.is_some() { replies } else { 0 },
    })
}

#[test]
fn a_week_is_drawn_by_the_day() {
    let ledger = priced(
        &[
            (
                at(2, 9),
                "alpha",
                tally(100, 0, 300, 600),
                timed(4, Some(1.5)),
            ),
            (at(0, 10), "alpha", tally(200, 0, 200, 100), timed(1, None)),
        ],
        &prices(),
        UTC,
    );
    let model = one(ledger, "Alpha");
    assert!(!model.trend_is_hourly);
    assert_eq!(model.trend.len(), 7);
    let first = &model.trend[4];
    assert_eq!(
        (first.tokens, first.cache_hit_rate),
        (Some(1_000), Some(0.75))
    );
    assert_eq!(
        (first.tokens_per_second, first.first_token),
        (Some(50.), Some(1.5))
    );
    // One reply is luck rather than a speed.
    let last = &model.trend[6];
    assert_eq!(
        (last.tokens_per_second, last.cache_hit_rate),
        (None, Some(0.5))
    );
    let quiet = &model.trend[5];
    assert_eq!((quiet.tokens, quiet.cache_hit_rate), (Some(0), None));
    assert_eq!(model.average_speed, Some(50.));
    assert_eq!(model.average_first_token, None);
    assert_eq!(model.cache_hit_rate, Some(500. / 800.));
}

#[test]
fn a_day_is_drawn_by_the_hour_up_to_the_one_in_progress() {
    let ledger = priced(
        &[
            (at(0, 3), "alpha", tally(10, 0, 30, 60), timed(3, None)),
            (
                at(0, 3) + TimeDelta::minutes(15),
                "alpha",
                tally(10, 0, 0, 10),
                None,
            ),
        ],
        &prices(),
        UTC,
    );
    let model = over(&ledgers([(SpendAgent::OpenCode, ledger)]), "Alpha", 1);
    assert!(model.trend_is_hourly);
    assert_eq!(model.trend.len(), 13);
    assert_eq!(
        (model.trend[3].tokens, model.trend[4].tokens),
        (Some(120), Some(0))
    );
    assert_eq!(model.trend[3].cache_hit_rate, Some(30. / 50.));
    assert_eq!(model.trend[3].tokens_per_second, Some(50.));
}

#[test]
fn the_day_the_clocks_go_back_has_25_hours() {
    let calendar = LedgerCalendar::in_zone("America/New_York".parse().unwrap());
    let date = |day| {
        calendar
            .day(chrono::NaiveDate::from_ymd_opt(2026, 11, day).unwrap())
            .unwrap()
    };
    let late = date(1) + TimeDelta::hours(24);
    let ledger = priced(&[(late, "alpha", input(7), None)], &prices(), calendar);
    let model = ModelSpendSummary::of(
        &ledgers([(SpendAgent::ClaudeCode, ledger)]),
        "Alpha",
        Bounds {
            from: Some(date(1)),
            until: Some(date(2)),
        },
        date(2) + TimeDelta::minutes(30),
        calendar,
        &BTreeSet::new(),
    );
    assert_eq!(model.trend.len(), 25);
    assert_eq!(model.trend.last().unwrap().tokens, Some(7));
    assert_eq!(
        model
            .trend
            .iter()
            .filter_map(|point| point.tokens)
            .sum::<i64>(),
        7
    );
}

#[test]
fn a_source_that_records_no_cache_has_no_hit_rate() {
    let mut ledger = read(&[(at(0, 10), "alpha", tally(100, 0, 300, 0))]);
    assert_eq!(one(ledger.clone(), "Alpha").cache_hit_rate, Some(0.75));
    ledger.reports_cache_reads = false;
    let model = one(ledger, "Alpha");
    assert_eq!(model.cache_hit_rate, None);
    assert!(
        model
            .trend
            .iter()
            .all(|point| point.cache_hit_rate.is_none())
    );
}
