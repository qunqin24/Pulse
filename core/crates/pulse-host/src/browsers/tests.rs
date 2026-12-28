//! Every profile here is made up and written by hand in a temporary folder.
//! No real browser's files are ever opened.
use super::*;
use crate::tests::host;
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, params};
use sha2::{Digest, Sha256};
use std::sync::Arc;

const KEY: [u8; 32] = [7; 32];
const NONCE: [u8; 12] = [3; 12];

/// Stands in for Windows. Not encryption: it only shows what was asked of it.
struct Fake(&'static str);

impl BrowserKeys for Fake {
    fn unprotect(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        Some(sealed.iter().map(|byte| !byte).collect())
    }
    fn open(&self, key: &[u8], nonce: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        assert_eq!((key, nonce), (&KEY[..], &NONCE[..]));
        let body = sealed.strip_suffix(&[9; 16])?;
        Some(body.iter().map(|byte| !byte).collect())
    }
    fn opens_links(&self) -> Option<String> {
        (!self.0.is_empty()).then(|| self.0.to_owned())
    }
}

fn sealed(version: &[u8], plain: &[u8]) -> Vec<u8> {
    let body: Vec<u8> = plain.iter().map(|byte| !byte).collect();
    [version, &NONCE, &body, &[9; 16]].concat()
}

struct Computer {
    folder: tempfile::TempDir,
    keys: Fake,
}

impl Computer {
    fn new(opens_links: &'static str) -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
            keys: Fake(opens_links),
        }
    }
    fn path(&self, rest: &str) -> PathBuf {
        let path = self.folder.path().join(rest);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        path
    }
    fn ask<T>(&self, ask: impl FnOnce(Browsers) -> T) -> T {
        ask(Browsers {
            roaming: Some(&self.folder.path().join("Roaming")),
            local: Some(&self.folder.path().join("Local")),
            keys: &self.keys,
        })
    }
    fn sign_in(&self, provider: ProviderId, chosen: Option<Browser>) -> Outcome<String> {
        self.ask(|browsers| browsers.sign_in(provider, None, chosen))
    }

    fn firefox(&self, profile: &str, cookies: &[(&str, &str, &str)]) -> Connection {
        let db = Connection::open(self.path(&format!("{profile}/cookies.sqlite"))).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE moz_cookies (id INTEGER PRIMARY KEY, name TEXT, value TEXT,
                host TEXT, path TEXT, isSecure INTEGER);",
        )
        .unwrap();
        for (host, name, value) in cookies {
            db.execute(
                "INSERT INTO moz_cookies (name, value, host, path, isSecure)
                 VALUES (?1, ?2, ?3, '/', 1)",
                [name, value, host],
            )
            .unwrap();
        }
        db
    }

    fn chromium(&self, store: &str, cookies: &[(&str, &str, Vec<u8>)]) -> Connection {
        let key: Vec<u8> = KEY.iter().map(|byte| !byte).collect();
        let key = STANDARD.encode([&b"DPAPI"[..], &key].concat());
        let state = json!({"os_crypt": {"encrypted_key": key}}).to_string();
        let user_data = store.split_inclusive("User Data").next().unwrap();
        std::fs::write(self.path(&format!("{user_data}/Local State")), state).unwrap();
        let db = Connection::open(self.path(store)).unwrap();
        db.execute_batch(
            "CREATE TABLE cookies (host_key TEXT, name TEXT, value TEXT DEFAULT '',
                encrypted_value BLOB, path TEXT, is_secure INTEGER);",
        )
        .unwrap();
        for (host, name, value) in cookies {
            db.execute(
                "INSERT INTO cookies (host_key, name, encrypted_value, path, is_secure)
                 VALUES (?1, ?2, ?3, '/', 1)",
                params![host, name, value],
            )
            .unwrap();
        }
        db
    }
}

const OLLAMA: &str = "__Secure-session";
const FIREFOX: &str = "Roaming/Mozilla/Firefox/Profiles";
const EDGE: &str = "Local/Microsoft/Edge/User Data";
const CHROME: &str = "Local/Google/Chrome/User Data";

fn found<T>(outcome: Outcome<T>) -> Option<(Browser, T)> {
    match outcome {
        Outcome::Found(browser, found) => Some((browser, found)),
        _ => None,
    }
}

