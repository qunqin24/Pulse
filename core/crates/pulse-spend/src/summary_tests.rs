//! Swift's `SpendSummaryTests`, `ModelListCostTests` and the project names of
//! `ProjectIdentityTests`.
use super::*;
use crate::{AgentUsageRecord, ModelSpendSummary, ledger::build, test_support::*};
use chrono::TimeDelta;
use pulse_engine::{
    PriceTable, TokenCost,
    usage_ledger::{LedgerDay, LedgerOrigin, LedgerSlot, SessionDay},
};

fn over(held: &Ledgers, bounds: Bounds) -> SpendSummary {
    SpendSummary::of(held, bounds, now(), UTC, &BTreeSet::new())
}

fn last(held: impl IntoIterator<Item = (SpendAgent, UsageLedger)>, days: i64) -> SpendSummary {
    over(&ledgers(held), Bounds::last(days, now(), UTC))
}

fn agents(summary: &SpendSummary) -> Vec<SpendAgent> {
    summary.agents.iter().map(|own| own.agent).collect()
}

fn session(id: &str, project: Option<&str>, slots: Vec<LedgerSlot>) -> LedgerSession {
    let ends = |pick: fn(Instant, Instant) -> Instant| {
        slots.iter().map(|slot| slot.start).reduce(pick).unwrap()
    };
    LedgerSession {
        id: id.into(),
        name: id.into(),
        title: None,
        is_review: false,
        project: UsageProject::new(project),
        start: ends(Instant::min),
        end: ends(Instant::max),
        tokens: slots.iter().map(|slot| slot.tokens).sum(),
        cost: slots.iter().map(|slot| slot.cost).sum(),
        unpriced_tokens: 0,
        slots,
        days: Vec::new(),
    }
}

/// A conversation whose reader kept only its totals.
fn whole(id: &str, project: Option<&str>, days_ago: i64, tokens: i64, cost: f64) -> LedgerSession {
    LedgerSession {
        slots: Vec::new(),
        ..session(id, project, vec![slot(at(days_ago, 0), tokens, cost)])
    }
}

#[test]
fn a_day_that_does_not_fit_is_left_out_of_the_summary_and_the_model_alike() {
    let first = ledger(vec![day(1, i64::MAX - 1, 2.)]);
    let other = ledger(vec![day(1, 3, 50.), day(0, 1, 1.)]);
    let held = ledgers([(SpendAgent::Codex, other), (SpendAgent::ClaudeCode, first)]);
    let bounds = Bounds::last(2, now(), UTC);
    let result = over(&held, bounds);
    assert!(result.has_partial_counts);
    assert_eq!((result.tokens, result.cost), (i64::MAX, 3.));
    let days: Vec<_> = result.days.iter().map(|day| day.tokens).collect();
    assert_eq!(days, [i64::MAX - 1, 1]);
    assert_eq!(
        (result.models[0].tokens, result.models[0].share),
        (i64::MAX, 1.)
    );
    let model = ModelSpendSummary::of(&held, "m", bounds, now(), UTC, &BTreeSet::new());
    assert!(model.has_partial_counts);
    assert_eq!(model.tokens, result.tokens);
    assert_eq!(
        model.days.iter().map(|day| day.tokens).collect::<Vec<_>>(),
        days
    );
    assert_eq!(model.hours, None);
}

#[test]
fn a_month_with_a_change_of_the_clocks_at_midnight_keeps_every_day() {
    // Santiago goes forward at 00:00 on 6 September 2026, which starts at 01:00.
    let santiago = LedgerCalendar::in_zone("America/Santiago".parse().unwrap());
    let date = |month, day| {
        santiago
            .day(chrono::NaiveDate::from_ymd_opt(2026, month, day).unwrap())
            .unwrap()
    };
    let worked = date(9, 20);
    let held = ledgers([(
        SpendAgent::ClaudeCode,
        ledger(vec![LedgerDay::new(
            worked,
            50,
            1.,
            0,
            counts(&[("m", 50)]),
        )]),
    )]);
    let bounds = Bounds {
        from: Some(date(9, 1)),
        until: Some(date(10, 1)),
    };
    let summary = SpendSummary::of(&held, bounds, date(10, 5), santiago, &BTreeSet::new());
    assert_eq!(summary.days.len(), 30);
    assert!(
        summary
            .days
            .iter()
            .all(|day| day.date == santiago.start_of_day(day.date))
    );
    assert!(
        summary
            .days
            .iter()
            .any(|day| day.date == worked && day.tokens == 50)
    );
    assert_eq!(summary.months.len(), 1);
}

