//! Pulse's own settings file. It holds choices only: keys, cookies and tokens
//! belong to the secret store.
use crate::{proxy::ProxySettings, storage};
use pulse_model::{AccountKey, UsageSource};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{Error as _, IntoDeserializer},
};
use serde_json::{Map, Value};
use std::{collections::BTreeMap, io, path::Path};

pub const FILE: &str = "settings.json";
const ASIDE: &str = "settings.unreadable";

/// Swift's `RefreshInterval` values. Zero, or any other number, is automatic.
const INTERVALS: [u64; 6] = [30, 60, 120, 300, 600, 1800];

/// Provider settings that carry a sign-in. Others are refused by their name.
const SECRET_WORDS: [&str; 7] = [
    "console", "cookie", "token", "secret", "password", "apikey", "session",
];

/// One account on the rail. The list's order is the rail's order.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Account {
    /// `provider` or `provider#slot`, as `AccountKey::id`.
    pub id: String,
    pub enabled: bool,
    /// The name the user gave it. Empty for the provider's own name.
    pub label: String,
    /// A `UsageSource` as text, so a newer route survives an older version.
    pub source: Option<String>,
    pub site: Option<String>,
    pub server_address: Option<String>,
    /// Swift's `BalanceBasis` raw value.
    pub balance_basis: Option<String>,
    pub balance_budget: Option<f64>,
    /// Tells when the balance falls under this figure.
    pub low_balance: Option<f64>,
    pub pinned_window: Option<String>,
    /// The `CardPart` raw values its card shows. None until one is changed.
    pub card_parts: Option<Vec<String>>,
    /// The limit its usage curve follows. None for the ring's.
    pub curve_window: Option<String>,
    /// Swift's `QuotaCurveSpan` raw value.
    pub curve_span: Option<String>,
    /// "#RRGGBB". None to colour the rings by how full they are.
    pub ring_colour: Option<String>,
    /// A robot in the ring in place of the provider's icon.
    pub robot: bool,
    /// The robot's own colour, "#RRGGBB". None for Automatic.
    pub robot_colour: Option<String>,
    /// The id of its figure. None for Automatic.
    pub robot_figure: Option<String>,
    /// The robot's surface in fur rather than flat.
    pub robot_fluffy: bool,
    /// A ring on the rail for each model group (Antigravity).
    pub split: bool,
    /// The groups that keep a ring while split. None for every one.
    pub shown_groups: Option<Vec<String>>,
    /// The browser its sign-in is read from. None for the default one.
    pub browser: Option<String>,
    /// What one provider's reading also needs, as its `ProviderSettings`.
    pub options: Map<String, Value>,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

impl Account {
    pub fn new(key: &AccountKey) -> Self {
        Self {
            id: key.id(),
            ..Self::default()
        }
    }

    /// None for a provider this version does not know.
    pub fn key(&self) -> Option<AccountKey> {
        self.id.parse().ok()
    }

    pub fn source(&self) -> UsageSource {
        let chosen = self.source.as_deref().unwrap_or_default();
        let text: serde::de::value::StrDeserializer<'_, serde::de::value::Error> =
            chosen.into_deserializer();
        UsageSource::deserialize(text).unwrap_or(UsageSource::Automatic)
    }
}

#[derive(Clone, Default, PartialEq, Serialize)]
pub struct Proxy {
    #[serde(flatten)]
    pub choice: ProxySettings,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

// By hand: `ProxySettings` reads a whole value at once, so a flattened map
// beside it would keep the known fields too and write each of them twice.
impl<'de> Deserialize<'de> for Proxy {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let saved = Value::deserialize(from)?;
        let choice = ProxySettings::deserialize(&saved).map_err(D::Error::custom)?;
        let mut unknown = match saved {
            Value::Object(fields) => fields,
            _ => Map::new(),
        };
        unknown.retain(|name, _| !["mode", "kind", "host", "port"].contains(&name.as_str()));
        Ok(Self { choice, unknown })
    }
}

/// The rings at the edge of the screen.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Rail {
    pub hidden: bool,
    /// The edge it is at or how it stands free, as `Dock` in `pulse-shell`
    /// writes it. None for the right edge.
    pub dock: Option<String>,
    /// How far across and down the room it can move in it is, 0 to 1. None for
    /// the right and for halfway.
    pub across: Option<f64>,
    pub down: Option<f64>,
    /// Stands wherever it is put, without going to an edge.
    pub loose: bool,
    /// Windows' name for the screen. None for the main one.
    pub screen: Option<String>,
    pub stays_in_full_screen: bool,
    /// Left out of screenshots and recordings.
    pub hides_from_capture: bool,
    /// Shrinks to a sliver while the pointer is elsewhere.
    pub collapses: bool,
    /// Moves to the screen the pointer is on.
    pub follows_pointer: bool,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

