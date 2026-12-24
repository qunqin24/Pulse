//! What the tools on this computer recorded, for the card beside the rings:
//! which records belong to which provider, reading them, and saying them.
//! Swift's `CardLedgers.swift` and the lower half of `UsageDetailCard.swift`.
use crate::{card_parts::Part, view::Teller, words::Words};
use pulse_engine::{
    PriceTable,
    budget_estimate::BudgetEstimator,
    prompt_cache::{self, PromptCache},
    usage_ledger::{LedgerCalendar, LedgerOrigin, UsageLedger, UsageLedgerReader},
};
use pulse_model::{Instant, ProviderId, ProviderUsage, UsageWindow};
use pulse_platform::Env;
use pulse_spend::stores::{self, OpenCodeIndex, Pricing};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

/// Days the card looks back.
const SPAN: i64 = 31;

#[derive(Clone, Copy)]
enum Records {
    /// Claude Code's and Codex's own transcripts.
    Transcripts,
    OpenCode,
    Grok,
    Kimi,
    /// Other tools that use this provider, added up: the client, and whether
    /// its records are an export rather than this computer's own.
    Agents(&'static [(&'static str, bool)]),
}

/// Swift's `Provider.cardHistory`, without the sources that need a sign-in to
/// a website: Windows has no way to make one yet.
fn records(provider: ProviderId) -> Option<Records> {
    Some(match provider {
        ProviderId::ClaudeCode | ProviderId::Codex => Records::Transcripts,
        ProviderId::OpenCodeGo => Records::OpenCode,
        ProviderId::Grok => Records::Grok,
        ProviderId::KimiCode => Records::Kimi,
        ProviderId::Cursor => Records::Agents(&[("cursor", true)]),
        ProviderId::Antigravity => Records::Agents(&[
            ("antigravity-cli", false),
            ("antigravity-ide", false),
            ("antigravity", true),
        ]),
        ProviderId::CommandCode => Records::Agents(&[("commandcode", false)]),
        ProviderId::Minimax => Records::Agents(&[("mcode", true)]),
        _ => return None,
    })
}

pub fn is_kept(provider: ProviderId) -> bool {
    records(provider).is_some()
}

/// The transcript reader remembers what it has parsed, so there is one.
#[derive(Default)]
struct Readers {
    transcripts: Mutex<Option<UsageLedgerReader>>,
    open_code: Mutex<OpenCodeIndex>,
}

/// Takes as long as the records are large; not for the service's own thread.
pub fn ledger(env: &Env, provider: ProviderId, prices: &PriceTable) -> UsageLedger {
    let Some(records) = records(provider) else {
        return UsageLedger::empty();
    };
    let calendar = LedgerCalendar::from_clock(env.clock.as_ref());
    let pricing = Pricing { prices, calendar };
    let files = env.files.as_ref();
    let home = env.paths.home();
    let vars: BTreeMap<String, String> = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    let readers = env.runtime.shared::<Readers>();
    match records {
        Records::Transcripts => {
            let mut held = readers
                .transcripts
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let reader = held.get_or_insert_with(|| UsageLedgerReader::from_env(env));
            reader.calendar = calendar;
            reader.ledger_in_env(env, provider, true, prices)
        }
        Records::OpenCode => stores::open_code(
            files,
            &home.join(".local/share/opencode/opencode.db"),
            &pricing,
            Some("opencode-go"),
            &mut readers
                .open_code
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        ),
        Records::Grok => {
            let moved = env.paths.config("grok").map(PathBuf::from);
            let folder = moved.unwrap_or_else(|| home.join(".grok"));
            stores::grok(files, &folder.join("sessions"), &pricing)
        }
        Records::Kimi => {
            let moved = vars
                .get("KIMI_CODE_HOME")
                .filter(|folder| !folder.trim().is_empty())
                .map_or_else(|| home.join(".kimi-code"), PathBuf::from);
            let roots = [home.join(".kimi/sessions"), moved.join("sessions")];
            stores::kimi(files, &roots, &pricing)
        }
        Records::Agents(clients) => {
            let ledgers: Vec<UsageLedger> = clients
                .iter()
                .map(|(client, exported)| {
                    let roots = pulse_spend::inputs(env, client, &vars);
                    let read = pulse_spend::read_for_ledger(env, client, &roots);
                    let vendor = (*client == "commandcode").then_some("commandcode");
                    let origin = if *exported && !read.reads_own_log {
                        LedgerOrigin::ImportedRecords
                    } else {
                        LedgerOrigin::LocalTranscripts
                    };
                    pulse_spend::ledger::build(
                        &read.records,
                        prices,
                        client,
                        vendor,
                        calendar,
                        origin,
                    )
                })
                .collect();
            UsageLedger::adding(&ledgers, calendar)
        }
    }
}