#[test]
fn a_span_is_a_stretch_of_the_calendar_not_the_last_rows_of_each_agent() {
    let summary = last(
        [
            (
                SpendAgent::Codex,
                ledger((0..7).map(|ago| day(ago, 100, 1.)).collect()),
            ),
            (
                SpendAgent::ClaudeCode,
                ledger((10..17).map(|ago| day(ago, 100, 1.)).collect()),
            ),
        ],
        7,
    );
    assert_eq!((summary.days.len(), summary.tokens), (7, 700));
    assert_eq!(agents(&summary), [SpendAgent::Codex]);
}

#[test]
fn quiet_days_are_in_the_series() {
    let held = [(
        SpendAgent::Codex,
        ledger(vec![day(0, 100, 1.), day(6, 50, 0.5)]),
    )];
    let summary = last(held.clone(), 7);
    assert_eq!((summary.days.len(), summary.active_days()), (7, 2));
    let all = over(&ledgers(held), Bounds::ALL);
    assert_eq!((all.days.len(), all.tokens), (7, 150));
}

#[test]
fn today_is_the_day_in_progress() {
    let summary = last(
        [(
            SpendAgent::Codex,
            ledger(vec![day(0, 100, 1.), day(1, 900, 9.)]),
        )],
        1,
    );
    assert_eq!(
        (summary.days.len(), summary.tokens, summary.cost),
        (1, 100, 1.)
    );
}

#[test]
fn a_provider_s_own_statistics_are_left_out() {
    let mut statistics = ledger(vec![day(0, 900, 0.)]);
    statistics.origin = LedgerOrigin::ProviderStatistics;
    let summary = last(
        [
            (SpendAgent::Codex, ledger(vec![day(0, 100, 2.)])),
            (SpendAgent::OpenCode, statistics),
        ],
        7,
    );
    assert_eq!((summary.tokens, summary.cost), (100, 2.));
    assert_eq!(agents(&summary), [SpendAgent::Codex]);
}

#[test]
fn agents_come_heaviest_first_and_a_silent_one_not_at_all() {
    let summary = last(
        [
            (SpendAgent::Codex, ledger(vec![day(0, 100, 1.)])),
            (SpendAgent::ClaudeCode, ledger(vec![day(0, 400, 9.)])),
            (SpendAgent::Pi, ledger(vec![day(0, 0, 0.)])),
        ],
        7,
    );
    assert_eq!(
        agents(&summary),
        [SpendAgent::ClaudeCode, SpendAgent::Codex]
    );
    assert_eq!((summary.tokens, summary.cost), (500, 10.));
}

#[test]
fn a_model_of_two_agents_is_one_row_with_both() {
    let of = |models: &[(&str, i64)], name: &[(&str, &str)]| {
        let tokens = models.iter().map(|(_, n)| n).sum();
        let mut ledger = ledger(vec![LedgerDay::new(today(), tokens, 1., 0, counts(models))]);
        ledger.model_names = names(name);
        ledger
    };
    let shared = ("shared", "Shared Model");
    let summary = last(
        [
            (
                SpendAgent::Codex,
                of(&[("shared", 200), ("gpt", 100)], &[shared, ("gpt", "GPT")]),
            ),
            (SpendAgent::ClaudeCode, of(&[("shared", 100)], &[shared])),
        ],
        7,
    );
    let first = &summary.models[0];
    assert_eq!((first.name.as_str(), first.tokens), ("Shared Model", 300));
    assert_eq!(first.agents, [SpendAgent::ClaudeCode, SpendAgent::Codex]);
    assert!((first.share - 0.75).abs() < 1e-9);
}

