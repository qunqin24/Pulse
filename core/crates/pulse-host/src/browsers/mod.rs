//! A sign-in read out of the browser the user already uses, when they ask for
//! it in a provider's settings.
//!
//! Only the provider's own site is looked at, and of that only what
//! `pulse_providers::browser_sessions` keeps for it; the rest is dropped here.
//! Nothing is copied, nothing is forced open, and nothing is written.
pub(crate) mod cookies;
mod level_db;
mod user_agent;

use crate::Host;
use cookies::{Cookie, Locked};
use pulse_model::{AccountKey, ProviderId, UsageSource};
use pulse_native::{
    browser_keys::{BrowserKeys, is_locked},
    settings::Account,
};
use pulse_providers::{
    Site,
    browser_sessions::{self, Live, Session},
};
use serde_json::json;
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Browser {
    Firefox,
    Chrome,
    Edge,
    Brave,
    Vivaldi,
}

impl Browser {
    pub const ALL: [Self; 5] = [
        Self::Firefox,
        Self::Chrome,
        Self::Edge,
        Self::Brave,
        Self::Vivaldi,
    ];

    /// As the Mac saves it.
    pub fn id(self) -> &'static str {
        match self {
            Self::Firefox => "firefox",
            Self::Chrome => "chrome",
            Self::Edge => "edge",
            Self::Brave => "brave",
            Self::Vivaldi => "vivaldi",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|browser| browser.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Firefox => "Firefox",
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Brave => "Brave",
            Self::Vivaldi => "Vivaldi",
        }
    }

    /// Windows names a program that opens addresses by a ProgID; some installs
    /// add a part of their own after it (`FirefoxURL-308046B0AF4A39CB`).
    fn from_prog_id(id: &str) -> Option<Self> {
        let name = id.split(['-', '.']).next()?;
        [
            ("FirefoxURL", Self::Firefox),
            ("ChromeHTML", Self::Chrome),
            ("MSEdgeHTM", Self::Edge),
            ("BraveHTML", Self::Brave),
            ("VivaldiHTM", Self::Vivaldi),
        ]
        .into_iter()
        .find_map(|(known, browser)| name.eq_ignore_ascii_case(known).then_some(browser))
    }

    /// The folder of a Chromium browser's profiles, in the local app data.
    fn user_data(self) -> Option<&'static str> {
        match self {
            Self::Firefox => None,
            Self::Chrome => Some("Google/Chrome/User Data"),
            Self::Edge => Some("Microsoft/Edge/User Data"),
            Self::Brave => Some("BraveSoftware/Brave-Browser/User Data"),
            Self::Vivaldi => Some("Vivaldi/User Data"),
        }
    }
}

/// Which browsers can be read for a provider, and which of them opens links.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Installed {
    pub browsers: Vec<Browser>,
    /// None when it is not one Pulse can read here.
    pub default: Option<Browser>,
}

/// What came of reading. The browser is the one asked.
pub enum Outcome<T> {
    Found(Browser, T),
    /// Not signed in there.
    Nothing,
    /// There is no browser to ask.
    NoBrowser,
    /// It is running and lets nobody else open its files.
    Locked(Browser),
    /// It keeps the cookies of this site closed to other programs.
    Closed(Browser),
}

impl<T> Outcome<T> {
    fn map<U>(self, change: impl FnOnce(T) -> U) -> Outcome<U> {
        match self {
            Self::Found(browser, found) => Outcome::Found(browser, change(found)),
            Self::Nothing => Outcome::Nothing,
            Self::NoBrowser => Outcome::NoBrowser,
            Self::Locked(browser) => Outcome::Locked(browser),
            Self::Closed(browser) => Outcome::Closed(browser),
        }
    }
}

/// The two folders the browsers keep their profiles in.
pub(crate) struct Browsers<'a> {
    pub roaming: Option<&'a Path>,
    pub local: Option<&'a Path>,
    pub keys: &'a dyn BrowserKeys,
}

