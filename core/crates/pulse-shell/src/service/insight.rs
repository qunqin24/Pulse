//! What an account's page asks for beyond the picture: the curve, the state of
//! the service, the last check and what the card shows. Worked out and sent
//! only while somebody has the page open.
use super::{Core, lock};
use crate::{
    card_parts::{self, Part},
    detail::{self, CopyView, Detail, PartsView},
    options::{Kind, OptionView},
    updates,
    view::{AccountView, Teller},
};
use pulse_engine::{
    connection_diagnostic::ConnectionDiagnostic,
    prompt_cache::PromptCache,
    quota_history::{QuotaCurveSpan, QuotaHistory, Series},
    response_log::Failure,
    service_history::Service,
    service_status::{self, Source},
};
use pulse_model::{AccountKey, Instant, ProviderId, ProviderUsage, UsageSource, UsageWindow};
use pulse_native::{logins, settings::Settings};
use pulse_platform::Storage;
use pulse_providers::{Credential, registry};
use std::sync::{Arc, Mutex};

/// The Mac's name for it, in Pulse's own folder.
const HISTORY_FILE: &str = "quota-history.json";

type Answer = Result<Vec<Service>, Failure>;

/// One look at a status page, and the next after five minutes.
#[derive(Default)]
struct Look {
    source: Option<Source>,
    found: Option<Answer>,
    asked_at: Option<Instant>,
    reading: bool,
}

/// One look at the conversations of the open page, and the next after half a
/// minute.
#[derive(Default)]
struct Caches {
    found: Option<PromptCache>,
    asked_at: Option<Instant>,
    reading: bool,
}

/// Seconds.
const CACHES_LAST: i64 = 30;

pub(super) struct Insight {
    pub history: QuotaHistory,
    /// Whose card was opened last. Only its curve is drawn.
    pub card: Option<AccountKey>,
    watched: Option<AccountKey>,
    /// The user has opened the servers' replies.
    replies: bool,
    look: Look,
    caches: Caches,
    read_caches: Arc<Mutex<Option<(u64, PromptCache)>>>,
    /// Counts the pages looked at, so that a late answer about one is not
    /// taken for another's.
    turn: u64,
    answer: Arc<Mutex<Option<(u64, Answer)>>>,
    asked: Option<String>,
}

impl Insight {
    pub fn load(storage: &dyn Storage) -> Self {
        Self {
            history: QuotaHistory::load(storage, HISTORY_FILE),
            card: None,
            watched: None,
            replies: false,
            look: Look::default(),
            caches: Caches::default(),
            read_caches: Arc::default(),
            turn: 0,
            answer: Arc::default(),
            asked: None,
        }
    }

    pub fn forget(&mut self, account: &AccountKey) {
        self.history.forget(account);
    }

    /// A page was opened, closed, or its replies were.
    pub fn watch(&mut self, account: Option<AccountKey>, replies: bool) {
        if self.watched != account {
            self.look = Look::default();
            self.caches = Caches::default();
            self.turn += 1;
            self.asked = None;
        }
        self.replies = replies && account.is_some();
        self.watched = account;
    }

    pub fn watched(&self) -> Option<&AccountKey> {
        self.watched.as_ref()
    }

    pub fn check_again(&mut self) {
        self.look.asked_at = None;
    }

    pub fn copy(&mut self, what: String) {
        self.asked = self.watched.is_some().then_some(what);
    }
}

/// The limit a curve follows: the chosen one, or the one on the ring.
fn followed<'a>(settings: &Settings, usage: &'a ProviderUsage) -> Option<&'a UsageWindow> {
    let saved = settings.account(&usage.account);
    let chosen = saved.and_then(|saved| saved.curve_window.as_deref());
    usage
        .windows
        .iter()
        .find(|window| Some(window.id.as_str()) == chosen)
        .or_else(|| usage.headline_window(saved.and_then(|saved| saved.pinned_window.as_deref())))
}

fn span_of(settings: &Settings, account: &AccountKey) -> (QuotaCurveSpan, &'static str) {
    detail::span(
        settings
            .account(account)
            .and_then(|saved| saved.curve_span.as_deref()),
    )
}

/// Tells the store which cards ask for more than a reading.
pub(super) fn share_parts(store: &mut pulse_engine::usage_store::UsageStore, settings: &Settings) {
    let codex = AccountKey::primary(ProviderId::Codex);
    let shown = card_parts::shown(settings, &codex).contains(&Part::ResetCredits);
    store.set_card_part(&codex, Part::ResetCredits.raw(), shown);
}

