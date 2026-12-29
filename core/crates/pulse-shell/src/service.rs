//! Keeps the readings current on a thread of its own and tells the window
//! whenever what it shows has changed.
mod accounts;
mod antigravity_folders;
mod balance;
mod browsers;
pub(crate) mod consoles;
mod credits;
mod extensions;
mod insight;
mod integrations;
mod rates;
mod recap;
mod robot;
mod setup;
mod source;
mod spend;
mod split;
mod star;
mod starter;
mod status_line;
mod web_sign_in;
mod year_recap;
pub use web_sign_in::WebSignInView;

use crate::{
    activity::Watcher,
    backend::Backend,
    demo::Demo,
    elsewhere::Elsewhere,
    extensions::Found as Extensions,
    history::{self, History},
    message::Letter,
    notices::{self, NoticeView},
    options::{self, ChoiceView, Kind, Listed, OptionView, Pages},
    owner::{self, Owner},
    placement::Dock,
    ring_colour, shortcuts,
    updates::{self, Updates},
    utilities::{self, Tool, monitor},
    view::{self, Choices, Needs, Picture, RailView, ServiceView, Teller},
    words::Words,
};
use pulse_engine::{
    outage_memory::{Component, OutageMemory},
    service_status::{self, Feed, Source},
    usage_alerts::{AlertSettings, AlertThreshold, UsageAlerts},
    usage_cache::UsageCache,
    usage_store::{
        BoxCredit, BoxFetch, CodexResetCredit, CodexResetCreditsReading, StoreSettings,
        UsageServices, UsageStore,
    },
};
use pulse_host::Host;
use pulse_model::{
    AccountKey, Instant, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    WindowClockDirection,
};
use pulse_native::{
    logins,
    machine::Available,
    settings::{Account, Settings},
};
use pulse_platform::Clock;
use pulse_providers::{BalanceBasis, Billing, Credential, registry};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, PoisonError},
    thread::JoinHandle,
    time::Duration,
};
use tokio::sync::{Notify, mpsc, oneshot};

/// How often "Updated 3 min. ago" is worked out again.
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// Seconds a provider's local records are kept before they are read again, so
/// that moving along the rings does not read everything at each one.
const RECORDS_LAST: i64 = 5 * 60;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    /// A Windows culture name, such as `zh-CN`.
    pub culture: String,
    pub clock24: bool,
    /// The day the reader's week starts on, 0 for Sunday, from the regional
    /// format. Monday where it is not said.
    pub first_weekday: Option<u8>,
    /// Sample data instead of this computer's accounts.
    pub demo: bool,
}

/// Windows counts the days of a week from Sunday.
fn weekday(from_sunday: Option<u8>) -> chrono::Weekday {
    use chrono::Weekday::{Fri, Mon, Sat, Sun, Thu, Tue, Wed};
    from_sunday
        .and_then(|day| {
            [Sun, Mon, Tue, Wed, Thu, Fri, Sat]
                .get(usize::from(day))
                .copied()
        })
        .unwrap_or(Mon)
}

// No Debug: a key passes through here.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    /// A `pulse://` link that was opened.
    Link {
        url: String,
    },
    /// Whether anybody can see the utilities, and the one whose card is open.
    Tools {
        watch: bool,
        #[serde(default)]
        card: Option<String>,
    },
    /// The robots the rail is showing: none while it is hidden, in the edge
    /// or covered. `still` when Windows has animations switched off.
    Robots {
        ids: Vec<String>,
        still: bool,
        /// Without a graphics processor to paint with, they move less often.
        #[serde(default)]
        slow: bool,
        /// Screen pixels a point of the rail, which a fluffy coat is drawn at.
        #[serde(default)]
        scale: Option<f64>,
    },
    /// The window has been opened.
    Looked,
    Refresh,
    /// The provider's own page, in the browser.
    UsagePage {
        id: String,
    },
    /// A ring was clicked: only its account is read.
    RefreshAccount {
        id: String,
    },
    Enable {
        id: String,
        on: bool,
    },
    /// An empty value removes what is saved.
    Key {
        id: String,
        value: String,
    },
    Address {
        id: String,
        value: String,
    },
    Site {
        id: String,
        value: String,
    },
    /// A row of the settings window was changed: one of `options`' own, or one
    /// of an account's.
    Set {
        id: String,
        account: Option<String>,
        value: String,
    },
    /// Another account of a provider, signed in to or typed in.
    AddAccount {
        id: String,
    },
    SignIn {
        id: String,
    },
    /// The page the code is typed on, once more.
    OpenSignInPage,
    CancelSignIn,
    SignOut {
        id: String,
    },
    RemoveAccount {
        id: String,
    },
    /// An account's card has been opened.
    Card {
        id: String,
    },
    /// An account's page has been opened in the settings window, or with no
    /// account, closed. `replies` once the servers' replies are open too.
    Watch {
        id: Option<String>,
        #[serde(default)]
        replies: bool,
    },
    /// The open page's service status is wanted afresh.
    CheckStatus,
    /// "report" or "replies" of the open page, for the clipboard.
    Copy {
        what: String,
    },
    /// The fonts on this computer, which the window looks up as it starts.
    Fonts {
        fonts: Vec<ChoiceView>,
    },
    /// Something on the Token spend page, which is told only between "open" and
    /// "close".
    Spend {
        id: String,
        #[serde(default)]
        value: String,
    },
    /// Something in the recap window, which is told only between "open" and
    /// "close". "open" may name the period, as `2026-11`.
    Recap {
        id: String,
        #[serde(default)]
        value: String,
    },
    /// The request for a star on GitHub: "shown" or "close".
    Star {
        id: String,
    },
    /// The animated year in review: "open", "close", "dismiss" for its place
    /// on the settings pages, "keep" a line to oneself, or "retry".
    YearRecap {
        id: String,
        #[serde(default)]
        value: String,
    },
    /// The first-run window: "open" when it is due, "sample" for its picture,
    /// "finish" with the chosen services separated by commas, or "close".
    Setup {
        id: String,
        #[serde(default)]
        value: String,
    },
    /// The rings were dragged to another place.
    Rail {
        dock: Dock,
        across: f64,
        down: f64,
        screen: Option<String>,
    },
    /// The developer's message: its window was closed, "Don't show again" was
    /// pressed, or one of its links.
    MessageClosed,
    MessageDismissed,
    MessageLink {
        url: String,
    },
    /// What the sign-in window was left holding, to be saved as if pasted.
    WebSignIn {
        id: String,
        turn: u64,
        #[serde(default)]
        cookies: Vec<web_sign_in::Cookie>,
        #[serde(default)]
        values: BTreeMap<String, String>,
    },
    /// Which of the shortcuts Windows did not give to Pulse.
    Shortcuts {
        refused: BTreeSet<String>,
    },
    /// The settings window waits for a key combination, or no longer does.
    Recording {
        on: bool,
    },
    /// Whether Windows refused to keep the rail out of screenshots.
    Capture {
        refused: bool,
    },
    /// Nothing of Pulse is in use, so a downloaded update may restart it. Sent
    /// while the picture says that one waits.
    Idle,
}

/// What was said about each provider's service, as on the Mac.
const OUTAGES_FILE: &str = "status-alerts.json";

/// What the store saw, kept until the loop judges it.
enum Seen {
    /// A fetch as it came back, for the window starter.
    Raw(Box<ProviderUsage>),
    /// As shown, and as it came back.
    Reading(Box<(ProviderUsage, ProviderUsage)>),
    Credits(AccountKey, Option<Vec<CodexResetCredit>>, Instant),
    Forgotten(AccountKey),
}

type Found = BTreeMap<Feed, Vec<Component>>;

type Answered = Arc<Mutex<BTreeSet<String>>>;
type Histories = Arc<Mutex<std::collections::HashMap<ProviderId, History>>>;

