//! Logins borrowed from the desktop apps of the services themselves, read where
//! the app keeps them, at every reading, and never saved. Both are built on
//! Electron, which seals like a Chromium browser does (`browsers::cookies`).
//!
//! - Cursor, now called Grok Build: `CursorAppLogin.swift`.
//! - The Claude desktop app: `ClaudeDesktopSession.swift`.
//!
//! The places are those of Win-CodexBar (MIT), which is used on Windows.
use crate::{
    Host,
    browsers::{Browsers, cookies},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use pulse_model::{Unavailability, UsageSource};
use pulse_native::{browser_keys::BrowserKeys, settings::Account};
use pulse_providers::DESKTOP_STANDS_IN;
use pulse_spend::support::open_in_place;
use rusqlite::types::ValueRef;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// Says that Grok Bot is read with the editor's login. Never saved.
pub(crate) const BORROWED: &str = "borrowedLogin";
const SEALED: &str = "cursor-safe-storage:v1:";
const ACTIVE_ORGANIZATION: &str = "lastActiveOrg";

enum Login {
    Token(String),
    Absent,
    /// It is there and does not open. The editor writes it anew when opened.
    Unreadable,
}

impl Host {
    /// None when nobody is signed in to the editor.
    pub(crate) async fn cursor_login(&self) -> Result<Option<String>, Unavailability> {
        let read = |computer: Browsers| match computer.roaming {
            Some(roaming) => cursor(&roaming.join("Cursor"), computer.keys),
            None => Login::Absent,
        };
        match self.with_browsers(read).await {
            Some(Login::Token(token)) => Ok(Some(token)),
            Some(Login::Unreadable) => Err(Unavailability::CursorLoginExpired),
            Some(Login::Absent) | None => Ok(None),
        }
    }

    /// The session of the Claude desktop app, for the readings that use it.
    /// Whether the Claude desktop app keeps cookies here. Nothing is opened.
    pub fn claude_desktop_available(&self) -> bool {
        let paths = self.env.paths.as_ref();
        let roaming = paths.roaming_data();
        claude_store(roaming, paths.local_data()).is_some()
    }

    pub(crate) async fn claude_desktop(
        &self,
        source: UsageSource,
        saved: &mut Account,
    ) -> Option<String> {
        if matches!(source, UsageSource::Endpoint | UsageSource::Tooling) {
            return None;
        }
        let session = self
            .with_browsers(|computer| claude(computer.roaming, computer.local, computer.keys))
            .await??;
        saved.options.remove(ACTIVE_ORGANIZATION);
        if let Some(id) = session.organization {
            saved.options.insert(ACTIVE_ORGANIZATION.into(), id.into());
        }
        // Nothing asks the user before this is read, so it needs no leave to
        // stand in for the command line's login.
        saved.options.insert(DESKTOP_STANDS_IN.into(), true.into());
        Some(session.cookie)
    }
}

fn cursor(folder: &Path, keys: &dyn BrowserKeys) -> Login {
    let store = folder.join("User/globalStorage/state.vscdb");
    let Some(stored) = stored_token(&store) else {
        return Login::Absent;
    };
    let Some(sealed) = stored.strip_prefix(SEALED) else {
        return Login::Token(stored);
    };
    let token = STANDARD.decode(sealed.trim()).ok().and_then(|sealed| {
        let key = cookies::key(folder, keys)?;
        String::from_utf8(cookies::unseal(&sealed, &key, keys)?).ok()
    });
    match token {
        Some(token) if !token.is_empty() => Login::Token(token),
        _ => Login::Unreadable,
    }
}

/// The cell as the editor wrote it.
fn stored_token(store: &Path) -> Option<String> {
    if !store.is_file() {
        return None;
    }
    let database = open_in_place(store)?;
    database.busy_timeout(Duration::from_millis(500)).ok()?;
    database
        .query_row(
            "SELECT value FROM ItemTable WHERE key = 'cursorAuth/accessToken' LIMIT 1",
            [],
            |row| {
                Ok(match row.get_ref(0)? {
                    ValueRef::Text(text) | ValueRef::Blob(text) => decoded(text),
                    _ => None,
                })
            },
        )
        .ok()
        .flatten()
        .filter(|token| !token.is_empty())
}

/// Text, or as has been seen UTF-16 without a mark, where every second byte of
/// a token is zero.
fn decoded(bytes: &[u8]) -> Option<String> {
    if bytes.len() % 2 == 0 && matches!(bytes, [first, 0, ..] if *first != 0) {
        let wide: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        return String::from_utf16(&wide).ok();
    }
    String::from_utf8(bytes.to_vec()).ok()
}

struct Session {
    cookie: String,
    /// The one the app has in front. Not a secret and never sent.
    organization: Option<String>,
}

fn claude(roaming: Option<&Path>, local: Option<&Path>, keys: &dyn BrowserKeys) -> Option<Session> {
    let (folder, store) = claude_store(roaming, local)?;
    let key = cookies::key(&folder, keys);
    let rows = cookies::chromium(&store, "claude.ai", key.as_deref(), keys).ok()?;
    // The first of a repeated name: Chromium holds one for the host alone and
    // one for the domain.
    let value = |name: &str| {
        rows.iter()
            .filter(|row| row.name == name)
            .find_map(|row| row.value.as_deref().filter(|value| !value.is_empty()))
    };
    // These two carry the session, and no other cookie is sent.
    let cookie: Vec<String> = ["sessionKey", "sessionKeyV3"]
        .iter()
        .filter_map(|name| Some(format!("{name}={}", value(name)?)))
        .collect();
    if cookie.is_empty() {
        return None;
    }
    let organization = value(ACTIVE_ORGANIZATION)
        .map(|id| id.replace("%22", "").trim_matches('"').to_owned())
        .filter(|id| !id.is_empty());
    Some(Session {
        cookie: cookie.join("; "),
        organization,
    })
}

/// The app's folder and its cookies. The Store edition has a roaming folder of
/// its own; of two, the one written last is the one in use.
fn claude_store(roaming: Option<&Path>, local: Option<&Path>) -> Option<(PathBuf, PathBuf)> {
    let packages = local
        .and_then(|local| std::fs::read_dir(local.join("Packages")).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|package| {
            let name = package.file_name().to_string_lossy().to_lowercase();
            name.starts_with("claude_")
        })
        .map(|package| package.path().join("LocalCache/Roaming/Claude"));
    roaming
        .map(|roaming| roaming.join("Claude"))
        .into_iter()
        .chain(packages)
        .filter_map(|folder| {
            let store = ["Network/Cookies", "Cookies"]
                .iter()
                .map(|place| folder.join(place))
                .find(|store| store.is_file())?;
            let written = store.metadata().and_then(|it| it.modified()).ok()?;
            Some((written, folder, store))
        })
        .max_by_key(|(written, ..)| *written)
        .map(|(_, folder, store)| (folder, store))
}

#[cfg(test)]
#[path = "app_logins_tests.rs"]
mod tests;
