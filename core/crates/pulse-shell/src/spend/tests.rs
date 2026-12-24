use super::*;
use crate::{
    demo,
    view::Choices,
    words::{LANGUAGES, Words},
};
use pulse_engine::money::{DisplayCurrency, Money, Rates};

const NOW: &str = "2026-12-24T15:00:00Z";

fn teller(words: &Words) -> Teller<'_> {
    Teller {
        words,
        now: NOW.parse().unwrap(),
        zone: chrono_tz::UTC,
        clock24: true,
        choices: Choices::USUAL,
        money: Money::default(),
    }
}

fn worked_out(saved: &TokenSpend, look: &Look, own: &CustomModelPrices) -> Figures {
    let now: Instant = NOW.parse().unwrap();
    let calendar = LedgerCalendar::in_zone(chrono_tz::UTC);
    let today = calendar.local(now).date();
    let bounds = chosen_span(saved).bounds(chosen_days(saved, today), now, calendar);
    figures(
        &demo::ledgers(now, calendar, own),
        look.agent,
        look.model.as_deref(),
        (bounds, now),
        calendar,
        chrono::Weekday::Mon,
        &own.iter().map(|(id, _)| id.to_owned()).collect(),
    )
}

fn page_in(teller: &Teller, saved: &TokenSpend, look: &Look, own: &CustomModelPrices) -> SpendView {
    let figures = worked_out(saved, look, own);
    Told {
        teller,
        saved,
        look,
        figures: Some(&figures),
        custom: own,
        published: &PriceTable::new(),
        limited: false,
        reading: false,
        failed: false,
        progress: None,
    }
    .page()
}

fn page(saved: &TokenSpend, look: &Look) -> SpendView {
    let words = Words::new("en");
    page_in(&teller(&words), saved, look, &CustomModelPrices::default())
}

fn over(span: &str) -> TokenSpend {
    TokenSpend {
        on: true,
        span: Some(span.into()),
        ..TokenSpend::default()
    }
}

fn ids(view: &SpendView) -> Vec<&'static str> {
    view.blocks.iter().map(|block| block.id).collect()
}

fn block<'a>(view: &'a SpendView, id: &str) -> &'a Block {
    view.blocks.iter().find(|block| block.id == id).unwrap()
}

#[test]
fn everything_comes_in_the_order_of_the_mac() {
    let view = page(&over("quarter"), &Look::default());
    assert_eq!(
        ids(&view),
        [
            "total", "activity", "kinds", "pattern", "hours", "days", "months", "agents", "models",
            "projects", "sessions", "notes", "silent"
        ]
    );
    assert!(view.back.is_none() && view.busy.is_none() && view.depth == 0);
    assert_eq!(view.span.value, "quarter");
    assert_eq!(view.span.choices.len(), 9);
    assert_eq!(view.span.choices[1].name, "Last 7 days");
    let total = block(&view, "total");
    assert_eq!(total.chart.as_ref().unwrap().bars.len(), 90);
    assert_eq!(
        total.total.as_ref().unwrap().note.as_deref(),
        Some("Partial estimate")
    );
    assert_eq!(total.facts.last().unwrap().value, "4");
    assert_eq!(block(&view, "silent").message.as_deref(), Some("Kiro"));
    // The model without a price has tokens and no amount.
    let models = &block(&view, "models").rows;
    let unpriced = models
        .iter()
        .find(|row| row.name.contains("ample"))
        .unwrap();
    assert_eq!(unpriced.figures[1].text, "—");
    assert_eq!(unpriced.icon.as_deref(), Some("line-cpu"));
}

#[test]
fn one_day_is_drawn_by_the_hour() {
    let one = TokenSpend {
        first_day: Some("2026-12-22".into()),
        last_day: Some("2026-12-22".into()),
        ..over("custom")
    };
    for saved in [over("today"), one] {
        let view = page(&saved, &Look::default());
        assert!(!ids(&view).contains(&"days"), "{:?}", ids(&view));
        let total = block(&view, "total");
        let chart = total.chart.as_ref().unwrap();
        assert!(chart.full && chart.bars.len() == 24);
        assert_eq!(total.facts[0].label, "Active hours");
    }
}