/// How the rings and the card look. Everything is off or None until changed.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Look {
    /// Swift's `PanelSize` and `RailSpacing` raw values.
    pub size: Option<String>,
    pub spacing: Option<String>,
    pub round_ends: bool,
    pub continuous_bars: bool,
    pub light: bool,
    /// No mark goes round a ring while it is refreshed.
    pub still_rings: bool,
    pub hides_figures: bool,
    /// Figures on a rail that lies across, and those beside the rings when it
    /// is free as well.
    pub figures_across: bool,
    pub figures_beside: bool,
    pub label_above: bool,
    pub shows_remaining: bool,
    pub second_ring: bool,
    pub window_clock: bool,
    pub clock_remaining: bool,
    /// The sliver of a collapsed rail never takes the colour of a warning.
    pub plain_sliver: bool,
    /// The percentage at which a ring turns red.
    pub warning: Option<u8>,
    /// The family that everything is written in. None for Windows' own.
    pub font: Option<String>,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

/// What Pulse may tell in a notification. Nothing, until switched on.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Notifications {
    /// The percentage used at which a limit is told about. Zero for never.
    pub threshold: u8,
    pub on_reset: bool,
    pub on_failure: bool,
    pub before_weekly_reset: bool,
    pub before_credit_expiry: bool,
    pub on_outage: bool,
    /// The month's recap, at the start of the next.
    pub on_recap: bool,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

/// Key combinations that work in any program, as `shortcuts` in `pulse-shell`
/// writes them. None until the user sets one.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Shortcuts {
    pub open_settings: Option<String>,
    pub toggle_panel: Option<String>,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

/// Sending one message to start a usage window. Off until the user has
/// confirmed the risk, for each provider's first account.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WindowStarter {
    pub claude_code: bool,
    pub codex: bool,
    /// The hours of the day it may act in, 0 to 23. None for 7 to 23.
    pub first_hour: Option<u8>,
    pub end_hour: Option<u8>,
    /// When each switch was last turned on, in Unix milliseconds: an attempt
    /// from before that no longer decides.
    pub armed_at: BTreeMap<String, i64>,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

/// The usage recap: what its window was told.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RecapChoices {
    /// What the subscription costs a month, in US dollars.
    pub price: Option<f64>,
    pub hides_projects: bool,
    /// The last month whose recap was announced, as `2026-11`.
    pub announced: Option<String>,
    /// The line to oneself in the animated year in review, by its year.
    pub year_lines: BTreeMap<String, String>,
    /// The year whose place on the settings pages was closed.
    pub year_banner_closed: Option<i32>,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

/// The Token spend page: whether it reads, and how it was last looked at.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TokenSpend {
    /// Every agent's records are read, not only those behind a card.
    pub on: bool,
    /// Swift's `SpendSpan` raw value. None for the usual week.
    pub span: Option<String>,
    /// The first and last day of a span of the user's own, as `2026-12-24`.
    pub first_day: Option<String>,
    pub last_day: Option<String>,
    /// Swift's `ActivityView` raw value.
    pub activity: Option<String>,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub accounts: Vec<Account>,
    pub proxy: Proxy,
    /// Seconds. Zero is automatic.
    pub refresh_interval: u64,
    pub rail: Rail,
    pub look: Look,
    /// The utilities switched on, by the Mac's names. Everything is off until
    /// chosen.
    pub system_tools: Vec<String>,
    /// Seconds between two readings of them. Zero for the usual three.
    pub system_tool_interval: u64,
    pub notifications: Notifications,
    pub window_starter: WindowStarter,
    pub shortcuts: Shortcuts,
    /// One of the six languages. None to follow Windows.
    pub language: Option<String>,
    /// Leaves out of the card what the tools on this computer recorded, which
    /// is then not read either.
    pub hides_local_usage: bool,
    /// Pulse asks about newer releases only when the user presses the button.
    pub skips_update_checks: bool,
    /// A scheduled check also downloads what it finds, and Pulse restarts to
    /// install it once idle.
    pub installs_updates: bool,
    /// Hours between two scheduled checks. None for two.
    pub update_hours: Option<u32>,
    pub token_spend: TokenSpend,
    pub recap: RecapChoices,
    /// The ISO code estimates are shown in. None for US dollars.
    pub currency: Option<String>,
    /// Rates the user typed, by currency: units to one US dollar.
    pub own_rates: BTreeMap<String, f64>,
    /// The services the version that last ran had, so that a newer one can be
    /// offered once. None before it was kept.
    pub offered_providers: Option<Vec<String>>,
    /// The status line Claude Code had before Pulse became it, to put back.
    pub status_line_before: Option<Value>,
    #[serde(flatten)]
    pub unknown: Map<String, Value>,
}

