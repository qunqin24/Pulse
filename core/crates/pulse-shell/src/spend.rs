//! The Token spend page in words and shapes: Swift's `TokenSpendView`. The
//! window only draws what is here, block by block.
//!
//! It is a message of its own beside the picture, and is only made while the
//! page is open (`service/spend.rs`).
mod charts;
mod model;

pub use model::typed_price;

use crate::{dates, history::tokens as short, money, options::ChoiceView, view::Teller};
use chrono::NaiveDate;
use pulse_engine::{
    PriceTable, TokenTally,
    prices::{CustomModelPrice, CustomModelPrices},
    tokens::TokenCost,
    usage_ledger::LedgerCalendar,
};
use pulse_model::Instant;
use pulse_native::settings::TokenSpend;
use pulse_spend::{
    Bounds, DayColumn, DayFigures, ModelSpendSummary, SpendAgent, SpendSpan, SpendSummary,
    TokenActivity, scan::Progress, span, summary,
};
use serde::Serialize;

/// Models and projects shown before the rest is asked for.
const FIRST_ROWS: usize = 8;
/// How many rows a page of a table may have.
pub const PAGE_SIZES: [usize; 4] = [10, 20, 30, 50];
pub const ACTIVITY_VIEWS: [(&str, &str); 3] = [
    ("daily", "Daily"),
    ("weekly", "Weekly"),
    ("cumulative", "Cumulative"),
];

/// A figure with the exact one behind it, for a tooltip and a screen reader.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Said {
    pub text: String,
    pub tip: Option<String>,
    /// Said more quietly: not known, or beside the point.
    pub quiet: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub label: String,
    pub value: String,
    pub tip: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Total {
    pub amount: Said,
    /// "Partial estimate", beside the amount.
    pub note: Option<String>,
    pub lines: Vec<Said>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bar {
    pub title: String,
    pub value: String,
    /// Its share of the highest one. Zero is drawn as a quiet line.
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chart {
    /// What a screen reader calls it.
    pub label: String,
    pub bars: Vec<Bar>,
    /// Under the bars, spread from one end to the other.
    pub marks: Vec<String>,
    /// The bars fill their places, as the hours of a day do.
    pub full: bool,
}

/// A day of the calendar. The step is how dark it is: 0 for a quiet day, up to
/// 4; -1 where nothing was recorded yet, and -2 for no day at all.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cell {
    pub step: i8,
    pub title: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Place {
    pub name: String,
    /// In columns from the left.
    pub at: f64,
}

/// A point of a line, both from 0 to 1, from the left and from the top.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub title: String,
    pub value: String,
}

/// The last twelve months. Only what the chosen view draws is filled in.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub view: String,
    pub choices: Vec<ChoiceView>,
    pub text: String,
    /// All of it in one sentence, for a screen reader.
    pub summary: String,
    pub columns: usize,
    /// Seven to a column.
    pub days: Vec<Cell>,
    pub weeks: Vec<Option<Bar>>,
    pub line: Vec<Point>,
    pub months: Vec<Place>,
    pub less: String,
    pub more: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Trend {
    pub title: String,
    pub figure: String,
    /// "orange", "purple", "teal" or "blue".
    pub tint: &'static str,
    pub points: Vec<Point>,
    /// Said instead of a line.
    pub message: Option<String>,
    pub first: String,
    pub last: String,
}

/// Something to press: the command is `spend` with these two.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Press {
    pub id: String,
    pub value: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub icon: Option<String>,
    pub name: String,
    pub note: Option<String>,
    pub share: Option<f64>,
    pub figures: Vec<Said>,
    /// The whole row opens something. The name is what a screen reader adds.
    pub press: Option<Press>,
    /// The icon at the end of a row that can be pressed.
    pub end: Option<&'static str>,
    pub buttons: Vec<Press>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Column {
    pub id: &'static str,
    pub name: String,
    /// "up", "down", or empty for one the table is not sorted by.
    pub sorted: &'static str,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Table {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Said>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pager {
    /// Of the commands: `<id>Page` and `<id>Size`.
    pub id: &'static str,
    pub label: String,
    pub sizes: Vec<ChoiceView>,
    pub size: String,
    pub range: String,
    pub page: usize,
    pub pages: usize,
    pub previous: String,
    pub next: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Field {
    pub name: String,
    pub note: Option<String>,
    pub value: String,
}

/// The four rates while they are typed.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Form {
    pub fields: Vec<Field>,
    pub note: String,
    pub cancel: Press,
    pub save: Press,
}

/// One card with what it is about above it. What is empty is not drawn; the
/// rest comes in the order of the fields.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub id: &'static str,
    pub title: Option<String>,
    /// Lines of text without a card.
    pub bare: bool,
    pub total: Option<Total>,
    pub message: Option<String>,
    pub chart: Option<Chart>,
    pub activity: Option<Activity>,
    pub trends: Vec<Trend>,
    pub facts: Vec<Fact>,
    pub table: Option<Table>,
    pub rows: Vec<Row>,
    pub form: Option<Form>,
    pub pager: Option<Pager>,
    pub notes: Vec<Said>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Back {
    /// Where it goes.
    pub to: String,
    pub icon: Option<String>,
    /// What is being looked at.
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpanView {
    pub title: String,
    pub name: String,
    pub note: String,
    pub value: &'static str,
    pub choices: Vec<ChoiceView>,
    pub rescan: String,
    pub can_rescan: bool,
    pub dates: Option<DatesView>,
}

/// Days are `2026-12-24`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatesView {
    pub name: String,
    pub first: String,
    pub first_name: String,
    pub last: String,
    pub last_name: String,
    pub today: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpendView {
    /// Changes when another page is opened, which then starts at its top.
    pub at: String,
    pub depth: usize,
    pub back: Option<Back>,
    pub span: SpanView,
    /// The agent being read.
    pub progress: Option<Fact>,
    pub note: Option<String>,
    /// Nothing can be shown yet.
    pub busy: Option<String>,
    pub blocks: Vec<Block>,
}

/// Which rows of a table are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub index: usize,
    pub size: usize,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            index: 0,
            size: PAGE_SIZES[0],
        }
    }
}