pub fn prompt_cache(env: &Env, provider: ProviderId) -> PromptCache {
    if provider == ProviderId::ClaudeCode {
        let folder = env.paths.tool_folder("claude", ".claude");
        prompt_cache::read_folder(env.files.as_ref(), &folder, env.clock.now())
    } else {
        PromptCache::default()
    }
}

/// What is known so far of one provider's records.
#[derive(Clone, Default)]
pub struct History {
    pub ledger: Option<std::sync::Arc<UsageLedger>>,
    pub cache: PromptCache,
    pub read_at: Option<Instant>,
    /// Windows seen spent on another computer, which take no value estimate.
    pub elsewhere: BTreeSet<String>,
    pub reading: bool,
    pub failed: bool,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Figure {
    pub label: String,
    /// How many of the last days it adds up.
    pub span: i64,
    pub tokens: String,
    pub cost: Option<String>,
}

/// The day so far, over every provider with records here.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Today {
    pub title: String,
    pub tokens: String,
    pub note: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// Which of the card's parts it is.
    #[serde(skip)]
    pub part: Part,
    pub label: String,
    pub value: String,
    /// Said more quietly: nothing to act on.
    pub quiet: bool,
    /// A line of its own under the row.
    pub note: Option<String>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryView {
    pub title: String,
    /// Said instead of the figures.
    pub message: Option<String>,
    pub figures: Vec<Figure>,
    /// Each day's share of the busiest one, today last. Fewer than `slots`
    /// when the records began more recently.
    pub days: Vec<f64>,
    pub slots: i64,
    pub rows: Vec<Row>,
}

/// "8819万", "3.19亿", or "119M": the scale is the point, not the digits.
pub fn tokens(count: i64, language: &str) -> String {
    let trimmed = |value: f64, decimals: usize| {
        let text = format!("{value:.decimals$}");
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        }
    };
    let value = count as f64;
    let units = match language {
        "zh-Hans" => Some(("万", "亿")),
        "zh-Hant" => Some(("萬", "億")),
        "ja" => Some(("万", "億")),
        "ko" => Some(("만", "억")),
        _ => None,
    };
    if let Some((ten_thousand, hundred_million)) = units {
        return if value >= 1e8 {
            let scaled = value / 1e8;
            let decimals = if scaled < 10. {
                2
            } else {
                usize::from(scaled < 100.)
            };
            trimmed(scaled, decimals) + hundred_million
        } else if value >= 1e4 {
            let scaled = value / 1e4;
            trimmed(scaled, usize::from(scaled < 10.)) + ten_thousand
        } else {
            count.to_string()
        };
    }
    for (scale, unit) in [(1e9, "B"), (1e6, "M"), (1e3, "K")] {
        if value >= scale {
            return trimmed(value / scale, usize::from(value < scale * 10.)) + unit;
        }
    }
    count.to_string()
}

