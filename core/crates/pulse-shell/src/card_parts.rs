//! What an account's card shows beside its limits, each part switched on or
//! off per account, as Swift's `CardPart`. What was on the card before there
//! was a choice stays on; the forecast and the curve start switched off.
use crate::{
    history::{self, tokens},
    view::{AccountView, Balance, Teller},
};
use pulse_engine::burn_rate::{BurnRate, Reading};
use pulse_engine::usage_store::CodexResetCredits;
use pulse_model::{AccountKey, Kind, ProviderId, ProviderUsage, State, UsageWindow};
use pulse_native::settings::{Account, Settings};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Plan,
    Updated,
    Forecast,
    UsageCurve,
    Value,
    Amounts,
    ProductShare,
    Figures,
    Chart,
    TopModel,
    CacheHitRate,
    PromptCache,
    ResetCredits,
}

use Part::*;

/// Those read out of what this computer recorded.
const RECORDED: [Part; 6] = [Value, Figures, Chart, TopModel, CacheHitRate, PromptCache];

impl Part {
    pub const ALL: [Self; 13] = [
        Plan,
        Updated,
        Forecast,
        UsageCurve,
        Value,
        Amounts,
        ProductShare,
        Figures,
        Chart,
        TopModel,
        CacheHitRate,
        PromptCache,
        ResetCredits,
    ];

    /// As the Mac saves it.
    pub fn raw(self) -> &'static str {
        self.told().0
    }
    pub fn icon(self) -> &'static str {
        self.told().1
    }
    pub fn title(self) -> &'static str {
        self.told().2
    }

    fn told(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Plan => ("plan", "credit-card", "Plan"),
            Updated => ("updated", "clock", "Update time"),
            Forecast => ("forecast", "chart-area", "Forecast"),
            UsageCurve => ("usageCurve", "chart-line", "Usage curve"),
            Value => ("value", "currency-dollar", "Estimated value"),
            Amounts => ("amounts", "hash", "Quota amounts"),
            ProductShare => ("productShare", "columns", "Share of this week's usage"),
            Figures => ("figures", "calendar", "Today, 7 days and 31 days"),
            Chart => ("chart", "chart-bar", "31-day chart"),
            TopModel => ("topModel", "cpu", "Top model"),
            CacheHitRate => ("cacheHitRate", "sync", "Cache hit rate"),
            PromptCache => ("promptCache", "timer", "Prompt cache"),
            ResetCredits => ("resetCredits", "history", "Limit reset credits"),
        }
    }

    pub fn of(raw: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|part| part.raw() == raw)
    }

    pub fn is_recorded(self) -> bool {
        RECORDED.contains(&self)
    }

    /// Whether this account can show it at all.
    pub fn suits(self, account: &AccountKey) -> bool {
        let provider = account.provider;
        let kept = account.is_primary() && history::is_kept(provider);
        match self {
            Plan | Updated | Forecast | UsageCurve => true,
            // The others state what their limits are worth themselves.
            Value => kept && !matches!(provider, ProviderId::OpenCodeGo | ProviderId::DeepSeek),
            Amounts => matches!(provider, ProviderId::Copilot | ProviderId::Qoder),
            ProductShare => provider == ProviderId::ClaudeCode,
            Figures | Chart | TopModel | CacheHitRate => kept,
            PromptCache => kept && provider == ProviderId::ClaudeCode,
            ResetCredits => account.is_primary() && provider == ProviderId::Codex,
        }
    }

    /// The same, and what a kept console adds: an account with no records on
    /// this computer has its console's.
    pub fn suits_saved(self, settings: &Settings, account: &AccountKey) -> bool {
        self.suits(account)
            || (matches!(
                self,
                Part::Figures | Part::Chart | Part::TopModel | Part::CacheHitRate
            ) && has_account_history(settings, account))
    }

    fn is_usual(self) -> bool {
        !matches!(
            self,
            Forecast | UsageCurve | Amounts | ProductShare | ResetCredits
        )
    }
}

/// Whether a console's sign-in is kept, so that the card reads the account's
/// own records.
pub fn has_account_history(settings: &Settings, account: &AccountKey) -> bool {
    account.is_primary()
        && settings.account(account).is_some_and(|entry| {
            entry
                .options
                .contains_key(crate::service::consoles::HISTORY)
        })
}