impl Page {
    /// The last page when there are fewer rows than there were.
    fn within(self, rows: usize) -> (usize, usize) {
        let pages = rows.div_ceil(self.size.max(1)).max(1);
        (self.index.min(pages - 1), pages)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sort {
    pub column: DayColumn,
    pub ascending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            column: DayColumn::Date,
            ascending: false,
        }
    }
}

/// How the page is being looked at. Not a setting: it ends with the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub agent: Option<SpendAgent>,
    pub model: Option<String>,
    pub sort: Sort,
    pub days: Page,
    pub sessions: Page,
    pub all_models: bool,
    /// The four rates as typed, while a price is being changed.
    pub typing: Option<[String; 4]>,
    /// What was typed is not a price.
    pub refused: bool,
}

/// What was worked out for one agent or all, one model or none.
#[derive(Default)]
pub struct Figures {
    pub summary: SpendSummary,
    pub activity: TokenActivity,
    pub model: Option<ModelSpendSummary>,
    /// Those that are here and recorded nothing.
    pub silent: Vec<SpendAgent>,
}

/// Everything the page is made from.
pub struct Told<'a> {
    pub teller: &'a Teller<'a>,
    pub saved: &'a TokenSpend,
    pub look: &'a Look,
    /// None while they are being worked out.
    pub figures: Option<&'a Figures>,
    pub custom: &'a CustomModelPrices,
    pub published: &'a PriceTable,
    /// Some records could not be read.
    pub limited: bool,
    /// Reading for the first time, or again because the user asked.
    pub reading: bool,
    pub failed: bool,
    pub progress: Option<Progress>,
}

pub fn chosen_span(saved: &TokenSpend) -> SpendSpan {
    saved
        .span
        .as_deref()
        .and_then(SpendSpan::with_id)
        .unwrap_or_default()
}

/// The days of a span of the user's own, never after today and never the wrong
/// way round, whatever the file says.
pub fn chosen_days(saved: &TokenSpend, today: NaiveDate) -> span::Days {
    let usual = span::usual_days(today);
    let read = |day: &Option<String>| day.as_deref()?.parse::<NaiveDate>().ok();
    let last = read(&saved.last_day).unwrap_or(usual.1).min(today);
    let first = read(&saved.first_day).unwrap_or(usual.0).min(last);
    (first, last)
}

/// "daily" unless another was chosen.
fn chosen_activity(saved: &TokenSpend) -> &'static str {
    ACTIVITY_VIEWS
        .iter()
        .find(|(id, _)| Some(*id) == saved.activity.as_deref())
        .map_or("daily", |(id, _)| id)
}

/// The mark of the model's maker: Swift's `RecapVendorMark`. A chip for one
/// Pulse has no mark of, never another company's.
pub fn mark(model: &str) -> &'static str {
    const MARKS: [(&[&str], &str); 17] = [
        (&["claude", "opus", "sonnet", "haiku"], "claude"),
        (&["gpt", "codex", "chatgpt", "davinci"], "openai"),
        (&["gemini"], "gemini"),
        (&["glm", "zhipu"], "zai"),
        (&["kimi"], "kimi"),
        (&["moonshot"], "moonshot"),
        (&["deepseek"], "deepseek"),
        (&["qwen", "qwq"], "qwen"),
        (
            &["mistral", "codestral", "devstral", "magistral", "ministral"],
            "mistral",
        ),
        (&["minimax"], "minimax"),
        (&["grok"], "grok"),
        (&["doubao"], "volcengine"),
        (&["step-"], "stepfun"),
        (&["mimo"], "xiaomimimo"),
        (&["longcat"], "longcat"),
        (&["hunyuan"], "tencent"),
        (&["sonar"], "perplexity"),
    ];
    let name = model.to_lowercase();
    let known = MARKS
        .iter()
        .find(|(parts, _)| parts.iter().any(|part| name.contains(part)));
    if let Some((_, icon)) = known {
        return icon;
    }
    // "o3", "o4-mini".
    let mut letters = name.chars();
    if letters.next() == Some('o') && letters.next().is_some_and(|c| c.is_ascii_digit()) {
        "openai"
    } else {
        "line-cpu"
    }
}

