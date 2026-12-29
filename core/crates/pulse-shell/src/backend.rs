//! What the window's state is worked out from: this computer, or sample data.
use crate::{
    extensions::{self, Found, Shelf},
    history, message, starter_tool,
    status_line::StatusLine,
    update_install::{PageOnly, Setup, Updater, installed},
    updates::{self, Release, Unanswered},
    utilities::monitor,
};
use pulse_engine::{
    CustomModelPrices, ModelPrices, PriceTable, console_history,
    money::{DisplayCurrency, ExchangeRateKeeper, ExchangeRates},
    outage_memory::Component,
    prompt_cache::PromptCache,
    recorded_http::RecordedHttp,
    response_log::Failure as Failed,
    service_history::{self, Service},
    service_status::{self, Feed, Source},
    usage_ledger::UsageLedger,
    usage_store::{BoxCredit, BoxFetch},
    window_primer::PrimerOutcome,
};
use pulse_host::{
    Host,
    browsers::{Installed, Outcome},
};
use pulse_model::{AccountKey, ProviderId};
use pulse_native::{
    browser,
    folders::{self, Tell, Watch},
    logins::{Failure, Front, Granted, Pages},
    machine::{self, Available},
    settings::{Account, Settings},
};
use pulse_platform::{Clock, Files, Paths, Storage};
use pulse_providers::QoderCreditDays;
use pulse_providers::{Site, hugging_face_token_file, registry};
use pulse_spend::readers::antigravity_folders as acp;
use pulse_spend::scan;
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
};

pub type Read<T> = Pin<Box<dyn Future<Output = T> + Send>>;
/// Asked just before the window starter runs its tool.
pub type MayStart = Arc<dyn Fn() -> bool + Send + Sync>;
pub type SignIn = Read<Result<Granted, Failure>>;

/// Told each agent before it is read, and None in between. False ends the read.
pub type GoesOn = Arc<dyn Fn(Option<scan::Progress>) -> bool + Send + Sync>;

/// One look at everything the agents on this computer recorded.
pub struct SpendJob {
    pub kept: Arc<Mutex<scan::Kept>>,
    /// Reads every store again, whatever is kept.
    pub afresh: bool,
    pub goes_on: GoesOn,
}

pub struct SpendRead {
    pub scanned: scan::Scanned,
    /// Without the user's own prices.
    pub published: PriceTable,
}

/// The account's records from its console. None when they could not be read.
async fn console_ledger(host: &Host, account: &AccountKey, console: String) -> Option<UsageLedger> {
    let read = if account.provider == ProviderId::DeepSeek {
        let settings = host.settings();
        let currency = settings
            .account(account)
            .and_then(|entry| entry.options.get("currency"))
            .and_then(|currency| currency.as_str());
        match console_history::deep_seek(host.env(), &console, currency).await {
            // Renewed from the browser once, as the balance is.
            console_history::Read::SignedOut => {
                let renewed = host.renew_console(account).await?;
                console_history::deep_seek(host.env(), &renewed, currency).await
            }
            read => read,
        }
    } else {
        console_history::open_code(host.env(), &console).await
    };
    match read {
        console_history::Read::Answered(ledger) => Some(*ledger),
        _ => None,
    }
}