impl Core {
    /// Reads the open page's status when it is time, and takes its answer.
    pub(super) fn look_at_status(&mut self) {
        let settings = self.backend.settings();
        let source = self
            .insight
            .watched
            .as_ref()
            .filter(|account| settings.is_enabled(account))
            .and_then(|account| {
                let site = self.backend.site(account).map(|site| site.id);
                service_status::source(account.provider, site)
            });
        let insight = &mut self.insight;
        // Another site has another page.
        if insight.look.source != source {
            insight.turn += 1;
            insight.caches = Caches::default();
            insight.look = Look {
                source,
                ..Look::default()
            };
        }
        if let Some((turn, answer)) = lock(&insight.answer).take()
            && turn == insight.turn
        {
            insight.look.reading = false;
            // A page that can't be read any more is not left looking healthy.
            insight.look.found = Some(answer);
        }
        let now = self.clock.now();
        let due = insight
            .look
            .asked_at
            .is_none_or(|at| (now - at).num_seconds().abs() >= service_status::CHECK_INTERVAL);
        let Some(source) = insight.look.source.clone() else {
            return;
        };
        if insight.look.reading || !due {
            return;
        }
        insight.look.reading = true;
        insight.look.asked_at = Some(now);
        let read = tokio::spawn(self.backend.clone().status_page(source));
        let (answer, turn, done) = (insight.answer.clone(), insight.turn, self.done.clone());
        tokio::spawn(async move {
            let found = read.await.unwrap_or(Err(Failure::UnusableReply));
            *lock(&answer) = Some((turn, found));
            done.notify_one();
        });
    }

    /// Reads which conversations hold a prompt cache, while the page that lists
    /// them is open.
    pub(super) fn look_at_caches(&mut self) {
        if !self.lists_caches() {
            return;
        }
        let insight = &mut self.insight;
        if let Some((turn, found)) = lock(&insight.read_caches).take()
            && turn == insight.turn
        {
            insight.caches.reading = false;
            insight.caches.found = Some(found);
        }
        let now = self.clock.now();
        let due = insight
            .caches
            .asked_at
            .is_none_or(|at| (now - at).num_seconds().abs() >= CACHES_LAST);
        if insight.caches.reading || !due {
            return;
        }
        insight.caches.reading = true;
        insight.caches.asked_at = Some(now);
        let read = tokio::spawn(self.backend.clone().prompt_cache(ProviderId::ClaudeCode));
        let (answer, turn, done) = (insight.read_caches.clone(), insight.turn, self.done.clone());
        tokio::spawn(async move {
            let found = read.await.unwrap_or_default();
            *lock(&answer) = Some((turn, found));
            done.notify_one();
        });
    }

    /// This computer's records are shown with the first account only.
    fn lists_caches(&self) -> bool {
        self.insight.watched.as_ref().is_some_and(|account| {
            account.provider == ProviderId::ClaudeCode
                && self.keeps_history(account, &self.backend.settings())
        })
    }

    fn series(
        &self,
        usage: &ProviderUsage,
        window: &UsageWindow,
        span: QuotaCurveSpan,
        minutes: i64,
    ) -> Series {
        self.insight.history.series(
            &usage.account,
            window,
            span,
            usage.source_scope.as_ref(),
            usage.requires_scope_match(),
            detail::settled(self.clock.now(), span, minutes),
        )
    }

    /// The parts of a card that the user chose.
    pub(super) fn dress(
        &self,
        view: &mut AccountView,
        usage: &ProviderUsage,
        settings: &Settings,
        teller: &Teller,
    ) {
        let account = &usage.account;
        let parts = card_parts::shown(settings, account);
        let is_codex = account.is_primary() && account.provider == ProviderId::Codex;
        let credits = self.store.codex_reset_credits().filter(|_| is_codex);
        teller.dress(view, usage, &parts, credits);
        if self.insight.card.as_ref() != Some(account) {
            return;
        }
        if let Some(window) = view.lead.and_then(|lead| usage.windows.get(lead)) {
            let series = self.series(usage, window, QuotaCurveSpan::CurrentWindow, 5);
            view.trace = teller.trace(&series);
        }
        if parts.contains(&Part::UsageCurve)
            && let Some(window) = followed(settings, usage)
        {
            let (span, _) = span_of(settings, account);
            let series = self.series(usage, window, span, 5);
            view.curve = Some(teller.card_curve(usage, window, span, &series));
        }
    }

    /// The settings that only change what is drawn. None for another's.
    pub(super) fn set_insight(
        &mut self,
        account: &AccountKey,
        id: &str,
        value: &str,
    ) -> Option<bool> {
        let backend = self.backend.clone();
        if let Some(part) = id.strip_prefix("card.") {
            let part =
                Part::of(part).filter(|part| part.suits_saved(&backend.settings(), account))?;
            let parts = card_parts::shown(&backend.settings(), account);
            let done = backend.change(account, &|entry| {
                card_parts::put(entry, parts.clone(), part, value == "on");
            });
            if done && part == Part::ResetCredits {
                share_parts(&mut self.store, &backend.settings());
                self.store.refresh_codex_reset_credits();
            }
            return Some(done);
        }
        match id {
            "curveWindow" => Some(backend.change(account, &|entry| {
                entry.curve_window = Some(value.to_owned());
            })),
            "curveSpan" => {
                let known = detail::SPANS.iter().any(|(_, raw, _)| *raw == value);
                known.then(|| {
                    backend.change(account, &|entry| {
                        entry.curve_span = Some(value.to_owned());
                    })
                })
            }
            _ => None,
        }
    }