#[test]
fn the_days_of_a_span_stay_in_order() {
    let today: NaiveDate = "2026-12-24".parse().unwrap();
    let days = |first: Option<&str>, last: Option<&str>| {
        let saved = TokenSpend {
            first_day: first.map(Into::into),
            last_day: last.map(Into::into),
            ..TokenSpend::default()
        };
        let (first, last) = chosen_days(&saved, today);
        format!("{first} {last}")
    };
    assert_eq!(days(None, None), "2026-12-18 2026-12-24");
    assert_eq!(
        days(Some("2026-12-01"), Some("2026-12-09")),
        "2026-12-01 2026-12-09"
    );
    assert_eq!(
        days(Some("2026-12-20"), Some("2026-12-09")),
        "2026-12-09 2026-12-09"
    );
    assert_eq!(
        days(Some("2026-12-20"), Some("2027-01-09")),
        "2026-12-20 2026-12-24"
    );
    assert_eq!(days(Some("nonsense"), Some("")), "2026-12-18 2026-12-24");
}

#[test]
fn an_agent_and_a_model_have_pages_of_their_own() {
    let mut look = Look {
        agent: Some(SpendAgent::ClaudeCode),
        ..Look::default()
    };
    let view = page(&over("month"), &look);
    let back = view.back.as_ref().unwrap();
    assert_eq!(
        (back.to.as_str(), back.name.as_str()),
        ("All agents", "Claude Code")
    );
    assert_eq!(view.depth, 1);
    for only_of_all in ["agents", "silent", "prices"] {
        assert!(!ids(&view).contains(&only_of_all));
    }
    assert_eq!(block(&view, "total").title.as_deref(), Some("This agent"));

    look.model = Some(block(&view, "models").rows[0].name.clone());
    let view = page(&over("month"), &look);
    assert_eq!(view.back.as_ref().unwrap().to, "Claude Code");
    assert_eq!(view.depth, 2);
    assert_eq!(
        ids(&view),
        [
            "total", "trends", "kinds", "hours", "agents", "days", "price", "notes"
        ]
    );
    let trends = &block(&view, "trends").trends;
    assert_eq!(trends.len(), 4);
    for trend in trends {
        assert!(trend.message.is_none(), "{}", trend.title);
        for point in &trend.points {
            assert!((0. ..=1.).contains(&point.x) && (0. ..=1.).contains(&point.y));
        }
    }
    assert!(trends[0].figure.ends_with("tok/s"), "{}", trends[0].figure);
    // Beside each kind stands what it cost.
    assert_eq!(block(&view, "kinds").rows[0].figures.len(), 2);

    look.model = Some("nobody".into());
    let view = page(&over("month"), &look);
    assert_eq!(ids(&view), ["empty"]);
    assert_eq!(view.blocks[0].rows[0].name, "Nothing in this span");
}

#[test]
fn a_table_is_sorted_and_turned_page_by_page() {
    let mut look = Look::default();
    let days = |look: &Look| {
        let view = page(&over("quarter"), look);
        let days = block(&view, "days");
        (days.table.clone().unwrap(), days.pager.clone())
    };
    let (table, pager) = days(&look);
    let pager = pager.unwrap();
    assert_eq!(table.rows.len(), 10);
    assert_eq!((pager.page, table.columns[0].sorted), (0, "down"));
    assert!(pager.range.starts_with("1–10 of "), "{}", pager.range);
    // A page that is no longer there is the last one.
    look.days = Page {
        index: 99,
        size: 20,
    };
    let (table, pager) = days(&look);
    let pager = pager.unwrap();
    assert_eq!(pager.page, pager.pages - 1);
    assert!(!table.rows.is_empty() && table.rows.len() <= 20);
    look.days = Page { index: 0, size: 50 };
    look.sort = Sort {
        column: DayColumn::Total,
        ascending: true,
    };
    let (table, _) = days(&look);
    let at = table
        .columns
        .iter()
        .position(|column| column.id == "total")
        .unwrap();
    assert_eq!(table.columns[at].sorted, "up");
    let figure = |row: &Vec<Said>| {
        let exact = row[at].tip.clone().unwrap();
        exact
            .replace([',', ' '], "")
            .replace("tokens", "")
            .parse::<i64>()
            .unwrap()
    };
    let figures: Vec<i64> = table.rows.iter().map(figure).collect();
    assert!(figures.is_sorted(), "{figures:?}");
}

#[test]
fn the_twelve_months_are_sent_in_the_chosen_view_only() {
    let drawn = |view: &str| {
        let saved = TokenSpend {
            activity: Some(view.into()),
            ..over("week")
        };
        block(&page(&saved, &Look::default()), "activity")
            .activity
            .clone()
            .unwrap()
    };
    let daily = drawn("nonsense");
    assert_eq!(daily.view, "daily");
    assert_eq!(daily.days.len(), daily.columns * 7);
    assert!(daily.weeks.is_empty() && daily.line.is_empty());
    assert!(daily.days.iter().any(|day| day.step == -1));
    assert!(daily.days.iter().any(|day| day.step == 4));
    let weekly = drawn("weekly");
    assert_eq!(weekly.weeks.len(), weekly.columns);
    assert!(weekly.weeks.iter().any(|week| week.is_none()));
    assert!(weekly.days.is_empty());
    let line = drawn("cumulative").line;
    assert!(line.is_sorted_by(|a, b| a.x < b.x && a.y >= b.y));
    assert!(line.last().unwrap().y.abs() < 1e-9);
}