#[test]
fn links_are_opened_by_a_browser_pulse_knows() {
    for (id, browser) in [
        ("FirefoxURL-308046B0AF4A39CB", Some(Browser::Firefox)),
        ("FirefoxURL", Some(Browser::Firefox)),
        ("ChromeHTML", Some(Browser::Chrome)),
        ("ChromeHTML.ABCDEF", Some(Browser::Chrome)),
        ("MSEdgeHTM", Some(Browser::Edge)),
        ("BraveHTML", Some(Browser::Brave)),
        ("VivaldiHTM.ABC", Some(Browser::Vivaldi)),
        ("AppXq0fevzme2pys62n3e0fbqa7peapykr8v", None),
        ("ChromiumHTM", None),
        ("", None),
    ] {
        assert_eq!(Browser::from_prog_id(id), browser, "{id}");
    }
    for browser in Browser::ALL {
        assert_eq!(Browser::from_id(browser.id()), Some(browser));
    }
}

/// Every profile, the Store edition's folder too, and while Firefox runs: the
/// databases stay open here with their rows still in the write-ahead log.
#[test]
fn firefox_is_read_in_every_profile_while_it_runs() {
    let computer = Computer::new("FirefoxURL-308046B0AF4A39CB");
    let _first = computer.firefox(
        &format!("{FIREFOX}/aaaa.default"),
        &[
            ("ollama.com", "_ga", "made-up-visit"),
            ("notollama.com", OLLAMA, "somebody else's"),
        ],
    );
    assert!(matches!(
        computer.sign_in(ProviderId::OllamaCloud, None),
        Outcome::Nothing
    ));
    let store = "Local/Packages/Mozilla.Firefox_abc/LocalCache/Roaming/Mozilla/Firefox/Profiles";
    let _second = computer.firefox(
        &format!("{store}/bbbb.default-release"),
        &[
            (".ollama.com", OLLAMA, "made-up"),
            ("ollama.com", "_ga", "made-up-visit"),
        ],
    );
    let (browser, kept) = found(computer.sign_in(ProviderId::OllamaCloud, None)).unwrap();
    assert_eq!(browser, Browser::Firefox);
    assert_eq!(kept, format!("{OLLAMA}=made-up"));
}

#[test]
fn only_the_browser_asked_for_is_opened() {
    let computer = Computer::new("MSEdgeHTM");
    let _firefox = computer.firefox(
        &format!("{FIREFOX}/a.default"),
        &[("ollama.com", OLLAMA, "from-firefox")],
    );
    let edge = [("ollama.com", OLLAMA, sealed(b"v10", b"from-edge"))];
    let _edge = computer.chromium(&format!("{EDGE}/Default/Network/Cookies"), &edge);
    let read = |chosen| found(computer.sign_in(ProviderId::OllamaCloud, chosen)).unwrap();
    assert_eq!(read(None).0, Browser::Edge);
    assert_eq!(read(Some(Browser::Firefox)).0, Browser::Firefox);
    assert!(matches!(
        computer.sign_in(ProviderId::OllamaCloud, Some(Browser::Brave)),
        Outcome::NoBrowser
    ));

    let session = browser_sessions::session(ProviderId::OllamaCloud, None).unwrap();
    assert_eq!(
        computer.ask(|browsers| browsers.installed(session)),
        Installed {
            browsers: vec![Browser::Firefox, Browser::Edge],
            default: Some(Browser::Edge),
        }
    );
    // Another program opens links: nothing is guessed in its place.
    let other = Computer {
        keys: Fake("OperaStable"),
        ..computer
    };
    assert!(matches!(
        other.sign_in(ProviderId::OllamaCloud, None),
        Outcome::NoBrowser
    ));
}

#[test]
fn chromium_values_open_with_the_user_s_own_key() {
    let hashed = [&Sha256::digest("ollama.com")[..], b"made-up"].concat();
    for (value, store) in [
        (sealed(b"v10", b"made-up"), "Default/Cookies"),
        (sealed(b"v11", b"made-up"), "Default/Network/Cookies"),
        (sealed(b"v10", &hashed), "Profile 2/Network/Cookies"),
    ] {
        let computer = Computer::new("ChromeHTML");
        let _db = computer.chromium(
            &format!("{CHROME}/{store}"),
            &[
                ("ollama.com", OLLAMA, value),
                ("ollama.com", "_ga", sealed(b"v10", b"visit")),
            ],
        );
        let kept = found(computer.sign_in(ProviderId::OllamaCloud, None)).unwrap();
        assert_eq!(kept, (Browser::Chrome, format!("{OLLAMA}=made-up")));
    }
}

