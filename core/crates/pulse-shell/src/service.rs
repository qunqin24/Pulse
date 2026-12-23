//! Keeps the readings current on a thread of its own and tells the window
//! whenever what it shows has changed.
use crate::{
    backend::Backend,
    demo::Demo,
    history::{self, History},
    options::{self, ChoiceView, Kind, Listed, OptionView, Pages},
    view::{self, Choices, Needs, Picture, RailView, ServiceView, Teller},
    words::Words,
};
use pulse_engine::{
    usage_cache::UsageCache,
    usage_store::{BoxFetch, StoreSettings, UsageServices, UsageStore},
};
use pulse_host::Host;
use pulse_model::{
    AccountKey, ProviderId, ProviderUsage, State, Unavailability, WindowClockDirection,
};
use pulse_native::settings::Settings;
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

/// Providers with no way to sign in on Windows yet: on the Mac, Pulse signs in
/// to them itself or reads a browser's storage.
const NOT_OFFERED: [ProviderId; 3] = [
    ProviderId::Copilot,
    ProviderId::GrokBot,
    ProviderId::JetBrainsAI,
];

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    /// A Windows culture name, such as `zh-CN`.
    pub culture: String,
    pub clock24: bool,
    /// Sample data instead of this computer's accounts.
    pub demo: bool,
}

// No Debug: a key passes through here.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    /// The window has been opened.
    Looked,
    Refresh,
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
    /// An account's card has been opened.
    Card {
        id: String,
    },
    /// The rings were dragged to another place.
    Rail {
        left: bool,
        along: f64,
        screen: Option<String>,
    },
}

type Answered = Arc<Mutex<BTreeSet<String>>>;
type Histories = Arc<Mutex<std::collections::HashMap<ProviderId, History>>>;

/// Reads on the runtime and wakes the loop, since the store does not wait for
/// a read by itself.
struct Reads {
    backend: Arc<dyn Backend>,
    done: Arc<Notify>,
    answered: Answered,
}