/// An estimate in dollars: cents below `whole_from`, whole dollars from there.
fn dollars(amount: f64, whole_from: f64) -> String {
    if amount > 0. && amount < 0.01 {
        return "< $0.01".into();
    }
    if amount < whole_from {
        return format!("${amount:.2}");
    }
    let digits = format!("{amount:.0}");
    let mut text = String::from("$");
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// "38 min", "1 hr 5 min": whole minutes, rounded up.
fn length(words: &Words, seconds: i64) -> String {
    let minutes = ((seconds + 59) / 60).max(1);
    let (hours, rest) = (minutes / 60, minutes % 60);
    let mut parts = Vec::new();
    if hours > 0 {
        parts.push(words.fill("%@ hr", &[&hours.to_string()]));
    }
    if rest > 0 {
        parts.push(words.fill("%@ min", &[&rest.to_string()]));
    }
    parts.join(" ")
}

impl Teller<'_> {
    fn calendar(&self) -> LedgerCalendar {
        LedgerCalendar::in_zone(self.zone)
    }

    /// "Estimated value $220 · $101 used", where this computer's records can
    /// say so. Not for a provider that states its limits in money itself.
    pub fn value(
        &self,
        usage: &ProviderUsage,
        window: &UsageWindow,
        history: &History,
    ) -> Option<String> {
        if matches!(
            usage.provider(),
            ProviderId::OpenCodeGo | ProviderId::DeepSeek
        ) || history.elsewhere.contains(&window.id)
        {
            return None;
        }
        let models = BudgetEstimator::model_filters(usage);
        let estimate = BudgetEstimator::estimate(
            window,
            history.ledger.as_deref()?,
            usage.observed_at,
            models.get(&window.id),
            self.now,
        )?;
        Some(self.words.fill(
            "Estimated value %@ · %@ used",
            &[
                &dollars(estimate.full, 100.),
                &dollars(estimate.spent, 100.),
            ],
        ))
    }

    /// None where there is nothing to add up, or where a part of it could not
    /// be read: a total that leaves something out would not say so.
    pub fn today(&self, histories: &[&History]) -> Option<Today> {
        let title = format!("{} · {}", self.say("Today"), self.say("On this PC"));
        if histories
            .iter()
            .any(|history| history.ledger.is_none() && !history.failed)
        {
            return Some(Today {
                title,
                tokens: "–".into(),
                note: self.say("Reading local records…"),
            });
        }
        let ledgers = histories
            .iter()
            .map(|history| history.ledger.as_deref())
            .collect::<Option<Vec<_>>>()?;
        if ledgers.iter().all(|ledger| ledger.days.is_empty()) {
            return None;
        }
        let (mut count, mut cost, mut unpriced) = (0, 0., 0);
        for day in ledgers
            .iter()
            .filter_map(|ledger| ledger.today(self.now, self.calendar()))
        {
            count += day.tokens;
            cost += day.cost;
            unpriced += day.unpriced_tokens;
        }
        Some(Today {
            title,
            tokens: tokens(count, self.words.language),
            note: if cost > 0. {
                let cost = dollars(cost, 1_000.) + if unpriced > 0 { "*" } else { "" };
                self.words.fill("Tokens · estimated %@", &[&cost])
            } else {
                self.say("Tokens")
            },
        })
    }

    pub fn history(&self, history: &History) -> HistoryView {
        let mut view = HistoryView {
            title: self.words.say("On this PC"),
            message: None,
            figures: Vec::new(),
            days: Vec::new(),
            slots: SPAN,
            rows: Vec::new(),
        };
        let ledger = match &history.ledger {
            Some(ledger) if !ledger.days.is_empty() => ledger,
            held => {
                let text = if held.is_some() {
                    "No history yet"
                } else if history.failed {
                    "Couldn't read the history."
                } else {
                    "Reading local records…"
                };
                view.message = Some(self.words.say(text));
                return view;
            }
        };
        let calendar = self.calendar();
        let today = ledger.today(self.now, calendar).map_or((0, 0., 0), |day| {
            (day.tokens, day.cost, day.unpriced_tokens)
        });
        let month = ledger.total_over_last(SPAN, self.now, calendar);
        // No line of money where there is none anywhere; with some, all three
        // keep the line so that they stay level.
        let priced = month.1 > 0.;
        for (label, span, (count, cost, unpriced)) in [
            ("Today", 1, today),
            ("7 days", 7, ledger.total_over_last(7, self.now, calendar)),
            ("31 days", SPAN, month),
        ] {
            view.figures.push(Figure {
                label: self.words.say(label),
                span,
                tokens: tokens(count, self.words.language),
                cost: priced.then(|| {
                    if cost > 0. {
                        // The star: part of it has no published price.
                        dollars(cost, 1_000.) + if unpriced > 0 { "*" } else { "" }
                    } else {
                        String::new()
                    }
                }),
            });
        }
        let days = ledger.recent(SPAN, self.now, calendar);
        let peak = days.iter().map(|day| day.tokens).max().unwrap_or(0).max(1) as f64;
        view.days = days.iter().map(|day| day.tokens as f64 / peak).collect();
        let mut row = |part, label: String, value: String, quiet: bool, note: Option<String>| {
            view.rows.push(Row {
                part,
                label,
                value,
                quiet,
                note,
            });
        };
        let percent = |share: f64| format!("{}%", (share * 100.).round());
        if let Some((name, share)) = ledger.top_model(SPAN, self.now, calendar) {
            let value = format!("{name} · {}", percent(share));
            row(
                Part::TopModel,
                self.words.say("Top model"),
                value,
                false,
                None,
            );
        }
        if let Some(rate) = ledger.cache_hit_rate(SPAN, self.now, calendar) {
            row(
                Part::CacheHitRate,
                self.words.say("Cache hit rate"),
                percent(rate),
                false,
                None,
            );
        }
        let alive = history.cache.alive(self.now);
        if let Some(soonest) = alive.first() {
            let left = (soonest.lapse.expires_at() - self.now).num_seconds();
            let left = length(self.words, left);
            if alive.len() == 1 {
                let lifetime = length(self.words, soonest.lapse.lifetime);
                row(
                    Part::PromptCache,
                    self.words.fill("Prompt cache (%@)", &[&lifetime]),
                    self.words.fill("%@ left", &[&left]),
                    false,
                    None,
                );
            } else {
                let name = soonest.name.clone();
                row(
                    Part::PromptCache,
                    self.words
                        .fill("Prompt cache · %@ chats", &[&alive.len().to_string()]),
                    self.words.fill("Soonest in %@", &[&left]),
                    false,
                    Some(name.unwrap_or_else(|| self.words.say("Untitled conversation"))),
                );
            }
        } else if let Some(lapse) = history
            .cache
            .lapsed()
            .filter(|lapse| lapse.is_worth_saying(self.now))
        {
            let lifetime = length(self.words, lapse.lifetime);
            row(
                Part::PromptCache,
                self.words.fill("Prompt cache (%@)", &[&lifetime]),
                self.words.say("Expired"),
                true,
                None,
            );
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::LANGUAGES;
    use chrono::TimeDelta;
    use pulse_engine::prompt_cache::{HOUR, Lapse, Session};
    use pulse_platform::{Clock, system::SystemClock};

    #[test]
    fn counts_and_money_are_as_short_as_on_the_mac() {
        assert_eq!(tokens(88_190_000, "zh-Hans"), "8819万");
        assert_eq!(tokens(319_000_000, "zh-Hans"), "3.19亿");
        assert_eq!(tokens(2_480_000_000, "ja"), "24.8億");
        assert_eq!(tokens(400_000_000, "zh-Hant"), "4億");
        assert_eq!(tokens(5_900_000_000, "en"), "5.9B");
        assert_eq!(tokens(119_000_000, "ru"), "119M");
        assert_eq!(tokens(950, "en"), "950");
        assert_eq!(dollars(58.171, 100.), "$58.17");
        assert_eq!(dollars(218.6, 100.), "$219");
        assert_eq!(dollars(1_234.5, 1_000.), "$1,234");
        assert_eq!(dollars(0.004, 100.), "< $0.01");
        assert_eq!(dollars(0., 100.), "$0.00");
    }

    #[test]
    fn a_length_is_rounded_up_to_whole_minutes() {
        let words = Words::new("zh-CN");
        assert_eq!(length(&words, 3_600), "1 小时");
        assert_eq!(length(&words, 3_481), "59 分钟");
        assert_eq!(length(&words, 3_900), "1 小时 5 分钟");
        assert_eq!(length(&words, 1), "1 分钟");
    }

    #[test]
    fn every_text_is_in_every_language() {
        for language in LANGUAGES {
            let words = Words::new(language);
            for key in [
                "On this PC",
                "No history yet",
                "Couldn't read the history.",
                "Reading local records…",
                "Today",
                "7 days",
                "31 days",
                "Top model",
                "Cache hit rate",
                "Prompt cache (%@)",
                "Prompt cache · %@ chats",
                "%@ left",
                "Soonest in %@",
                "Expired",
                "Untitled conversation",
                "Estimated value %@ · %@ used",
                "Tokens · estimated %@",
                "%@ hr",
                "%@ min",
            ] {
                assert!(words.has(key), "{language}: {key}");
            }
        }
    }

    #[test]
    fn several_conversations_name_the_one_that_lapses_first() {
        let words = Words::new("zh-CN");
        let now = chrono::Utc::now();
        let teller = Teller {
            words: &words,
            now,
            zone: chrono_tz::UTC,
            clock24: true,
            choices: crate::view::Choices::USUAL,
        };
        let session = |name: &str, minutes| Session {
            name: Some(name.into()),
            lapse: Lapse {
                last_request: now - TimeDelta::minutes(minutes),
                lifetime: HOUR,
            },
        };
        let mut history = History {
            ledger: Some(std::sync::Arc::new(crate::demo::ledger(
                ProviderId::ClaudeCode,
                now,
            ))),
            cache: PromptCache {
                live: vec![session("first", 50), session("second", 5)],
                last_lapsed: None,
            },
            ..History::default()
        };
        let row = teller.history(&history).rows.pop().unwrap();
        assert_eq!(row.label, "提示缓存 · 2 个对话");
        assert_eq!(row.value, "最早 10 分钟 后过期");
        assert_eq!(row.note.as_deref(), Some("first"));
        history.cache.live.remove(0);
        let row = teller.history(&history).rows.pop().unwrap();
        assert_eq!(row.label, "提示缓存（1 小时）");
        assert_eq!(row.value, "还剩 55 分钟");
        history.cache.live.clear();
        let rows = teller.history(&history).rows;
        assert!(rows.iter().all(|row| !row.label.contains("提示缓存")));
    }

    #[test]
    fn the_day_is_added_up_only_when_all_of_it_is_known() {
        let words = Words::new("zh-CN");
        let now = chrono::Utc::now();
        let teller = Teller {
            words: &words,
            now,
            zone: SystemClock.zone(),
            clock24: true,
            choices: crate::view::Choices::USUAL,
        };
        let read = |provider| History {
            ledger: Some(std::sync::Arc::new(crate::demo::ledger(provider, now))),
            ..History::default()
        };
        let (codex, claude) = (read(ProviderId::Codex), read(ProviderId::ClaudeCode));
        let one = teller.today(&[&codex]).unwrap();
        assert_eq!(one.title, "今天 · 本机用量");
        assert!(one.note.starts_with("Token · 估算 $"), "{}", one.note);
        let both = teller.today(&[&codex, &claude]).unwrap();
        assert!(both.tokens != one.tokens && both.note != one.note);

        let waiting = History::default();
        let said = teller.today(&[&codex, &waiting]).unwrap();
        assert_eq!(
            (said.tokens.as_str(), said.note),
            ("–", words.say("Reading local records…"))
        );
        let failed = History {
            failed: true,
            ..History::default()
        };
        assert!(teller.today(&[&codex, &failed]).is_none());
        assert!(teller.today(&[]).is_none());
        assert!(teller.today(&[&read(ProviderId::KimiCode)]).is_none());
    }

    #[test]
    fn what_has_not_been_read_is_said_so() {
        let words = Words::new("en");
        let teller = Teller {
            words: &words,
            now: chrono::Utc::now(),
            zone: chrono_tz::UTC,
            clock24: true,
            choices: crate::view::Choices::USUAL,
        };
        let mut history = History::default();
        let said = |history: &History| teller.history(history).message.unwrap();
        assert_eq!(said(&history), "Reading local records…");
        history.failed = true;
        assert_eq!(said(&history), "Couldn't read the history.");
        history.ledger = Some(std::sync::Arc::new(UsageLedger::empty()));
        assert_eq!(said(&history), "No history yet");
        assert!(teller.history(&history).figures.is_empty());
    }
}