pub trait Backend: Send + Sync {
    fn settings(&self) -> Settings;
    /// Which utilities this PC can supply. May take a moment.
    fn utilities_available(&self) -> Available {
        Available::default()
    }
    /// Where the utilities' figures are read from.
    fn machine(&self) -> monitor::Factory {
        Box::new(machine::this_pc)
    }
    /// Something the user should know from the start.
    fn notice(&self) -> Option<&'static str>;
    /// False when the change could not be saved, and so was not made.
    fn change(&self, account: &AccountKey, change: &dyn Fn(&mut Account)) -> bool;
    /// The same for a choice that belongs to no account.
    fn choose(&self, change: &dyn Fn(&mut Settings)) -> bool;
    /// The proxy has been changed.
    fn reconnect(&self) {}
    /// Where the tools on this computer keep their sessions. None for sample
    /// data.
    fn agent_files(&self) -> Option<(Arc<dyn Files>, Arc<dyn Paths>)> {
        None
    }
    /// What the last look at the extensions folder found.
    fn extensions(&self) -> Arc<Found>;
    /// Looks again. Runs nothing.
    fn scan_extensions(&self) {}
    fn extensions_folder(&self) -> String;
    /// Shows the extensions folder, or one extension's, in the file manager.
    fn open_extensions(&self, _: Option<&AccountKey>) -> bool {
        false
    }
    /// Tells what is written under one of those folders. None when it cannot
    /// be watched.
    fn watch(&self, _: &Path, _: Tell) -> Option<Watch> {
        None
    }
    fn site(&self, account: &AccountKey) -> Option<&'static Site>;
    fn has_key(&self, account: &AccountKey) -> bool;
    fn set_key(&self, account: &AccountKey, key: Option<&str>) -> bool;
    /// The provider's own app or tool has left its folder here.
    fn is_detected(&self, provider: ProviderId) -> bool;
    /// Pulse is signed in to the account itself.
    fn is_signed_in(&self, _: &AccountKey) -> bool {
        false
    }
    /// Signs in to an account of this provider. Dropped, it is cancelled.
    fn sign_in(self: Arc<Self>, _: ProviderId, _: Pages, _: Arc<dyn Front>) -> SignIn {
        Box::pin(async { Err(Failure::Unsupported) })
    }
    /// The Claude desktop app's cookies are on this PC, so that route can be
    /// offered.
    fn claude_desktop_available(&self) -> bool {
        false
    }
    /// Opens a page in the user's browser. May block for a moment.
    fn open_page(&self, _: &str) -> bool {
        false
    }
    /// Keeps what a sign-in brought. False when it could not be saved.
    fn keep(&self, _: &AccountKey, _: Granted) -> bool {
        false
    }
    /// Forgets an account's key or login. False when it is still there.
    fn forget(&self, _: &AccountKey) -> bool {
        false
    }
    /// The browsers an account's sign-in can be read from. None for one that
    /// is not read from a browser.
    fn browsers(self: Arc<Self>, _: AccountKey) -> Read<Option<Installed>> {
        Box::pin(async { None })
    }
    /// Looks for an account's sign-in in the browser chosen for it.
    fn read_browser(self: Arc<Self>, _: AccountKey) -> Read<Outcome<Option<String>>> {
        Box::pin(async { Outcome::NoBrowser })
    }
    /// Where the sign-in window may make its profiles. Empty with none.
    fn sign_in_folder(&self) -> String {
        String::new()
    }
    fn storage(&self) -> Arc<dyn Storage>;
    fn clock(&self) -> Arc<dyn Clock>;
    fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch;
    /// The year in review out of its season. None but for sample data.
    fn offers_a_year(&self, _today: chrono::NaiveDate) -> Option<i32> {
        None
    }
    /// Claude Code's status line on this computer. None for sample data.
    fn status_line(&self) -> Option<StatusLine> {
        None
    }
    /// Whether an export may write to the computer. Sample data never does.
    fn writes_files(&self) -> bool {
        false
    }
    /// The window starter's one message. None when nothing was run, which is
    /// all that sample data ever does.
    fn start_window(self: Arc<Self>, _: ProviderId, _: MayStart) -> Read<Option<PrimerOutcome>> {
        Box::pin(async { None })
    }
    /// Codex's limit reset credits, for the reminder before one expires.
    fn reset_credits(self: Arc<Self>) -> BoxCredit;
    /// Every component on a status page. None when it can't be read.
    fn service(self: Arc<Self>, feed: Feed) -> Read<Option<Vec<Component>>>;
    /// What the page shows for the provider, with its days, or why it could
    /// not be read. Asked for only while somebody is looking at it.
    fn status_page(self: Arc<Self>, _: Source) -> Read<Result<Vec<Service>, Failed>> {
        Box::pin(async { Err(Failed::NoRequest) })
    }
    /// What this computer recorded for a provider. None when it broke.
    fn ledger(self: Arc<Self>, provider: ProviderId) -> Read<Option<UsageLedger>>;
    fn qoder_credits(self: Arc<Self>) -> Read<Option<QoderCreditDays>> {
        Box::pin(async { None })
    }
    /// Antigravity's added folders, after `change`.
    fn antigravity_folders(&self, _: Option<acp::Change>) -> Result<Vec<PathBuf>, acp::Failure> {
        Ok(Vec::new())
    }
    /// Whether a console's sign-in is kept for this account.
    fn has_console(&self, _: &AccountKey) -> bool {
        false
    }
    fn set_console(&self, _: &AccountKey, _: Option<&str>) -> bool {
        false
    }
    fn prompt_cache(self: Arc<Self>, provider: ProviderId) -> Read<PromptCache>;
    /// The day's exchange rates, from what is kept while that is new enough.
    fn rates(self: Arc<Self>, _: DisplayCurrency) -> Read<Option<ExchangeRates>> {
        Box::pin(async { None })
    }
    /// None when it was ended, or broke.
    fn spend(self: Arc<Self>, _: SpendJob) -> Read<Option<SpendRead>> {
        Box::pin(async { None })
    }
    /// A release newer than `current` for Windows, None when up to date.
    fn latest_release(
        self: Arc<Self>,
        current: &'static str,
    ) -> Read<Result<Option<Release>, Unanswered>>;
    /// How a newer version is installed here.
    fn updater(self: Arc<Self>) -> Arc<dyn Updater> {
        Arc::new(PageOnly)
    }
    /// The version whose developer's message is due, having recorded this
    /// launch. Asked before anything else is written.
    fn message_due(&self) -> Option<String> {
        None
    }
    fn developer_message(
        self: Arc<Self>,
        _version: String,
        _language: &'static str,
    ) -> Read<Option<Vec<String>>> {
        Box::pin(async { None })
    }
}