impl Browsers<'_> {
    pub fn installed(&self, session: Session) -> Installed {
        let browsers: Vec<_> = Browser::ALL
            .into_iter()
            .filter(|browser| match session {
                Session::Cookies { .. } => !self.cookie_stores(*browser).is_empty(),
                // Firefox keeps these in another form, as on the Mac.
                Session::Stored { .. } | Session::Live { .. } => !self.storage(*browser).is_empty(),
            })
            .collect();
        let default = self
            .keys
            .opens_links()
            .and_then(|id| Browser::from_prog_id(&id))
            .filter(|browser| browsers.contains(browser));
        Installed { browsers, default }
    }

    /// The browser chosen, or the default one and no other.
    fn asked(&self, session: Session, chosen: Option<Browser>) -> Option<Browser> {
        let installed = self.installed(session);
        match chosen {
            Some(browser) => installed.browsers.contains(&browser).then_some(browser),
            None => installed.default,
        }
    }

    /// What is saved as if it had been pasted.
    pub fn sign_in(
        &self,
        provider: ProviderId,
        site: Option<&Site>,
        chosen: Option<Browser>,
    ) -> Outcome<String> {
        let Some(session) = browser_sessions::session(provider, site) else {
            return Outcome::Nothing;
        };
        let Some(browser) = self.asked(session, chosen) else {
            return Outcome::NoBrowser;
        };
        match session {
            Session::Cookies { host } => {
                let whole = browser_sessions::keeps_scope(provider, site);
                let shared = browser_sessions::shared(provider);
                self.cookies(browser, host, shared, whole, |rows| {
                    keep(browser.id(), provider, site, whole, rows)
                })
            }
            Session::Stored { origin } => self.stored(browser, &[origin], |values| {
                browser_sessions::stored(provider, values)
            }),
            // Never saved.
            Session::Live { .. } => Outcome::Nothing,
        }
    }

    /// A console's sign-in, as it is kept beside the key (`consoles.rs`).
    pub fn console(&self, provider: ProviderId, chosen: Option<Browser>) -> Outcome<String> {
        let Some(session) = browser_sessions::console(provider) else {
            return Outcome::Nothing;
        };
        let Some(browser) = self.asked(session, chosen) else {
            return Outcome::NoBrowser;
        };
        match session {
            Session::Cookies { host } => self.cookies(browser, host, None, false, console_header),
            Session::Stored { origin } => self.stored(browser, &[origin], |values| {
                let token = browser_sessions::console_token(values)?;
                Some(crate::consoles::kept_token(&token, Some(browser.id())))
            }),
            Session::Live { .. } => Outcome::Nothing,
        }
    }

    pub fn live(&self, provider: ProviderId, chosen: Option<Browser>) -> Outcome<Live> {
        let Some(session @ Session::Live { origins }) = browser_sessions::session(provider, None)
        else {
            return Outcome::Nothing;
        };
        let Some(browser) = self.asked(session, chosen) else {
            return Outcome::NoBrowser;
        };
        self.stored(browser, origins, |values| {
            browser_sessions::live(provider, values)
        })
    }

    /// Goes on to the next profile until one is signed in: the first may hold
    /// nothing but what a visit left.
    fn cookies(
        &self,
        browser: Browser,
        host: &str,
        shared: Option<Shared>,
        whole: bool,
        keep: impl Fn(&[Cookie]) -> Option<String>,
    ) -> Outcome<String> {
        let key = self
            .user_data(browser)
            .and_then(|folder| cookies::key(&folder, self.keys));
        let mut failed = Outcome::Nothing;
        for store in self.cookie_stores(browser) {
            let read = |host: &str| match browser {
                Browser::Firefox => cookies::firefox(&store, host),
                _ => cookies::chromium(&store, host, key.as_deref(), self.keys),
            };
            // From the same store, so two profiles' sign-ins are never mixed.
            let rows = read(host).and_then(|mut rows| {
                if let Some((domain, names)) = shared.filter(|_| !rows.is_empty()) {
                    rows.extend(
                        read(domain)?
                            .into_iter()
                            .filter(|row| is_shared(&row.host, &row.name, (domain, names)))
                            .filter(|row| row.value.is_some()),
                    );
                }
                Ok(rows)
            });
            let Ok(rows) = rows.map_err(|Locked| failed = Outcome::Locked(browser)) else {
                continue;
            };
            let closed = rows.iter().any(|row| row.value.is_none());
            // Of a whole session nobody can say which cookie signs in, so a
            // part of one is not taken for it.
            let kept = (!whole || !closed).then(|| keep(&rows)).flatten();
            if let Some(kept) = kept {
                return Outcome::Found(browser, kept);
            }
            if closed && matches!(failed, Outcome::Nothing) {
                failed = Outcome::Closed(browser);
            }
        }
        failed
    }

    fn stored<T>(
        &self,
        browser: Browser,
        origins: &[&str],
        accept: impl Fn(&BTreeMap<String, String>) -> Option<T>,
    ) -> Outcome<T> {
        let mut failed = Outcome::Nothing;
        for store in self.storage(browser) {
            for origin in origins {
                match level_db::values(&store, origin) {
                    Ok(values) => {
                        if let Some(found) = accept(&values) {
                            return Outcome::Found(browser, found);
                        }
                    }
                    Err(error) if is_locked(&error) => failed = Outcome::Locked(browser),
                    Err(_) => {}
                }
            }
        }
        failed
    }

    fn user_data(&self, browser: Browser) -> Option<PathBuf> {
        Some(self.local?.join(browser.user_data()?))
    }

    fn profiles(&self, browser: Browser) -> Vec<PathBuf> {
        if browser != Browser::Firefox {
            return self
                .user_data(browser)
                .map(|folder| {
                    folders(&folder, |name| {
                        name == "Default" || name.starts_with("Profile ")
                    })
                })
                .unwrap_or_default();
        }
        let usual = self
            .roaming
            .map(|folder| folder.join("Mozilla/Firefox/Profiles"));
        // The Store edition sees a roaming folder of its own.
        let store = self
            .local
            .map(|folder| {
                folders(&folder.join("Packages"), |name| {
                    name.starts_with("Mozilla.Firefox_")
                })
            })
            .unwrap_or_default()
            .into_iter()
            .map(|package| package.join("LocalCache/Roaming/Mozilla/Firefox/Profiles"));
        usual
            .into_iter()
            .chain(store)
            .flat_map(|profiles| folders(&profiles, |_| true))
            .collect()
    }

    fn cookie_stores(&self, browser: Browser) -> Vec<PathBuf> {
        let places: &[&str] = match browser {
            Browser::Firefox => &["cookies.sqlite"],
            _ => &["Network/Cookies", "Cookies"],
        };
        self.within(browser, places)
    }

    fn storage(&self, browser: Browser) -> Vec<PathBuf> {
        match browser {
            Browser::Firefox => Vec::new(),
            _ => self.within(browser, &["Local Storage/leveldb"]),
        }
    }

    fn within(&self, browser: Browser, places: &[&str]) -> Vec<PathBuf> {
        self.profiles(browser)
            .iter()
            .flat_map(|profile| places.iter().map(|place| profile.join(place)))
            .filter(|path| path.exists())
            .collect()
    }
}