fn grouped(count: i64) -> String {
    let digits = count.unsigned_abs().to_string();
    let mut text = String::from(if count < 0 { "-" } else { "" });
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn share(part: i64, whole: i64) -> f64 {
    if whole > 0 {
        (part as f64 / whole as f64).clamp(0., 1.)
    } else {
        0.
    }
}

/// None when nothing in it had a price: not the same as costing nothing.
fn priced(cost: f64, tokens: i64, unpriced: i64) -> Option<f64> {
    (tokens == 0 || unpriced != tokens).then_some(cost)
}

/// The amount has a star, so the page has to say what it means.
fn is_partial(unpriced: i64, tokens: i64) -> bool {
    unpriced > 0 && unpriced < tokens
}

/// None of the agents keeps a figure for the cache, so its zero says nothing.
fn cache_is_unreported(mut agents: impl Iterator<Item = SpendAgent> + Clone) -> bool {
    agents.clone().next().is_some() && agents.all(|agent| !agent.reports_cache_reads())
}

impl Told<'_> {
    fn say(&self, key: &str) -> String {
        self.teller.words.say(key)
    }
    fn fill(&self, key: &str, values: &[&str]) -> String {
        self.teller.words.fill(key, values)
    }
    fn language(&self) -> &'static str {
        self.teller.words.language
    }
    fn short(&self, count: i64) -> String {
        short(count, self.language())
    }
    /// "119M tokens".
    fn tokens(&self, count: i64) -> String {
        self.fill("%@ tokens", &[&self.short(count)])
    }
    fn exact_tokens(&self, count: i64) -> String {
        self.fill("%@ tokens", &[&grouped(count)])
    }
    fn unpriced(&self, count: i64) -> String {
        self.fill("%@ tokens unpriced", &[&grouped(count)])
    }
    fn amount(&self, usd: f64) -> String {
        money::estimate(&self.teller.money, usd, 1_000.)
    }
    fn exact(&self, usd: f64) -> String {
        money::exact(&self.teller.money, usd)
    }
    fn calendar(&self) -> LedgerCalendar {
        LedgerCalendar::in_zone(self.teller.zone)
    }
    fn date(&self, at: Instant) -> NaiveDate {
        self.calendar().local(at).date()
    }
    fn day(&self, at: Instant) -> String {
        dates::day(self.language(), self.date(at))
    }
    fn full_day(&self, at: Instant) -> String {
        dates::full(self.language(), self.date(at))
    }
    fn hour(&self, hour: u32) -> String {
        self.fill("%@ o'clock", &[&hour.to_string()])
    }
    fn count_of(&self, part: usize, whole: usize) -> String {
        self.fill("%@ of %@", &[&part.to_string(), &whole.to_string()])
    }
    fn today(&self) -> NaiveDate {
        self.date(self.teller.now)
    }
    fn is_one_day(&self) -> bool {
        chosen_span(self.saved).is_one_day(chosen_days(self.saved, self.today()))
    }

    fn fact(&self, label: &str, value: String) -> Fact {
        Fact {
            label: self.say(label),
            value,
            tip: None,
        }
    }

    fn block(&self, id: &'static str, title: &str) -> Block {
        Block {
            id,
            title: Some(self.say(title)),
            ..Block::default()
        }
    }

    /// An estimate, or a dash where there is none. The star says that part of
    /// it has no price, and the tip how much.
    fn cost(&self, cost: Option<f64>, unpriced: i64) -> Said {
        let Some(cost) = cost else {
            return Said {
                text: "—".into(),
                tip: Some(self.say("Estimate unavailable")),
                quiet: true,
            };
        };
        let (mut text, mut tip) = (self.amount(cost), self.exact(cost));
        if unpriced > 0 {
            text.push('*');
            tip = format!("{tip} · {}", self.unpriced(unpriced));
        }
        Said {
            text,
            tip: Some(tip),
            quiet: false,
        }
    }

    fn count(&self, tokens: i64) -> Said {
        Said {
            text: self.tokens(tokens),
            tip: Some(self.exact_tokens(tokens)),
            quiet: true,
        }
    }

    fn line(&self, key: &str) -> Said {
        Said {
            text: self.say(key),
            tip: None,
            quiet: true,
        }
    }

    pub fn page(&self) -> SpendView {
        let look = self.look;
        let mut view = SpendView {
            at: String::new(),
            depth: usize::from(look.agent.is_some()) + usize::from(look.model.is_some()),
            back: None,
            span: self.span(),
            progress: self.progress.filter(|_| self.reading).map(|step| Fact {
                label: self.fill("Reading %@…", &[step.agent.name()]),
                value: format!("{}/{}", step.index + 1, step.total),
                tip: None,
            }),
            note: self
                .limited
                .then(|| self.say("Some compressed records could not be read.")),
            busy: None,
            blocks: Vec::new(),
        };
        view.at = format!(
            "{} {}",
            look.agent.map_or("", SpendAgent::id),
            look.model.as_deref().unwrap_or("")
        );
        view.back = match (&look.model, look.agent) {
            (Some(model), agent) => Some(Back {
                to: agent.map_or_else(|| self.say("All models"), |agent| agent.name().into()),
                icon: Some(mark(model).into()),
                name: model.clone(),
            }),
            (None, Some(agent)) => Some(Back {
                to: self.say("All agents"),
                icon: agent.icon().map(Into::into),
                name: agent.name().into(),
            }),
            (None, None) => None,
        };
        let Some(figures) = self.figures else {
            if self.reading || !self.failed {
                view.busy = Some(self.say("Reading…"));
            } else {
                view.blocks.push(Block {
                    message: Some(self.say("Couldn't read the history.")),
                    ..self.block("empty", "Total")
                });
            }
            return view;
        };
        view.blocks = match (&figures.model, &look.model) {
            (Some(model), Some(name)) if model.is_empty() => vec![self.nothing_here(name)],
            (Some(model), Some(_)) => self.model(model),
            _ => self.overview(figures),
        };
        view
    }

    fn span(&self) -> SpanView {
        let chosen = chosen_span(self.saved);
        let (first, last) = chosen_days(self.saved, self.today());
        SpanView {
            title: self.say("Span"),
            name: self.say("Counting"),
            note: self.say("Read from local records and exports, priced at published API rates."),
            value: chosen.id(),
            choices: SpendSpan::ALL
                .into_iter()
                .map(|span| ChoiceView {
                    id: span.id().into(),
                    name: self.span_name(span),
                })
                .collect(),
            rescan: self.say("Rescan"),
            can_rescan: !self.reading,
            dates: (chosen == SpendSpan::Custom).then(|| DatesView {
                name: self.say("Dates"),
                first: first.to_string(),
                first_name: self.say("First day"),
                last: last.to_string(),
                last_name: self.say("Last day"),
                today: self.today().to_string(),
            }),
        }
    }

    fn span_name(&self, span: SpendSpan) -> String {
        match (span, span.rolling_days()) {
            (SpendSpan::Today, _) => self.say("Today"),
            (_, Some(days)) => self.fill("Last %@ days", &[&days.to_string()]),
            (SpendSpan::ThisMonth, _) => self.say("This month"),
            (SpendSpan::LastMonth, _) => self.say("Last month"),
            (SpendSpan::ThisYear, _) => self.say("This year"),
            (SpendSpan::Custom, _) => self.say("Custom range"),
            _ => self.say("All time"),
        }
    }

    fn nothing_here(&self, name: &str) -> Block {
        Block {
            id: "empty",
            title: Some(name.into()),
            rows: vec![Row {
                name: self.say("Nothing in this span"),
                note: Some(self.say("Try a longer span, or rescan.")),
                ..Row::default()
            }],
            ..Block::default()
        }
    }

    fn overview(&self, figures: &Figures) -> Vec<Block> {
        let summary = &figures.summary;
        let agent = self.look.agent;
        let mut blocks = Vec::new();
        if summary.is_empty() {
            blocks.push(match agent {
                Some(agent) => self.nothing_here(agent.name()),
                None => self.nothing_yet(),
            });
        } else {
            let one_day = self.is_one_day();
            blocks.push(self.total(summary, one_day));
            blocks.extend(self.activity(&figures.activity));
            blocks.push(self.kinds(summary));
            blocks.push(self.pattern(summary));
            if !one_day {
                blocks.push(self.hours(summary.hours_are_complete().then_some(&summary.hours)));
                blocks.push(self.days(
                    &summary.days,
                    cache_is_unreported(summary.agents.iter().map(|row| row.agent)),
                    summary.unclassified_tokens > 0,
                    true,
                ));
            }
            if summary.months.len() > 1 {
                blocks.push(self.months(summary));
            }
            if agent.is_none() {
                blocks.push(self.agents(summary));
            }
            if !summary.models.is_empty() {
                blocks.push(self.models(summary));
            }
            if !summary.projects.is_empty() {
                blocks.push(self.projects(summary));
            }
            if !summary.sessions.is_empty() {
                blocks.push(self.sessions(summary));
            }
            if agent.is_none() {
                blocks.extend(self.own_prices());
            }
            blocks.push(self.footnotes(summary));
        }
        if agent.is_none() && !figures.silent.is_empty() {
            let names: Vec<&str> = figures.silent.iter().map(|agent| agent.name()).collect();
            blocks.push(Block {
                message: Some(names.join(" · ")),
                ..self.block("silent", "No usage data read")
            });
        }
        blocks
    }

    fn nothing_yet(&self) -> Block {
        let (name, note) = if self.reading {
            ("Reading…", "Going through local records and exports.")
        } else {
            (
                "Nothing yet",
                "No local records or exports have been found yet.",
            )
        };
        Block {
            rows: vec![Row {
                name: self.say(name),
                note: Some(self.say(note)),
                ..Row::default()
            }],
            ..self.block("empty", "Total")
        }
    }

    fn total(&self, summary: &SpendSummary, one_day: bool) -> Block {
        let combined = self.look.agent.is_none();
        let cost = priced(summary.cost, summary.tokens, summary.unpriced_tokens);
        let partial = summary.unpriced_tokens > 0 || summary.has_partial_counts;
        let mut block = self.block("total", if combined { "Total" } else { "This agent" });
        block.total = Some(Total {
            amount: match cost {
                Some(cost) => Said {
                    text: self.amount(cost),
                    tip: Some(self.exact(cost)),
                    quiet: false,
                },
                None => self.line("Estimate unavailable"),
            },
            note: (cost.is_some() && partial).then(|| self.say("Partial estimate")),
            lines: vec![self.count(summary.tokens)],
        });
        if one_day {
            // Part of the day drawn as the day would be a wrong shape.
            if summary.hours_are_complete() {
                block.chart = Some(self.hour_chart(&summary.hours));
                block
                    .facts
                    .push(self.fact("Active hours", self.count_of(summary.active_hours(), 24)));
                if let Some(hour) = summary.peak_hour() {
                    let tokens = summary.hours.get(&hour).copied().unwrap_or(0);
                    block.facts.push(self.fact(
                        "Busiest hour",
                        format!("{} · {}", self.hour(hour), self.short(tokens)),
                    ));
                }
            } else {
                block.message = Some(self.say("Hourly detail unavailable."));
            }
        } else {
            block.chart = self.day_chart(summary.days.iter().map(|day| (day.date, day.tokens)));
            block.facts.push(self.fact(
                "Active days",
                self.count_of(summary.active_days(), summary.days.len().max(1)),
            ));
            if let Some(day) = summary.busiest_day().filter(|day| day.tokens > 0) {
                block.facts.push(self.fact(
                    "Busiest",
                    format!("{} · {}", self.day(day.date), self.short(day.tokens)),
                ));
            }
        }
        if combined && summary.agents.len() > 1 {
            block
                .facts
                .push(self.fact("Agents", summary.agents.len().to_string()));
        }
        block
    }

    fn kinds(&self, summary: &SpendSummary) -> Block {
        let mut block = self.block("kinds", "By kind");
        if summary.has_token_breakdown {
            let unreported = summary.tally.reports_no_cache()
                || cache_is_unreported(summary.agents.iter().map(|row| row.agent));
            block.rows = self.kind_rows(
                &summary.tally,
                summary.unclassified_tokens,
                None,
                0,
                unreported,
            );
        } else {
            block.message = Some(self.say("Token breakdown unavailable."));
        }
        block
    }

    /// Swift's `TokenKindBreakdown`. With `cost`, an amount beside each kind.
    fn kind_rows(
        &self,
        tally: &TokenTally,
        unclassified: i64,
        cost: Option<TokenCost>,
        unpriced: i64,
        cache_unreported: bool,
    ) -> Vec<Row> {
        let whole = tally.total().saturating_add(unclassified);
        let row = |name: &str, note: String, tokens: i64, cost: Option<f64>, amounts: bool| Row {
            name: self.say(name),
            note: Some(note),
            share: Some(share(tokens, whole)),
            figures: std::iter::once(self.count(tokens))
                .chain(amounts.then(|| self.cost(cost, unpriced)))
                .collect(),
            ..Row::default()
        };
        let missing = |name: &str, note: &str| Row {
            name: self.say(name),
            note: Some(self.say(note)),
            figures: vec![self.line("Not reported")],
            ..Row::default()
        };
        const NOT_SPLIT: &str = "These records do not report this token category separately.";
        let amounts = cost.is_some();
        // Nothing but tokens nobody split: no measured zero to show.
        let unknown = tally.total() == 0 && unclassified > 0;
        let input = if tally.cache_write > 0 {
            self.fill(
                "Recorded input, with reported cache hits counted separately. Includes %@ recorded cache writes.",
                &[&self.short(tally.cache_write)],
            )
        } else {
            self.say("Recorded input, with reported cache hits counted separately.")
        };
        let mut rows = vec![
            if unknown {
                missing("Input", NOT_SPLIT)
            } else {
                let cost = cost.map(|cost| cost.input + cost.cache_write);
                row("Input", input, tally.fresh(), cost, amounts)
            },
            // A hit that did turn up is shown, whatever the agent is said to keep.
            if (cache_unreported || unknown) && tally.cache_read == 0 {
                missing("Cache hit", "These records carry no cache figures.")
            } else {
                row(
                    "Cache hit",
                    self.say("Recorded cache hits. Unreported cache use is not estimated."),
                    tally.cache_read,
                    cost.map(|cost| cost.cache_read),
                    amounts,
                )
            },
            if unknown {
                missing("Output", NOT_SPLIT)
            } else {
                row(
                    "Output",
                    self.say("Model output as recorded by each agent."),
                    tally.output,
                    cost.map(|cost| cost.output),
                    amounts,
                )
            },
        ];
        if unclassified > 0 {
            rows.push(row(
                "Unclassified",
                self.say("Reported tokens without a usable category breakdown."),
                unclassified,
                None,
                amounts,
            ));
        }
        rows
    }

    fn pattern(&self, summary: &SpendSummary) -> Block {
        let days = |count: i64| self.fill("%@ days", &[&count.to_string()]);
        let mut block = self.block("pattern", "Pattern");
        block.facts = vec![
            self.fact("Current streak", days(summary.current_streak)),
            self.fact("Longest streak", days(summary.longest_streak)),
        ];
        if let Some(hour) = summary.peak_hour().filter(|_| summary.hours_are_complete()) {
            block.facts.push(self.fact("Peak hour", self.hour(hour)));
        }
        if let Some(model) = summary.models.first() {
            block
                .facts
                .push(self.fact("Most tokens", model.name.clone()));
        }
        block
    }

    /// The days with work on them. `dash_zero`: a kind nobody recorded that day
    /// is a dash on the page of everything, and a zero on that of one model.
    fn days<D: DayFigures + Clone>(
        &self,
        days: &[D],
        cache_unreported: bool,
        unclassified: bool,
        dash_zero: bool,
    ) -> Block {
        let sort = self.look.sort;
        let worked: Vec<D> = days
            .iter()
            .filter(|day| day.count(DayColumn::Total).is_some_and(|tokens| tokens > 0))
            .cloned()
            .collect();
        let rows = summary::sorted(&worked, sort.column, sort.ascending, cache_unreported);
        let columns: Vec<DayColumn> = DayColumn::ALL
            .into_iter()
            .filter(|column| {
                *column != DayColumn::Unclassified || unclassified || sort.column == *column
            })
            .collect();
        let dash = || Said {
            text: "—".into(),
            tip: None,
            quiet: true,
        };
        let cell = |day: &D, column: DayColumn| match column {
            DayColumn::Date => Said {
                text: self.day(day.date()),
                tip: Some(self.full_day(day.date())),
                quiet: false,
            },
            DayColumn::Cost => self.cost(day.money(), day.unpriced()),
            _ => match day.count(column) {
                Some(0) if column == DayColumn::CacheRead && cache_unreported => dash(),
                Some(0) if dash_zero => dash(),
                Some(count) => Said {
                    text: self.short(count),
                    tip: Some(self.exact_tokens(count)),
                    quiet: count == 0,
                },
                None => dash(),
            },
        };
        let (index, _) = self.look.days.within(rows.len());
        let table = Table {
            columns: columns
                .iter()
                .map(|column| Column {
                    id: column.id(),
                    name: self.say(column_name(*column)),
                    sorted: match (sort.column == *column, sort.ascending) {
                        (false, _) => "",
                        (true, true) => "up",
                        (true, false) => "down",
                    },
                })
                .collect(),
            rows: rows
                .iter()
                .skip(index * self.look.days.size)
                .take(self.look.days.size)
                .map(|day| columns.iter().map(|column| cell(day, *column)).collect())
                .collect(),
        };
        Block {
            table: Some(table),
            pager: self.pager("day", self.look.days, rows.len()),
            ..self.block("days", "Day by day")
        }
    }

    fn pager(&self, id: &'static str, page: Page, rows: usize) -> Option<Pager> {
        if rows <= PAGE_SIZES[0] {
            return None;
        }
        let (index, pages) = page.within(rows);
        Some(Pager {
            id,
            label: self.say("Rows per page"),
            sizes: PAGE_SIZES
                .iter()
                .map(|size| ChoiceView {
                    id: size.to_string(),
                    name: self.fill("%@ per page", &[&size.to_string()]),
                })
                .collect(),
            size: page.size.to_string(),
            range: self.fill(
                "%@–%@ of %@",
                &[
                    &(index * page.size + 1).to_string(),
                    &((index + 1) * page.size).min(rows).to_string(),
                    &rows.to_string(),
                ],
            ),
            page: index,
            pages,
            previous: self.say("Previous page"),
            next: self.say("Next page"),
        })
    }

    fn months(&self, summary: &SpendSummary) -> Block {
        let mut block = self.block("months", "By month");
        block.rows = summary
            .months
            .iter()
            .rev()
            .map(|month| Row {
                name: dates::month_of_year(self.language(), self.date(month.date)),
                note: Some(self.tokens(month.tokens)),
                figures: vec![self.cost(month.estimated_cost(), month.unpriced_tokens)],
                ..Row::default()
            })
            .collect();
        block
    }

    fn agents(&self, summary: &SpendSummary) -> Block {
        let mut block = self.block("agents", "By agent");
        block.rows = summary
            .agents
            .iter()
            .map(|row| Row {
                icon: Some(row.agent.icon().unwrap_or("line-code").into()),
                name: row.agent.name().into(),
                note: Some(self.tokens(row.tokens)),
                share: Some(share(row.tokens, summary.tokens)),
                figures: vec![self.cost(
                    priced(row.cost, row.tokens, row.unpriced_tokens),
                    row.unpriced_tokens,
                )],
                press: Some(Press {
                    id: "agent".into(),
                    value: row.agent.id().into(),
                    name: String::new(),
                }),
                end: Some("line-chevron-right"),
                ..Row::default()
            })
            .collect();
        block
    }

    fn models(&self, summary: &SpendSummary) -> Block {
        let all = self.look.all_models;
        let mut block = self.block("models", "By model");
        block.rows = summary
            .models
            .iter()
            .take(if all { usize::MAX } else { FIRST_ROWS })
            .map(|model| {
                let agents: Vec<&str> = model.agents.iter().map(|agent| agent.name()).collect();
                Row {
                    icon: Some(mark(&model.name).into()),
                    name: model.name.clone(),
                    note: Some(agents.join(" · ")),
                    share: Some(model.share),
                    figures: vec![
                        self.count(model.tokens),
                        self.cost(model.cost, model.unpriced_tokens),
                    ],
                    press: Some(Press {
                        id: "model".into(),
                        value: model.name.clone(),
                        name: self.say("Show this model's details"),
                    }),
                    end: Some("line-chevron-right"),
                    ..Row::default()
                }
            })
            .collect();
        if summary.models.len() > FIRST_ROWS {
            block.rows.push(Row {
                name: self.say(if all { "Show fewer" } else { "Show all models" }),
                press: Some(Press {
                    id: "allModels".into(),
                    value: if all { "off" } else { "on" }.into(),
                    name: String::new(),
                }),
                end: Some(if all {
                    "line-chevron-up"
                } else {
                    "line-chevron-down"
                }),
                ..Row::default()
            });
        }
        block
    }

    fn projects(&self, summary: &SpendSummary) -> Block {
        let mut block = self.block("projects", "By project");
        block.rows = summary
            .projects
            .iter()
            .take(FIRST_ROWS)
            .map(|project| Row {
                name: project.name.clone(),
                note: Some(self.fill(
                    "%@ sessions · last used %@",
                    &[&project.sessions.to_string(), &self.day(project.last_used)],
                )),
                // Of all the work, not only of that with a project.
                share: Some(share(project.tokens, summary.tokens)),
                figures: vec![self.cost(project.estimated_cost(), project.unpriced_tokens)],
                ..Row::default()
            })
            .collect();
        block
    }

    fn sessions(&self, summary: &SpendSummary) -> Block {
        let page = self.look.sessions;
        let (index, _) = page.within(summary.sessions.len());
        let mut block = self.block("sessions", "By session");
        block.rows = summary
            .sessions
            .iter()
            .skip(index * page.size)
            .take(page.size)
            .map(|row| {
                let session = &row.session;
                let project = summary.project_name(row);
                let name = match (&session.title, project) {
                    (Some(title), _) => title.clone(),
                    (None, _) if session.is_review => self.say("Codex review"),
                    (None, Some(project)) => project.to_owned(),
                    (None, None) => self.say("Untitled conversation"),
                };
                let ended = format!(
                    "{} {}",
                    self.day(session.end),
                    self.teller.time(session.end)
                );
                Row {
                    icon: row.agent.icon().map(Into::into),
                    name,
                    note: Some(match project.filter(|_| session.names_itself()) {
                        Some(project) => format!("{ended} · {project}"),
                        None => ended,
                    }),
                    figures: vec![
                        self.count(session.tokens),
                        self.cost(session.estimated_cost(), session.unpriced_tokens),
                    ],
                    ..Row::default()
                }
            })
            .collect();
        block.pager = self.pager("session", page, summary.sessions.len());
        block
    }

    /// Every price the user set, each with a way back.
    fn own_prices(&self) -> Option<Block> {
        let mut block = self.block("prices", "Prices you set");
        block.rows = self
            .custom
            .iter()
            .map(|(id, price)| Row {
                icon: Some("line-currency-dollar".into()),
                name: id.into(),
                note: Some(self.rates(price)),
                buttons: vec![Press {
                    id: "restorePrice".into(),
                    value: id.into(),
                    name: self.say("Restore default"),
                }],
                ..Row::default()
            })
            .collect();
        if block.rows.len() > 1 {
            block.rows.push(Row {
                name: self.say("Restore every default"),
                buttons: vec![Press {
                    id: "restoreAllPrices".into(),
                    value: String::new(),
                    name: self.say("Restore all"),
                }],
                ..Row::default()
            });
        }
        (!block.rows.is_empty()).then_some(block)
    }

    /// "Input $3 · Output $15 · Cached $0.3": prices are in dollars, whatever
    /// estimates are shown in.
    fn rates(&self, price: CustomModelPrice) -> String {
        [
            ("Input", Some(price.input)),
            ("Output", Some(price.output)),
            ("Cached", price.cache_read),
            ("Cache write", price.cache_write),
        ]
        .into_iter()
        .filter_map(|(name, rate)| Some(format!("{} ${}", self.say(name), money::plain(rate?))))
        .collect::<Vec<_>>()
        .join(" · ")
    }

    fn footnotes(&self, summary: &SpendSummary) -> Block {
        let starred = summary
            .agents
            .iter()
            .any(|row| is_partial(row.unpriced_tokens, row.tokens))
            || summary
                .days
                .iter()
                .chain(&summary.months)
                .any(|day| is_partial(day.unpriced_tokens, day.tokens))
            || summary
                .projects
                .iter()
                .any(|row| is_partial(row.unpriced_tokens, row.tokens))
            || summary
                .sessions
                .iter()
                .any(|row| is_partial(row.session.unpriced_tokens, row.session.tokens));
        let mut notes = self.notes(
            summary.uses_custom_prices,
            summary.has_partial_counts,
            starred,
            summary.has_aggregate_timing,
        );
        if !summary.unpriced_models.is_empty() {
            notes.push(Said {
                text: self.fill(
                    "%@ models without public pricing: tokens only.",
                    &[&summary.unpriced_models.len().to_string()],
                ),
                tip: Some(summary.unpriced_models.join(", ")),
                quiet: true,
            });
        }
        Block {
            id: "notes",
            bare: true,
            notes,
            ..Block::default()
        }
    }

    fn notes(&self, custom: bool, partial: bool, starred: bool, dated: bool) -> Vec<Said> {
        [
            (
                true,
                "Usage records, estimated at published API rates—not an actual bill.",
            ),
            (custom, "Some models use prices you set."),
            (partial, "Counts may be incomplete."),
            (starred, "Excludes unpriced tokens."),
            (dated, "Some records use session report dates."),
        ]
        .into_iter()
        .filter(|(said, _)| *said)
        .map(|(_, key)| self.line(key))
        .collect()
    }
}