/// Reads on the runtime and wakes the loop, since the store does not wait for
/// a read by itself.
struct Reads {
    backend: Arc<dyn Backend>,
    done: Arc<Notify>,
    answered: Answered,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl UsageServices for Reads {
    fn observe(&self, reading: &ProviderUsage, raw: &ProviderUsage) {
        lock(&self.seen).push(Seen::Raw(Box::new(raw.clone())));
        let both = Box::new((reading.clone(), raw.clone()));
        lock(&self.seen).push(Seen::Reading(both));
    }
    fn observe_reset_credits(
        &self,
        credits: Option<&[CodexResetCredit]>,
        account: &AccountKey,
        at: Instant,
    ) {
        let credits = credits.map(<[_]>::to_vec);
        lock(&self.seen).push(Seen::Credits(account.clone(), credits, at));
    }
    fn forget_observations(&self, account: &AccountKey) {
        lock(&self.seen).push(Seen::Forgotten(account.clone()));
    }
    fn codex_reset_credits(&self) -> BoxCredit {
        let read = tokio::spawn(self.backend.clone().reset_credits());
        let (send, receive) = oneshot::channel();
        let done = self.done.clone();
        tokio::spawn(async move {
            let _ = send.send(read.await.unwrap_or_default());
            done.notify_one();
        });
        Box::pin(async move {
            receive
                .await
                .unwrap_or_else(|_| CodexResetCreditsReading::default())
        })
    }
    fn fetch(&self, account: AccountKey, _: Option<String>) -> BoxFetch {
        let (send, receive) = oneshot::channel();
        let reading = self.backend.clone().read(account.clone());
        let task = tokio::spawn(reading);
        let done = self.done.clone();
        tokio::spawn(async move {
            // A read that panicked must not leave its account waiting.
            if let Ok(usage) = task.await {
                let _ = send.send(usage);
            } else {
                drop(send);
            }
            done.notify_one();
        });
        let answered = self.answered.clone();
        Box::pin(async move {
            let usage = receive.await.unwrap_or_else(|_| {
                ProviderUsage::unavailable(account.clone(), Unavailability::UnreadableReply)
            });
            answered
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(account.id());
            usage
        })
    }
}

fn store_settings(settings: &Settings, extensions: Vec<AccountKey>) -> StoreSettings {
    let known: Vec<AccountKey> = settings
        .enabled_accounts()
        .into_iter()
        .filter(|account| account.provider != ProviderId::PulseExtension)
        .collect();
    let (mut first, extra): (Vec<_>, Vec<_>) = known.into_iter().partition(AccountKey::is_primary);
    // Switched on as the others are, but listed apart: the folder says which
    // there are.
    first.extend(
        extensions
            .iter()
            .filter(|account| settings.is_enabled(account))
            .cloned(),
    );
    let mut store = StoreSettings::new(first).with_extensions(extensions);
    store.refresh_interval = settings.fixed_interval().map(|seconds| seconds as f64);
    store.alerts_before_credit_expiry = settings.notifications.before_credit_expiry;
    for account in extra {
        store = store.with_extra_account(account);
    }
    for account in accounts::idle(settings) {
        store = store.with_idle_account(account);
    }
    for saved in &settings.accounts {
        let Some(key) = saved.key() else { continue };
        store = store.with_route(
            &key,
            saved.source(),
            saved.site.as_deref(),
            saved.server_address.as_deref(),
        );
        let basis = BalanceBasis::ALL
            .into_iter()
            .find(|basis| Some(basis.raw()) == saved.balance_basis.as_deref());
        if basis.is_some() || saved.balance_budget.is_some() {
            store = store.with_balance(&key, basis.unwrap_or_default(), saved.balance_budget);
        }
    }
    store
}

/// What the user wants to be told, about one account or about none.
fn wanted(settings: &Settings, account: Option<&AccountKey>) -> AlertSettings {
    let tell = &settings.notifications;
    AlertSettings {
        threshold: AlertThreshold::from_percent(options::threshold(settings)).unwrap_or_default(),
        announces_reset: tell.on_reset,
        announces_failure: tell.on_failure,
        low_balance: account.and_then(|account| settings.account(account)?.low_balance),
        alerts_before_weekly_reset: tell.before_weekly_reset,
        alerts_before_credit_expiry: tell.before_credit_expiry,
        shown_accounts: settings
            .enabled_accounts()
            .iter()
            .map(AccountKey::id)
            .collect(),
    }
}

/// The name the user gave an account, or else its provider's.
fn name_of(settings: &Settings, found: &Extensions, account: &AccountKey) -> String {
    settings
        .account(account)
        .map(|saved| saved.label.trim())
        .filter(|label| !label.is_empty())
        .or_else(|| Some(found.of(account)?.name.as_str()))
        .or_else(|| Some(registry::lookup(account.provider)?.meta().display_name))
        .unwrap_or("Pulse")
        .to_owned()
}

struct Core {
    backend: Arc<dyn Backend>,
    store: UsageStore,
    clock: Arc<dyn Clock>,
    /// Windows' own language, used until another is chosen.
    culture: String,
    words: Words,
    clock24: bool,
    /// What the recap's weeks start on.
    first_weekday: chrono::Weekday,
    credits: credits::Credits,
    /// What the last change to Antigravity's folders came to.
    folder_said: Option<&'static str>,
    answered: Answered,
    detected: BTreeSet<&'static str>,
    save_failed: bool,
    /// The page a link asked for, until it has been told.
    open: Option<String>,
    integrations: crate::options::integrations::Integrations,
    line: status_line::Line,
    histories: Histories,
    done: Arc<Notify>,
    seen: Arc<Mutex<Vec<Seen>>>,
    alerts: UsageAlerts,
    outages: OutageMemory,
    updates: Updates,
    letter: Letter,
    /// The status pages are being read.
    looking: bool,
    looked_at: Option<Instant>,
    found: Arc<Mutex<Option<Found>>>,
    activity: Watcher,
    elsewhere: Elsewhere,
    owner: Owner,
    /// To be posted with the next picture.
    notices: Vec<NoticeView>,
    fonts: Vec<ChoiceView>,
    refused: BTreeSet<String>,
    recording: bool,
    desk: accounts::Desk,
    shelf: browsers::Shelf,
    /// What came of the last sign-in window.
    signed: Option<web_sign_in::Answer>,
    insight: insight::Insight,
    rates: rates::Rates,
    spend: spend::Spend,
    starter: starter::Starting,
    recap: recap::Desk,
    year: year_recap::Show,
    setup: setup::Setup,
    star: star::Star,
    available: Available,
    /// Reads the utilities' figures, and what it was last told to read.
    utilities: Option<monitor::Reader>,
    reading: monitor::Config,
    robots: robot::Robots,
    /// The window shows something that was refused, so it is told again.
    tell_again: bool,
}

impl Core {
    fn new(backend: Arc<dyn Backend>, options: &Options, done: Arc<Notify>) -> Self {
        let answered = Answered::default();
        let clock = backend.clock();
        let available = backend.utilities_available();
        let settings = backend.settings();
        let seen = Arc::<Mutex<Vec<Seen>>>::default();
        // Before anything of this launch is written.
        let letter = Letter::due(backend.message_due());
        let updater = backend.clone().updater();
        let storage = backend.storage();
        let started = clock.now();
        let elsewhere = Elsewhere::load(storage.as_ref(), started);
        let updates = Updates::load(storage.as_ref(), started, updates::VERSION).over(updater);
        let owner = Owner::load(&mut UsageCache::new(storage.clone()), started);
        backend.scan_extensions();
        let mut store = UsageStore::new(
            store_settings(&settings, backend.extensions().accounts()),
            Arc::new(Reads {
                backend: backend.clone(),
                done: done.clone(),
                answered: answered.clone(),
                seen: seen.clone(),
            }),
            UsageCache::new(storage.clone()),
            clock.clone(),
        );
        for saved in &settings.accounts {
            if let Some(key) = saved.key() {
                store.set_pinned_window(&key, saved.pinned_window.as_deref());
            }
        }
        let mut core = Self {
            folder_said: None,
            credits: Default::default(),
            backend,
            store,
            clock,
            words: Words::new(options::language(&settings).unwrap_or(&options.culture)),
            culture: options.culture.clone(),
            clock24: options.clock24,
            first_weekday: weekday(options.first_weekday),
            answered,
            detected: BTreeSet::new(),
            save_failed: false,
            open: None,
            integrations: Default::default(),
            line: Default::default(),
            histories: Histories::default(),
            done,
            seen,
            alerts: UsageAlerts::load(storage.as_ref()),
            outages: storage
                .load(OUTAGES_FILE)
                .and_then(|bytes| OutageMemory::from_bytes(&bytes))
                .unwrap_or_default(),
            updates,
            letter,
            looking: false,
            looked_at: None,
            found: Arc::default(),
            activity: Watcher::default(),
            elsewhere,
            owner,
            notices: Vec::new(),
            fonts: Vec::new(),
            refused: BTreeSet::new(),
            recording: false,
            desk: accounts::Desk::default(),
            shelf: browsers::Shelf::default(),
            signed: None,
            insight: insight::Insight::load(storage.as_ref()),
            rates: rates::Rates::load(storage.as_ref()),
            spend: spend::Spend::new(started, &settings),
            starter: starter::Starting::new(storage.as_ref()),
            recap: recap::Desk::default(),
            year: year_recap::Show::default(),
            setup: setup::Setup::default(),
            star: star::Star::default(),
            available,
            utilities: None,
            reading: monitor::Config::default(),
            robots: robot::Robots::new(Arc::new(|_| {})),
            tell_again: false,
        };
        insight::share_parts(&mut core.store, &settings);
        core.look_for_extensions();
        if let Some(line) = core.backend.status_line() {
            line.mend();
        }
        core.detect();
        core.begin_setup(options.demo);
        core
    }

    fn detect(&mut self) {
        self.detected = ProviderId::ALL
            .iter()
            .filter(|provider| self.backend.is_detected(**provider))
            .map(|provider| provider.raw())
            .collect();
        self.look_at_the_line();
    }

    fn forget_answer(&self, account: &AccountKey) {
        if account.provider == ProviderId::Qoder {
            self.credits.forget();
        }
        self.answered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&account.id());
    }

    /// Reads what this computer recorded, for an account whose card is open.
    fn read_history(&self, account: &AccountKey) {
        if !self.keeps_history(account, &self.backend.settings()) {
            return;
        }
        let provider = account.provider;
        let now = self.clock.now();
        let due = {
            let mut histories = lock(&self.histories);
            let held = histories.entry(provider).or_default();
            let fresh = held
                .read_at
                .is_some_and(|at| (now - at).num_seconds() < RECORDS_LAST);
            held.account_wide =
                crate::card_parts::has_account_history(&self.backend.settings(), account);
            let due = !fresh && !held.reading;
            held.reading |= due;
            due
        };
        // One new message moves the countdown, so it is read at each opening.
        let (backend, histories, done) = (
            self.backend.clone(),
            self.histories.clone(),
            self.done.clone(),
        );
        tokio::spawn(async move {
            let cache = backend.prompt_cache(provider).await;
            lock(&histories).entry(provider).or_default().cache = cache;
            done.notify_one();
        });
        if !due {
            return;
        }
        let read = tokio::spawn(self.backend.clone().ledger(provider));
        let (histories, done, clock) = (
            self.histories.clone(),
            self.done.clone(),
            self.clock.clone(),
        );
        tokio::spawn(async move {
            // A read that broke must not leave the card waiting.
            let ledger = read.await.ok().flatten();
            {
                let mut histories = lock(&histories);
                let held = histories.entry(provider).or_default();
                held.reading = false;
                held.read_at = Some(clock.now());
                held.failed = ledger.is_none();
                if let Some(ledger) = ledger {
                    held.ledger = Some(Arc::new(ledger));
                }
            }
            done.notify_one();
        });
    }

    /// This computer's records belong to nobody in particular, so they are
    /// shown with the first account only.
    fn keeps_history(&self, account: &AccountKey, settings: &Settings) -> bool {
        account.is_primary()
            && !settings.hides_local_usage
            && settings.is_enabled(account)
            && (history::is_kept(account.provider)
                || crate::card_parts::has_account_history(settings, account))
    }

