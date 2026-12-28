//! Puts the live pieces of `pulse-native` together into the `Env` the core
//! runs on. Apart from that crate because the providers build SQLite's C code,
//! which a Mac cannot check for Windows; `pulse-native` alone it can.
mod accounts;
mod app_logins;
pub mod browsers;
mod consoles;

use async_trait::async_trait;
use pulse_model::{AccountKey, ProviderId, ProviderUsage, State, Unavailability, UsageSource};
use pulse_native::{
    browser_keys::{BrowserKeys, SystemKeys},
    http::NativeHttp,
    paths::NativePaths,
    processes::NativeProcesses,
    proxy::{ProxyMode, ProxySettings},
    secrets::NativeSecrets,
    settings::{self, Account, Loaded, Settings},
    storage::NativeStorage,
    system,
};
use pulse_platform::{
    AccountCredentials, Command, Env, Http, LocalServer, Output, Paths, ProcessError,
    ProcessSession, Processes, SecretStore, StoredLogin,
    replay::offline,
    system::{SystemClock, SystemFiles},
};
use pulse_providers::{
    FetchContext, QoderCreditDays, Site, browser_sessions,
    codex_account::{self, CodexResetCreditsReading},
    fetch_qoder_credit_days, registry,
};
use std::{
    path::PathBuf,
    sync::{Arc, PoisonError, RwLock},
    time::Duration,
};

/// As on the Mac: longer than any provider's own limits, so it only ends a
/// read that is stuck.
const LONGEST_READ: Duration = Duration::from_secs(155);

/// The tools Pulse starts, which take the custom proxy from their environment.
struct Tools(RwLock<Arc<NativeProcesses>>);

impl Tools {
    fn over(proxy: &ProxySettings) -> Arc<NativeProcesses> {
        Arc::new(NativeProcesses {
            binaries: Default::default(),
            environment: proxy.process_environment(
                &std::env::vars_os()
                    .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
                    .collect(),
            ),
            offline: false,
        })
    }
    fn now(&self) -> Arc<NativeProcesses> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

#[async_trait]
impl Processes for Tools {
    async fn local_servers(&self, name: &str) -> Option<Vec<LocalServer>> {
        self.now().local_servers(name).await
    }
    fn network_offline(&self) -> bool {
        self.now().network_offline()
    }
    fn may_prompt(&self) -> bool {
        self.now().may_prompt()
    }
    fn find(&self, command: &str) -> Option<PathBuf> {
        self.now().find(command)
    }
    async fn run(&self, command: Command, timeout: Duration) -> Result<Output, ProcessError> {
        self.now().run(command, timeout).await
    }
    async fn start(&self, command: Command) -> Result<Box<dyn ProcessSession>, ProcessError> {
        self.now().start(command).await
    }
    async fn run_bounded(
        &self,
        command: Command,
        timeout: Duration,
        ceiling: usize,
        may_start: &(dyn Fn() -> bool + Send + Sync),
    ) -> Result<Output, ProcessError> {
        self.now()
            .run_bounded(command, timeout, ceiling, may_start)
            .await
    }
}

/// Where there is no way to seal a value, nothing is held and nothing is kept.
struct NoSecrets;

impl SecretStore for NoSecrets {
    fn get(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn set(&self, _: &str, _: Option<Vec<u8>>) {}
    fn login(&self, _: &AccountKey) -> StoredLogin {
        StoredLogin::Absent
    }
    fn renew(&self, _: &AccountKey, _: AccountCredentials) -> bool {
        false
    }
}

pub struct Host {
    settings: RwLock<Settings>,
    /// The file is there and could not be read, so its choices are unknown.
    pub settings_unreadable: bool,
    /// None on a system without a sealer.
    pub secrets: Option<Arc<NativeSecrets>>,
    folder: PathBuf,
    http: Arc<NativeHttp>,
    tools: Arc<Tools>,
    env: Env,
    /// What Windows holds for the browsers' own files.
    keys: Arc<dyn BrowserKeys>,
}

impl Host {
    pub fn open() -> Option<Self> {
        let paths = NativePaths::discover()?;
        let secrets = NativeSecrets::open(paths.pulse_data().to_owned());
        Some(Self::over(paths, secrets))
    }