/// Where Windows apps keep what Mac apps keep in Application Support. None for
/// a Mac application bundle.
fn place(path: &str, windows: bool) -> Option<PathBuf> {
    if !windows {
        return Some(path.into());
    }
    if path.contains(".app") {
        return None;
    }
    Some(match path.strip_prefix("Library/Application Support/") {
        Some(rest) => PathBuf::from("AppData/Roaming").join(rest),
        None => path.into(),
    })
}

/// What shows a provider's tool is here, where the Mac's list of paths doesn't
/// say: folders a variable moved, and ones Windows keeps elsewhere.
fn windows_places(paths: &dyn Paths, provider: ProviderId) -> Vec<PathBuf> {
    let moved = |tool: &str| paths.config(tool).map(PathBuf::from);
    let local = |name: &str| paths.local_data().map(|at| at.join(name));
    let found = match provider {
        ProviderId::ClaudeCode => moved("claude"),
        ProviderId::Codex => moved("codex"),
        ProviderId::Grok => moved("grok"),
        ProviderId::Gemini => moved("gemini").map(|at| at.join(".gemini")),
        ProviderId::HuggingFace => Some(hugging_face_token_file(paths)),
        ProviderId::NousPortal => local("hermes"),
        ProviderId::Zed => local("Zed/threads"),
        ProviderId::JetBrainsAI => paths.roaming_data().map(|at| at.join("JetBrains")),
        _ => None,
    };
    found.into_iter().collect()
}

impl Backend for Host {
    fn utilities_available(&self) -> Available {
        machine::available()
    }