#[test]
fn a_model_without_kinds_in_one_source_is_still_one_row() {
    let prices = PriceTable::from([(
        "gpt-5".into(),
        price("GPT-5", [1_000., 10_000.], Some([100., 1_000.])),
    )]);
    let of = |tally, unclassified, namespace| {
        let record = AgentUsageRecord {
            timestamp: at(0, 10),
            model: "gpt-5".into(),
            tally,
            unclassified_tokens: unclassified,
            ..AgentUsageRecord::default()
        };
        build(
            &[record],
            &prices,
            namespace,
            None,
            UTC,
            LedgerOrigin::LocalTranscripts,
        )
    };
    let held = ledgers([
        (SpendAgent::Codex, of(input(1_000), 0, "a")),
        (SpendAgent::ClaudeCode, of(TokenTally::default(), 500, "b")),
    ]);
    let bounds = Bounds::last(7, now(), UTC);
    let summary = over(&held, bounds);
    assert_eq!((summary.tokens, summary.unclassified_tokens), (1_500, 500));
    assert_eq!(summary.tally, input(1_000));
    assert!(summary.has_token_breakdown);
    assert_eq!(summary.models.len(), 1);
    assert_eq!(
        (summary.models[0].name.as_str(), summary.models[0].tokens),
        ("GPT-5", 1_500)
    );
    let day = summary.days.last().unwrap();
    assert_eq!((day.unpriced_tokens, day.unclassified_tokens), (500, 500));
    assert_eq!(day.classified_tally(), Some(&input(1_000)));

    let model = ModelSpendSummary::of(&held, "GPT-5", bounds, now(), UTC, &BTreeSet::new());
    assert_eq!(
        (
            model.tokens,
            model.unpriced_tokens,
            model.unclassified_tokens
        ),
        (1_500, 500, 500)
    );
    assert_eq!(model.cost.map(TokenCost::total), Some(1.));
    assert_eq!(model.tally, Some(input(1_000)));
    assert_eq!(model.agents.len(), 2);
}

#[test]
fn faults_of_two_agents_do_not_cancel_out() {
    let of = |kinds: i64| {
        let mut day = LedgerDay::new(today(), 500, 0., 500, counts(&[("m", 500)]));
        day.tally = input(kinds);
        ledger(vec![day])
    };
    let summary = last(
        [
            (SpendAgent::Codex, of(100)),
            (SpendAgent::OpenCode, of(900)),
        ],
        7,
    );
    assert_eq!((summary.tokens, summary.tally.total()), (1_000, 1_000));
    assert!(!summary.has_token_breakdown);
    assert!(!summary.days.last().unwrap().has_token_breakdown());
    assert_eq!(summary.days.last().unwrap().classified_tally(), None);
}

fn row(days_ago: i64, tokens: i64, cost: f64, tally: TokenTally, unclassified: i64) -> SpendDay {
    SpendDay {
        tally,
        unclassified_tokens: unclassified,
        ..SpendDay::new(at(days_ago, 0), tokens, cost)
    }
}

fn order(days: &[SpendDay], column: DayColumn, ascending: bool) -> Vec<i64> {
    sorted(days, column, ascending, false)
        .iter()
        .map(|day| day.tokens)
        .collect()
}

#[test]
fn a_day_without_kinds_is_not_a_day_of_zero() {
    let days = [
        row(0, 500, 0., TokenTally::default(), 500),
        row(1, 10, 0., tally(0, 0, 0, 10), 0),
        row(2, 150, 0., input(100), 50),
    ];
    assert!(days[0].has_token_breakdown());
    assert_eq!(days[0].classified_tally(), None);
    assert_eq!(order(&days, DayColumn::Fresh, true), [10, 150, 500]);
    assert_eq!(order(&days, DayColumn::Fresh, false), [150, 10, 500]);
    assert_eq!(order(&days, DayColumn::Unclassified, true), [10, 150, 500]);
}

#[test]
fn large_neighbours_keep_their_order() {
    let low = 9_007_199_254_740_992;
    let days = [
        row(1, low + 1, 0., TokenTally::default(), low + 1),
        row(0, low, 0., TokenTally::default(), low),
    ];
    assert_eq!(order(&days, DayColumn::Unclassified, true), [low, low + 1]);
    assert_eq!(order(&days, DayColumn::Total, false), [low + 1, low]);
}

#[test]
fn the_table_sorts_by_any_column_and_blanks_come_last() {
    let days = [
        row(0, 10, 9., tally(1, 0, 9, 0), 0),
        row(1, 900, 1., tally(800, 0, 100, 0), 0),
        row(2, 500, 2., input(5), 0),
    ];
    assert_eq!(order(&days, DayColumn::Cost, false), [10, 500, 900]);
    assert_eq!(order(&days, DayColumn::Total, false), [900, 500, 10]);
    assert_eq!(order(&days, DayColumn::Date, false), [10, 900, 500]);
    assert_eq!(order(&days, DayColumn::Fresh, true), [10, 900, 500]);
    assert_eq!(order(&days, DayColumn::Fresh, false), [900, 10, 500]);
    // Hits a store never records are blank rather than nothing.
    let silent = [
        row(0, 1, 0., input(1), 0),
        row(1, 2, 0., tally(1, 0, 1, 0), 0),
    ];
    let hits = sorted(&silent, DayColumn::CacheRead, true, true);
    assert_eq!(hits[0].tokens, 2);
}