#[test]
fn estimates_follow_the_currency_and_prices_do_not() {
    let words = Words::new("en");
    let mut own = CustomModelPrices::default();
    let price = CustomModelPrice {
        input: 3.,
        output: 15.,
        cache_read: Some(0.3),
        cache_write: None,
    };
    own.set(&["sample-coder", "another"], Some(price));
    let mut teller = teller(&words);
    teller.money = Money {
        currency: DisplayCurrency::Cny,
        rates: Rates::from([("CNY".into(), 7.)]),
        ..Money::default()
    };
    let view = page_in(&teller, &over("month"), &Look::default(), &own);
    let amount = &block(&view, "total").total.as_ref().unwrap().amount;
    assert!(amount.text.starts_with('¥'), "{}", amount.text);
    let prices = &block(&view, "prices").rows;
    assert_eq!(
        prices[0].note.as_deref(),
        Some("Input $3 · Output $15 · Cached $0.3")
    );
    assert_eq!(prices[2].buttons[0].id, "restoreAllPrices");
    let notes = &block(&view, "notes").notes;
    assert!(
        notes
            .iter()
            .any(|note| note.text == "Some models use prices you set.")
    );
}

#[test]
fn what_is_not_known_yet_is_said_so() {
    let words = Words::new("en");
    let teller = teller(&words);
    let saved = over("week");
    let look = Look::default();
    let empty = Figures::default();
    let published = PriceTable::new();
    let own = CustomModelPrices::default();
    let told = |figures, reading, failed| Told {
        teller: &teller,
        saved: &saved,
        look: &look,
        figures,
        custom: &own,
        published: &published,
        limited: true,
        reading,
        failed,
        progress: Some(Progress {
            agent: SpendAgent::Codex,
            index: 1,
            total: 3,
        }),
    };
    let view = told(None, true, false).page();
    assert!(view.busy.is_some() && view.blocks.is_empty() && !view.span.can_rescan);
    let progress = view.progress.unwrap();
    assert_eq!(
        (progress.label.as_str(), progress.value.as_str()),
        ("Reading Codex…", "2/3")
    );
    assert_eq!(
        view.note.as_deref(),
        Some("Some compressed records could not be read.")
    );
    let view = told(None, false, true).page();
    assert_eq!(
        view.blocks[0].message.as_deref(),
        Some("Couldn't read the history.")
    );
    let view = told(Some(&empty), false, false).page();
    assert!(view.progress.is_none());
    assert_eq!(view.blocks[0].rows[0].name, "Nothing yet");
}

// RecapVendorMarkTests
#[test]
fn a_model_has_the_mark_of_its_maker_or_none() {
    for (model, icon) in [
        ("Claude Opus 5", "claude"),
        ("GPT-6 Astra", "openai"),
        ("o4-mini", "openai"),
        ("GLM-5", "zai"),
        ("Step-3", "stepfun"),
        ("omega", "line-cpu"),
        ("Unheard of", "line-cpu"),
    ] {
        assert_eq!(mark(model), icon, "{model}");
    }
}

const SOURCES: [&str; 3] = [
    include_str!("../spend.rs"),
    include_str!("charts.rs"),
    include_str!("model.rs"),
];

/// The quoted texts of this module's own code, without its tests.
fn quoted() -> std::collections::BTreeSet<String> {
    SOURCES
        .iter()
        .flat_map(|source| source.split("#[cfg(test)]").next().unwrap().lines())
        .filter(|line| !line.trim_start().starts_with("//"))
        .flat_map(|line| line.split('"').skip(1).step_by(2))
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_text_is_in_every_language() {
    let texts: Vec<String> = quoted()
        .into_iter()
        .filter(|text| text.contains("%@") || text.starts_with(|c: char| c.is_uppercase()))
        .collect();
    assert!(texts.len() > 90, "{}", texts.len());
    for language in LANGUAGES {
        let words = Words::new(language);
        for text in &texts {
            assert!(words.has(text), "{language}: {text}");
            assert!(!words.say(text).contains("Mac"), "{language}: {text}");
        }
    }
}

#[test]
fn the_window_has_every_icon() {
    const LINES: &str = include_str!("../../../../../windows/PulseSettings/lines.txt");
    const ICONS: &str = include_str!("../../../../../windows/Pulse/icons.txt");
    let drawn = |icon: &str, file: &str| file.lines().any(|l| l.split('|').next() == Some(icon));
    for icon in quoted().iter().filter(|text| text.starts_with("line-")) {
        assert!(drawn(icon, LINES), "{icon}");
    }
    for model in [
        "claude", "gpt", "gemini", "glm", "kimi", "moonshot", "deepseek", "qwen", "mistral",
        "minimax", "grok", "doubao", "step-", "mimo", "longcat", "hunyuan", "sonar",
    ] {
        assert!(drawn(mark(model), ICONS), "{model}");
    }
}

const RECORDS: &str = include_str!("../../../../../windows/PulseSettings/Spend.cs");
const PAGE: &str = include_str!("../../../../../windows/PulseSettings/SpendPage.cs");
const SERVICE: &str = include_str!("../service/spend.rs");

/// Every object in a value.
fn objects<'a>(value: &'a serde_json::Value, found: &mut Vec<&'a serde_json::Value>) {
    match value {
        serde_json::Value::Object(fields) => {
            found.push(value);
            fields.values().for_each(|field| objects(field, found));
        }
        serde_json::Value::Array(all) => all.iter().for_each(|one| objects(one, found)),
        _ => {}
    }
}