/// The parts this account's card shows.
pub fn shown(settings: &Settings, account: &AccountKey) -> BTreeSet<Part> {
    let saved = settings
        .account(account)
        .and_then(|entry| entry.card_parts.as_ref());
    Part::ALL
        .into_iter()
        .filter(|part| part.suits_saved(settings, account))
        .filter(|part| match saved {
            Some(saved) => saved.iter().any(|raw| raw == part.raw()),
            None => part.is_usual(),
        })
        .collect()
}

/// Writes every part out, and keeps the names a newer version saved.
pub fn put(entry: &mut Account, mut parts: BTreeSet<Part>, part: Part, on: bool) {
    if on {
        parts.insert(part);
    } else {
        parts.remove(&part);
    }
    let unknown = entry
        .card_parts
        .take()
        .into_iter()
        .flatten()
        .filter(|raw| Part::of(raw).is_none());
    entry.card_parts = Some(
        parts
            .into_iter()
            .map(|part| part.raw().to_owned())
            .chain(unknown)
            .collect(),
    );
}

/// A line under a limit that says how it is going, and never a figure the
/// provider reported.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ForecastView {
    pub text: String,
    /// The limit runs out before it resets.
    pub warns: bool,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareView {
    pub title: String,
    pub rows: Vec<ShareRow>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareRow {
    pub name: String,
    pub percent: String,
    /// Of the whole week, 0 to 1.
    pub fraction: f64,
}

/// "about 40 minutes": rounded, because the precision is not real.
fn approximate(teller: &Teller, seconds: f64) -> String {
    let words = teller.words;
    let minutes = (seconds / 60.).round() as i64;
    if minutes < 15 {
        return words.say("under 15 minutes");
    }
    if minutes < 68 {
        return match ((minutes as f64 / 15.).round() as i64).max(1) {
            4 => words.say("about an hour"),
            quarters => words.fill("about %@ minutes", &[&(quarters * 15).to_string()]),
        };
    }
    let halves = (minutes as f64 / 30.).round() as i64;
    if halves == 2 {
        return words.say("about an hour");
    }
    let mut hours = (halves / 2).to_string();
    if halves % 2 == 1 {
        hours.push_str(if words.language == "ru" { ",5" } else { ".5" });
    }
    words.fill("about %@ hours", &[&hours])
}

/// "5,843", or shorter from a million on.
fn credits(teller: &Teller, amount: f64) -> String {
    if amount >= 1e6 {
        tokens(amount as i64, teller.words.language)
    } else {
        crate::view::amount(amount)
    }
}

impl Teller<'_> {
    fn forecast(&self, usage: &ProviderUsage, window: &UsageWindow) -> Option<ForecastView> {
        if window.is_spent() || !BurnRate::is_forecastable(window) {
            return None;
        }
        Some(self.projection(BurnRate::reading_for_usage(usage, window, self.now)?))
    }

    fn projection(&self, reading: Reading) -> ForecastView {
        ForecastView {
            text: match reading.time_to_exhaustion {
                Some(seconds) => self
                    .words
                    .fill("Runs out in %@", &[&approximate(self, seconds)]),
                None if reading.exhausts_before_reset => self.words.say("Won't last the window"),
                None => self.words.say("Expected to last the window"),
            },
            warns: reading.exhausts_before_reset,
        }
    }

    /// "5,843 / 6,000", the same way round as the percentage. None where the
    /// provider stated no remainder and the card counts what is left.
    fn amounts(&self, window: &UsageWindow, asked: bool) -> Option<String> {
        let amounts = window.amounts.as_ref().filter(|a| a.limit > 0.)?;
        let figure = if self.choices.remaining {
            amounts.remaining?
        } else {
            amounts.used
        }
        .max(0.);
        match &amounts.currency {
            Some(currency) => Some(format!(
                "{} / {}",
                self.money(figure, currency),
                self.money(amounts.limit, currency)
            )),
            None => asked.then(|| {
                format!(
                    "{} / {}",
                    credits(self, figure),
                    credits(self, amounts.limit)
                )
            }),
        }
    }

    /// How the week splits between the provider's products. Not once that week
    /// is over: the figure beside it would be another week's.
    pub(crate) fn product_share(&self, usage: &ProviderUsage) -> Option<ShareView> {
        let share = usage.product_share.as_ref()?;
        let week = usage
            .windows
            .iter()
            .find(|window| window.kind == Kind::Weekly && window.scope.is_none());
        if week
            .and_then(|week| week.resets_at)
            .is_some_and(|at| at <= self.now)
        {
            return None;
        }
        // Shares that add up to more than all of it are drawn smaller to fit.
        let whole = share
            .rows
            .iter()
            .map(|row| row.percent)
            .sum::<f64>()
            .max(100.);
        Some(ShareView {
            title: self.words.say("Share of this week's usage"),
            rows: share
                .rows
                .iter()
                .map(|row| ShareRow {
                    name: row.name.clone(),
                    percent: match row.percent.round() as i64 {
                        0 => "<1%".into(),
                        percent => format!("{percent}%"),
                    },
                    fraction: row.percent / whole,
                })
                .collect(),
        })
    }

    fn reset_credits(&self, credits: &CodexResetCredits) -> Vec<Balance> {
        let row = |title: &str, text: String| Balance {
            title: self.words.say(title),
            text,
        };
        let title = "Limit reset credits";
        match credits {
            CodexResetCredits::Available { count, next_expiry } => {
                let text = match count {
                    1 => self.words.say("1 available"),
                    count => self.words.fill("%@ available", &[&count.to_string()]),
                };
                let mut rows = vec![row(title, text)];
                if let Some(at) = next_expiry.filter(|_| *count > 0) {
                    // With the year: one can last past New Year.
                    rows.push(row("Next expiry", self.stamp(at, false)));
                }
                rows
            }
            CodexResetCredits::Unreported => vec![row(title, self.words.say("Not available"))],
            CodexResetCredits::CodexMissing => vec![row(title, self.words.say("codex not found"))],
        }
    }

    /// Leaves on the card what was chosen, and adds what is not there yet.
    pub fn dress(
        &self,
        view: &mut AccountView,
        usage: &ProviderUsage,
        parts: &BTreeSet<Part>,
        credits: Option<&CodexResetCredits>,
    ) {
        let has = |part| parts.contains(&part);
        if !has(Plan) {
            view.plan = None;
        }
        // Old figures always say how old they are.
        if !has(Updated) && usage.state == State::Live {
            view.updated = None;
        }
        for (limit, window) in view.limits.iter_mut().zip(&usage.windows) {
            if !has(Value) {
                limit.value = None;
            }
            if has(Forecast) {
                limit.forecast = self.forecast(usage, window);
            }
            limit.amount = self.amounts(window, has(Amounts));
        }
        if has(ProductShare) {
            view.share = self.product_share(usage);
        }
        if has(ResetCredits) {
            view.credits = credits.map_or_else(Vec::new, |known| self.reset_credits(known));
        }
        if !parts
            .iter()
            .any(|part| part.is_recorded() && *part != Value)
        {
            view.history = None;
        }
        if let Some(history) = &mut view.history {
            if !has(Figures) {
                history.figures.clear();
            }
            if !has(Chart) {
                history.days.clear();
                history.slots = 0;
            }
            history.rows.retain(|row| has(row.part));
        }
    }

    /// "3:04" or "3:04:05", the way the clock is written.
    fn clock(&self, at: pulse_model::Instant, seconds: bool) -> String {
        let mut text = self.time(at);
        if let Some(end) = text.rfind(|c: char| c.is_ascii_digit()).filter(|_| seconds) {
            text.insert_str(end + 1, &format!(":{:02}", at.timestamp().rem_euclid(60)));
        }
        text
    }

    pub fn stamp(&self, at: pulse_model::Instant, seconds: bool) -> String {
        let between = if matches!(self.words.language, "en" | "ru") {
            ", "
        } else {
            " "
        };
        format!("{}{between}{}", self.date(at), self.clock(at, seconds))
    }

    pub fn clock_with_seconds(&self, at: pulse_model::Instant) -> String {
        self.clock(at, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{view::Choices, words::Words};

    fn teller(words: &Words) -> Teller<'_> {
        Teller {
            words,
            now: "2026-10-18T06:00:00Z".parse().unwrap(),
            zone: chrono_tz::Asia::Shanghai,
            clock24: true,
            money: Default::default(),
            choices: Choices {
                remaining: false,
                warning: 0.75,
                second_ring: false,
                clock: None,
            },
        }
    }

    #[test]
    fn a_forecast_is_as_rough_as_it_is_sure() {
        let words = Words::new("en");
        let teller = teller(&words);
        for (minutes, said) in [
            (14., "under 15 minutes"),
            (15., "about 15 minutes"),
            (40., "about 45 minutes"),
            (60., "about an hour"),
            (67., "about an hour"),
            (68., "about an hour"),
            (95., "about 1.5 hours"),
            (180., "about 3 hours"),
        ] {
            assert_eq!(approximate(&teller, minutes * 60.), said);
        }
        let told = |exhausts_before_reset, time_to_exhaustion| {
            let view = teller.projection(Reading {
                exhausts_before_reset,
                time_to_exhaustion,
            });
            (view.text, view.warns)
        };
        assert_eq!(
            told(true, Some(2400.)),
            ("Runs out in about 45 minutes".into(), true)
        );
        assert_eq!(told(true, None), ("Won't last the window".into(), true));
        assert_eq!(
            told(false, None),
            ("Expected to last the window".into(), false)
        );
    }

    #[test]
    fn a_card_starts_with_what_it_always_showed() {
        let claude = AccountKey::primary(ProviderId::ClaudeCode);
        let mut settings = Settings::default();
        let usual = shown(&settings, &claude);
        assert_eq!(usual.len(), 8);
        assert!(!usual.contains(&Forecast) && !usual.contains(&UsageCurve));
        // An added account has none of this computer's records.
        let added: AccountKey = "claudeCode#work".parse().unwrap();
        assert_eq!(shown(&settings, &added), BTreeSet::from([Plan, Updated]));
        // A name from a newer version outlives a change here.
        let entry = settings.entry(&claude);
        entry.card_parts = Some(vec!["plan".into(), "fromLater".into()]);
        put(entry, BTreeSet::from([Plan]), Forecast, true);
        assert_eq!(
            entry.card_parts.as_deref().unwrap(),
            ["plan", "forecast", "fromLater"]
        );
        assert_eq!(shown(&settings, &claude), BTreeSet::from([Plan, Forecast]));
    }

    #[test]
    fn amounts_are_the_providers_own() {
        let words = Words::new("en");
        let mut teller = teller(&words);
        let mut window = UsageWindow::new("credits", Kind::Credits, 0.97, 0, None);
        assert_eq!(teller.amounts(&window, true), None);
        window.amounts = Some(pulse_model::Amounts {
            used: 5843.,
            limit: 6000.,
            remaining: None,
            currency: None,
        });
        assert_eq!(
            teller.amounts(&window, true).as_deref(),
            Some("5,843 / 6,000")
        );
        assert_eq!(teller.amounts(&window, false), None);
        // The remainder is not worked out for a provider that gave none.
        teller.choices.remaining = true;
        assert_eq!(teller.amounts(&window, true), None);
    }

    #[test]
    fn a_week_that_is_over_has_no_split() {
        let words = Words::new("en");
        let teller = teller(&words);
        let account = AccountKey::primary(ProviderId::ClaudeCode);
        let mut usage = ProviderUsage::new(account, State::Live, Some(teller.now));
        usage.product_share = crate::demo_insight::product_share(teller.now);
        let mut week = UsageWindow::new("week", Kind::Weekly, 0.5, 604_800, None);
        week.resets_at = Some(teller.now + chrono::TimeDelta::hours(1));
        usage.windows = vec![week];
        let share = teller.product_share(&usage).unwrap();
        assert_eq!(share.rows[0].percent, "71%");
        usage.windows[0].resets_at = Some(teller.now);
        assert!(teller.product_share(&usage).is_none());
    }

    #[test]
    fn a_date_can_carry_its_year_and_seconds() {
        let at = "2027-01-02T07:04:05Z".parse().unwrap();
        for (language, said) in [
            ("en", "Jan 2, 2027, 15:04:05"),
            ("zh-Hans", "2027年1月2日 15:04:05"),
            ("ko", "2027년 1월 2일 15:04:05"),
        ] {
            assert_eq!(teller(&Words::new(language)).stamp(at, true), said);
        }
        let words = Words::new("en");
        let twelve = Teller {
            clock24: false,
            ..teller(&words)
        };
        assert_eq!(twelve.stamp(at, true), "Jan 2, 2027, 3:04:05 PM");
    }
}