impl Settings {
    pub fn account(&self, key: &AccountKey) -> Option<&Account> {
        let id = key.id();
        self.accounts.iter().find(|account| account.id == id)
    }

    /// The account's entry, added at the end when there is none.
    pub fn entry(&mut self, key: &AccountKey) -> &mut Account {
        let id = key.id();
        let at = self
            .accounts
            .iter()
            .position(|account| account.id == id)
            .unwrap_or(self.accounts.len());
        if at == self.accounts.len() {
            self.accounts.push(Account::new(key));
        }
        &mut self.accounts[at]
    }

    /// An account that is not listed is off, so a new provider stays off.
    pub fn is_enabled(&self, key: &AccountKey) -> bool {
        self.account(key).is_some_and(|account| account.enabled)
    }

    pub fn enabled_accounts(&self) -> Vec<AccountKey> {
        self.accounts
            .iter()
            .filter(|account| account.enabled)
            .filter_map(Account::key)
            .collect()
    }

    /// None when Pulse paces itself.
    pub fn fixed_interval(&self) -> Option<u64> {
        INTERVALS
            .contains(&self.refresh_interval)
            .then_some(self.refresh_interval)
    }
}

pub enum Loaded {
    /// No file yet: a first run.
    Missing,
    Read(Box<Settings>),
    /// The file is there and could not be read or understood.
    Unreadable,
}

fn parse(bytes: &[u8]) -> Option<Settings> {
    // Notepad may put a byte order mark first.
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    serde_json::from_slice(text).ok()
}

pub fn load(folder: &Path) -> Loaded {
    match storage::read(&folder.join(FILE)) {
        Ok(bytes) => parse(&bytes).map_or(Loaded::Unreadable, |settings| {
            Loaded::Read(Box::new(settings))
        }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Loaded::Missing,
        Err(_) => Loaded::Unreadable,
    }
}

/// Copy an unreadable file aside, without replacing an earlier copy.
fn keep_aside(folder: &Path, bytes: &[u8]) -> bool {
    for number in 1..100 {
        let copy = folder.join(format!("{ASIDE}-{number}.json"));
        match storage::read(&copy) {
            Ok(held) if held == bytes => return true,
            Ok(_) => continue,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return storage::write_atomic(&copy, bytes);
            }
            Err(_) => continue,
        }
    }
    false
}

fn carries_sign_in(name: &str) -> bool {
    let name = name.to_ascii_lowercase().replace(['_', '-'], "");
    SECRET_WORDS.iter().any(|word| name.contains(word))
}