pub fn column_name(column: DayColumn) -> &'static str {
    match column {
        DayColumn::Date => "Date",
        DayColumn::Fresh => "Input",
        DayColumn::CacheRead => "Cached",
        DayColumn::Output => "Output",
        DayColumn::Unclassified => "Unclassified",
        DayColumn::Total => "Total",
        DayColumn::Cost => "Cost",
    }
}

/// Works out what one place of the page needs. Slow for a long history, so not
/// for the service's own thread.
pub fn figures(
    ledgers: &pulse_spend::Ledgers,
    agent: Option<SpendAgent>,
    model: Option<&str>,
    (bounds, now): (Bounds, Instant),
    calendar: LedgerCalendar,
    first_weekday: chrono::Weekday,
    custom: &std::collections::BTreeSet<String>,
) -> Figures {
    let chosen: pulse_spend::Ledgers = ledgers
        .iter()
        .filter(|(held, _)| agent.is_none_or(|agent| agent == **held))
        .map(|(held, ledger)| (*held, ledger.clone()))
        .collect();
    let silent = ledgers
        .iter()
        .filter(|(_, ledger)| ledger.all_time().0 == 0)
        .map(|(agent, _)| *agent)
        .collect();
    match model {
        Some(model) => Figures {
            model: Some(ModelSpendSummary::of(
                &chosen, model, bounds, now, calendar, custom,
            )),
            ..Figures::default()
        },
        None => Figures {
            summary: SpendSummary::of(&chosen, bounds, now, calendar, custom),
            activity: TokenActivity::of(&chosen, now, calendar, first_weekday),
            model: None,
            silent,
        },
    }
}

#[cfg(test)]
#[path = "spend/tests.rs"]
mod tests;