/// Xiaomi's account cookie is on the parent domain: only that one is taken from
/// it, only from the profile that is signed in.
#[test]
fn a_named_cookie_of_the_parent_domain_comes_along() {
    let computer = Computer::new("FirefoxURL");
    let _visited = computer.firefox(&format!("{FIREFOX}/a"), &[(".mi.com", "userId", "other")]);
    let _signed_in = computer.firefox(
        &format!("{FIREFOX}/b"),
        &[
            ("mimo.mi.com", "mimo-mi-st_serviceToken", "made-up"),
            (".mi.com", "userId", "42"),
            (".mi.com", "passToken", "theirs"),
            ("shop.mi.com", "userId", "43"),
        ],
    );
    assert_eq!(
        found(computer.sign_in(ProviderId::XiaomiMiMo, None)),
        Some((
            Browser::Firefox,
            "mimo-mi-st_serviceToken=made-up; userId=42".to_owned()
        ))
    );
    let cookies = vec![
        window_cookie("mimo.mi.com", "mimo-mi-st_serviceToken", "made-up"),
        window_cookie("mi.com", "userId", "43"),
        window_cookie(".mi.com", "userId", "42"),
        window_cookie(".mi.com", "passToken", "theirs"),
    ];
    assert_eq!(
        signed_in(ProviderId::XiaomiMiMo, None, cookies, &BTreeMap::new()).as_deref(),
        Some("mimo-mi-st_serviceToken=made-up; userId=42")
    );
}

/// App-bound values are said to be closed, and never handed to anything.
#[test]
fn app_bound_cookies_stay_closed() {
    let computer = Computer::new("ChromeHTML");
    let store = format!("{CHROME}/Default/Network/Cookies");
    let db = computer.chromium(
        &store,
        &[
            ("ollama.com", OLLAMA, sealed(b"v20", b"made-up")),
            ("ollama.com", "_ga", sealed(b"v10", b"visit")),
        ],
    );
    assert!(matches!(
        computer.sign_in(ProviderId::OllamaCloud, None),
        Outcome::Closed(Browser::Chrome)
    ));
    // Not signed in anywhere else on this computer's account.
    assert!(matches!(
        computer.sign_in(ProviderId::XiaomiMiMo, None),
        Outcome::Nothing
    ));
    // Part of a whole session is not taken for the session.
    for (name, value) in [("a", sealed(b"v10", b"1")), ("b", sealed(b"v20", b"2"))] {
        db.execute(
            "INSERT INTO cookies (host_key, name, encrypted_value, path, is_secure)
             VALUES ('www.workbuddy.cn', ?1, ?2, '/', 1)",
            params![name, value],
        )
        .unwrap();
    }
    assert!(matches!(
        computer.sign_in(ProviderId::WorkBuddy, None),
        Outcome::Closed(Browser::Chrome)
    ));
    // The user's own key does not open: sealed for somebody else, or gone.
    db.execute(
        "UPDATE cookies SET encrypted_value = ?1",
        [sealed(b"v10", b"x")],
    )
    .unwrap();
    std::fs::write(computer.path(&format!("{CHROME}/Local State")), "{}").unwrap();
    assert!(matches!(
        computer.sign_in(ProviderId::OllamaCloud, None),
        Outcome::Closed(Browser::Chrome)
    ));
}

#[test]
fn a_locked_store_is_said_to_be_locked() {
    let computer = Computer::new("MSEdgeHTM");
    let edge = [("ollama.com", OLLAMA, sealed(b"v10", b"made-up"))];
    let db = computer.chromium(&format!("{EDGE}/Default/Network/Cookies"), &edge);
    db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE;")
        .unwrap();
    assert!(matches!(
        computer.sign_in(ProviderId::OllamaCloud, None),
        Outcome::Locked(Browser::Edge)
    ));
    drop(db);
    assert!(found(computer.sign_in(ProviderId::OllamaCloud, None)).is_some());
}