#[test]
fn the_busiest_day_is_the_busiest_of_all_agents_together() {
    let summary = last(
        [
            (
                SpendAgent::Codex,
                ledger(vec![day(0, 60, 1.), day(1, 50, 1.)]),
            ),
            (SpendAgent::ClaudeCode, ledger(vec![day(1, 50, 1.)])),
        ],
        7,
    );
    let busiest = summary.busiest_day().unwrap();
    assert_eq!((busiest.tokens, busiest.date), (100, at(1, 0)));
}

#[test]
fn days_and_months_carry_their_kinds_and_what_has_no_price() {
    let of = |tokens, unpriced, split: TokenTally| {
        let mut day = LedgerDay::new(today(), tokens, 1., unpriced, counts(&[("m", tokens)]));
        day.tally = split;
        ledger(vec![day])
    };
    let summary = last(
        [
            (SpendAgent::Codex, of(300, 0, tally(100, 50, 120, 30))),
            (SpendAgent::ClaudeCode, of(100, 100, tally(10, 5, 80, 5))),
        ],
        7,
    );
    let day = summary.days.last().unwrap();
    assert_eq!(
        (day.tally.input, day.tally.cache_read, day.tally.total()),
        (110, 200, 400)
    );
    assert_eq!(day.unpriced_tokens, 100);
    assert_eq!(summary.months.last().unwrap().unpriced_tokens, 100);
    assert_eq!(summary.days[0].unpriced_tokens, 0);
}

#[test]
fn a_conversation_with_only_a_total_counts_on_the_day_it_ended() {
    let mut held = ledger(vec![day(0, 10, 1.)]);
    held.sessions = vec![
        whole("recent", Some("/w/Pulse"), 1, 100, 1.),
        whole("old", Some("/w/Pulse"), 14, 900, 9.),
    ];
    let summary = last([(SpendAgent::Codex, held)], 7);
    assert_eq!(summary.sessions.len(), 1);
    assert_eq!(summary.sessions[0].session.name, "recent");
}

#[test]
fn conversations_roll_up_into_projects_and_one_without_is_no_project() {
    let mut held = ledger(vec![day(0, 10, 1.)]);
    held.sessions = vec![
        whole("a", Some("/w/Pulse"), 0, 100, 1.),
        whole("b", Some("/w/Pulse"), 2, 300, 3.),
        whole("c", None, 0, 900, 9.),
    ];
    let summary = last([(SpendAgent::Codex, held)], 7);
    assert_eq!((summary.projects.len(), summary.sessions.len()), (1, 3));
    let project = &summary.projects[0];
    assert_eq!(
        (project.name.as_str(), project.tokens, project.sessions),
        ("Pulse", 400, 2)
    );
    assert_eq!(project.last_used, today());
}

#[test]
fn a_streak_ends_today_or_yesterday_and_counts_the_whole_history() {
    let of = |worked: &[i64], span| {
        let days = worked.iter().map(|ago| day(*ago, 10, 1.)).collect();
        let summary = last([(SpendAgent::Codex, ledger(days))], span);
        (
            summary.current_streak,
            summary.longest_streak,
            summary.tokens,
        )
    };
    assert_eq!(of(&[0, 1, 2, 4, 5, 6, 7], 10), (3, 4, 70));
    assert_eq!(of(&[1, 2, 3, 4], 10), (4, 4, 40));
    assert_eq!(of(&[2, 3, 4, 5], 10), (0, 4, 40));
    assert_eq!(of(&(0..20).collect::<Vec<_>>(), 1), (20, 20, 10));
}

#[test]
fn the_peak_hour_comes_from_the_quarter_hours() {
    let mut held = ledger(vec![day(0, 400, 1.)]);
    held.slots = vec![slot(at(0, 9), 100, 0.25), slot(at(0, 16), 300, 0.75)];
    let summary = last([(SpendAgent::Codex, held)], 7);
    assert_eq!((summary.peak_hour(), summary.active_hours()), (Some(16), 2));
    assert_eq!(summary.hours.get(&9), Some(&100));
    assert!(summary.hours_are_complete());
}

#[test]
fn nothing_to_add_up_is_empty() {
    assert!(last([], 7).is_empty());
    assert!(last([(SpendAgent::Codex, UsageLedger::empty())], 7).is_empty());
}

