//! Every app folder here is made up and written in a temporary folder.
use super::*;
use crate::tests::host;
use pulse_model::{AccountKey, ProviderId, State};
use pulse_native::logins::Granted;
use pulse_platform::{AccountCredentials, replay::ReplayHttp};
use rusqlite::{Connection, params, types::Value};
use std::sync::Arc;

const KEY: [u8; 32] = [7; 32];
const NONCE: [u8; 12] = [3; 12];

/// Stands in for Windows. Not encryption: it only shows what was asked of it.
struct Fake;

impl BrowserKeys for Fake {
    fn unprotect(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        Some(sealed.iter().map(|byte| !byte).collect())
    }
    fn open(&self, key: &[u8], nonce: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        (key == KEY && nonce == NONCE).then(|| sealed.iter().map(|byte| !byte).collect())
    }
    fn opens_links(&self) -> Option<String> {
        None
    }
}

fn sealed(version: &str, plain: &str) -> Vec<u8> {
    let body: Vec<u8> = plain.bytes().map(|byte| !byte).collect();
    [version.as_bytes(), &NONCE, &body].concat()
}

struct Computer(tempfile::TempDir);

impl Computer {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }
    fn path(&self, rest: &str) -> PathBuf {
        let path = self.0.path().join("AppData").join(rest);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        path
    }
    fn key(&self, folder: &str, key: [u8; 32]) {
        let key: Vec<u8> = key.iter().map(|byte| !byte).collect();
        let key = STANDARD.encode([&b"DPAPI"[..], &key].concat());
        let state = serde_json::json!({"os_crypt": {"encrypted_key": key}}).to_string();
        std::fs::write(self.path(&format!("{folder}/Local State")), state).unwrap();
    }
    /// Stays open, as the editor's does while it runs. Written anew in place:
    /// Windows does not delete a file that is open.
    fn cursor(&self, value: impl Into<Value>) -> Connection {
        let store = self.path("Roaming/Cursor/User/globalStorage/state.vscdb");
        let db = Connection::open(store).unwrap();
        db.execute_batch(
            "PRAGMA journal_mode=WAL; DROP TABLE IF EXISTS ItemTable;
             CREATE TABLE ItemTable (key TEXT UNIQUE, value BLOB);",
        )
        .unwrap();
        db.execute(
            "INSERT INTO ItemTable VALUES ('cursorAuth/accessToken', ?1)",
            [value.into()],
        )
        .unwrap();
        db
    }
    fn claude(&self, folder: &str, cookies: &[(&str, &str, Vec<u8>)]) {
        self.key(folder, KEY);
        let db = Connection::open(self.path(&format!("{folder}/Network/Cookies"))).unwrap();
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
    }
    fn host(&self) -> Host {
        let mut host = host(self.0.path(), "{}");
        host.keys = Arc::new(Fake);
        host.env.http = Arc::new(ReplayHttp::default());
        host.env.paths = Arc::new(pulse_platform::replay::WindowsPaths::new(
            self.0.path(),
            self.0.path().join("data"),
        ));
        host
    }
    fn session(&self) -> Option<Session> {
        let (roaming, local) = (self.path("Roaming/x"), self.path("Local/x"));
        claude(roaming.parent(), local.parent(), &Fake)
    }
}

#[tokio::test]
async fn the_editor_s_login_is_read_as_it_was_written() {
    let computer = Computer::new();
    let host = computer.host();
    assert_eq!(host.cursor_login().await, Ok(None));

    let made_up = "made.up.token";
    let found = Ok(Some(made_up.to_owned()));
    let _open = computer.cursor(made_up.to_owned());
    assert_eq!(host.cursor_login().await, found);
    let wide: Vec<u8> = made_up.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let _open = computer.cursor(wide);
    assert_eq!(host.cursor_login().await, found);

    let cell = |version, plain| format!("{SEALED}{}", STANDARD.encode(sealed(version, plain)));
    let expired = Err(Unavailability::CursorLoginExpired);
    let _open = computer.cursor(cell("v10", made_up));
    assert_eq!(host.cursor_login().await, expired, "no key yet");
    computer.key("Roaming/Cursor", KEY);
    assert_eq!(host.cursor_login().await, found);
    computer.key("Roaming/Cursor", [8; 32]);
    assert_eq!(host.cursor_login().await, expired, "another key");
    computer.key("Roaming/Cursor", KEY);
    for unreadable in [
        cell("v20", made_up),
        cell("v10", ""),
        format!("{SEALED}not base64"),
    ] {
        let _open = computer.cursor(unreadable);
        assert_eq!(host.cursor_login().await, expired);
    }
    let _open = computer.cursor(String::new());
    assert_eq!(host.cursor_login().await, Ok(None));
}

