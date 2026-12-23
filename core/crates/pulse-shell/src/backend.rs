//! What the window's state is worked out from: this computer, or sample data.
use pulse_engine::usage_store::BoxFetch;
use pulse_host::Host;
use pulse_model::{AccountKey, ProviderId};
use pulse_native::settings::{Account, Settings};
use pulse_platform::{Clock, Storage};
use pulse_providers::{Site, registry};
use std::{path::PathBuf, sync::Arc};

pub trait Backend: Send + Sync {
    fn settings(&self) -> Settings;
    /// Something the user should know from the start.
    fn notice(&self) -> Option<&'static str>;
    /// False when the change could not be saved, and so was not made.
    fn change(&self, account: &AccountKey, change: &dyn Fn(&mut Account)) -> bool;
    fn site(&self, account: &AccountKey) -> Option<&'static Site>;
    fn has_key(&self, account: &AccountKey) -> bool;
    fn set_key(&self, account: &AccountKey, key: Option<&str>) -> bool;
    /// The provider's own app or tool has left its folder here.
    fn is_detected(&self, provider: ProviderId) -> bool;
    fn storage(&self) -> Arc<dyn Storage>;
    fn clock(&self) -> Arc<dyn Clock>;
    fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch;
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

impl Backend for Host {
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
            .any(|path| env.files.exists(&env.paths.home().join(path)))
    }
    fn storage(&self) -> Arc<dyn Storage> {
        self.env().storage.clone()
    }
    fn clock(&self) -> Arc<dyn Clock> {
        self.env().clock.clone()
    }
    fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch {
        Box::pin(async move { Host::read(&self, account, None).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