#[test]
fn a_conversation_past_midnight_is_counted_day_by_day() {
    let night = at(1, 23) + TimeDelta::minutes(30);
    let mut held = ledger(vec![day(1, 900, 9.), day(0, 100, 1.)]);
    let long = session(
        "long",
        Some("/w/Pulse"),
        vec![slot(night, 900, 9.), slot(at(0, 12), 100, 1.)],
    );
    // One whose reader kept days instead of quarter-hours.
    let by_day = LedgerSession {
        id: "days".into(),
        slots: Vec::new(),
        days: vec![
            SessionDay {
                date: at(1, 0),
                tokens: 900,
                cost: 9.,
                unpriced_tokens: 0,
            },
            SessionDay {
                date: today(),
                tokens: 100,
                cost: 1.,
                unpriced_tokens: 0,
            },
        ],
        ..long.clone()
    };
    held.sessions = vec![long, by_day];
    let today = last([(SpendAgent::Codex, held.clone())], 1);
    assert_eq!((today.tokens, today.cost), (100, 1.));
    assert_eq!(
        (today.projects[0].tokens, today.projects[0].cost),
        (200, 2.)
    );
    assert!(today.sessions.iter().all(|row| row.session.tokens == 100));
    let week = last([(SpendAgent::Codex, held)], 7);
    assert_eq!(
        (week.projects[0].tokens, week.projects[0].cost),
        (2_000, 20.)
    );
}

#[test]
fn projects_come_to_the_span_s_own_total() {
    let mut held = ledger(vec![day(1, 500, 5.), day(0, 300, 3.)]);
    held.sessions = vec![
        session(
            "a",
            Some("/w/Pulse"),
            vec![slot(at(1, 23), 500, 5.), slot(at(0, 15), 100, 1.)],
        ),
        session("b", Some("/w/Pulse"), vec![slot(at(0, 9), 200, 2.)]),
    ];
    let summary = last([(SpendAgent::Codex, held)], 1);
    assert_eq!(summary.projects[0].tokens, summary.tokens);
    assert_eq!(summary.projects[0].cost, summary.cost);
}

#[test]
fn paths_join_across_agents_and_labels_do_not() {
    let of = |projects: &[(SpendAgent, &str)]| {
        last(
            projects.iter().map(|(agent, project)| {
                let mut held = ledger(vec![day(0, 10, 1.)]);
                held.sessions = vec![whole("s", Some(project), 0, 10, 1.)];
                (*agent, held)
            }),
            7,
        )
    };
    let merged = of(&[
        (SpendAgent::ClaudeCode, "/work/api"),
        (SpendAgent::Codex, "/work/api/"),
    ]);
    assert_eq!(merged.projects.len(), 1);
    assert_eq!(
        (merged.projects[0].name.as_str(), merged.projects[0].tokens),
        ("api", 20)
    );
    let labels = of(&[
        (SpendAgent::ClaudeCode, "api"),
        (SpendAgent::Codex, "api"),
        (SpendAgent::OpenCode, "/work/api"),
    ]);
    let names: BTreeSet<_> = labels
        .projects
        .iter()
        .map(|row| row.name.as_str())
        .collect();
    assert_eq!((labels.projects.len(), names.len()), (3, 3));
    for row in &labels.sessions {
        assert!(names.contains(labels.project_name(row).unwrap()));
    }
}

#[test]
fn each_model_has_its_own_money_and_one_without_a_price_has_none() {
    let prices = PriceTable::from([("priced-a".into(), price("Priced", [1., 2.], None))]);
    let held = priced(
        &[
            (
                at(0, 9),
                "priced-a",
                tally(1_000_000, 0, 0, 1_000_000),
                None,
            ),
            (at(0, 9), "mystery", input(500), None),
        ],
        &prices,
        UTC,
    );
    let custom = BTreeSet::from(["mystery".to_owned()]);
    let held = ledgers([(SpendAgent::ClaudeCode, held)]);
    let summary = SpendSummary::of(&held, Bounds::ALL, now(), UTC, &custom);
    let model = |name: &str| {
        summary
            .models
            .iter()
            .find(|model| model.name == name)
            .unwrap()
    };
    assert!((model("Priced").cost.unwrap() - 3.).abs() < 1e-9);
    assert_eq!(model("Priced").unpriced_tokens, 0);
    assert_eq!(
        (model("mystery").cost, model("mystery").unpriced_tokens),
        (None, 500)
    );
    assert!(summary.uses_custom_prices);
    assert!(!over(&held, Bounds::ALL).uses_custom_prices);
}