/// Saved with where each cookie may go, and read back by the provider's own
/// reader as the header its host gets.
#[test]
fn a_whole_session_keeps_where_each_cookie_goes() {
    let computer = Computer::new("FirefoxURL");
    let _db = computer.firefox(
        &format!("{FIREFOX}/a.default"),
        &[
            ("www.workbuddy.cn", "sid", "made-up"),
            (".workbuddy.cn", "shared", "made-up-too"),
            ("other.workbuddy.cn", "bad", "a;b"),
        ],
    );
    let (_, kept) = found(computer.sign_in(ProviderId::WorkBuddy, None)).unwrap();
    let kept: serde_json::Value = serde_json::from_str(&kept).unwrap();
    assert_eq!(
        kept,
        json!({"pulseSession": 1, "browser": "firefox", "cookies": [
            {"name": "sid", "value": "made-up", "domain": "www.workbuddy.cn",
             "hostOnly": true, "path": "/", "secure": true},
            {"name": "shared", "value": "made-up-too", "domain": "workbuddy.cn",
             "hostOnly": false, "path": "/", "secure": true},
        ]})
    );
}

#[test]
fn stored_values_come_from_chromium_browsers_only() {
    let computer = Computer::new("FirefoxURL");
    let _firefox = computer.firefox(&format!("{FIREFOX}/a.default"), &[]);
    let values = [
        ("devin_session_token", "made-up-token"),
        ("devin_auth1_token", "made-up-auth"),
        ("devin_account_id", "account"),
        ("devin_primary_org_id", "org"),
    ];
    let session = browser_sessions::session(ProviderId::Windsurf, None).unwrap();
    let Session::Stored { origin } = session else {
        unreachable!()
    };
    let log = level_db::tests::log_of(origin, &values);
    let store = computer.path(&format!(
        "{EDGE}/Profile 1/Local Storage/leveldb/000003.log"
    ));
    std::fs::write(&store, &log).unwrap();
    let installed = computer.ask(|browsers| browsers.installed(session));
    assert_eq!(installed.browsers, [Browser::Edge]);
    assert_eq!(installed.default, None);
    assert!(matches!(
        computer.sign_in(ProviderId::Windsurf, None),
        Outcome::NoBrowser
    ));
    let edge = Some(Browser::Edge);
    let (_, kept) = found(computer.sign_in(ProviderId::Windsurf, edge)).unwrap();
    assert!(kept.contains("made-up-token"));
    // One value short is not a sign-in.
    let log = level_db::tests::log_of(origin, &values[1..]);
    std::fs::write(&store, log).unwrap();
    assert!(matches!(
        computer.sign_in(ProviderId::Windsurf, edge),
        Outcome::Nothing
    ));
}

/// Devin's session is looked up for each reading, and is saved nowhere.
#[tokio::test]
async fn devin_s_session_is_read_each_time_and_never_kept() {
    let folder = tempfile::tempdir().unwrap();
    let settings = r#"{"accounts":[{"id":"devin","enabled":true,"browser":"edge"}]}"#;
    let mut host = host(folder.path(), settings);
    host.keys = Arc::new(Fake("ChromeHTML"));
    host.env.paths = Arc::new(pulse_platform::replay::WindowsPaths::new(
        folder.path(),
        folder.path().join("data"),
    ));
    let account = AccountKey::primary(ProviderId::Devin);
    let store = folder
        .path()
        .join("AppData/Local/Microsoft/Edge/User Data/Default/Local Storage/leveldb");
    std::fs::create_dir_all(&store).unwrap();
    let session = r#"{"token":"auth1_made-up-token-0001","userId":"user-1"}"#;
    let values = [
        ("auth1_session", session),
        ("devin_primary_org_id", "org-0123456789abcdef"),
    ];
    let log = level_db::tests::log_of("https://app.devin.ai", &values);
    std::fs::write(store.join("000003.log"), log).unwrap();

    let installed = host.browsers(&account).await.unwrap();
    assert_eq!(installed.browsers, [Browser::Edge]);
    assert!(matches!(
        host.read_browser(&account).await,
        Outcome::Found(Browser::Edge, None)
    ));
    let mut saved = Account::new(&account);
    saved.options.insert("accountID".into(), "earlier".into());
    let live = host
        .live_sign_in(&account, UsageSource::Automatic, &mut saved)
        .await
        .unwrap();
    assert!(live.starts_with("auth1_made-up-token-0001 "));
    assert_eq!(saved.options["accountID"], "user-1");
    assert!(!host.has_key(&account));
    // Only the app was asked for, or the default browser, which is not there.
    let tooling = host.live_sign_in(&account, UsageSource::Tooling, &mut saved);
    assert_eq!(tooling.await, None);
    host.change_account(&account, |account| account.browser = None);
    let default = host.live_sign_in(&account, UsageSource::Automatic, &mut saved);
    assert_eq!(default.await, None);
    // Another provider is never read from a browser on its own.
    let other = AccountKey::primary(ProviderId::OllamaCloud);
    let other = host.live_sign_in(&other, UsageSource::Automatic, &mut saved);
    assert_eq!(other.await, None);
}