    fn over(paths: NativePaths, secrets: Option<NativeSecrets>) -> Self {
        let folder = paths.pulse_data().to_owned();
        let loaded = settings::load(&folder);
        let settings_unreadable = matches!(loaded, Loaded::Unreadable);
        let settings = match loaded {
            Loaded::Read(settings) => *settings,
            Loaded::Missing => Settings::default(),
            Loaded::Unreadable => {
                // The proxy the user chose is unknown, so nothing may go out
                // directly until the file is put right.
                let mut settings = Settings::default();
                settings.proxy.choice.mode = ProxyMode::SystemRequired;
                settings
            }
        };
        let proxy: ProxySettings = settings.proxy.choice.clone();
        let secrets = secrets.map(Arc::new);

        let mut env = offline(paths.home().to_owned(), pulse_model::Instant::UNIX_EPOCH);
        env.app_version = include_str!("../../../../VERSION").trim().into();
        if let Some((name, version)) = system::version() {
            env.os_name = name;
            env.os_version = version;
        }
        env.clock = Arc::new(SystemClock);
        env.files = Arc::new(SystemFiles);
        env.paths = Arc::new(paths);
        env.storage = Arc::new(NativeStorage::new(folder.clone()));
        let tools = Arc::new(Tools(RwLock::new(Tools::over(&proxy))));
        env.processes = tools.clone();
        let http = Arc::new(NativeHttp::new(proxy));
        env.http = http.clone();
        env.secrets = match &secrets {
            Some(secrets) => secrets.clone(),
            None => Arc::new(NoSecrets),
        };
        Self {
            settings: RwLock::new(settings),
            settings_unreadable,
            secrets,
            folder,
            http,
            tools,
            env,
            keys: Arc::new(SystemKeys),
        }
    }

    /// Uses the proxy now in the settings, for requests and for tools alike.
    pub fn reconnect(&self) {
        let proxy = self.settings().proxy.choice;
        *self.tools.0.write().unwrap_or_else(PoisonError::into_inner) = Tools::over(&proxy);
        self.http.set_proxy(proxy);
    }

    /// The connection itself, for a file too large to hold in one reply.
    pub fn http(&self) -> &NativeHttp {
        &self.http
    }

    /// The runner of the tools, through the proxy now chosen.
    pub fn tools(&self) -> Arc<NativeProcesses> {
        self.tools.now()
    }

    pub fn env(&self) -> &Env {
        &self.env
    }