#[test]
fn the_window_reads_every_field() {
    let look = Look {
        model: Some("Claude Opus 5.5".into()),
        typing: Some(Default::default()),
        ..Look::default()
    };
    let own = TokenSpend {
        activity: Some("cumulative".into()),
        first_day: Some("2026-12-01".into()),
        ..over("custom")
    };
    let sent = [
        page(&over("quarter"), &Look::default()),
        page(&own, &Look::default()),
        page(&own, &look),
    ]
    .map(|view| serde_json::to_value(view).unwrap());
    let mut found = Vec::new();
    sent.iter().for_each(|view| objects(view, &mut found));

    // Each kind of object has a record, and each record is sent.
    let mut records = std::collections::BTreeMap::from([(
        vec!["id".to_owned(), "name".to_owned()],
        "Choice".to_owned(),
    )]);
    for record in RECORDS.split("internal sealed record ").skip(1) {
        let (name, rest) = record.split_once('(').unwrap();
        let mut fields: Vec<String> = rest
            .split(')')
            .next()
            .unwrap()
            .split(',')
            .map(|field| {
                let name = field.split_whitespace().last().unwrap();
                name[..1].to_lowercase() + &name[1..]
            })
            .collect();
        fields.sort();
        assert!(records.insert(fields, name.to_owned()).is_none(), "{name}");
    }
    records.retain(|_, name| name != "SpendMessage");
    let mut seen = std::collections::BTreeSet::new();
    for object in found {
        let mut fields: Vec<String> = object.as_object().unwrap().keys().cloned().collect();
        fields.sort();
        let name = records.get(&fields).unwrap_or_else(|| panic!("{fields:?}"));
        seen.insert(name.clone());
    }
    let missing: Vec<&String> = records
        .values()
        .filter(|name| !seen.contains(*name))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn the_window_sends_only_what_is_understood() {
    let sent = PAGE
        .split("Do(\"")
        .skip(1)
        .chain(
            PAGE.split("Pick(")
                .skip(1)
                .filter_map(|rest| rest.split_once("\"").map(|r| r.1)),
        )
        .filter_map(|rest| rest.split('"').next());
    let mut count = 0;
    for id in sent.filter(|id| !id.is_empty()) {
        count += 1;
        assert!(SERVICE.contains(&format!("\"{id}\"")), "{id}");
    }
    assert!(count >= 8, "{count}");
    for press in [
        "agent",
        "model",
        "allModels",
        "restorePrice",
        "restoreAllPrices",
        "typePrice",
        "restoreModel",
        "cancelPrice",
        "savePrice",
        "dayPage",
        "daySize",
        "sessionPage",
        "sessionSize",
    ] {
        assert!(SERVICE.contains(&format!("\"{press}\"")), "{press}");
    }
}

#[test]
fn the_window_has_every_style_and_tint() {
    const STYLES: &str = include_str!("../../../../../windows/PulseSettings/App.xaml");
    const PLOT: &str = include_str!("../../../../../windows/PulseSettings/Plot.cs");
    for style in ["Mark", "PlainMark", "QuietMark", "Stroke"] {
        assert!(STYLES.contains(&format!("x:Key=\"{style}\"")), "{style}");
        assert!(PLOT.contains(&format!("\"{style}\"")), "{style}");
    }
    for tint in ["orange", "purple", "teal"] {
        assert!(PAGE.contains(&format!("\"{tint}\" =>")), "{tint}");
    }
    // The page has nothing of its own to say.
    assert!(!PAGE.contains("tokens"));
}
