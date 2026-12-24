//! Links, and the developer integrations page's commands.
use super::Core;
use crate::{
    links::{self, Link},
    options::integrations::{ACCOUNT, EXPORT, powershell, program},
};
use pulse_providers::registry;
use std::{io::ErrorKind, path::Path};

const SCRIPT: &str = include_str!("../../../../../Integrations/windows/pulse-status.ps1");

/// Writes the kit into a new folder of its own inside the chosen one, and says
/// how that went. Nothing already there is replaced.
fn export(into: &Path) -> &'static str {
    let failed = "Couldn't export integration files. Choose a writable folder.";
    if !into.is_absolute() {
        return failed;
    }
    let kit = into.join("Pulse Integrations");
    match std::fs::create_dir(&kit) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            return "Pulse Integrations already exists here. Choose another folder.";
        }
        Err(_) => return failed,
    }
    // The script is told where this Pulse is; the path goes into its string.
    let quoted = powershell(&program());
    // With a byte order mark, or Windows PowerShell reads a path with other
    // than ASCII letters wrongly.
    let script = format!("\u{feff}{}", SCRIPT.replace("'__PULSE_JSON__'", &quoted));
    if std::fs::write(kit.join("pulse-status.ps1"), script).is_err() {
        let _ = std::fs::remove_dir(&kit);
        return failed;
    }
    "Integration files exported."
}

impl Core {
    /// Only chooses a settings page: nothing is changed, read or sent.
    pub(super) fn follow(&mut self, url: &str) {
        let page = match links::parse(url) {
            None => return,
            Some(Link::Settings) => "appearance".to_owned(),
            Some(Link::Integrations) => "integrations".to_owned(),
            Some(Link::Account(account)) => {
                let settings = self.backend.settings();
                let known = self.backend.extensions().of(&account).is_some()
                    || registry::lookup(account.provider).is_some()
                        && super::accounts::of(&settings, account.provider).contains(&account);
                if !known {
                    return;
                }
                format!("provider {}", account.id())
            }
        };
        self.open = Some(page);
    }

    /// False when the row is not one of this page's.
    pub(super) fn set_integration(&mut self, id: &str, value: &str) -> bool {
        match id {
            ACCOUNT => self.integrations.account = Some(value.to_owned()),
            EXPORT => {
                if self.backend.writes_files() {
                    self.integrations.exported = Some(export(Path::new(value)));
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kit_is_written_once_and_knows_where_pulse_is() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(export(dir.path()), "Integration files exported.");
        let script = dir.path().join("Pulse Integrations/pulse-status.ps1");
        let text = std::fs::read_to_string(&script).unwrap();
        assert!(!text.contains("__PULSE_JSON__") && text.contains("pulse-json.exe'"));
        std::fs::write(&script, "mine").unwrap();
        assert!(export(dir.path()).starts_with("Pulse Integrations already exists"));
        assert_eq!(std::fs::read_to_string(&script).unwrap(), "mine");
        assert!(export(Path::new("relative")).starts_with("Couldn't export"));
    }
}
