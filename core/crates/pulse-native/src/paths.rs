//! Where Pulse and the tools it reads keep their files.
use pulse_platform::Paths;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
};

/// Puts Pulse's data somewhere else, for developers and tests.
const DATA_OVERRIDE: &str = "PULSE_CORE_DATA";

/// The variables each tool itself honours for the folder it keeps files in.
/// The value is handed on as the tool reads it: `GEMINI_CLI_HOME`, for one,
/// names the folder that holds `.gemini`, not `.gemini` itself.
const TOOLS: [(&str, &str); 13] = [
    ("claude", "CLAUDE_CONFIG_DIR"),
    ("codex", "CODEX_HOME"),
    ("copilot", "COPILOT_HOME"),
    ("crush", "CRUSH_GLOBAL_DATA"),
    ("gemini", "GEMINI_CLI_HOME"),
    ("goose", "GOOSE_PATH_ROOT"),
    ("grok", "GROK_HOME"),
    ("huggingface", "HF_HOME"),
    ("huggingface-token", "HF_TOKEN_PATH"),
    ("kimi", "KIMI_CODE_HOME"),
    ("trilium", "TRILIUM_DATA_DIR"),
    ("xdg-cache", "XDG_CACHE_HOME"),
    ("xdg-data", "XDG_DATA_HOME"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum System {
    Windows,
    Mac,
    Other,
}

impl System {
    const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::Mac
    } else {
        Self::Other
    };

    /// Judged on the text, so that Windows rules can be tested anywhere.
    fn is_absolute(self, path: &str) -> bool {
        if self != Self::Windows {
            return path.starts_with('/');
        }
        match path.as_bytes() {
            [drive, b':', b'\\' | b'/', ..] => drive.is_ascii_alphabetic(),
            [b'\\', b'\\', ..] => true,
            _ => false,
        }
    }
}

pub struct NativePaths {
    home: PathBuf,
    data: PathBuf,
    configs: BTreeMap<String, PathBuf>,
    /// `%APPDATA%` and `%LOCALAPPDATA%`, on Windows only.
    roaming: Option<PathBuf>,
    local: Option<PathBuf>,
}

impl NativePaths {
    /// Explicit places, for tests and for a host that already knows them.
    pub fn new(home: PathBuf, data: PathBuf, configs: BTreeMap<String, PathBuf>) -> Self {
        Self {
            home,
            data,
            configs,
            roaming: None,
            local: None,
        }
    }

    pub fn discover() -> Option<Self> {
        Self::from_variables(System::CURRENT, |name| std::env::var_os(name))
    }

    fn from_variables(system: System, get: impl Fn(&str) -> Option<OsString>) -> Option<Self> {
        let absolute = |name: &str| {
            let value = get(name)?;
            system
                .is_absolute(&value.to_string_lossy())
                .then(|| PathBuf::from(value))
        };
        let home = absolute(if system == System::Windows {
            "USERPROFILE"
        } else {
            "HOME"
        })?;
        let data = if get(DATA_OVERRIDE).is_some_and(|value| !value.is_empty()) {
            // A relative override is a mistake. Falling back would send a
            // developer run into the real data folder.
            let chosen = absolute(DATA_OVERRIDE)?;
            if system == System::Mac && is_inside(&chosen, &swift_data(&home)) {
                return None;
            }
            chosen
        } else {
            match system {
                // Local, not roaming: DPAPI data is bound to this computer.
                System::Windows => absolute("LOCALAPPDATA")?.join("Pulse"),
                // Never the Swift app's own folder.
                System::Mac => home.join("Library/Application Support/Pulse Core Preview"),
                System::Other => home.join(".local/share/pulse-core"),
            }
        };
        let configs = TOOLS
            .iter()
            .filter_map(|(tool, variable)| Some(((*tool).to_owned(), absolute(variable)?)))
            .collect();
        let mut paths = Self::new(home, data, configs);
        if system == System::Windows {
            paths.roaming = absolute("APPDATA");
            paths.local = absolute("LOCALAPPDATA");
        }
        Some(paths)
    }
}

fn swift_data(home: &Path) -> PathBuf {
    home.join("Library/Application Support/Pulse")
}

/// Ignores letter case, as the Mac's file system usually does.
fn is_inside(path: &Path, folder: &Path) -> bool {
    let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    lower(path).starts_with(lower(folder))
}

impl Paths for NativePaths {
    fn home(&self) -> &Path {
        &self.home
    }
    fn pulse_data(&self) -> &Path {
        &self.data
    }
    fn config(&self, tool: &str) -> Option<&Path> {
        self.configs.get(tool).map(PathBuf::as_path)
    }
    fn roaming_data(&self) -> Option<&Path> {
        self.roaming.as_deref()
    }
    fn local_data(&self) -> Option<&Path> {
        self.local.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn discover(system: System, variables: &[(&str, &str)]) -> Option<NativePaths> {
        NativePaths::from_variables(system, |name| {
            variables
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.into())
        })
    }

    const PROFILE: (&str, &str) = ("USERPROFILE", r"C:\Users\a");
    const LOCAL: (&str, &str) = ("LOCALAPPDATA", r"C:\Users\a\AppData\Local");

    #[test]
    fn windows_data_is_local() {
        let paths = discover(System::Windows, &[PROFILE, LOCAL]).unwrap();
        assert_eq!(paths.home(), Path::new(r"C:\Users\a"));
        assert_eq!(paths.pulse_data(), Path::new(LOCAL.1).join("Pulse"));
        assert!(discover(System::Windows, &[PROFILE]).is_none());
        assert!(discover(System::Windows, &[("HOME", "/h"), LOCAL]).is_none());
    }

    #[test]
    fn windows_absolute_paths() {
        for path in [r"C:\x", "d:/x", r"\\server\share\x"] {
            assert!(System::Windows.is_absolute(path), "{path}");
        }
        for path in ["", "x", r"\x", "/x", "C:x", r"..\x", r"1:\x"] {
            assert!(!System::Windows.is_absolute(path), "{path}");
        }
    }

    #[test]
    fn a_mac_run_never_uses_the_apps_folder() {
        let home = ("HOME", "/Users/a");
        let paths = discover(System::Mac, &[home]).unwrap();
        assert_eq!(
            paths.pulse_data(),
            Path::new("/Users/a/Library/Application Support/Pulse Core Preview")
        );
        for taken in [
            "/Users/a/Library/Application Support/Pulse",
            "/Users/a/library/application support/pulse/x",
        ] {
            assert!(discover(System::Mac, &[home, (DATA_OVERRIDE, taken)]).is_none());
        }
    }

    #[test]
    fn the_override_must_be_absolute() {
        let windows = [PROFILE, (DATA_OVERRIDE, r"D:\data")];
        let paths = discover(System::Windows, &windows).unwrap();
        assert_eq!(paths.pulse_data(), Path::new(r"D:\data"));
        for system in [System::Mac, System::Other] {
            let paths = discover(system, &[("HOME", "/h"), (DATA_OVERRIDE, "/d")]).unwrap();
            assert_eq!(paths.pulse_data(), Path::new("/d"));
            assert!(discover(system, &[("HOME", "/h"), (DATA_OVERRIDE, "d")]).is_none());
        }
    }

    #[test]
    fn app_data_folders_are_windows_only_and_absolute() {
        const HOME: &str = r"D:\用户\张 伟";
        let roaming = ("APPDATA", r"D:\用户\张 伟\AppData\Roaming");
        let local = ("LOCALAPPDATA", "D:/用户/张 伟/AppData/Local");
        let paths = discover(System::Windows, &[("USERPROFILE", HOME), roaming, local]).unwrap();
        assert_eq!(paths.home(), Path::new(HOME));
        assert_eq!(paths.roaming_data(), Some(Path::new(roaming.1)));
        assert_eq!(paths.local_data(), Some(Path::new(local.1)));
        let paths = discover(
            System::Windows,
            &[
                PROFILE,
                LOCAL,
                ("APPDATA", "Roaming"),
                ("CODEX_HOME", r"x\y"),
            ],
        )
        .unwrap();
        assert_eq!(paths.roaming_data(), None);
        assert_eq!(paths.config("codex"), None);
        assert_eq!(
            paths.tool_folder("codex", ".codex"),
            Path::new(PROFILE.1).join(".codex")
        );
        let mac = discover(
            System::Mac,
            &[("HOME", "/h"), ("APPDATA", "/a"), ("LOCALAPPDATA", "/l")],
        )
        .unwrap();
        assert_eq!((mac.roaming_data(), mac.local_data()), (None, None));
    }

    #[test]
    fn tool_folders_come_from_their_variables() {
        let paths = discover(
            System::Other,
            &[
                ("HOME", "/h"),
                ("CODEX_HOME", "/c"),
                ("CLAUDE_CONFIG_DIR", "relative"),
            ],
        )
        .unwrap();
        assert_eq!(paths.config("codex"), Some(Path::new("/c")));
        assert_eq!(paths.config("claude"), None);
        assert_eq!(paths.config("unknown"), None);
    }
}