/// False when nothing was written.
pub fn save(folder: &Path, settings: &Settings) -> bool {
    let file = folder.join(FILE);
    match storage::read(&file) {
        Ok(bytes) if parse(&bytes).is_none() && !keep_aside(folder, &bytes) => return false,
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        // What cannot be read cannot be copied, so it is left alone.
        Err(_) => return false,
    }
    let mut clean = settings.clone();
    for account in &mut clean.accounts {
        account.options.retain(|name, _| !carries_sign_in(name));
    }
    serde_json::to_vec_pretty(&clean).is_ok_and(|bytes| storage::write_atomic(&file, &bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::proxy::ProxyMode;
    use pulse_model::ProviderId;
    use serde_json::json;

    fn read(folder: &Path) -> Settings {
        match load(folder) {
            Loaded::Read(settings) => *settings,
            _ => panic!("not read"),
        }
    }

    fn written(folder: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(folder.join(FILE)).unwrap()).unwrap()
    }

    #[test]
    fn a_first_run_has_everything_off() {
        let folder = tempfile::tempdir().unwrap();
        assert!(matches!(load(folder.path()), Loaded::Missing));
        let settings = Settings::default();
        assert!(!settings.is_enabled(&AccountKey::primary(ProviderId::Codex)));
        assert!(settings.enabled_accounts().is_empty());
        assert!(settings.proxy.choice.mode == ProxyMode::System);
        assert_eq!(settings.fixed_interval(), None);
    }

    #[test]
    fn saved_choices_come_back_in_order() {
        let folder = tempfile::tempdir().unwrap();
        let codex = AccountKey::primary(ProviderId::Codex);
        let work = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "work".into(),
        };
        let mut first = Account::new(&work);
        first.enabled = true;
        first.label = "Work".into();
        first.source = Some("desktopApp".into());
        let mut second = Account::new(&codex);
        second.enabled = true;
        second.server_address = Some("https://example.invalid".into());
        let settings = Settings {
            accounts: vec![first, second],
            refresh_interval: 300,
            ..Settings::default()
        };
        assert!(save(folder.path(), &settings));
        let back = read(folder.path());
        assert!(back == settings);
        assert!(back.enabled_accounts() == vec![work.clone(), codex.clone()]);
        assert!(back.account(&work).unwrap().source() == UsageSource::DesktopApp);
        assert!(back.account(&codex).unwrap().source() == UsageSource::Automatic);
        assert_eq!(back.fixed_interval(), Some(300));
    }

    #[test]
    fn what_a_newer_version_wrote_survives() {
        let folder = tempfile::tempdir().unwrap();
        let file = json!({
            "later": {"a": 1},
            "refreshInterval": 45,
            "proxy": {"mode": "manual", "host": "h", "port": 1, "later": 2},
            "accounts": [
                {"id": "somethingNew", "enabled": true, "later": 3},
                {"id": "codex", "enabled": true, "source": "laterRoute"}
            ]
        });
        std::fs::write(folder.path().join(FILE), serde_json::to_vec(&file).unwrap()).unwrap();
        let settings = read(folder.path());
        assert_eq!(settings.enabled_accounts().len(), 1);
        assert_eq!(settings.fixed_interval(), None);
        assert!(settings.accounts[1].source() == UsageSource::Automatic);
        assert!(settings.proxy.choice.mode == ProxyMode::Manual);
        assert!(save(folder.path(), &settings));
        let saved = written(folder.path());
        assert_eq!(saved["later"], json!({"a": 1}));
        assert_eq!(saved["proxy"]["later"], 2);
        assert_eq!(saved["proxy"]["host"], "h");
        assert_eq!(saved["accounts"][0]["later"], 3);
        assert_eq!(saved["accounts"][1]["source"], "laterRoute");
        assert!(read(folder.path()) == settings);
    }

    #[test]
    fn an_unreadable_file_is_copied_before_it_is_replaced() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(FILE);
        for (number, damaged) in [(1, "{ half"), (2, "[]")] {
            std::fs::write(&file, damaged).unwrap();
            assert!(matches!(load(folder.path()), Loaded::Unreadable));
            assert!(save(folder.path(), &Settings::default()));
            let copy = folder.path().join(format!("{ASIDE}-{number}.json"));
            assert_eq!(std::fs::read_to_string(copy).unwrap(), damaged);
            assert!(matches!(load(folder.path()), Loaded::Read(_)));
        }
    }

    #[test]
    fn a_file_that_cannot_be_opened_is_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join(FILE)).unwrap();
        assert!(matches!(load(folder.path()), Loaded::Unreadable));
        assert!(!save(folder.path(), &Settings::default()));
        assert!(folder.path().join(FILE).is_dir());
    }

    #[test]
    fn a_byte_order_mark_is_accepted() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join(FILE), "\u{feff}{}").unwrap();
        assert!(read(folder.path()) == Settings::default());
    }

    #[test]
    fn sign_ins_never_reach_the_file() {
        let folder = tempfile::tempdir().unwrap();
        let mut account = Account::new(&AccountKey::primary(ProviderId::DeepSeek));
        for name in ["console", "sessionCookie", "access_token", "api-key"] {
            account.options.insert(name.into(), json!("private-value"));
        }
        account.options.insert("connected".into(), json!(true));
        let settings = Settings {
            accounts: vec![account],
            ..Settings::default()
        };
        assert!(save(folder.path(), &settings));
        let text = std::fs::read_to_string(folder.path().join(FILE)).unwrap();
        assert!(!text.contains("private-value"));
        assert_eq!(
            written(folder.path())["accounts"][0]["options"],
            json!({"connected": true})
        );
    }

    #[test]
    fn the_proxy_choice_is_written_once_and_beside_newer_fields() {
        let folder = tempfile::tempdir().unwrap();
        let saved =
            r#"{"proxy":{"mode":"manual","kind":"socks5","host":"h","port":1080,"newer":1}}"#;
        std::fs::write(folder.path().join(FILE), saved).unwrap();
        let mut settings = read(folder.path());
        assert_eq!(settings.proxy.choice.port, Some(1080));
        settings.proxy.choice.mode = ProxyMode::Direct;
        assert!(save(folder.path(), &settings));
        let text = std::fs::read_to_string(folder.path().join(FILE)).unwrap();
        assert_eq!(text.matches("\"mode\"").count(), 1, "{text}");
        let again = read(folder.path());
        assert_eq!(again.proxy.choice, settings.proxy.choice);
        assert_eq!(again.proxy.unknown.get("newer"), Some(&Value::from(1)));
    }
}