/// The folders here with a name that fits, in the same order every time.
fn folders(parent: &Path, fits: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(&fits))
        .map(|entry| entry.path())
        .collect();
    found.sort();
    found
}

fn console_header(rows: &[Cookie]) -> Option<String> {
    let header: Vec<String> = rows
        .iter()
        .filter_map(|row| Some((row.name.as_str(), row.value.as_deref()?)))
        // Neither can be in a cookie, and either would change the header.
        .filter(|(name, value)| {
            ![name, value]
                .iter()
                .any(|text| text.contains(|c: char| c == ';' || c.is_control()))
        })
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    browser_sessions::console_cookies(&header.join("; "))
}

/// What the provider keeps of these cookies, as it is saved: a header, or for a
/// whole session every cookie with where it may be sent (`ImportedSession`).
fn keep(
    browser: &str,
    provider: ProviderId,
    site: Option<&Site>,
    whole: bool,
    rows: &[Cookie],
) -> Option<String> {
    let rows: Vec<(&Cookie, &str)> = rows
        .iter()
        .filter_map(|row| Some((row, row.value.as_deref()?)))
        // Neither can be in a cookie, and either would change the header.
        .filter(|(row, value)| {
            ![row.name.as_str(), value]
                .iter()
                .any(|text| text.contains(|c: char| c == ';' || c.is_control()))
        })
        .collect();
    let header: Vec<String> = rows
        .iter()
        .map(|(row, value)| format!("{}={value}", row.name))
        .collect();
    let kept = browser_sessions::keep(provider, site, &header.join("; "))?;
    if !whole {
        return Some(kept);
    }
    let names: HashSet<&str> = kept
        .split(';')
        .filter_map(|pair| Some(pair.split_once('=')?.0.trim()))
        .collect();
    let cookies: Vec<_> = rows
        .iter()
        .filter(|(row, _)| names.contains(row.name.as_str()))
        .map(|(row, value)| {
            let host = row.host.to_lowercase();
            json!({
                "name": row.name,
                "value": value,
                "domain": host.strip_prefix('.').unwrap_or(&host),
                "hostOnly": !host.starts_with('.'),
                "path": if row.path.is_empty() { "/" } else { &row.path },
                "secure": row.secure,
            })
        })
        .collect();
    Some(json!({"pulseSession": 1, "browser": browser, "cookies": cookies}).to_string())
}