    fn teller(&self, settings: &Settings) -> Teller<'_> {
        Teller {
            words: &self.words,
            now: self.clock.now(),
            zone: self.clock.zone(),
            clock24: self.clock24,
            choices: Choices {
                remaining: settings.look.shows_remaining,
                warning: options::warning(settings),
                second_ring: settings.look.second_ring,
                clock: settings
                    .look
                    .window_clock
                    .then_some(if settings.look.clock_remaining {
                        WindowClockDirection::Remaining
                    } else {
                        WindowClockDirection::Elapsed
                    }),
            },
            money: self.rates.money(settings),
        }
    }

    fn watch_activity(&mut self) {
        let settings = self.backend.settings();
        let fixed = settings.fixed_interval().is_some();
        let marks = !settings.rail.hidden && !settings.look.still_rings;
        self.activity
            .turn(&self.backend, &mut self.store, fixed, marks, &self.done);
    }

    /// An account's readings are of somebody else from here on, or are gone.
    fn forget_what_was_seen(&mut self, account: &AccountKey) {
        let storage = self.backend.storage();
        self.alerts.forget(account, storage.as_ref());
        self.elsewhere.forget(account, storage.as_ref());
        self.insight.forget(account);
        self.robots.forget(account);
    }

    /// Judges what has been seen since the last time. Asked at every turn of
    /// the loop, so a mark before a deadline waits for no refresh.
    fn judge(&mut self) {
        let settings = self.backend.settings();
        let storage = self.backend.storage();
        let now = self.clock.now();
        let mut said = Vec::new();
        let seen = std::mem::take(&mut *lock(&self.seen));
        for seen in seen {
            match seen {
                Seen::Forgotten(account) => {
                    self.starter.primer.forget(&account);
                    self.forget_what_was_seen(&account);
                }
                Seen::Raw(raw) => self.starter.primer.heard(&raw, now),
                Seen::Credits(account, credits, at) => self.alerts.observe_reset_credits(
                    credits.as_deref(),
                    &account,
                    at,
                    &wanted(&settings, None),
                ),
                Seen::Reading(both) => {
                    let (reading, raw) = *both;
                    let may_read = !settings.hides_local_usage;
                    if self.owner.changed(&reading) {
                        self.forget_what_was_seen(&reading.account);
                    }
                    if !owner::is_another(&reading) {
                        self.elsewhere
                            .observe(&self.backend, &reading, may_read, now, &self.done);
                    }
                    let account = &reading.account;
                    self.insight.history.observe(&reading, account, now);
                    self.robots.observe(&reading, now);
                    let route = settings
                        .account(account)
                        .map_or(UsageSource::Automatic, |saved| saved.source());
                    said.extend(self.alerts.observe(
                        storage.as_ref(),
                        &reading,
                        &raw,
                        account,
                        route,
                        &wanted(&settings, Some(account)),
                        now,
                    ));
                }
            }
        }
        self.elsewhere.settle(storage.as_ref(), now);
        self.insight.history.flush(storage.as_ref());
        self.announce_recap(&settings);
        let due = self
            .alerts
            .consider_reminders(storage.as_ref(), &wanted(&settings, None), now);
        let teller = self.teller(&settings);
        let found = self.backend.extensions();
        let mut notices: Vec<NoticeView> = said
            .iter()
            .map(|alert| teller.alert(alert, &name_of(&settings, &found, &alert.account)))
            .collect();
        notices.extend(teller.reminders(&due, |account| name_of(&settings, &found, account)));
        self.notices.append(&mut notices);
        self.watch_services(&settings, now);
        let plan = updates::Plan {
            checks: !settings.skips_update_checks,
            installs: settings.installs_updates,
            every: updates::hours(settings.update_hours),
        };
        let backend = self.backend.clone();
        let ask = |current| backend.clone().latest_release(current);
        if let Some(version) = self
            .updates
            .turn(storage.as_ref(), &ask, &self.done, now, plan)
        {
            self.notices.push(notices::update(&self.words, &version));
        }
        let (backend, language) = (self.backend.clone(), self.words.language);
        let read = |version| backend.developer_message(version, language);
        self.letter.turn(read, &self.done);
    }

    /// Compares the status pages of the providers in use with what was said
    /// about them, and reads them again when it is time.
    fn watch_services(&mut self, settings: &Settings, now: Instant) {
        let before = self.outages.clone();
        let mut sources: Vec<Source> = Vec::new();
        if settings.notifications.on_outage {
            for account in settings.enabled_accounts() {
                let provider = account.provider;
                if sources.iter().any(|known| known.page.provider == provider) {
                    continue;
                }
                let site = self.backend.site(&account).map(|site| site.id);
                sources.extend(service_status::source(provider, site));
            }
        }
        let watched: Vec<ProviderId> = sources.iter().map(|known| known.page.provider).collect();
        self.outages.keep_only(&watched);
        if let Some(found) = lock(&self.found).take() {
            self.looking = false;
            for source in &sources {
                let Some(components) = found.get(&source.feed) else {
                    continue;
                };
                let about: Vec<Component> = components
                    .iter()
                    .filter(|component| source.page.notifies_about(component))
                    .cloned()
                    .collect();
                let provider = source.page.provider;
                let change = self.outages.changes(&about, provider);
                if !change.is_empty() {
                    let name = registry::lookup(provider)
                        .map_or("Pulse", |provider| provider.meta().display_name);
                    let notice = self.teller(settings).outage(name, source.company, &change);
                    self.notices.push(notice);
                }
            }
        }
        if self.outages != before {
            if let Some(bytes) = self.outages.to_bytes() {
                self.backend.storage().save(OUTAGES_FILE, Some(bytes));
            }
        }
        let due = self
            .looked_at
            .is_none_or(|at| (now - at).num_seconds().abs() >= service_status::CHECK_INTERVAL);
        if sources.is_empty() || self.looking || !due {
            return;
        }
        self.looking = true;
        self.looked_at = Some(now);
        let feeds: BTreeSet<Feed> = sources.iter().map(|source| source.feed).collect();
        let reads: Vec<_> = feeds
            .into_iter()
            .map(|feed| (feed, tokio::spawn(self.backend.clone().service(feed))))
            .collect();
        let (found, done) = (self.found.clone(), self.done.clone());
        tokio::spawn(async move {
            let mut pages = Found::new();
            for (feed, read) in reads {
                // A page that can't be read changes nothing.
                if let Ok(Some(components)) = read.await {
                    pages.insert(feed, components);
                }
            }
            *lock(&found) = Some(pages);
            done.notify_one();
        });
    }

    /// Judges the readings in hand by what has just been switched on: a limit
    /// already past the line is told about now, not after the next refresh.
    fn reconsider(&mut self) {
        let now = self.clock.now();
        let mut stale = false;
        for account in self.store.settings().shown_accounts() {
            let usage = self.store.usage(&account);
            let current = usage
                .observed_at
                .filter(|at| usage.state == State::Live && (now - *at).num_hours() < 24)
                .and_then(|_| usage.current(now));
            stale |= current.is_none_or(|current| current.windows.len() != usage.windows.len());
            if usage.state == State::Live {
                lock(&self.seen).push(Seen::Reading(Box::new((usage.clone(), usage))));
            }
        }
        if stale {
            self.store.refresh(false);
        }
    }

    /// One of Pulse's own settings.
    fn set(&mut self, id: &str, value: &str) {
        if self.set_integration(id, value) {
            return;
        }
        if id == "resetOrder" {
            self.save_failed = !self.backend.choose(&|settings| {
                settings
                    .accounts
                    .sort_by_key(|saved| usual_place(saved.key()));
            });
            return;
        }
        if id == "version" {
            if value != "check" {
                let now = self.clock.now();
                return self.updates.act(value, &self.done, now);
            }
            let (backend, now) = (self.backend.clone(), self.clock.now());
            let ask = |current| backend.clone().latest_release(current);
            self.updates
                .check_now(backend.storage().as_ref(), &ask, &self.done, now);
            return;
        }
        if id == "tellTest" {
            self.notices.push(notices::test(&self.words));
            return;
        }
        if id == "font" {
            // Only one that is here, since the name comes from outside.
            let font = self.fonts.iter().find(|font| font.id == value);
            if font.is_some() || value == "system" {
                self.save_failed = !self.backend.choose(&|settings| {
                    settings.look.font = font.map(|font| font.id.clone());
                });
            }
            return;
        }
        // Tried first, so that nonsense is not written to the file.
        if !options::put(&mut self.backend.settings(), id, value) {
            self.tell_again = true;
            return;
        }
        self.save_failed = !self.backend.choose(&|settings| {
            options::put(settings, id, value);
        });
        if self.save_failed {
            return;
        }
        let settings = self.backend.settings();
        match id {
            "interval" => self
                .store
                .set_refresh_interval(settings.fixed_interval().map(|seconds| seconds as f64)),
            "language" => {
                self.words = Words::new(options::language(&settings).unwrap_or(&self.culture));
            }
            "threshold" | "tellReset" | "tellFailure" => self.reconsider(),
            "tellCredits" => {
                self.store.settings_mut().alerts_before_credit_expiry =
                    settings.notifications.before_credit_expiry;
                self.store.refresh_codex_reset_credits();
            }
            // An outage already under way is told about now.
            "tellOutage" => self.looked_at = None,
            "localUsage" if settings.hides_local_usage => lock(&self.histories).clear(),
            "proxyMode" | "proxyKind" | "proxyHost" | "proxyPort" => {
                self.backend.reconnect();
                let proxy = &settings.proxy.choice;
                // Half a custom proxy connects to nothing, so there is nothing to read yet.
                if *proxy == proxy.recovered() {
                    self.store.refresh(false);
                }
            }
            _ => {}
        }
    }

    /// One of an account's settings that the reading does not depend on.
    fn set_account(&mut self, account: &AccountKey, id: &str, value: &str) {
        if self.set_starter(account, id, value) {
            return;
        }
        if let Some(done) = self.set_insight(account, id, value) {
            self.save_failed = !done;
            return;
        }
        if let Some(done) = self.set_rings(account, id, value) {
            self.save_failed = !done;
            return;
        }
        let backend = self.backend.clone();
        let done = match id {
            "name" => backend.change(account, &|entry| entry.label = value.trim().to_owned()),
            "ring" => {
                let pin = Some(value).filter(|pin| !pin.is_empty());
                let done = backend.change(account, &|entry| {
                    entry.pinned_window = pin.map(str::to_owned)
                });
                if done {
                    self.store.set_pinned_window(account, pin);
                }
                done
            }
            "ringColour" | "colour" => {
                if !ring_colour::put(&mut Account::default(), id, value) {
                    return;
                }
                backend.change(account, &|entry| {
                    ring_colour::put(entry, id, value);
                })
            }
            "robot" | "robotColour" | "robotInk" | "robotFigure" | "robotMaterial" => {
                if !robot::put(&mut Account::default(), account.provider, id, value) {
                    return;
                }
                backend.change(account, &|entry| {
                    robot::put(entry, account.provider, id, value);
                })
            }
            "lowBalance" => {
                let figure = options::money(value);
                let done = backend.change(account, &|entry| entry.low_balance = figure);
                if done {
                    self.reconsider();
                }
                done
            }
            balance::BASIS => self.choose_basis(account, value),
            balance::BUDGET => self.choose_budget(account, value),
            status_line::ROW => return self.set_line(account, value),
            "move" => backend.choose(&|settings| {
                options::move_account(settings, &account.id(), value == "up");
            }),
            "browser" => self.choose_browser(account, value),
            source::ROW => self.choose_source(account, value),
            "readBrowser" => return self.read_browser(account),
            credits::REFRESH => return self.credits.forget(),
            consoles::REMOVE => self.keep_console(account, None),
            id if id == antigravity_folders::ADD || id.starts_with(antigravity_folders::REMOVE) => {
                return self.change_folders(id, value);
            }
            _ => return,
        };
        self.save_failed = !done;
    }

    fn obey(&mut self, command: Command) {
        self.shelf.overtaken_by(&command);
        let Some(command) = self.obey_about_extensions(command) else {
            return;
        };
        let Some(command) = self.obey_about_spend(command) else {
            return;
        };
        let Some(command) = self.obey_about_recap(command) else {
            return;
        };
        let Some(command) = self.obey_about_the_star(command) else {
            return;
        };
        let Some(command) = self.obey_about_the_year(command) else {
            return;
        };
        let Some(command) = self.obey_about_setup(command) else {
            return;
        };
        let Some(command) = self.obey_about_accounts(command) else {
            return;
        };
        let Some(command) = self.obey_about_web(command) else {
            return;
        };
        let command = match command {
            Command::Set {
                id,
                account: Some(account),
                value,
            } => match id.as_str() {
                "enabled" => Command::Enable {
                    id: account,
                    on: value == "on",
                },
                "site" => Command::Site { id: account, value },
                _ => {
                    if let Ok(account) = account.parse::<AccountKey>() {
                        self.set_account(&account, &id, &value);
                    }
                    return;
                }
            },
            Command::Set { id, value, .. } => return self.set(&id, &value),
            Command::Robots {
                ids,
                still,
                slow,
                scale,
            } => {
                let scale = scale.filter(|scale| *scale > 0.0).unwrap_or(1.0);
                return self.robots.view(pulse_robot::OnView {
                    ids,
                    still,
                    slow,
                    scale,
                });
            }
            // A message on its way would be cut off.
            Command::Idle => {
                if !self.starter.primer.sending() {
                    let now = self.clock.now();
                    let storage = self.backend.storage();
                    self.updates
                        .install_when_idle(storage.as_ref(), &self.done, now);
                }
                return;
            }
            Command::Link { url } => return self.follow(&url),
            Command::Tools { watch, card } => {
                if let Some(reader) = &self.utilities {
                    reader.watch(watch, card.as_deref().and_then(Tool::read));
                }
                return;
            }
            other => other,
        };
        let (id, saved) = match &command {
            Command::Looked => {
                self.detect();
                self.look_for_extensions();
                self.store.note_looked();
                // The overview adds them up.
                for account in self.backend.settings().enabled_accounts() {
                    self.read_history(&account);
                }
                return;
            }
            Command::Refresh => {
                self.store.refresh(false);
                return;
            }
            Command::UsagePage { id } => {
                let account = id.parse::<AccountKey>().ok();
                if let Some(page) =
                    account.and_then(|account| crate::usage_pages::of(account.provider))
                {
                    let backend = self.backend.clone();
                    tokio::task::spawn_blocking(move || backend.open_page(page));
                }
                return;
            }
            Command::RefreshAccount { id } => {
                if let Ok(account) = id.parse::<AccountKey>() {
                    self.store.refresh_account(&account);
                }
                return;
            }
            Command::Card { id } => {
                if let Ok(account) = id.parse::<AccountKey>() {
                    self.read_history(&account);
                    self.insight.card = Some(account);
                }
                return;
            }
            Command::Watch { id, replies } => {
                let account = id.as_ref().and_then(|id| id.parse().ok());
                self.insight.watch(account, *replies);
                return;
            }
            Command::CheckStatus => return self.insight.check_again(),
            Command::Copy { what } => return self.insight.copy(what.clone()),
            Command::Fonts { fonts } => {
                self.fonts.clone_from(fonts);
                return;
            }
            Command::Rail {
                dock,
                across,
                down,
                screen,
            } => {
                let share = |ratio: f64| ratio.is_finite().then(|| ratio.clamp(0., 1.));
                self.save_failed = !self.backend.choose(&|settings| {
                    settings.rail.dock = Some(dock.id().into());
                    settings.rail.across = share(*across);
                    settings.rail.down = share(*down);
                    settings.rail.screen.clone_from(screen);
                });
                return;
            }
            Command::Shortcuts { refused } => {
                self.refused.retain(|id| id == options::HIDE_FROM_CAPTURE);
                self.refused.extend(refused.iter().cloned());
                return;
            }
            Command::Capture { refused } => {
                if *refused {
                    self.refused.insert(options::HIDE_FROM_CAPTURE.into());
                } else {
                    self.refused.remove(options::HIDE_FROM_CAPTURE);
                }
                return;
            }
            Command::MessageClosed => return self.letter.close(),
            Command::MessageDismissed => {
                return self.letter.dismiss(self.backend.storage().as_ref());
            }
            Command::MessageLink { url } => {
                if self.letter.links_to(url) {
                    let (backend, url) = (self.backend.clone(), url.clone());
                    tokio::task::spawn_blocking(move || backend.open_page(&url));
                }
                return;
            }
            Command::Recording { on } => {
                self.recording = *on;
                return;
            }
            Command::Set { .. }
            | Command::AddAccount { .. }
            | Command::SignIn { .. }
            | Command::OpenSignInPage
            | Command::CancelSignIn
            | Command::SignOut { .. }
            | Command::RemoveAccount { .. }
            | Command::Spend { .. }
            | Command::Recap { .. }
            | Command::YearRecap { .. }
            | Command::Setup { .. }
            | Command::Star { .. }
            | Command::WebSignIn { .. }
            | Command::Robots { .. }
            | Command::Tools { .. }
            | Command::Link { .. }
            | Command::Idle => return,
            Command::Enable { id, .. }
            | Command::Key { id, .. }
            | Command::Address { id, .. }
            | Command::Site { id, .. } => (id, &command),
        };
        let Ok(account) = id.parse::<AccountKey>() else {
            return;
        };
        let backend = self.backend.clone();
        let done = match saved {
            Command::Enable { on, .. } => {
                let done = backend.change(&account, &|entry| entry.enabled = *on);
                if done {
                    self.forget_answer(&account);
                    self.store.set_enabled(*on, &account);
                }
                done
            }
            Command::Key { value, .. } => {
                let key = Some(value.trim()).filter(|key| !key.is_empty());
                let done = backend.set_key(&account, key);
                if done && self.store.settings().is_enabled(&account) {
                    self.forget_answer(&account);
                    self.store.reset_reading(&account);
                }
                done
            }
            Command::Address { value, .. } => {
                let address = value.trim();
                let done = backend.change(&account, &|entry| {
                    entry.server_address = (!address.is_empty()).then(|| address.to_owned());
                });
                if done {
                    self.forget_answer(&account);
                    self.store.set_server_address(address, &account);
                }
                done
            }
            Command::Site { value, .. } => {
                let known = registry::lookup(account.provider)
                    .is_some_and(|p| p.meta().sites.iter().any(|site| site.id == value));
                if !known {
                    return;
                }
                let done = backend.change(&account, &|entry| entry.site = Some(value.clone()));
                if done {
                    self.forget_answer(&account);
                    self.store.set_site(value, &account);
                }
                done
            }
            _ => true,
        };
        self.save_failed = !done;
    }

    /// The reading, or "Loading" until the first answer: before that the store
    /// can only guess that a key is missing.
    fn reading(&self, account: &AccountKey) -> ProviderUsage {
        let usage = self.store.usage(account);
        let waiting = !self
            .answered
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&account.id());
        if waiting && matches!(usage.state, State::Unavailable { .. }) {
            return ProviderUsage::unavailable(account.clone(), Unavailability::Loading);
        }
        usage
    }

    /// Tells the reader what to read, when that has changed.
    fn turn_utilities(&mut self, tools: &[Tool]) {
        let config = monitor::Config {
            tools: tools.to_vec(),
            seconds: utilities::interval(&self.backend.settings()),
            language: self.words.language,
        };
        if config != self.reading {
            if let Some(reader) = &self.utilities {
                reader.configure(config.clone());
            }
            self.reading = config;
        }
    }

    fn picture(&self) -> Picture {
        let settings = self.backend.settings();
        let tools = utilities::shown(&settings, self.available);
        let teller = self.teller(&settings);
        let shown: Vec<AccountKey> = settings
            .enabled_accounts()
            .into_iter()
            .filter(|account| self.store.settings().is_enabled(account))
            .collect();
        let readings: Vec<(ProviderUsage, Option<String>)> = shown
            .iter()
            .map(|account| {
                let saved = settings.account(account);
                (
                    self.reading(account),
                    saved.and_then(|saved| saved.pinned_window.clone()),
                )
            })
            .collect();
        let mut histories = lock(&self.histories).clone();
        for (usage, _) in readings.iter().filter(|(u, _)| u.account.is_primary()) {
            if let Some(history) = histories.get_mut(&usage.provider()) {
                history.elsewhere = self.elsewhere.marked(usage);
            }
        }
        let unread = History::default();
        let found = self.backend.extensions();
        let draw = |usage: &ProviderUsage, pin: &Option<String>, group: Option<&str>| {
            let icon = match registry::lookup(usage.provider()) {
                Some(provider) => provider.meta().icon_resource.to_owned(),
                None => found.icon(&found.of(&usage.account)?.id),
            };
            let mut name = name_of(&settings, &found, &usage.account);
            if let Some(group) = group {
                name = format!("{name} · {group}");
            }
            let history = self
                .keeps_history(&usage.account, &settings)
                .then(|| histories.get(&usage.provider()).unwrap_or(&unread));
            let mut account = teller.account(usage, name, &icon, pin.as_deref(), history);
            if group.is_some() {
                account.owner = Some(account.id.clone());
                account.id = format!("{}@{}", account.id, group.unwrap_or_default());
            }
            account.refreshing = self.store.is_refreshing_account(&usage.account);
            self.dress(&mut account, usage, &settings, &teller);
            ring_colour::dress(&mut account, settings.account(&usage.account));
            account.working = self.activity.is_working(usage.provider());
            account.robot = settings
                .account(&usage.account)
                .is_some_and(|entry| entry.robot);
            Some(account)
        };
        let accounts: Vec<_> = readings
            .iter()
            .filter_map(|(usage, pin)| draw(usage, pin, None))
            .collect();
        let rings = split::any(&settings, &readings).then(|| {
            readings
                .iter()
                .flat_map(|(usage, pin)| {
                    let groups = split::rings(usage, settings.account(&usage.account));
                    if groups.is_empty() {
                        return draw(usage, pin, None).into_iter().collect::<Vec<_>>();
                    }
                    groups
                        .iter()
                        .filter_map(|group| draw(&split::only(usage, group), pin, Some(group)))
                        .collect()
                })
                .collect::<Vec<_>>()
        });
        let kept: Vec<&History> = readings
            .iter()
            .filter(|(usage, _)| self.keeps_history(&usage.account, &settings))
            .map(|(usage, _)| histories.get(&usage.provider()).unwrap_or(&unread))
            .collect();
        let today = teller.today(&kept);
        let tooltip = view::fullest(&readings)
            .and_then(|id| accounts.iter().find(|account| account.id == id))
            .map_or_else(
                || "Pulse".to_owned(),
                |account| format!("Pulse · {} {}", account.name, account.figure),
            );
        let notice = if self.save_failed {
            Some("Couldn't save the change. Check that Pulse's data folder can be written to.")
        } else {
            self.backend.notice()
        };
        Picture {
            language: self.words.language,
            font: settings.look.font.clone(),
            labels: labels(&self.words),
            notice: notice.map(|text| self.words.say(text)),
            notices: Vec::new(),
            open: None,
            refreshing: self.store.is_refreshing(),
            rail: RailView {
                alert: ring_colour::alert(rings.as_ref().unwrap_or(&accounts))
                    .filter(|_| settings.rail.collapses && !settings.look.plain_sliver),
                tools: tools.len(),
                ..rail(&settings)
            },
            tools,
            shortcuts: (!self.recording).then(|| shortcuts::wanted(&settings)),
            pages: {
                let mut pages = self.pages(&settings, &accounts, &teller).all();
                pages.push(self.extension_page(&settings, &found));
                pages
            },
            tooltip,
            message: self.letter.view(&self.words),
            today,
            year: self.year_offer(&settings),
            star: self.star.view(&self.words),
            install_waits: self.updates.view().waits,
            accounts,
            rings,
            services: self.services(&settings, &teller, &readings),
        }
    }

    fn pages<'a>(
        &'a self,
        settings: &'a Settings,
        accounts: &[view::AccountView],
        teller: &Teller,
    ) -> Pages<'a> {
        let order: Vec<_> = settings
            .enabled_accounts()
            .into_iter()
            .map(|account| usual_place(Some(account)))
            .collect();
        Pages {
            words: &self.words,
            settings,
            minutes: (self.store.current_interval() / 60.).round() as i64,
            accounts: accounts
                .iter()
                .map(|account| Listed {
                    id: account.id.clone(),
                    name: account.name.clone(),
                    icon: account.icon.clone(),
                })
                .collect(),
            reordered: !order.is_sorted(),
            version: updates::VERSION,
            update: self.updates.view(),
            fonts: &self.fonts,
            refused: &self.refused,
            day_rates: self.rates.of_the_day(teller),
            integrations: &self.integrations,
            available: self.available,
        }
    }

    /// Those in use first, in the order of the rings.
    fn services(
        &self,
        settings: &Settings,
        teller: &Teller,
        readings: &[(ProviderUsage, Option<String>)],
    ) -> Vec<ServiceView> {
        let mut services: Vec<ServiceView> = registry::ALL
            .iter()
            .flat_map(|provider| {
                let meta = provider.meta();
                accounts::of(settings, meta.id)
                    .into_iter()
                    .filter_map(move |account| {
                        self.service(meta, &account, settings, teller, readings)
                    })
            })
            .collect();
        let found = self.backend.extensions();
        services.extend(self.extension_services(settings, &found, teller, readings));
        // Stable, so the rest keep the usual order.
        services.sort_by_key(|service| {
            settings
                .accounts
                .iter()
                .position(|saved| service.enabled && saved.id == service.id)
                .unwrap_or(usize::MAX)
        });
        services
    }

    /// An account's settings, as rows above its connection.
    fn account_rows(
        &self,
        meta: &'static pulse_providers::ProviderMeta,
        account: &AccountKey,
        settings: &Settings,
        teller: &Teller,
        readings: &[(ProviderUsage, Option<String>)],
    ) -> Vec<OptionView> {
        let entry = settings.account(account);
        let enabled = entry.is_some_and(|entry| entry.enabled);
        let row = |id: &str, kind, icon: &str, name: &str, value: String| OptionView {
            id: id.into(),
            account: Some(account.id()),
            kind,
            icon: format!("line-{icon}"),
            name: self.words.say(name),
            note: None,
            value,
            choices: Vec::new(),
            enabled: true,
        };
        let on = if enabled { "on" } else { "off" };
        let mut rows = vec![OptionView {
            note: (account.is_primary() && self.detected.contains(meta.id.raw()))
                .then(|| self.words.say("Detected on this PC")),
            ..row("enabled", Kind::Switch, "eye", "Show in panel", on.into())
        }];
        if !enabled {
            return rows;
        }
        let label = entry
            .map(|entry| entry.label.trim())
            .filter(|label| !label.is_empty())
            .unwrap_or(meta.display_name);
        rows.push(row("name", Kind::Text, "tag", "Name", label.into()));
        let reading = readings.iter().find(|(usage, _)| usage.account == *account);
        rows.extend(self.pin_row(account, teller, readings));
        rows.extend(split::rows(
            &self.words,
            account,
            entry,
            reading.map(|(usage, _)| usage),
        ));
        rows.extend(ring_colour::rows(&self.words, &account.id(), entry));
        rows.extend(robot::rows(&self.words, account, entry));
        // Xiaomi's is money only for an account without a plan.
        let holds_money = meta.reports_spendable_balance
            || (meta.id == ProviderId::XiaomiMiMo
                && reading.is_some_and(|(usage, _)| usage.credit_remaining.is_some()));
        if holds_money {
            rows.extend(self.balance_rows(account, entry, readings));
            rows.push(self.low_balance_row(account, entry));
        }
        rows.extend(self.source_row(meta, account, settings));
        rows.extend(self.antigravity_folder_rows(account));
        if meta.sites.len() > 1 {
            rows.push(OptionView {
                choices: meta
                    .sites
                    .iter()
                    .map(|site| ChoiceView {
                        id: site.id.into(),
                        name: site.name.into(),
                    })
                    .collect(),
                ..row(
                    "site",
                    Kind::Choice,
                    "globe",
                    "Site",
                    self.backend
                        .site(account)
                        .map(|site| site.id.to_owned())
                        .unwrap_or_default(),
                )
            });
        }
        // The status line is a backup no route but the endpoint leaves out.
        if Self::chosen_source(account, settings) != UsageSource::Endpoint {
            rows.extend(self.line_row(account));
        }
        rows.extend(self.usage_page_row(account));
        rows
    }

    /// Which limit the ring tracks, where there is more than one.
    fn pin_row(
        &self,
        account: &AccountKey,
        teller: &Teller,
        readings: &[(ProviderUsage, Option<String>)],
    ) -> Option<OptionView> {
        let (usage, pin) = readings
            .iter()
            .find(|(usage, _)| usage.account == *account && usage.windows.len() > 1)?;
        let pinned = pin
            .as_ref()
            .filter(|pin| usage.windows.iter().any(|window| window.id == **pin));
        let mut choices = vec![ChoiceView {
            id: String::new(),
            name: self.words.say("Highest usage"),
        }];
        choices.extend(usage.windows.iter().map(|window| ChoiceView {
            id: window.id.clone(),
            name: teller.name(window),
        }));
        Some(OptionView {
            id: "ring".into(),
            account: Some(account.id()),
            kind: Kind::Choice,
            icon: "line-loader".into(),
            name: self.words.say("Ring shows"),
            note: Some(self.words.say("Which limit the rail's ring tracks.")),
            value: pinned.cloned().unwrap_or_default(),
            choices,
            enabled: true,
        })
    }

    fn low_balance_row(&self, account: &AccountKey, entry: Option<&Account>) -> OptionView {
        OptionView {
            id: "lowBalance".into(),
            account: Some(account.id()),
            kind: Kind::Text,
            icon: "line-bell".into(),
            name: self.words.say("Warn below"),
            note: Some(
                self.words
                    .say("Notify once when the balance falls under this. Blank for never."),
            ),
            value: entry
                .and_then(|entry| entry.low_balance)
                .map(|figure| figure.to_string())
                .unwrap_or_default(),
            choices: Vec::new(),
            enabled: true,
        }
    }

    fn service(
        &self,
        meta: &'static pulse_providers::ProviderMeta,
        account: &AccountKey,
        settings: &Settings,
        teller: &Teller,
        readings: &[(ProviderUsage, Option<String>)],
    ) -> Option<ServiceView> {
        let site = self.backend.site(account);
        let (needs, note) = match &meta.credential {
            _ if logins::signs_in_here(account) => (Needs::SignIn, String::new()),
            Credential::BrowserStorage { .. } if meta.id == ProviderId::Devin => (
                Needs::Key,
                self.words.say(
                    "A Bearer token from app.devin.ai, a space, then your organization. Optional: without it, Pulse reads Devin's app. Stored encrypted on this PC, for your Windows account only.",
                ),
            ),
            Credential::BrowserStorage { .. } => (Needs::Key, self.stored_note()),
            Credential::LocalLogin => (
                Needs::Login,
                self.words
                    .fill("Uses the login %@ saved on this PC.", &[meta.display_name]),
            ),
            Credential::ApiKey { .. } => (Needs::Key, self.stored_note()),
            Credential::KeyAndAddress => (Needs::KeyAndAddress, self.stored_note()),
            Credential::SessionCookie { host, .. } => {
                let host = site.map_or(*host, |site| site.host);
                (
                    Needs::Cookie,
                    self.words.fill(
                        "Sign in to %@ in a browser, then copy the Cookie request header.",
                        &[host],
                    ),
                )
            }
        };
        let types_key = !matches!(needs, Needs::Login | Needs::SignIn);
        let key_name = match &meta.credential {
            _ if needs == Needs::Cookie => "Cookie",
            Credential::BrowserStorage { .. } if meta.id == ProviderId::Devin => {
                "Token and organization"
            }
            Credential::BrowserStorage { .. } => "Browser session",
            _ => "API key",
        };
        let saved = (types_key && self.backend.has_key(account)).then(|| {
            self.words.say(match key_name {
                "Cookie" => "Cookie saved",
                "API key" => "API key saved",
                _ => "Saved",
            })
        });
        let entry = settings.account(account);
        Some(ServiceView {
            id: account.id(),
            name: if account.is_primary() {
                meta.display_name.to_owned()
            } else {
                name_of(settings, &self.backend.extensions(), account)
            },
            icon: meta.icon_resource.to_owned(),
            enabled: entry.is_some_and(|entry| entry.enabled),
            api: matches!(meta.billing, Billing::Api),
            rows: self.account_rows(meta, account, settings, teller, readings),
            groups: self
                .starter_group(account, settings, teller)
                .into_iter()
                .chain(self.sign_in_groups(meta, account, settings))
                .collect(),
            needs,
            web: self.web_sign_in(account, meta.display_name),
            key_name: self.words.say(key_name),
            note,
            saved,
            address: entry
                .and_then(|entry| entry.server_address.clone())
                .unwrap_or_default(),
        })
    }

    fn stored_note(&self) -> String {
        self.words
            .say("Stored encrypted on this PC, for your Windows account only.")
    }

    fn wait(&self) -> Duration {
        let timers = [
            self.store.timer().map(|timer| timer.deadline),
            self.starter.primer.wake(),
        ];
        timers
            .into_iter()
            .flatten()
            .filter_map(|at| (at - self.clock.now()).to_std().ok())
            .min()
            .map_or(LONGEST_WAIT, |wait| wait.min(LONGEST_WAIT))
            // A timer that is already due is taken by `tick` straight away.
            .max(Duration::from_millis(20))
    }
}