impl UsageServices for Reads {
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

fn store_settings(settings: &Settings) -> StoreSettings {
    let known: Vec<AccountKey> = settings
        .enabled_accounts()
        .into_iter()
        .filter(|account| account.provider != ProviderId::PulseExtension)
        .collect();
    let (first, extra): (Vec<_>, Vec<_>) = known.into_iter().partition(AccountKey::is_primary);
    let mut store = StoreSettings::new(first);
    store.refresh_interval = settings.fixed_interval().map(|seconds| seconds as f64);
    for account in extra {
        store = store.with_extra_account(account);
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

struct Core {
    backend: Arc<dyn Backend>,
    store: UsageStore,
    clock: Arc<dyn Clock>,
    /// Windows' own language, used until another is chosen.
    culture: String,
    words: Words,
    clock24: bool,
    answered: Answered,
    detected: BTreeSet<&'static str>,
    save_failed: bool,
    histories: Histories,
    done: Arc<Notify>,
}

impl Core {
    fn new(backend: Arc<dyn Backend>, options: &Options, done: Arc<Notify>) -> Self {
        let answered = Answered::default();
        let clock = backend.clock();
        let settings = backend.settings();
        let mut store = UsageStore::new(
            store_settings(&settings),
            Arc::new(Reads {
                backend: backend.clone(),
                done: done.clone(),
                answered: answered.clone(),
            }),
            UsageCache::new(backend.storage()),
            clock.clone(),
        );
        for saved in &settings.accounts {
            if let Some(key) = saved.key() {
                store.set_pinned_window(&key, saved.pinned_window.as_deref());
            }
        }
        let mut core = Self {
            backend,
            store,
            clock,
            words: Words::new(options::language(&settings).unwrap_or(&options.culture)),
            culture: options.culture.clone(),
            clock24: options.clock24,
            answered,
            detected: BTreeSet::new(),
            save_failed: false,
            histories: Histories::default(),
            done,
        };
        core.detect();
        core
    }

    fn detect(&mut self) {
        self.detected = ProviderId::ALL
            .iter()
            .filter(|provider| self.backend.is_detected(**provider))
            .map(|provider| provider.raw())
            .collect();
    }

    fn forget_answer(&self, account: &AccountKey) {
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
            && history::is_kept(account.provider)
    }

    /// One of Pulse's own settings.
    fn set(&mut self, id: &str, value: &str) {
        if id == "resetOrder" {
            self.save_failed = !self.backend.choose(&|settings| {
                settings
                    .accounts
                    .sort_by_key(|saved| usual_place(saved.key()));
            });
            return;
        }
        // Tried first, so that nonsense is not written to the file.
        if !options::put(&mut self.backend.settings(), id, value) {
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
            "move" => backend.choose(&|settings| {
                options::move_account(settings, &account.id(), value == "up");
            }),
            _ => return,
        };
        self.save_failed = !done;
    }

    fn obey(&mut self, command: Command) {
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
            other => other,
        };
        let (id, saved) = match &command {
            Command::Looked => {
                self.detect();
                self.store.note_looked();
                return;
            }
            Command::Refresh => {
                self.store.refresh(false);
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
                }
                return;
            }
            Command::Rail {
                left,
                along,
                screen,
            } => {
                let along = if along.is_finite() {
                    along.clamp(0., 1.)
                } else {
                    0.5
                };
                self.save_failed = !self.backend.choose(&|settings| {
                    settings.rail.left = *left;
                    settings.rail.along = Some(along);
                    settings.rail.screen.clone_from(screen);
                });
                return;
            }
            Command::Set { .. } => return,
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

    fn picture(&self) -> Picture {
        let settings = self.backend.settings();
        let teller = Teller {
            words: &self.words,
            now: self.clock.now(),
            zone: self.clock.zone(),
            clock24: self.clock24,
            choices: Choices {
                remaining: settings.look.shows_remaining,
                warning: options::warning(&settings),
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
        };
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
        let histories = lock(&self.histories).clone();
        let unread = History::default();
        let accounts: Vec<_> = readings
            .iter()
            .filter_map(|(usage, pin)| {
                let meta = registry::lookup(usage.provider())?.meta();
                let label = settings
                    .account(&usage.account)
                    .map(|saved| saved.label.trim().to_owned())
                    .filter(|label| !label.is_empty());
                let name = label.unwrap_or_else(|| meta.display_name.to_owned());
                let history = self
                    .keeps_history(&usage.account, &settings)
                    .then(|| histories.get(&usage.provider()).unwrap_or(&unread));
                let mut account =
                    teller.account(usage, name, meta.icon_resource, pin.as_deref(), history);
                account.refreshing = self.store.is_refreshing_account(&usage.account);
                Some(account)
            })
            .collect();
        let tray = view::tray(&readings, teller.choices);
        let tooltip = tray
            .as_ref()
            .and_then(|tray| accounts.iter().find(|account| account.id == tray.account))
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
            labels: labels(&self.words),
            notice: notice.map(|text| self.words.say(text)),
            refreshing: self.store.is_refreshing(),
            rail: rail(&settings),
            pages: self.pages(&settings, &accounts).all(),
            tooltip,
            tray,
            accounts,
            services: self.services(&settings, &teller, &readings),
        }
    }

    fn pages<'a>(&'a self, settings: &'a Settings, accounts: &[view::AccountView]) -> Pages<'a> {
        let order: Vec<usize> = settings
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
                    icon: account.icon.to_owned(),
                })
                .collect(),
            reordered: !order.is_sorted(),
            version: include_str!("../../../../VERSION").trim(),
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
            .filter_map(|provider| self.service(provider.meta(), settings, teller, readings))
            .collect();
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
        settings: &Settings,
        teller: &Teller,
        readings: &[(ProviderUsage, Option<String>)],
    ) -> Vec<OptionView> {
        let account = AccountKey::primary(meta.id);
        let entry = settings.account(&account);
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
            note: self
                .detected
                .contains(meta.id.raw())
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
        let reading = readings.iter().find(|(usage, _)| usage.account == account);
        if let Some((usage, pin)) = reading.filter(|(usage, _)| usage.windows.len() > 1) {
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
            rows.push(OptionView {
                note: Some(self.words.say("Which limit the rail's ring tracks.")),
                choices,
                ..row(
                    "ring",
                    Kind::Choice,
                    "loader",
                    "Ring shows",
                    pinned.cloned().unwrap_or_default(),
                )
            });
        }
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
                        .site(&account)
                        .map(|site| site.id.to_owned())
                        .unwrap_or_default(),
                )
            });
        }
        rows
    }

    fn service(
        &self,
        meta: &'static pulse_providers::ProviderMeta,
        settings: &Settings,
        teller: &Teller,
        readings: &[(ProviderUsage, Option<String>)],
    ) -> Option<ServiceView> {
        if NOT_OFFERED.contains(&meta.id) {
            return None;
        }
        let account = AccountKey::primary(meta.id);
        let site = self.backend.site(&account);
        let (needs, note) = match &meta.credential {
            Credential::BrowserStorage { .. } => return None,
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
        let saved = (needs != Needs::Login && self.backend.has_key(&account)).then(|| {
            self.words.say(if needs == Needs::Cookie {
                "Cookie saved"
            } else {
                "API key saved"
            })
        });
        let entry = settings.account(&account);
        Some(ServiceView {
            id: account.id(),
            name: meta.display_name.to_owned(),
            icon: meta.icon_resource,
            enabled: entry.is_some_and(|entry| entry.enabled),
            api: matches!(meta.billing, Billing::Api),
            rows: self.account_rows(meta, settings, teller, readings),
            needs,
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
        self.store
            .timer()
            .and_then(|timer| (timer.deadline - self.clock.now()).to_std().ok())
            .map_or(LONGEST_WAIT, |wait| wait.min(LONGEST_WAIT))
            // A timer that is already due is taken by `tick` straight away.
            .max(Duration::from_millis(20))
    }
}

/// Where Pulse lists a provider until the user moves it.
fn usual_place(account: Option<AccountKey>) -> usize {
    account
        .and_then(|account| {
            registry::ALL
                .iter()
                .position(|provider| provider.meta().id == account.provider)
        })
        .unwrap_or(usize::MAX)
}

pub fn rail(settings: &Settings) -> RailView {
    let (rail, look) = (&settings.rail, &settings.look);
    RailView {
        shown: !rail.hidden,
        left: rail.left,
        along: rail.along.unwrap_or(0.5),
        screen: rail.screen.clone(),
        size: options::scale(settings),
        spacing: options::spacing(settings),
        round: look.round_ends,
        light: look.light,
        moves: !look.still_rings,
        segmented: !look.continuous_bars,
        figures: !look.hides_figures,
        label_above: look.label_above,
        clock: look.window_clock,
        hides_in_full_screen: !rail.stays_in_full_screen,
        hides_from_capture: rail.hides_from_capture,
        collapses: rail.collapses,
        follows_pointer: rail.follows_pointer,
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
        labels: labels(words),
        notice: Some(words.say("Pulse can't open its data folder.")),
        refreshing: false,
        rail: RailView {
            shown: false,
            ..rail(&Settings::default())
        },
        pages: Vec::new(),
        tooltip: "Pulse".into(),
        tray: None,
        accounts: Vec::new(),
        services: Vec::new(),
    }
}

async fn run(
    backend: Option<Arc<dyn Backend>>,
    options: Options,
    mut commands: mpsc::UnboundedReceiver<Command>,
    tell: impl Fn(&str),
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
    core.store.refresh(false);
    let mut told = String::new();
    loop {
        core.store.drive();
        if let Ok(text) = serde_json::to_string(&core.picture()) {
            if text != told {
                tell(&text);
                told = text;
            }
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
    core.store.stop();
}

/// Runs until it is dropped, which waits for the thread to end.
pub struct Service {
    commands: Option<mpsc::UnboundedSender<Command>>,
    thread: Option<JoinHandle<()>>,
}

impl Service {
    /// `tell` is given the whole picture as JSON, on the service's own thread.
    pub fn start(options: Options, tell: impl Fn(&str) + Send + 'static) -> Option<Self> {
        let demo = options.demo;
        Self::over(
            move || {
                if demo {
                    Some(Arc::new(Demo::new()))
                } else {
                    Host::open().map(|host| Arc::new(host) as Arc<dyn Backend>)
                }
            },
            options,
            tell,
        )
    }

    fn over(
        backend: impl FnOnce() -> Option<Arc<dyn Backend>> + Send + 'static,
        options: Options,
        tell: impl Fn(&str) + Send + 'static,
    ) -> Option<Self> {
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
    use crate::backend::Read;
    use pulse_engine::{prompt_cache::PromptCache, usage_ledger::UsageLedger};
    use pulse_native::settings::Account;
    use pulse_platform::Storage;
    use pulse_providers::Site;
    use serde_json::Value;
    use std::sync::mpsc::{Receiver, channel};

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
                demo: true,
            },
            move |text| {
                let _ = send.send(serde_json::from_str(text).unwrap());
            },
        )
        .unwrap();
        (service, pictures)
    }

    fn until(pictures: &Receiver<Value>, wanted: impl Fn(&Value) -> bool) -> Value {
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

    #[test]
    fn the_sample_accounts_fill_the_window() {
        let (_service, pictures) = open(|| Some(Arc::new(Demo::new())));
        let picture = until(&pictures, settled);
        assert_eq!(picture["accounts"].as_array().unwrap().len(), 5);
        assert_eq!(picture["accounts"][0]["name"], "Codex");
        assert_eq!(picture["accounts"][0]["figure"], "86%");
        assert_eq!(picture["accounts"][3]["figure"], "¥42.50");
        assert_eq!(picture["tray"]["account"], "claudeCode");
        assert_eq!(picture["tray"]["tone"], "spent");
        assert_eq!(picture["tooltip"], "Pulse · Claude Code 100%");
        assert_eq!(picture["notice"], "Sample data");
        // Those in use lead the list, in the order of the rings.
        for index in 0..5 {
            assert_eq!(
                picture["services"][index]["id"],
                picture["accounts"][index]["id"]
            );
        }
        assert_eq!(picture["services"][5]["enabled"], false);
        assert_eq!(
            option(&picture, "codex", "enabled")["note"],
            "Detected on this PC"
        );
        assert!(option(&picture, "zai", "enabled")["note"].is_null());
        assert!(
            picture["services"]
                .as_array()
                .unwrap()
                .iter()
                .all(|service| service["id"] != "copilot" && service["id"] != "windsurf")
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

        for id in ["codex", "claudeCode", "kimiCode", "deepSeek", "zai"] {
            send(
                &service_,
                serde_json::json!({"do": "enable", "id": id, "on": false}),
            );
        }
        let picture = until(&pictures, |p| p["accounts"].as_array().unwrap().is_empty());
        assert!(picture["tray"].is_null());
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
    }
    impl Broken {
        fn open(hangs: bool) -> Option<Arc<dyn Backend>> {
            let demo = Arc::new(Demo::new());
            demo.change(&AccountKey::primary(ProviderId::Zai), &|zai| {
                zai.enabled = hangs;
            });
            Some(Arc::new(Self { demo, hangs }))
        }
    }
    impl Backend for Broken {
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
        fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch {
            match account.provider {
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
        assert!(account(&picture, "deepSeek").unwrap()["history"].is_null());
        assert!(account(&picture, "deepSeek").unwrap()["ring"].is_null());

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
        assert_eq!(history["rows"][2]["label"], "Prompt cache (1 hr)");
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
                "shown": true, "left": false, "along": 0.5, "screen": null,
                "size": 1., "spacing": 1., "round": false, "light": false, "moves": true,
                "segmented": true, "figures": true, "labelAbove": false, "clock": false,
                "hidesInFullScreen": true, "hidesFromCapture": false, "collapses": false,
                "followsPointer": false
            })
        );
        send(
            &service_,
            serde_json::json!({"do": "rail", "left": true, "along": 7, "screen": "two"}),
        );
        let picture = until(&pictures, |p| p["rail"]["left"] == true);
        assert_eq!(picture["rail"]["along"], 1.);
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
        assert_eq!(picture["rail"]["size"], 0.82);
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
        assert_eq!(picture["rail"]["size"], 0.82);
        assert_eq!(setting(&picture, "size")["name"], "整体大小");
        set("language", "system");
        until(&pictures, |p| p["language"] == "en");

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
    fn a_clicked_ring_reads_only_its_account() {
        let (service_, pictures) = open(|| Some(Arc::new(Demo::new())));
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