    fn settings(&self) -> Settings {
        Host::settings(self)
    }
    fn notice(&self) -> Option<&'static str> {
        self.settings_unreadable.then_some(
            "Pulse's settings file can't be read. Until it is fixed, Pulse connects only through the system proxy.",
        )
    }
    fn change(&self, account: &AccountKey, change: &dyn Fn(&mut Account)) -> bool {
        self.change_account(account, change)
    }
    fn choose(&self, change: &dyn Fn(&mut Settings)) -> bool {
        self.save_change(change)
    }
    fn reconnect(&self) {
        Host::reconnect(self);
    }
    fn agent_files(&self) -> Option<(Arc<dyn Files>, Arc<dyn Paths>)> {
        let env = self.env();
        Some((env.files.clone(), env.paths.clone()))
    }
    fn watch(&self, folder: &Path, tell: Tell) -> Option<Watch> {
        folders::watch(folder, tell)
    }
    fn extensions(&self) -> Arc<Found> {
        self.env().runtime.shared::<Shelf>().found()
    }
    fn scan_extensions(&self) {
        let env = self.env();
        env.runtime.shared::<Shelf>().scan(env.paths.pulse_data());
    }
    fn extensions_folder(&self) -> String {
        let folder = self.env().paths.pulse_data().join(extensions::FOLDER);
        folder.to_string_lossy().into_owned()
    }
    /// The extensions folder is made when it is first asked for.
    fn open_extensions(&self, account: Option<&AccountKey>) -> bool {
        let folder = match account {
            Some(account) => match Backend::extensions(self).of(account) {
                Some(found) => found.folder.clone(),
                None => return false,
            },
            None => {
                let folder = self.env().paths.pulse_data().join(extensions::FOLDER);
                if std::fs::create_dir_all(&folder).is_err() {
                    return false;
                }
                folder
            }
        };
        pulse_native::extensions::open_folder(&folder)
    }
    fn site(&self, account: &AccountKey) -> Option<&'static Site> {
        Host::site(self, account)
    }
    fn has_key(&self, account: &AccountKey) -> bool {
        Host::has_key(self, account)
    }
    fn set_key(&self, account: &AccountKey, key: Option<&str>) -> bool {
        Host::set_key(self, account, key)
    }
    fn is_detected(&self, provider: ProviderId) -> bool {
        let Some(provider) = registry::lookup(provider) else {
            return false;
        };
        let env = self.env();
        provider
            .meta()
            .discovery_paths
            .iter()
            .filter_map(|path| place(path, cfg!(windows)))
            .map(|path| env.paths.home().join(path))
            .chain(windows_places(env.paths.as_ref(), provider.meta().id))
            .any(|path| env.files.exists(&path))
    }
    fn claude_desktop_available(&self) -> bool {
        Host::claude_desktop_available(self)
    }
    fn has_console(&self, account: &AccountKey) -> bool {
        self.console(account).is_some()
    }
    fn antigravity_folders(
        &self,
        change: Option<acp::Change>,
    ) -> Result<Vec<PathBuf>, acp::Failure> {
        acp::added(self.env(), change)
    }
    fn set_console(&self, account: &AccountKey, kept: Option<&str>) -> bool {
        if account.provider == ProviderId::OpenCodeGo {
            console_history::forget_open_code(self.env());
        }
        Host::set_console(self, account, kept)
    }
    fn is_signed_in(&self, account: &AccountKey) -> bool {
        Host::is_signed_in(self, account)
    }
    fn sign_in(
        self: Arc<Self>,
        provider: ProviderId,
        pages: Pages,
        front: Arc<dyn Front>,
    ) -> SignIn {
        Box::pin(async move { Host::sign_in(&self, provider, front.as_ref(), &pages).await })
    }
    fn open_page(&self, page: &str) -> bool {
        browser::open(page)
    }
    fn keep(&self, account: &AccountKey, granted: Granted) -> bool {
        Host::keep(self, account, granted)
    }
    fn forget(&self, account: &AccountKey) -> bool {
        Host::forget(self, account)
    }
    fn browsers(self: Arc<Self>, account: AccountKey) -> Read<Option<Installed>> {
        Box::pin(async move { Host::browsers(&self, &account).await })
    }
    fn read_browser(self: Arc<Self>, account: AccountKey) -> Read<Outcome<Option<String>>> {
        Box::pin(async move { Host::read_browser(&self, &account).await })
    }
    fn sign_in_folder(&self) -> String {
        let folder = self.env().paths.pulse_data().join("WebSignIn");
        folder.to_string_lossy().into_owned()
    }
    fn storage(&self) -> Arc<dyn Storage> {
        self.env().storage.clone()
    }
    fn clock(&self) -> Arc<dyn Clock> {
        self.env().clock.clone()
    }
    fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch {
        Box::pin(async move {
            if account.provider == ProviderId::PulseExtension {
                let found = Backend::extensions(self.as_ref());
                let proxy = Host::settings(&self).proxy.choice;
                let clock = self.env().clock.clone();
                return extensions::read(&found, account, &proxy, || clock.now()).await;
            }
            let http = RecordedHttp::over(self.env());
            let mut usage = self.read_over(account, None, http.clone()).await;
            // Held in memory until the next check, for the diagnostics.
            usage.responses = http.entries();
            usage
        })
    }
    fn reset_credits(self: Arc<Self>) -> BoxCredit {
        Box::pin(async move { Host::reset_credits(&self).await })
    }
    fn status_line(&self) -> Option<StatusLine> {
        let program = crate::options::integrations::program();
        Some(StatusLine::new(self.env().paths.as_ref(), &program))
    }
    fn writes_files(&self) -> bool {
        true
    }
    fn start_window(
        self: Arc<Self>,
        provider: ProviderId,
        may_start: MayStart,
    ) -> Read<Option<PrimerOutcome>> {
        Box::pin(async move { starter_tool::send(&self, provider, may_start).await })
    }
    fn service(self: Arc<Self>, feed: Feed) -> Read<Option<Vec<Component>>> {
        Box::pin(async move { service_status::current(self.env(), feed).await })
    }
    fn status_page(self: Arc<Self>, source: Source) -> Read<Result<Vec<Service>, Failed>> {
        Box::pin(async move { service_history::read(self.env(), &source).await })
    }
    fn qoder_credits(self: Arc<Self>) -> Read<Option<QoderCreditDays>> {
        Box::pin(async move { Host::qoder_credits(&self).await })
    }
    fn ledger(self: Arc<Self>, provider: ProviderId) -> Read<Option<UsageLedger>> {
        Box::pin(async move {
            let account = AccountKey::primary(provider);
            if let Some(console) = self.console(&account) {
                return console_ledger(&self, &account, console).await;
            }
            let prices = self
                .env()
                .runtime
                .shared::<ModelPrices>()
                .prices(self.env())
                .await;
            tokio::task::spawn_blocking(move || history::ledger(self.env(), provider, &prices))
                .await
                .ok()
        })
    }
    fn prompt_cache(self: Arc<Self>, provider: ProviderId) -> Read<PromptCache> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || history::prompt_cache(self.env(), provider))
                .await
                .unwrap_or_default()
        })
    }
    fn spend(self: Arc<Self>, job: SpendJob) -> Read<Option<SpendRead>> {
        Box::pin(async move {
            let env = self.env();
            let published = env
                .runtime
                .shared::<ModelPrices>()
                .published_prices(env)
                .await;
            tokio::task::spawn_blocking(move || {
                let env = self.env();
                let own = CustomModelPrices::load(env.storage.as_ref());
                let scanned = scan::scan(
                    env,
                    &history::variables(),
                    &env.runtime.shared::<scan::Readers>(),
                    &mut job.kept.lock().unwrap_or_else(PoisonError::into_inner),
                    &own.applying(&published),
                    job.afresh,
                    &*job.goes_on,
                )?;
                Some(SpendRead { scanned, published })
            })
            .await
            .ok()
            .flatten()
        })
    }
    fn rates(self: Arc<Self>, currency: DisplayCurrency) -> Read<Option<ExchangeRates>> {
        Box::pin(async move {
            let keeper = self
                .env()
                .runtime
                .shared::<tokio::sync::Mutex<ExchangeRateKeeper>>();
            let mut keeper = keeper.lock().await;
            keeper.refresh(self.env(), currency).await;
            keeper.kept.clone()
        })
    }
    fn latest_release(
        self: Arc<Self>,
        current: &'static str,
    ) -> Read<Result<Option<Release>, Unanswered>> {
        Box::pin(async move { updates::ask(self.env(), current).await })
    }
    fn updater(self: Arc<Self>) -> Arc<dyn Updater> {
        let paths = self.env().paths.clone();
        let here = cfg!(windows)
            && std::env::current_exe()
                .is_ok_and(|exe| installed(&exe, paths.local_data(), Path::exists));
        let setup = Setup::new(self, paths.pulse_data(), updates::VERSION, here);
        Arc::new(setup)
    }
    fn message_due(&self) -> Option<String> {
        let storage = self.env().storage.as_ref();
        // What a Pulse from before this feature would have left.
        let ran_before = [
            pulse_native::settings::FILE,
            pulse_engine::usage_cache::FILE,
            updates::FILE,
        ]
        .iter()
        .any(|file| storage.load(file).is_some());
        message::note_launch(storage, updates::VERSION, ran_before)
    }
    fn developer_message(
        self: Arc<Self>,
        version: String,
        language: &'static str,
    ) -> Read<Option<Vec<String>>> {
        Box::pin(async move { message::fetch(self.env(), &version, language).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::WindowsPaths;

    #[test]
    fn detection_follows_moved_and_local_folders() {
        let paths = WindowsPaths::new("/home/a", "/data").moved("codex", "/elsewhere");
        let places = |provider| windows_places(&paths, provider);
        assert_eq!(places(ProviderId::Codex), [PathBuf::from("/elsewhere")]);
        assert!(places(ProviderId::ClaudeCode).is_empty());
        assert_eq!(
            places(ProviderId::NousPortal),
            [PathBuf::from("/home/a/AppData/Local/hermes")]
        );
    }

    #[test]
    fn detection_looks_where_windows_keeps_things() {
        assert_eq!(place(".codex", true), Some(".codex".into()));
        assert_eq!(
            place(
                "Library/Application Support/Cursor/User/globalStorage/state.vscdb",
                true
            ),
            Some("AppData/Roaming/Cursor/User/globalStorage/state.vscdb".into())
        );
        assert_eq!(place("/Applications/Zed.app", true), None);
        assert!(place("/Applications/Zed.app", false).is_some());
    }
}