/// A cookie of the sign-in window's own profile.
// No Debug: this is the secret itself.
pub struct WindowCookie {
    pub name: String,
    pub value: String,
    /// With a leading dot when subdomains share it.
    pub host: String,
    pub path: String,
    pub secure: bool,
}

/// A parent domain and the cookies taken from it (`browser_sessions::shared`).
type Shared = (&'static str, &'static [&'static str]);

/// The leading dot leaves out what the domain keeps to itself, and every other
/// subdomain's.
fn is_shared(host: &str, name: &str, (domain, names): Shared) -> bool {
    host.strip_prefix('.') == Some(domain) && names.contains(&name)
}

/// What Pulse's sign-in window was left holding, as it is saved: the same part
/// of it that a read from a browser keeps, by the same rules. None when nobody
/// signed in.
pub fn signed_in(
    provider: ProviderId,
    site: Option<&Site>,
    cookies: Vec<WindowCookie>,
    values: &BTreeMap<String, String>,
) -> Option<String> {
    let console = browser_sessions::session(provider, site).is_none();
    match browser_sessions::looked_for(provider, site)? {
        Session::Cookies { host } => {
            let under = format!(".{host}");
            let rows: Vec<Cookie> = cookies
                .into_iter()
                .filter(|cookie| {
                    cookie.host == host
                        || cookie.host.ends_with(&under)
                        || browser_sessions::shared(provider)
                            .is_some_and(|shared| is_shared(&cookie.host, &cookie.name, shared))
                })
                .filter(|cookie| !cookie.value.is_empty())
                .map(|cookie| Cookie {
                    name: cookie.name,
                    value: Some(cookie.value),
                    host: cookie.host,
                    path: cookie.path,
                    secure: cookie.secure,
                })
                .collect();
            if console {
                return console_header(&rows);
            }
            let whole = browser_sessions::keeps_scope(provider, site);
            // The window is Edge's engine, which is what a site is told when it
            // asks for the browser the session came from.
            keep(Browser::Edge.id(), provider, site, whole, &rows)
        }
        // No browser is named, so it is never renewed from one: that may be
        // another account.
        Session::Stored { .. } if console => browser_sessions::console_token(values)
            .map(|token| crate::consoles::kept_token(&token, None)),
        Session::Stored { .. } => browser_sessions::stored(provider, values),
        Session::Live { .. } => None,
    }
}

impl Host {
    /// Runs away from the readings: this opens another program's databases.
    pub(crate) async fn with_browsers<T: Send + 'static>(
        &self,
        ask: impl FnOnce(Browsers) -> T + Send + 'static,
    ) -> Option<T> {
        let (paths, keys) = (self.env.paths.clone(), self.keys.clone());
        tokio::task::spawn_blocking(move || {
            ask(Browsers {
                roaming: paths.roaming_data(),
                local: paths.local_data(),
                keys: keys.as_ref(),
            })
        })
        .await
        .ok()
    }

    /// None for a provider that is not read from a browser.
    pub async fn browsers(&self, account: &AccountKey) -> Option<Installed> {
        let session = browser_sessions::looked_for(account.provider, self.site(account))?;
        self.with_browsers(move |browsers| browsers.installed(session))
            .await
    }

    pub(crate) fn chosen_browser(&self, account: &AccountKey) -> Option<Browser> {
        let id = self.settings().account(account)?.browser.clone()?;
        Browser::from_id(&id)
    }

    /// Looks for the account's sign-in in the browser chosen for it. Nothing is
    /// saved here: by the time this comes back it may no longer be wanted.
    pub async fn read_browser(&self, account: &AccountKey) -> Outcome<Option<String>> {
        let provider = account.provider;
        let (site, chosen) = (self.site(account), self.chosen_browser(account));
        self.with_browsers(move |browsers| {
            match browser_sessions::session(provider, site) {
                None => browsers.console(provider, chosen).map(Some),
                // Read again at every refresh, so there is nothing to keep.
                Some(Session::Live { .. }) => browsers.live(provider, chosen).map(|_| None),
                _ => browsers.sign_in(provider, site, chosen).map(Some),
            }
        })
        .await
        .unwrap_or(Outcome::Nothing)
    }

    /// The User-Agents of the browser a session was read from. A pasted one
    /// names none, and gets the browser a read would use now.
    pub(crate) async fn user_agents(&self, account: &AccountKey, session: &str) -> Vec<String> {
        let named = serde_json::from_str::<serde_json::Value>(session)
            .ok()
            .and_then(|saved| Browser::from_id(saved.get("browser")?.as_str()?));
        let browser = named.or_else(|| self.chosen_browser(account));
        self.with_browsers(move |browsers| {
            let default = || Browser::from_prog_id(&browsers.keys.opens_links()?);
            browser
                .or_else(default)
                .map(|browser| browsers.user_agents(browser))
        })
        .await
        .flatten()
        .unwrap_or_default()
    }

    /// Devin's session, as its site has it now.
    pub(crate) async fn live_sign_in(
        &self,
        account: &AccountKey,
        source: UsageSource,
        saved: &mut Account,
    ) -> Option<String> {
        let provider = account.provider;
        let session = browser_sessions::session(provider, None);
        if source == UsageSource::Tooling || !matches!(session, Some(Session::Live { .. })) {
            return None;
        }
        let chosen = self.chosen_browser(account);
        let found = self
            .with_browsers(move |browsers| browsers.live(provider, chosen))
            .await?;
        let Outcome::Found(_, live) = found else {
            return None;
        };
        saved.options.remove("accountID");
        if let Some(id) = live.account_id {
            saved.options.insert("accountID".into(), id.into());
        }
        Some(live.credential)
    }
}

#[cfg(test)]
mod tests;