    pub fn settings(&self) -> Settings {
        self.settings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Changes the settings in memory only.
    pub fn change(&self, change: impl FnOnce(&mut Settings)) {
        change(
            &mut self
                .settings
                .write()
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    pub fn change_account(&self, key: &AccountKey, change: impl FnOnce(&mut Account)) -> bool {
        self.save_change(|settings| change(settings.entry(key)))
    }

    /// Changes the settings and the file. When the file cannot be written the
    /// change is undone, so what is shown is what is saved.
    pub fn save_change(&self, change: impl FnOnce(&mut Settings)) -> bool {
        let before = self.settings();
        self.change(change);
        let saved = settings::save(&self.folder, &self.settings());
        if !saved {
            self.change(|settings| *settings = before);
        }
        saved
    }

    pub fn has_key(&self, account: &AccountKey) -> bool {
        self.secrets.as_ref().is_some_and(|secrets| {
            secrets
                .key(account.provider, key_slot(account, self.site(account)))
                .is_some()
        })
    }

    /// The site chosen, else the provider's first. None for one without sites.
    pub fn site(&self, account: &AccountKey) -> Option<&'static Site> {
        let sites = registry::lookup(account.provider)?.meta().sites;
        let chosen = self
            .settings()
            .account(account)
            .and_then(|a| a.site.clone());
        sites
            .iter()
            .find(|site| Some(site.id) == chosen.as_deref())
            .or(sites.first())
    }

    /// Saves a key, or removes it when it is None or blank.
    pub fn set_key(&self, account: &AccountKey, key: Option<&str>) -> bool {
        let slot = key_slot(account, self.site(account));
        self.secrets
            .as_ref()
            .is_some_and(|secrets| secrets.set_key(account.provider, slot, key))
    }

    /// Reads one account now. `source` overrides the saved choice for this read.
    pub async fn read(&self, account: AccountKey, source: Option<UsageSource>) -> ProviderUsage {
        self.read_over(account, source, self.env.http.clone()).await
    }

    /// The same, with the provider's requests going through `http`. Renewing
    /// Pulse's own login does not, so its replies are never seen there.
    pub async fn read_over(
        &self,
        account: AccountKey,
        source: Option<UsageSource>,
        http: Arc<dyn Http>,
    ) -> ProviderUsage {
        let usage = self.read_once(account.clone(), source, http.clone()).await;
        let expired = usage.state
            == (State::Unavailable {
                reason: Unavailability::SessionExpired,
            });
        // With no key set the refresh loop notices an expired console sign-in
        // first, and should not wait for a history read.
        if expired
            && account.provider == ProviderId::DeepSeek
            && self.renew_console(&account).await.is_some()
        {
            return self.read_once(account, source, http).await;
        }
        usage
    }

    async fn read_once(
        &self,
        account: AccountKey,
        source: Option<UsageSource>,
        http: Arc<dyn Http>,
    ) -> ProviderUsage {
        let Some(provider) = registry::lookup(account.provider) else {
            return ProviderUsage::unavailable(account, Unavailability::NotConnected);
        };
        let mut saved = self
            .settings()
            .account(&account)
            .cloned()
            .unwrap_or_else(|| Account::new(&account));
        let site = self.site(&account);
        let chosen = source.unwrap_or_else(|| saved.source());
        let found = if account == AccountKey::primary(ProviderId::GrokBot) {
            self.grok_bot(&account, chosen, &mut saved).await
        } else {
            self.credential(&account, site, &mut saved).await
        };
        let credential = match found {
            Ok(credential) => credential,
            Err(reason) => return ProviderUsage::unavailable(account, reason),
        };
        let borrowed = saved.options.remove(app_logins::BORROWED).is_some();
        let source = chosen;
        let credential = match credential {
            None if account == AccountKey::primary(ProviderId::ClaudeCode) => {
                self.claude_desktop(source, &mut saved).await
            }
            None => self.live_sign_in(&account, source, &mut saved).await,
            pasted => pasted,
        };
        if let (true, Some(session)) = (provider.meta().sends_browser_user_agent, &credential) {
            let agents = self.user_agents(&account, session).await;
            saved.options.insert("userAgents".into(), agents.into());
        }
        // The console's sign-in goes beside the key, never instead of it,
        // unless it is the route chosen.
        let console = self.console(&account);
        let credential = match &console {
            Some(console) if source == UsageSource::BrowserSession => Some(console.clone()),
            _ if source == UsageSource::BrowserSession
                && browser_sessions::console(account.provider).is_some() =>
            {
                None
            }
            _ => credential,
        };
        if let Some(console) = console {
            saved.options.insert("console".into(), console.into());
        }
        let env = Env {
            http,
            ..self.env.clone()
        };
        let context = FetchContext {
            credential,
            server_address: saved.server_address.clone(),
            site,
            source,
            settings: &saved.options,
            env: &env,
            account: account.clone(),
        };
        let reading = tokio::time::timeout(LONGEST_READ, provider.fetch(context)).await;
        if account.provider == ProviderId::Codex && account.is_primary() {
            codex_account::shutdown(&self.env).await;
        }
        let refused = Unavailability::SignedOut;
        match reading {
            // The login refused was the editor's, which renews it itself.
            Ok(usage) if borrowed && usage.state == (State::Unavailable { reason: refused }) => {
                ProviderUsage::unavailable(account, Unavailability::CursorLoginExpired)
            }
            Ok(usage) => usage,
            Err(_) => ProviderUsage::unavailable(account, Unavailability::Unreachable),
        }
    }
}

impl Host {
    /// Qoder's credit history for the month, asked for its settings page.
    pub async fn qoder_credits(&self) -> Option<QoderCreditDays> {
        let account = AccountKey::primary(ProviderId::Qoder);
        let site = self.site(&account);
        let cookie = self
            .secrets
            .as_ref()?
            .key(account.provider, key_slot(&account, site))?;
        let read = fetch_qoder_credit_days(&self.env, &cookie, site);
        tokio::time::timeout(LONGEST_READ, read).await.ok()?
    }

    /// Codex's limit reset credits, from the same helper its limits may use.
    pub async fn reset_credits(&self) -> CodexResetCreditsReading {
        let reading =
            tokio::time::timeout(LONGEST_READ, codex_account::read_reset_credits(&self.env)).await;
        codex_account::shutdown(&self.env).await;
        reading.unwrap_or_default()
    }
}

/// Where an account's key is kept: a provider with several sites keeps one per
/// site, and an added account has an entry of its own.
pub fn key_slot<'a>(account: &'a AccountKey, site: Option<&'a Site>) -> Option<&'a str> {
    if account.is_primary() {
        site.map(|site| site.id)
    } else {
        Some(account.slot.as_str())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use pulse_model::State;
    use pulse_native::secrets::Sealer;
    use std::{
        io::{Read, Write},
        path::Path,
    };

    /// Not encryption: it only shows that the store is used.
    struct Flipped;
    impl Sealer for Flipped {
        fn seal(&self, plain: &[u8], _: &str) -> Option<Vec<u8>> {
            Some(plain.iter().map(|byte| !byte).collect())
        }
        fn open(&self, sealed: &[u8], purpose: &str) -> Option<Vec<u8>> {
            self.seal(sealed, purpose)
        }
    }

    pub(crate) fn host(folder: &Path, settings: &str) -> Host {
        std::fs::write(folder.join(settings::FILE), settings).unwrap();
        Host::over(
            NativePaths::new(folder.to_owned(), folder.to_owned(), Default::default()),
            Some(NativeSecrets::with_sealer(
                folder.to_owned(),
                Box::new(Flipped),
            )),
        )
    }

    #[test]
    fn an_unreadable_settings_file_never_leads_to_a_direct_connection() {
        let folder = tempfile::tempdir().unwrap();
        let host = host(folder.path(), "{ not json");
        assert!(host.settings_unreadable);
        assert_eq!(host.settings().proxy.choice.mode, ProxyMode::SystemRequired);
    }

    #[test]
    fn each_site_and_each_added_account_has_its_own_key() {
        let folder = tempfile::tempdir().unwrap();
        let host = host(folder.path(), "{}");
        let first = AccountKey::primary(ProviderId::Helmcode);
        let site = host.site(&first);
        assert!(site.is_some());
        assert_eq!(key_slot(&first, site), site.map(|site| site.id));
        let added: AccountKey = "helmcode#work".parse().unwrap();
        assert_eq!(key_slot(&added, site), Some("work"));
        let plain = AccountKey::primary(ProviderId::DeepSeek);
        assert_eq!(key_slot(&plain, host.site(&plain)), None);
    }

    /// From the settings file and the saved key to a reading, over a socket.
    #[tokio::test]
    async fn a_reading_comes_back_from_a_server() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        let served = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut asked = Vec::new();
            let mut buffer = [0; 1024];
            while !asked.windows(4).any(|end| end == b"\r\n\r\n") {
                let n = stream.read(&mut buffer).unwrap();
                assert!(n > 0);
                asked.extend_from_slice(&buffer[..n]);
            }
            let body = r#"{"providers":{"a":{"quota_groups":{"g":{"remaining_percent":75}}}}}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            String::from_utf8(asked).unwrap()
        });
        let folder = tempfile::tempdir().unwrap();
        let host = host(
            folder.path(),
            &format!(
                r#"{{"accounts":[{{"id":"llmProxy","enabled":true,"serverAddress":"http://{address}"}}]}}"#
            ),
        );
        let account = AccountKey::primary(ProviderId::LlmProxy);
        assert!(host.set_key(&account, Some(" fake-key \n")));
        let usage = host.read(account, None).await;
        let asked = served.join().unwrap().to_ascii_lowercase();
        assert!(asked.contains("authorization: bearer fake-key\r\n"));
        assert!(matches!(usage.state, State::Live), "{:?}", usage.state);
        assert_eq!(usage.windows[0].used_fraction, 0.25);
    }