    /// Everything the open page shows of its own. None while none is open.
    pub(super) fn detail(&mut self) -> Option<Detail> {
        let account = self.insight.watched.clone()?;
        let asked = self.insight.asked.take();
        let settings = self.backend.settings();
        let mut detail = Detail {
            detail: account.id(),
            card: None,
            curve: None,
            status: None,
            diagnostics: None,
            metrics: None,
            caches: None,
            credits: None,
            usage: None,
            copy: None,
        };
        if !settings.is_enabled(&account) {
            return Some(detail);
        }
        let teller = self.teller(&settings);
        let usage = self.reading(&account);
        let diagnostic = self.store.diagnostic(&account);
        detail.usage = Some(teller.usage_now(&usage, settings.is_enabled(&account)));
        detail.card = Some(self.parts(&account, &settings));
        detail.metrics = teller.metrics(&usage.metrics);
        detail.caches = self
            .lists_caches()
            .then(|| teller.caches(self.insight.caches.found.as_ref()));
        detail.credits = self.credits_view(&account, &teller);
        if let Some(window) = followed(&settings, &usage) {
            let chosen = span_of(&settings, &account);
            let series = self.series(&usage, window, chosen.0, 1);
            detail.curve = Some(teller.curve(&usage, window, chosen, &series));
        }
        let look = &self.insight.look;
        detail.status = look
            .source
            .as_ref()
            .map(|source| teller.status(source, look.found.as_ref(), look.reading));
        let (browser, said) = self.browser_repair(&account);
        detail.diagnostics = Some(teller.diagnostics(&detail::Checked {
            account: &account,
            shown: &usage,
            diagnostic,
            can_retry: !self.store.is_refreshing(),
            replies: self.insight.replies,
            takes_key: self.takes_key(&account),
            signs_in: logins::signs_in_here(&account),
            repairs: detail::Repairs {
                line: self.line_repair(&account),
                browser,
                said,
            },
        }));
        detail.copy = asked.and_then(|what| {
            let (what, text) = match what.as_str() {
                "report" => (
                    "report",
                    ConnectionDiagnostic::report(
                        &account,
                        settings
                            .account(&account)
                            .map_or(UsageSource::Automatic, |saved| saved.source()),
                        &usage,
                        diagnostic,
                        updates::VERSION,
                        self.clock.now(),
                    ),
                ),
                "replies" if self.insight.replies => {
                    ("replies", detail::replies_text(&diagnostic?.responses))
                }
                _ => return None,
            };
            Some(CopyView { what, text })
        });
        Some(detail)
    }

    fn takes_key(&self, account: &AccountKey) -> bool {
        !logins::signs_in_here(account)
            && registry::lookup(account.provider).is_some_and(|provider| {
                matches!(
                    provider.meta().credential,
                    Credential::ApiKey { .. }
                        | Credential::KeyAndAddress
                        | Credential::SessionCookie { .. }
                )
            })
    }

    fn parts(&self, account: &AccountKey, settings: &Settings) -> PartsView {
        let shown = card_parts::shown(settings, account);
        let rows: Vec<OptionView> = Part::ALL
            .into_iter()
            .filter(|part| part.suits_saved(settings, account))
            .map(|part| OptionView {
                id: format!("card.{}", part.raw()),
                account: Some(account.id()),
                kind: Kind::Switch,
                icon: format!("line-{}", part.icon()),
                name: self.words.say(part.title()),
                note: match part {
                    Part::ResetCredits => {
                        Some(self.words.say("Asks Codex's app server on every refresh."))
                    }
                    part if part.is_recorded() && settings.hides_local_usage => {
                        Some(self.words.say("Needs Token spend on."))
                    }
                    _ => None,
                },
                value: if shown.contains(&part) { "on" } else { "off" }.into(),
                choices: Vec::new(),
                enabled: true,
            })
            .collect();
        PartsView {
            title: self.words.say("Card contents"),
            name: self.words.say("Choose what the card shows"),
            note: self.words.fill(
                "%@ of %@ shown.",
                &[&shown.len().to_string(), &rows.len().to_string()],
            ),
            rows,
        }
    }
}

#[cfg(test)]
#[path = "insight_tests.rs"]
mod tests;