/// Where Pulse lists an account until the user moves it: with its provider,
/// the added ones last.
fn usual_place(account: Option<AccountKey>) -> (usize, bool) {
    account
        .and_then(|account| {
            registry::ALL
                .iter()
                .position(|provider| provider.meta().id == account.provider)
                .map(|place| (place, !account.is_primary()))
        })
        .unwrap_or((usize::MAX, false))
}

pub fn rail(settings: &Settings) -> RailView {
    let (rail, look) = (&settings.rail, &settings.look);
    RailView {
        shown: !rail.hidden,
        dock: options::dock(settings),
        across: rail.across.unwrap_or(1.),
        down: rail.down.unwrap_or(0.5),
        snaps: !rail.loose,
        screen: rail.screen.clone(),
        size: options::scale(settings),
        spacing: options::spacing(settings),
        round: look.round_ends,
        light: look.light,
        moves: !look.still_rings,
        segmented: !look.continuous_bars,
        figures: !look.hides_figures,
        figures_across: look.figures_across,
        figures_beside: look.figures_beside,
        label_above: look.label_above,
        clock: look.window_clock,
        hides_in_full_screen: !rail.stays_in_full_screen,
        hides_from_capture: rail.hides_from_capture,
        collapses: rail.collapses,
        follows_pointer: rail.follows_pointer,
        alert: None,
        tools: 0,
    }
}

fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

fn labels(words: &Words) -> BTreeMap<&'static str, String> {
    view::LABELS
        .iter()
        .map(|label| (*label, words.say(label)))
        .collect()
}

/// What is shown when Pulse cannot open its own folder.
fn closed(words: &Words) -> Picture {
    Picture {
        language: words.language,
        font: None,
        labels: labels(words),
        notice: Some(words.say("Pulse can't open its data folder.")),
        notices: Vec::new(),
        open: None,
        refreshing: false,
        rail: RailView {
            shown: false,
            ..rail(&Settings::default())
        },
        shortcuts: None,
        pages: Vec::new(),
        tooltip: "Pulse".into(),
        message: None,
        today: None,
        year: None,
        star: None,
        install_waits: false,
        tools: Vec::new(),
        accounts: Vec::new(),
        rings: None,
        services: Vec::new(),
    }
}

async fn run(
    backend: Option<Arc<dyn Backend>>,
    options: Options,
    mut commands: mpsc::UnboundedReceiver<Command>,
    tell: pulse_robot::Sink,
) {
    let Some(backend) = backend else {
        if let Ok(text) = serde_json::to_string(&closed(&Words::new(&options.culture))) {
            tell(&text);
        }
        while commands.recv().await.is_some() {}
        return;
    };
    let done = Arc::new(Notify::new());
    let mut core = Core::new(backend, &options, done.clone());
    core.robots = robot::Robots::new(tell.clone());
    core.utilities = monitor::Reader::start(core.backend.machine(), tell.clone());
    core.store.refresh(false);
    let mut told = String::new();
    let mut detailed = String::new();
    loop {
        core.watch_activity();
        core.hear_sign_in();
        core.hear_browsers();
        core.store.drive();
        core.judge();
        core.start_windows();
        core.watch_rates();
        core.count_this_day();
        let mut picture = core.picture();
        core.turn_robots(picture.rings.as_ref().unwrap_or(&picture.accounts));
        core.turn_utilities(&picture.tools);
        picture.notices = std::mem::take(&mut core.notices);
        picture.open = core.open.take();
        if let Ok(text) = serde_json::to_string(&picture) {
            // The same notice twice is two notices.
            let again = std::mem::take(&mut core.tell_again);
            if text != told || again || !picture.notices.is_empty() || picture.open.is_some() {
                tell(&text);
                told = text;
                // Said once: the kept picture must not send a later window there.
                if picture.open.take().is_some() {
                    picture.notices.clear();
                    if let Ok(text) = serde_json::to_string(&picture) {
                        tell(&text);
                        told = text;
                    }
                }
            }
        }
        core.look_at_status();
        core.look_at_caches();
        core.look_at_credits();
        match core.detail().map(|detail| serde_json::to_string(&detail)) {
            Some(Ok(text)) if text != detailed => {
                tell(&text);
                detailed = text;
            }
            Some(_) => {}
            None => detailed.clear(),
        }
        // After the picture, whose choices it depends on.
        if let Some(text) = core.turn_spend() {
            tell(&text);
        }
        // After Token spend, whose read it is built from.
        if let Some(text) = core.turn_recap() {
            tell(&text);
        }
        if let Some(text) = core.turn_year() {
            tell(&text);
        }
        if let Some(text) = core.turn_setup() {
            tell(&text);
        }
        tokio::select! {
            command = commands.recv() => match command {
                Some(command) => core.obey(command),
                None => break,
            },
            () = done.notified() => {}
            () = tokio::time::sleep(core.wait()) => {}
        }
        core.store.tick();
    }
    // Ends its thread, so that nothing is told after this.
    core.utilities = None;
    core.store.stop();
}

/// Runs until it is dropped, which waits for the thread to end.
pub struct Service {
    commands: Option<mpsc::UnboundedSender<Command>>,
    thread: Option<JoinHandle<()>>,
}

impl Service {
    /// `tell` is given the whole picture as JSON, on the service's own thread,
    /// and the robots' frames on theirs.
    pub fn start(options: Options, tell: impl Fn(&str) + Send + Sync + 'static) -> Option<Self> {
        let demo = options.demo;
        Self::over(
            move || {
                if demo {
                    Some(Arc::new(Demo::at_a_natural_pace()))
                } else {
                    Host::open().map(|host| Arc::new(host) as Arc<dyn Backend>)
                }
            },
            options,
            tell,
        )
    }

    pub(crate) fn over(
        backend: impl FnOnce() -> Option<Arc<dyn Backend>> + Send + 'static,
        options: Options,
        tell: impl Fn(&str) + Send + Sync + 'static,
    ) -> Option<Self> {
        // The robots' frames come on a thread of their own.
        let tell: pulse_robot::Sink = Arc::new(tell);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .ok()?;
        let (commands, received) = mpsc::unbounded_channel();
        let thread = std::thread::Builder::new()
            .name("pulse".into())
            .spawn(move || {
                runtime.block_on(async move { run(backend(), options, received, tell).await });
                // A read in progress is not worth waiting for.
                runtime.shutdown_timeout(Duration::from_secs(1));
            })
            .ok()?;
        Some(Self {
            commands: Some(commands),
            thread: Some(thread),
        })
    }