#[tokio::test]
async fn a_session_goes_with_the_browser_it_came_from() {
    let folder = tempfile::tempdir().unwrap();
    let mut host = host(folder.path(), "{}");
    host.keys = Arc::new(Fake("ChromeHTML"));
    host.env.paths = Arc::new(pulse_platform::replay::WindowsPaths::new(
        folder.path(),
        folder.path().join("data"),
    ));
    let write = |path: &str, text: &str| {
        let path = folder.path().join("AppData").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let account = AccountKey::primary(ProviderId::WorkBuddy);
    let edge = r#"{"pulseSession":1,"browser":"edge","cookies":[]}"#;
    assert!(host.user_agents(&account, edge).await.is_empty());

    write(&format!("{CHROME}/Last Version"), "141.0.7390.55\n");
    write(&format!("{EDGE}/Last Version"), "140.0.3485.54");
    write(
        &format!("{FIREFOX}/a.default/compatibility.ini"),
        "[Compatibility]\r\nLastVersion=143.0.1_20260918/20260918\r\nLastOSABI=WINNT\r\n",
    );
    let agents = host.user_agents(&account, edge).await;
    assert!(agents[0].ends_with("Chrome/140.0.0.0 Safari/537.36 Edg/140.0.0.0"));
    assert!(agents[1].ends_with("Chrome/139.0.0.0 Safari/537.36 Edg/139.0.0.0"));
    // Pasted: the default browser, then the one chosen.
    let agents = host.user_agents(&account, "sid=made-up").await;
    assert!(agents[0].ends_with("Chrome/141.0.0.0 Safari/537.36"));
    host.change_account(&account, |account| account.browser = Some("firefox".into()));
    assert_eq!(
        host.user_agents(&account, "sid=made-up").await,
        ["Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:143.0) Gecko/20100101 Firefox/143.0"]
    );
}

fn window_cookie(host: &str, name: &str, value: &str) -> WindowCookie {
    WindowCookie {
        name: name.into(),
        value: value.into(),
        host: host.into(),
        path: "/".into(),
        secure: true,
    }
}

#[test]
fn a_sign_in_window_s_cookies_are_kept_as_a_browser_s_are() {
    let none = BTreeMap::new();
    let cookies = vec![
        window_cookie(
            "www.perplexity.ai",
            "__Secure-next-auth.session-token",
            "made-up",
        ),
        window_cookie("www.perplexity.ai", "other", "x"),
        window_cookie("evil.example", "__Secure-next-auth.session-token", "theirs"),
    ];
    assert_eq!(
        signed_in(ProviderId::Perplexity, None, cookies, &none).as_deref(),
        Some("__Secure-next-auth.session-token=made-up")
    );
    // A whole session keeps where each cookie may be sent, and the engine.
    let cookies = vec![
        window_cookie(".workbuddy.cn", "a", "made-up"),
        window_cookie("example.com", "b", "theirs"),
    ];
    let kept = signed_in(ProviderId::WorkBuddy, None, cookies, &none).unwrap();
    let kept: serde_json::Value = serde_json::from_str(&kept).unwrap();
    assert_eq!(kept["browser"], "edge");
    assert_eq!(kept["cookies"].as_array().unwrap().len(), 1);
    assert_eq!(kept["cookies"][0]["hostOnly"], false);
    assert_eq!(signed_in(ProviderId::Devin, None, vec![], &none), None);
}