    #[tokio::test]
    async fn without_a_key_nothing_is_sent() {
        let folder = tempfile::tempdir().unwrap();
        let usage = host(folder.path(), "{}")
            .read(AccountKey::primary(ProviderId::DeepSeek), None)
            .await;
        assert!(matches!(usage.state, State::Unavailable { .. }));
    }

    /// Answers without a network, and keeps what was asked.
    #[derive(Default)]
    struct Heard(std::sync::Mutex<Vec<String>>);

    #[async_trait::async_trait]
    impl Http for Heard {
        async fn send(
            &self,
            request: pulse_platform::Request,
        ) -> Result<pulse_platform::Response, Unavailability> {
            self.0.lock().unwrap().push(request.url);
            Err(Unavailability::Unreachable)
        }
    }

    #[tokio::test]
    async fn a_read_can_be_listened_to() {
        let folder = tempfile::tempdir().unwrap();
        let host = host(folder.path(), "{}");
        let account = AccountKey::primary(ProviderId::DeepSeek);
        assert!(host.set_key(&account, Some("made-up")));
        let heard = Arc::new(Heard::default());
        let usage = host.read_over(account, None, heard.clone()).await;
        assert!(matches!(usage.state, State::Unavailable { .. }));
        assert!(!heard.0.lock().unwrap().is_empty());
    }
}