    pub fn send(&self, command: Command) -> bool {
        self.commands
            .as_ref()
            .is_some_and(|commands| commands.send(command).is_ok())
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.commands = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        backend::Read,
        updates::{Release, Unanswered},
    };
    use pulse_engine::{prompt_cache::PromptCache, usage_ledger::UsageLedger};
    use pulse_native::settings::Account;
    use pulse_platform::Storage;
    use pulse_providers::Site;
    use serde_json::Value;
    use serde_json::json;
    use std::sync::mpsc::{Receiver, channel};
    use tokio::sync::Semaphore;

    const PATIENCE: Duration = Duration::from_secs(20);

    fn open(
        backend: impl FnOnce() -> Option<Arc<dyn Backend>> + Send + 'static,
    ) -> (Service, Receiver<Value>) {
        let (send, pictures) = channel();
        let service = Service::over(
            backend,
            Options {
                culture: "en-US".into(),
                clock24: true,
                first_weekday: None,
                demo: true,
            },
            move |text| {
                let _ = send.send(serde_json::from_str(text).unwrap());
            },
        )
        .unwrap();
        (service, pictures)
    }

    fn until(pictures: &Receiver<Value>, mut wanted: impl FnMut(&Value) -> bool) -> Value {
        let deadline = std::time::Instant::now() + PATIENCE;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let picture = pictures.recv_timeout(left).expect("the picture never came");
            if wanted(&picture) {
                return picture;
            }
        }
    }

    fn send(service: &Service, command: Value) {
        assert!(service.send(serde_json::from_value(command).unwrap()));
    }

    fn account<'a>(picture: &'a Value, id: &str) -> Option<&'a Value> {
        picture["accounts"]
            .as_array()?
            .iter()
            .find(|a| a["id"] == id)
    }

    fn service<'a>(picture: &'a Value, id: &str) -> &'a Value {
        let services = picture["services"].as_array().unwrap();
        services.iter().find(|s| s["id"] == id).unwrap()
    }

    /// One of an account's rows.
    fn option<'a>(picture: &'a Value, account: &str, id: &str) -> &'a Value {
        let rows = service(picture, account)["rows"].as_array().unwrap();
        rows.iter().find(|row| row["id"] == id).unwrap()
    }

    /// One of Pulse's own rows, on whichever page it is.
    fn setting<'a>(picture: &'a Value, id: &str) -> &'a Value {
        let pages = picture["pages"].as_array().unwrap();
        pages
            .iter()
            .flat_map(|page| page["sections"].as_array().unwrap())
            .flat_map(|section| section["rows"].as_array().unwrap())
            .find(|row| row["id"] == id)
            .unwrap()
    }

    fn settled(picture: &Value) -> bool {
        picture["refreshing"] == false
            && picture["accounts"]
                .as_array()
                .unwrap()
                .iter()
                .all(|account| account["message"] != "Loading…")
    }

    /// The settings window keeps one control for each (OptionRow.Key), and
    /// WinUI ends the program when one is put in two places.
    #[test]
    fn no_two_rows_of_a_page_are_taken_for_the_same() {
        let (_service, pictures) = open(|| Some(Arc::new(Demo::new())));
        let picture = until(&pictures, |p| {
            settled(p) && p.to_string().contains("releaseNotes")
        });
        let lists = |of: &str, rows: &str| {
            let owners = picture[of].as_array().unwrap().iter();
            owners
                .map(|owner| (owner["id"].clone(), owner[rows].as_array().unwrap().clone()))
                .collect::<Vec<_>>()
        };
        let mut checked = 0;
        for (page, sections) in lists("pages", "sections")
            .into_iter()
            .chain(lists("services", "groups"))
        {
            let mut seen = std::collections::HashSet::new();
            for row in sections.iter().flat_map(|s| s["rows"].as_array().unwrap()) {
                let key = ["kind", "id", "account", "icon"].map(|part| row[part].to_string());
                assert!(seen.insert(key.clone()), "{page}: {key:?}");
                checked += 1;
            }
        }
        assert!(checked > 50);
    }

    #[test]
    fn a_balance_is_measured_against_what_the_user_chooses() {
        let (service, pictures) = open(|| Some(Arc::new(Demo::new())));
        let set = |id: &str, value: &str| {
            send(
                &service,
                json!({"do": "set", "id": id, "account": "deepSeek", "value": value}),
            )
        };
        let has = |picture: &Value, id: &str| {
            let rows = self::service(picture, "deepSeek")["rows"]
                .as_array()
                .unwrap();
            rows.iter().any(|row| row["id"] == id)
        };
        let ring = |picture: &Value| account(picture, "deepSeek").unwrap()["ring"].clone();
        let picture = until(&pictures, settled);
        assert_eq!(
            option(&picture, "deepSeek", "balanceBasis")["value"],
            "sinceTopUp"
        );
        assert!(!has(&picture, "balanceBudget"));
        assert!(ring(&picture).is_object());

        set("balanceBasis", "balanceOnly");
        until(&pictures, |p| ring(p).is_null());
        // Without a figure there is nothing to measure against yet.
        set("balanceBasis", "budget");
        let picture = until(&pictures, |p| has(p, "balanceBudget"));
        assert!(ring(&picture).is_null());
        set("balanceBudget", "¥85");
        let picture = until(&pictures, |p| ring(p).is_object());
        assert_eq!(ring(&picture)["fraction"], 0.5);
        assert_eq!(option(&picture, "deepSeek", "balanceBudget")["value"], "85");
        set("balanceBudget", "inf");
        until(&pictures, |p| ring(p).is_null());
        set("balanceBasis", "nonsense");
        set("balanceBasis", "sinceTopUp");
        until(&pictures, |p| {
            ring(p).is_object() && !has(p, "balanceBudget")
        });
    }

    #[test]
    fn the_status_line_is_connected_only_by_the_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(".claude/settings.json");
        std::fs::create_dir(dir.path().join(".claude")).unwrap();
        std::fs::write(&file, r#"{"statusLine":{"command":"mine"}}"#).unwrap();
        let mut demo = Demo::new();
        demo.claude = Some(dir.path().to_owned());
        let (service, pictures) = open(move || Some(Arc::new(demo)));
        let set = |value: &str| {
            send(
                &service,
                json!({"do": "set", "id": "statusLine", "account": "claudeCode", "value": value}),
            )
        };
        let row = |picture: &Value| option(picture, "claudeCode", "statusLine").clone();
        let line = || {
            let text = std::fs::read(&file).unwrap();
            let settings: Value = serde_json::from_slice(&text).unwrap();
            settings["statusLine"]["command"].clone()
        };
        let picture = until(&pictures, settled);
        assert_eq!(row(&picture)["value"], "off");
        assert_eq!(row(&picture)["kind"], "confirm");
        set("on");
        set("confirmed");
        until(&pictures, |p| row(p)["value"] == "on");
        assert_eq!(line(), "C:/Pulse/pulse-json.exe --statusline");
        set("off");
        until(&pictures, |p| row(p)["value"] == "off");
        assert_eq!(line(), "mine");

        // One it does not understand is left alone, and the note says so.
        std::fs::write(&file, "{ // mine\n}").unwrap();
        set("confirmed");
        until(&pictures, |p| {
            row(p)["note"]
                .as_str()
                .unwrap()
                .contains("couldn't be read")
                && row(p)["value"] == "off"
        });
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ // mine\n}");
    }

    #[test]
    fn a_provider_s_own_page_is_offered_where_there_is_one() {
        let (_service, pictures) = open(|| Some(Arc::new(Demo::new())));
        let picture = until(&pictures, settled);
        assert_eq!(
            account(&picture, "codex").unwrap()["usagePage"],
            "Open Codex usage page"
        );
        assert_eq!(
            option(&picture, "codex", "usagePage")["value"],
            "https://chatgpt.com/codex/settings/usage"
        );
        let without = picture["accounts"].as_array().unwrap().iter();
        assert!(
            without
                .clone()
                .any(|account| account["usagePage"].is_null())
        );
    }

    #[test]
    fn the_window_starter_is_switched_on_only_by_the_confirmation() {
        let (service, pictures) = open(|| Some(Arc::new(Demo::new())));
        let row = |picture: &Value, account: &str, id: &str| {
            self::service(picture, account)["groups"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|group| group["rows"].as_array().unwrap())
                .find(|row| row["id"] == id)
                .cloned()
        };
        let set = |value: &str| {
            send(
                &service,
                json!({"do": "set", "id": "windowStarter", "account": "codex", "value": value}),
            )
        };
        let picture = until(&pictures, settled);
        let switch = row(&picture, "codex", "windowStarter").unwrap();
        assert_eq!(switch["kind"], "confirm");
        assert_eq!(switch["value"], "off");
        assert_eq!(switch["choices"].as_array().unwrap().len(), 4);
        assert!(row(&picture, "codex", "starterLast").is_none());
        // Only the first account of Claude Code and Codex.
        assert!(row(&picture, "codex#sample", "windowStarter").is_none());
        assert!(row(&picture, "kimiCode", "windowStarter").is_none());
        assert!(row(&picture, "claudeCode", "starterLast").is_some());

        set("on");
        set("confirmed");
        let picture = until(&pictures, |p| {
            row(p, "codex", "windowStarter").is_some_and(|row| row["value"] == "on")
        });
        assert_eq!(
            row(&picture, "codex", "starterLast").unwrap()["note"],
            "Not started yet"
        );
        set("off");
        until(&pictures, |p| {
            row(p, "codex", "windowStarter").is_some_and(|row| row["value"] == "off")
        });
    }

    #[test]
    fn a_failed_start_is_notified_and_noted() {
        let (service, pictures) = open(|| {
            let mut demo = Demo::new();
            demo.runner = Some(|_| pulse_engine::window_primer::PrimerOutcome::Failed);
            demo.choose(&|settings| {
                settings.window_starter.first_hour = Some(0);
                settings.window_starter.end_hour = Some(0);
            });
            demo.choose(&|settings| settings.window_starter.codex = true);
            Some(Arc::new(demo))
        });
        let picture = until(&pictures, |p| {
            p["notices"].as_array().is_some_and(|all| !all.is_empty())
        });
        assert_eq!(
            picture["notices"][0],
            json!({
                "recap": "",
                "title": "Codex · Couldn't start the window",
                "text": "The message didn't go through; check that the tool is signed in. No retry until the next reset."
            })
        );
        let picture = until(&pictures, |p| {
            self::service(p, "codex")["groups"]
                .to_string()
                .contains("did not go through")
        });
        assert!(picture["notices"].as_array().is_none_or(Vec::is_empty));
        drop(service);
    }

    #[test]
    fn a_link_only_chooses_a_page_and_only_once() {
        let (service, pictures) = open(|| Some(Arc::new(Demo::new())));
        let link = |url: &str| send(&service, json!({"do": "link", "url": url}));
        let before = until(&pictures, settled);
        link("pulse://refresh/codex");
        link("pulse://account/minimax%23nobody");
        link("pulse://account/codex%23sample");
        let picture = until(&pictures, |p| !p["open"].is_null());
        assert_eq!(picture["open"], "provider codex#sample");
        let after = until(&pictures, |p| p["open"].is_null());
        assert_eq!(after["services"], before["services"]);
        link("pulse://integrations");
        until(&pictures, |p| p["open"] == "integrations");
        link("pulse://settings");
        until(&pictures, |p| p["open"] == "appearance");
    }

    #[test]
    fn a_shortcut_is_set_refused_and_out_of_the_way_while_one_is_recorded() {
        let (service, pictures) = open(|| Some(Arc::new(Demo::new())));
        let command = |command: Value| send(&service, command);
        let keys = |picture: &Value| picture["shortcuts"].as_array().map(Vec::len);
        command(serde_json::json!({"do": "set", "id": "openSettings", "value": ""}));
        until(&pictures, |p| keys(p) == Some(0));
        command(serde_json::json!({"do": "recording", "on": true}));
        until(&pictures, |p| p["shortcuts"].is_null());
        command(serde_json::json!({"do": "set", "id": "togglePanel", "value": "80:3"}));
        command(serde_json::json!({"do": "recording", "on": false}));
        let picture = until(&pictures, |p| keys(p) == Some(1));
        assert_eq!(
            picture["shortcuts"][0],
            serde_json::json!({"id": "togglePanel", "key": 80, "modifiers": 3})
        );
        let note = |picture: &Value| setting(picture, "togglePanel")["note"].clone();
        let usual = note(&picture);
        command(serde_json::json!({"do": "shortcuts", "refused": ["togglePanel"]}));
        let taken = "Another app is already using this combination.";
        until(&pictures, |p| note(p) == taken);
        // What Windows said of screenshots stands on its own.
        let capture = |p: &Value| setting(p, "hideFromScreenshots")["note"].clone();
        let allowed = capture(&picture);
        command(serde_json::json!({"do": "capture", "refused": true}));
        until(&pictures, |p| capture(p) != allowed);
        command(serde_json::json!({"do": "shortcuts", "refused": []}));
        until(&pictures, |p| note(p) == usual && capture(p) != allowed);
        command(serde_json::json!({"do": "capture", "refused": false}));
        until(&pictures, |p| capture(p) == allowed);
    }

    #[test]
    fn the_sample_accounts_fill_the_window() {
        let (_service, pictures) = open(|| Some(Arc::new(Demo::new())));
        let picture = until(&pictures, settled);
        assert_eq!(picture["accounts"].as_array().unwrap().len(), 6);
        // A second account of Codex, under a name of its own.
        assert_eq!(picture["accounts"][5]["name"], "Work");
        assert_eq!(picture["accounts"][0]["name"], "Codex");
        assert_eq!(picture["accounts"][0]["figure"], "86%");
        assert_eq!(picture["accounts"][3]["figure"], "¥42.50");
        assert_eq!(picture["tooltip"], "Pulse · Claude Code 100%");
        assert_eq!(picture["notice"], "Sample data");
        // Those in use lead the list, in the order of the rings.
        for index in 0..6 {
            assert_eq!(
                picture["services"][index]["id"],
                picture["accounts"][index]["id"]
            );
        }
        assert_eq!(picture["services"][6]["enabled"], false);
        assert_eq!(
            option(&picture, "codex", "enabled")["note"],
            "Detected on this PC"
        );
        assert!(option(&picture, "zai", "enabled")["note"].is_null());
        // None is left out, and Codex is there twice.
        assert_eq!(
            picture["services"].as_array().unwrap().len(),
            registry::ALL.len() + 2
        );
    }

    #[test]
    fn switches_and_keys_take_effect() {
        let (service_, pictures) = open(|| Some(Arc::new(Demo::new())));
        until(&pictures, settled);
        send(
            &service_,
            serde_json::json!({"do": "enable", "id": "codex", "on": false}),
        );
        let picture = until(&pictures, |p| account(p, "codex").is_none());
        assert_eq!(service(&picture, "codex")["enabled"], false);

        send(
            &service_,
            serde_json::json!({"do": "key", "id": "deepSeek", "value": " "}),
        );
        let picture = until(&pictures, |p| {
            settled(p) && account(p, "deepSeek").unwrap()["message"].is_string()
        });
        assert!(service(&picture, "deepSeek")["saved"].is_null());
        assert_eq!(
            account(&picture, "deepSeek").unwrap()["message"],
            "Add an API key in Settings."
        );

        send(
            &service_,
            serde_json::json!({"do": "key", "id": "deepSeek", "value": "test"}),
        );
        let picture = until(&pictures, |p| {
            settled(p) && account(p, "deepSeek").unwrap()["figure"] == "¥42.50"
        });
        assert_eq!(service(&picture, "deepSeek")["saved"], "API key saved");
        assert!(!picture.to_string().contains("\"test\""));

        for id in [
            "codex",
            "claudeCode",
            "kimiCode",
            "deepSeek",
            "zai",
            "codex#sample",
        ] {
            send(
                &service_,
                serde_json::json!({"do": "enable", "id": id, "on": false}),
            );
        }
        let picture = until(&pictures, |p| p["accounts"].as_array().unwrap().is_empty());
        assert_eq!(picture["tooltip"], "Pulse");
        // The first one switched on from nothing is read as well.
        send(
            &service_,
            serde_json::json!({"do": "enable", "id": "codex", "on": true}),
        );
        until(&pictures, |p| {
            account(p, "codex").is_some_and(|codex| codex["figure"] == "86%")
        });
    }

    #[test]
    fn the_sample_shows_a_newer_version_without_a_balloon() {
        let (service, pictures) = open(|| Some(Arc::new(Demo::new())));
        let picture = until(&pictures, settled);
        let row = setting(&picture, "version");
        assert_eq!(row["kind"], "button");
        assert_eq!(row["choices"][0]["id"], "download");
        let notes = setting(&picture, "releaseNotes")["note"].as_str().unwrap();
        assert!(notes.contains("sample release notes"), "{notes}");
        assert!(picture["notices"].as_array().unwrap().is_empty());
        let action = |p: &Value| setting(p, "version")["choices"][0]["id"].clone();
        for (value, next) in [("download", "install"), ("install", "install")] {
            send(
                &service,
                serde_json::json!({"do": "set", "id": "version", "value": value}),
            );
            until(&pictures, |p| action(p) == next);
        }
        send(
            &service,
            serde_json::json!({"do": "set", "id": "updateCheck", "value": "off"}),
        );
        until(&pictures, |p| setting(p, "updateCheck")["value"] == "off");
    }

    /// Core.cs sends this when a waiting update may restart Pulse.
    #[test]
    fn the_windows_word_for_idle_is_understood() {
        assert!(matches!(
            serde_json::from_str(r#"{"do":"idle"}"#),
            Ok(super::Command::Idle)
        ));
        assert!(include_str!("../../../../windows/Pulse/Core.cs").contains(r#"@do = "idle""#));
    }

    #[test]
    fn the_developers_message_is_shown_until_closed() {
        let (service, pictures) = open(|| Some(Arc::new(Demo::new())));
        let picture = until(&pictures, |p| p["message"].is_object());
        assert_eq!(picture["message"]["close"], "Close");
        assert_eq!(picture["message"]["paragraphs"][0][1]["bold"], true);
        send(&service, serde_json::json!({"do": "messageDismissed"}));
        until(&pictures, |p| p["message"].is_null());
    }

    #[test]
    fn a_folder_that_cannot_be_opened_is_said_so() {
        let (service, pictures) = open(|| None);
        let picture = until(&pictures, |_| true);
        assert_eq!(picture["notice"], "Pulse can't open its data folder.");
        send(&service, serde_json::json!({"do": "refresh"}));
        drop(service);
    }

    /// The samples, on a disk that cannot be written, with one read that breaks
    /// and, when `hangs`, one that never ends.
    struct Broken {
        demo: Arc<Demo>,
        hangs: bool,
        /// Codex answers as in the samples, once for each permit.
        held: Option<Arc<Semaphore>>,
    }
    impl Broken {
        fn open(hangs: bool) -> Option<Arc<dyn Backend>> {
            let demo = Arc::new(Demo::new());
            demo.change(&AccountKey::primary(ProviderId::Zai), &|zai| {
                zai.enabled = hangs;
            });
            Some(Arc::new(Self {
                demo,
                hangs,
                held: None,
            }))
        }
    }
    impl Backend for Broken {
        fn extensions(&self) -> std::sync::Arc<crate::extensions::Found> {
            self.demo.extensions()
        }
        fn extensions_folder(&self) -> String {
            self.demo.extensions_folder()
        }
        fn settings(&self) -> Settings {
            self.demo.settings()
        }
        fn notice(&self) -> Option<&'static str> {
            None
        }
        fn change(&self, _: &AccountKey, _: &dyn Fn(&mut Account)) -> bool {
            false
        }
        fn choose(&self, _: &dyn Fn(&mut Settings)) -> bool {
            false
        }
        fn ledger(self: Arc<Self>, _: ProviderId) -> Read<Option<UsageLedger>> {
            Box::pin(async { panic!("the records broke") })
        }
        fn latest_release(
            self: Arc<Self>,
            current: &'static str,
        ) -> Read<Result<Option<Release>, Unanswered>> {
            self.demo.clone().latest_release(current)
        }
        fn prompt_cache(self: Arc<Self>, provider: ProviderId) -> Read<PromptCache> {
            self.demo.clone().prompt_cache(provider)
        }
        fn site(&self, account: &AccountKey) -> Option<&'static Site> {
            self.demo.site(account)
        }
        fn has_key(&self, account: &AccountKey) -> bool {
            self.demo.has_key(account)
        }
        fn set_key(&self, _: &AccountKey, _: Option<&str>) -> bool {
            false
        }
        fn is_detected(&self, _: ProviderId) -> bool {
            false
        }
        fn storage(&self) -> Arc<dyn Storage> {
            self.demo.storage()
        }
        fn clock(&self) -> Arc<dyn Clock> {
            self.demo.clock()
        }
        fn reset_credits(self: Arc<Self>) -> BoxCredit {
            Box::pin(async { panic!("the helper broke") })
        }
        fn service(self: Arc<Self>, _: Feed) -> Read<Option<Vec<Component>>> {
            Box::pin(async { panic!("the page broke") })
        }
        fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch {
            match account.provider {
                _ if !account.is_primary() => self.demo.clone().read(account),
                ProviderId::Codex if self.held.is_some() => Box::pin(async move {
                    if let Some(held) = &self.held {
                        held.acquire().await.unwrap().forget();
                    }
                    self.demo.clone().read(account).await
                }),
                ProviderId::Codex => Box::pin(async { panic!("a provider broke") }),
                ProviderId::Zai if self.hangs => Box::pin(std::future::pending()),
                _ => self.demo.clone().read(account),
            }
        }
    }

    #[test]
    fn trouble_is_shown_and_does_not_stop_the_rest() {
        let (service_, pictures) = open(|| Broken::open(false));
        let picture = until(&pictures, settled);
        assert_eq!(
            account(&picture, "codex").unwrap()["message"],
            "Couldn't read the reply."
        );
        assert_eq!(account(&picture, "claudeCode").unwrap()["figure"], "100%");

        send(
            &service_,
            serde_json::json!({"do": "enable", "id": "codex", "on": false}),
        );
        let picture = until(&pictures, |p| p["notice"].is_string());
        assert!(account(&picture, "codex").is_some());
    }

    #[test]
    fn a_card_reads_this_computer_s_records_when_it_opens() {
        let (service_, pictures) = open(|| Some(Arc::new(Demo::new())));
        let picture = until(&pictures, settled);
        let claude = account(&picture, "claudeCode").unwrap();
        assert_eq!(claude["title"], "Claude Code usage");
        assert_eq!(claude["ring"]["fraction"], 1.);
        assert_eq!(claude["history"]["message"], "Reading local records…");
        assert!(claude["limits"][0]["value"].is_null());
        assert!(account(&picture, "zai").unwrap()["history"].is_null());
        // Money with nothing spent since it was first seen.
        assert_eq!(
            account(&picture, "deepSeek").unwrap()["ring"]["fraction"],
            0.
        );
        assert_eq!(account(&picture, "deepSeek").unwrap()["figure"], "¥42.50");

        send(
            &service_,
            serde_json::json!({"do": "card", "id": "claudeCode"}),
        );
        let read = |p: &Value| {
            let history = &account(p, "claudeCode").unwrap()["history"];
            history["rows"].as_array().unwrap().len() == 3 && history["days"].is_array()
        };
        let picture = until(&pictures, read);
        let claude = account(&picture, "claudeCode").unwrap();
        let history = &claude["history"];
        assert_eq!(history["title"], "On this PC");
        assert_eq!(history["figures"][2]["label"], "31 days");
        assert!(
            history["figures"][2]["cost"]
                .as_str()
                .unwrap()
                .starts_with('$')
        );
        assert_eq!(history["days"].as_array().unwrap().len(), 31);
        assert_eq!(history["rows"][0]["value"], "Claude Opus 5.5 · 100%");
        assert_eq!(history["rows"][2]["label"], "Prompt cache · 2 chats");
        assert!(
            claude["limits"][1]["value"]
                .as_str()
                .unwrap()
                .starts_with("Estimated value $")
        );
        // A limit on some models only is not priced from all of them.
        assert!(claude["limits"][2]["value"].is_null());

        send(
            &service_,
            serde_json::json!({"do": "set", "id": "localUsage", "value": "off"}),
        );
        let picture = until(&pictures, |p| setting(p, "localUsage")["value"] == "off");
        let claude = account(&picture, "claudeCode").unwrap();
        assert!(claude["history"].is_null());
        assert!(claude["limits"][1]["value"].is_null());
    }

    #[test]
    fn the_rings_stay_where_they_were_put() {
        let (service_, pictures) = open(|| Some(Arc::new(Demo::new())));
        let picture = until(&pictures, settled);
        assert_eq!(
            picture["rail"],
            serde_json::json!({
                "shown": true, "dock": "right", "across": 1., "down": 0.5, "snaps": true, "tools": 0,
                "screen": null,
                "size": 0.8125, "spacing": 1., "round": false, "light": false, "moves": true,
                "segmented": true, "figures": true, "figuresAcross": false,
                "figuresBeside": false, "labelAbove": false, "clock": false,
                "hidesInFullScreen": true, "hidesFromCapture": false, "collapses": false,
                "followsPointer": false, "alert": null
            })
        );
        send(
            &service_,
            serde_json::json!({"do": "rail", "dock": "across", "across": 7, "down": 0.2, "screen": "two"}),
        );
        let picture = until(&pictures, |p| p["rail"]["dock"] == "across");
        assert_eq!(picture["rail"]["across"], 1.);
        assert_eq!(picture["rail"]["down"], 0.2);
        assert_eq!(setting(&picture, "position")["value"], "across");
        assert_eq!(picture["rail"]["screen"], "two");
        send(
            &service_,
            serde_json::json!({"do": "set", "id": "showRail", "value": "off"}),
        );
        until(&pictures, |p| p["rail"]["shown"] == false);
    }

    #[test]
    fn a_setting_changes_what_is_shown() {
        let (service_, pictures) = open(|| Some(Arc::new(Demo::new())));
        until(&pictures, settled);
        let set = |id: &str, value: &str| {
            send(
                &service_,
                serde_json::json!({"do": "set", "id": id, "value": value}),
            );
        };
        set("size", "small");
        set("warning", "90");
        set("remaining", "on");
        let picture = until(&pictures, |p| setting(p, "remaining")["value"] == "on");
        assert_eq!(picture["rail"]["size"], 0.71875);
        assert_eq!(account(&picture, "codex").unwrap()["figure"], "14%");
        assert_eq!(
            account(&picture, "codex").unwrap()["ring"]["tone"],
            "caution"
        );

        // Neither a value nor a setting that does not exist changes anything.
        set("size", "enormous");
        set("nothing", "on");
        set("language", "zh-Hans");
        let picture = until(&pictures, |p| p["language"] == "zh-Hans");
        assert_eq!(picture["rail"]["size"], 0.71875);
        assert_eq!(setting(&picture, "size")["name"], "整体大小");
        set("language", "system");
        until(&pictures, |p| p["language"] == "en");

        // A font is only taken once it is known to be here.
        set("font", "Noto Sans SC");
        send(
            &service_,
            serde_json::json!({"do": "fonts", "fonts": [{"id": "DengXian", "name": "等线"}]}),
        );
        let picture = until(&pictures, |p| {
            setting(p, "font")["choices"].as_array().map(Vec::len) == Some(2)
        });
        assert_eq!(picture["font"], Value::Null);
        assert_eq!(setting(&picture, "font")["value"], "system");
        set("font", "DengXian");
        let picture = until(&pictures, |p| p["font"] == "DengXian");
        assert_eq!(setting(&picture, "font")["value"], "DengXian");
        set("font", "system");
        until(&pictures, |p| p["font"].is_null());

        set("interval", "300");
        let picture = until(&pictures, |p| setting(p, "interval")["value"] == "300");
        assert_eq!(
            setting(&picture, "interval")["note"],
            "How often to fetch new figures."
        );
    }

    #[test]
    fn an_account_can_be_named_moved_and_pinned() {
        let (service_, pictures) = open(|| Some(Arc::new(Demo::new())));
        until(&pictures, settled);
        let reset = serde_json::json!({"do": "set", "id": "resetOrder", "value": "reset"});
        send(&service_, reset.clone());
        let picture = until(&pictures, |p| setting(p, "resetOrder")["enabled"] == false);
        let first = picture["accounts"][0]["id"].as_str().unwrap().to_owned();
        let set = |id: &str, value: &str| {
            send(
                &service_,
                serde_json::json!({"do": "set", "id": id, "account": first, "value": value}),
            );
        };
        let other = option(&picture, &first, "ring")["choices"]
            .as_array()
            .unwrap()
            .last()
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        set("ring", &other);
        set("name", " Work ");
        set("move", "down");
        let picture = until(&pictures, |p| p["accounts"][1]["id"] == first.as_str());
        assert_eq!(picture["accounts"][1]["name"], "Work");
        assert_eq!(option(&picture, &first, "ring")["value"], other);
        assert_eq!(setting(&picture, "resetOrder")["enabled"], true);

        send(&service_, reset);
        until(&pictures, |p| setting(p, "resetOrder")["enabled"] == false);
    }

    #[test]
    fn a_colour_of_ones_own_gives_way_to_a_spent_limit() {
        let (service_, pictures) = open(|| Some(Arc::new(Demo::new())));
        until(&pictures, settled);
        let set = |id: &str, account: Option<&str>, value: &str| {
            send(
                &service_,
                serde_json::json!({"do": "set", "id": id, "account": account, "value": value}),
            );
        };
        for account in ["codex", "claudeCode"] {
            set("ringColour", Some(account), "custom");
            // Nonsense changes nothing.
            set("colour", Some(account), "a colour");
        }
        set("secondRing", None, "on");
        set("collapse", None, "on");
        let picture = until(&pictures, |p| p["rail"]["alert"] == "spent");
        let codex = account(&picture, "codex").unwrap();
        assert_eq!(codex["ring"]["tone"], "warning");
        assert_eq!(codex["ring"]["colour"], ring_colour::SUGGESTIONS[0]);
        assert_eq!(codex["second"]["colour"], ring_colour::SUGGESTIONS[0]);
        let claude = account(&picture, "claudeCode").unwrap();
        assert_eq!(claude["ring"]["tone"], "spent");
        assert!(claude["ring"]["colour"].is_null());
        assert_eq!(claude["second"]["colour"], ring_colour::SUGGESTIONS[0]);
        assert_eq!(option(&picture, "codex", "colour")["value"], "#4099FF");

        set("ringColour", Some("codex"), "automatic");
        set("dockAlert", None, "off");
        let picture = until(&pictures, |p| p["rail"]["alert"].is_null());
        assert!(account(&picture, "codex").unwrap()["ring"]["colour"].is_null());
    }

    #[test]
    fn nothing_is_told_until_it_is_switched_on() {
        let demo = Arc::new(Demo::new());
        let storage = demo.storage();
        let (service_, pictures) = open(move || Some(demo));
        let set = |id: &str, account: Option<&str>, value: &str| {
            send(
                &service_,
                serde_json::json!({"do": "set", "id": id, "account": account, "value": value}),
            );
        };
        // Each notice is in one picture only, so they are kept as they come.
        let told = |count: usize| {
            let mut notices: Vec<String> = Vec::new();
            until(&pictures, |p| {
                for notice in p["notices"].as_array().unwrap() {
                    notices
                        .push(format!("{}: {}", notice["title"], notice["text"]).replace('"', ""));
                }
                notices.len() >= count
            });
            notices.sort();
            notices
        };
        let picture = until(&pictures, |p| {
            assert_eq!(p["notices"], serde_json::json!([]));
            settled(p)
        });
        assert_eq!(setting(&picture, "tellReset")["enabled"], false);
        assert_eq!(option(&picture, "deepSeek", "lowBalance")["value"], "");
        assert!(storage.load("alerts.json").is_none());

        set("tellTest", None, "send");
        set("tellTest", None, "send");
        assert!(
            told(2)
                .iter()
                .all(|notice| notice.starts_with("Pulse: This is a test"))
        );

        // What is already past the line is told at once, and only once.
        set("threshold", None, "80");
        let limits = told(2);
        assert!(limits[0].starts_with("Claude Code · Weekly limit · Opus: This limit is spent."));
        assert!(
            limits[1].starts_with("Codex · 5-hour limit: 86% used. Resets "),
            "{limits:?}"
        );
        assert!(storage.load("alerts.json").is_some());

        set("lowBalance", Some("deepSeek"), "50");
        assert_eq!(told(1), ["DeepSeek · Balance: ¥42.50 left."]);
        set("tellCredits", None, "on");
        assert!(told(1)[0].starts_with("Codex · Limit reset credits: One expires in 20 hr, at "));
        set("tellOutage", None, "on");
        assert_eq!(
            told(1),
            ["Codex · Service status: OpenAI reports CLI (Partial outage)."]
        );
        assert!(storage.load("status-alerts.json").is_some());

        // Said already: the test is the only one that comes.
        set("threshold", None, "75");
        set("tellFailure", None, "on");
        send(&service_, serde_json::json!({"do": "refresh"}));
        set("tellTest", None, "send");
        assert!(told(1)[0].starts_with("Pulse: "));
    }

    #[test]
    fn a_status_page_that_breaks_says_nothing() {
        let demo = Arc::new(Demo::new());
        demo.choose(&|settings| {
            settings.notifications.on_outage = true;
            settings.notifications.before_credit_expiry = true;
        });
        let (service_, pictures) = open(move || {
            Some(Arc::new(Broken {
                demo,
                hangs: false,
                held: None,
            }))
        });
        until(&pictures, |p| {
            assert_eq!(p["notices"], serde_json::json!([]));
            settled(p)
        });
        send(
            &service_,
            serde_json::json!({"do": "set", "id": "tellTest", "value": "send"}),
        );
        until(&pictures, |p| p["notices"][0]["title"] == "Pulse");
    }

    #[test]
    fn a_clicked_ring_reads_only_its_account() {
        let held = Arc::new(Semaphore::new(1));
        let backend = Broken {
            demo: Arc::new(Demo::new()),
            hangs: false,
            held: Some(held.clone()),
        };
        let (service_, pictures) = open(move || Some(Arc::new(backend)));
        until(&pictures, settled);
        send(
            &service_,
            serde_json::json!({"do": "refreshAccount", "id": "codex"}),
        );
        let picture = until(&pictures, |p| {
            account(p, "codex").unwrap()["refreshing"] == true
        });
        assert_eq!(
            account(&picture, "claudeCode").unwrap()["refreshing"],
            false
        );
        held.add_permits(1);
        until(&pictures, |p| {
            account(p, "codex").unwrap()["refreshing"] == false
        });
    }

    #[test]
    fn records_that_break_are_said_so() {
        let (service_, pictures) = open(|| Broken::open(false));
        until(&pictures, settled);
        send(
            &service_,
            serde_json::json!({"do": "card", "id": "claudeCode"}),
        );
        until(&pictures, |p| {
            account(p, "claudeCode").unwrap()["history"]["message"] == "Couldn't read the history."
        });
    }

    #[test]
    fn closing_does_not_wait_for_a_read_that_never_ends() {
        let (service, pictures) = open(|| Broken::open(true));
        let picture = until(&pictures, |p| p["refreshing"] == true);
        assert_eq!(account(&picture, "zai").unwrap()["message"], "Loading…");
        let closing = std::time::Instant::now();
        drop(service);
        assert!(closing.elapsed() < Duration::from_secs(5));
    }
}