#[tokio::test]
async fn cursor_and_grok_bot_say_what_to_do_about_the_editor() {
    let reason = |usage: pulse_model::ProviderUsage| match usage.state {
        State::Unavailable { reason } => Some(reason),
        _ => None,
    };
    let computer = Computer::new();
    let host = computer.host();
    let (cursor, bot) = (
        AccountKey::primary(ProviderId::Cursor),
        AccountKey::primary(ProviderId::GrokBot),
    );
    let read = async |account: &AccountKey| reason(host.read(account.clone(), None).await);
    assert_eq!(
        read(&cursor).await,
        Some(Unavailability::CursorSignInRequired)
    );
    assert_eq!(read(&bot).await, Some(Unavailability::NotSignedIn));
    // There, and too old to be a login: the editor renews it, not Pulse.
    let _open = computer.cursor("made.up.token".to_owned());
    for account in [&cursor, &bot] {
        assert_eq!(
            read(account).await,
            Some(Unavailability::CursorLoginExpired)
        );
        assert!(!host.is_signed_in(account));
    }
    // A login of Pulse's own is used instead, also when it is refused.
    let own = AccountCredentials {
        access_token: "made-up".into(),
        refresh_token: "made-up".into(),
        id_token: None,
        expires_at: (std::time::SystemTime::now() + Duration::from_secs(86_400)).into(),
        account_id: None,
        account_name: None,
        sign_in: "own".into(),
    };
    assert!(host.keep(&bot, Granted::Login(own)));
    assert_eq!(read(&bot).await, Some(Unavailability::SignedOut));
}

#[test]
fn only_claude_s_session_is_taken_from_its_app() {
    let computer = Computer::new();
    assert!(computer.session().is_none());
    computer.claude(
        "Roaming/Claude",
        &[
            ("claude.ai", "sessionKey", sealed("v10", "made-up")),
            (".claude.ai", "sessionKey", sealed("v10", "second")),
            (".claude.ai", "sessionKeyV3", sealed("v10", "made-up-3")),
            (".claude.ai", "lastActiveOrg", sealed("v10", "%22org%22")),
            (".claude.ai", "cf_clearance", sealed("v10", "other")),
            ("notclaude.ai", "sessionKey", sealed("v10", "theirs")),
        ],
    );
    let session = computer.session().unwrap();
    assert_eq!(session.cookie, "sessionKey=made-up; sessionKeyV3=made-up-3");
    assert_eq!(session.organization.as_deref(), Some("org"));
}

#[test]
fn the_store_edition_is_read_when_it_is_the_one_in_use() {
    let computer = Computer::new();
    let store = "Local/Packages/Claude_abc123/LocalCache/Roaming/Claude";
    let cookie = |value| [("claude.ai", "sessionKey", sealed("v10", value))];
    computer.claude("Roaming/Claude", &cookie("old"));
    computer.claude(store, &cookie("new"));
    let written = |folder: &str, seconds| {
        let file = computer.path(&format!("{folder}/Network/Cookies"));
        let file = std::fs::File::options().write(true).open(file).unwrap();
        let at = std::time::UNIX_EPOCH + Duration::from_secs(seconds);
        file.set_modified(at).unwrap();
    };
    written("Roaming/Claude", 1_000);
    written(store, 2_000);
    assert_eq!(computer.session().unwrap().cookie, "sessionKey=new");
    written("Roaming/Claude", 3_000);
    assert_eq!(computer.session().unwrap().cookie, "sessionKey=old");
}

#[test]
fn a_session_kept_closed_to_other_programs_is_left_alone() {
    let computer = Computer::new();
    computer.claude(
        "Roaming/Claude",
        &[("claude.ai", "sessionKey", sealed("v20", "made-up"))],
    );
    assert!(computer.session().is_none());
}

#[tokio::test]
async fn claude_s_app_is_not_opened_for_the_other_routes() {
    let computer = Computer::new();
    computer.claude(
        "Roaming/Claude",
        &[("claude.ai", "sessionKey", sealed("v10", "made-up"))],
    );
    let host = computer.host();
    let mut saved = Account::new(&AccountKey::primary(ProviderId::ClaudeCode));
    for source in [UsageSource::Endpoint, UsageSource::Tooling] {
        assert_eq!(host.claude_desktop(source, &mut saved).await, None);
    }
    assert!(saved.options.is_empty());
    let found = host
        .claude_desktop(UsageSource::Automatic, &mut saved)
        .await;
    assert_eq!(found.as_deref(), Some("sessionKey=made-up"));
    assert_eq!(saved.options[DESKTOP_STANDS_IN], true);
}
