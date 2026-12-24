//! Key combinations that Pulse answers to in any program (`GlobalShortcut` on
//! the Mac). None is set until the user sets one. The main window registers
//! them with Windows and says which were refused.
use pulse_native::settings::Settings;
use serde::Serialize;

const ALT: u8 = 1;
const CTRL: u8 = 2;
const SHIFT: u8 = 4;
const WIN: u8 = 8;

/// What each can do, by its row in the settings.
pub const IDS: [&str; 2] = ["openSettings", "togglePanel"];

/// A virtual key and the `MOD_` bits of `RegisterHotKey`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keys {
    pub key: u8,
    pub modifiers: u8,
}

/// For the main window to register.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutView {
    pub id: &'static str,
    pub key: u8,
    pub modifiers: u8,
}

impl Keys {
    /// "80:3", as the settings window sends it and as it is saved. None for one
    /// that would take a key away from every text field: Shift alone does not
    /// count.
    fn read(text: &str) -> Option<Self> {
        let (key, modifiers) = text.split_once(':')?;
        let (key, modifiers): (u8, u8) = (key.parse().ok()?, modifiers.parse().ok()?);
        let is_modifier = matches!(key, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5);
        (!matches!(key, 0 | 0xFF)
            && !is_modifier
            && modifiers <= ALT | CTRL | SHIFT | WIN
            && modifiers & (ALT | CTRL | WIN) != 0)
            .then_some(Self { key, modifiers })
    }

    fn written(self) -> String {
        format!("{}:{}", self.key, self.modifiers)
    }

    /// "Ctrl+Alt+P". The names of the keys are the same in every language.
    pub fn display(self) -> String {
        let mut text = String::new();
        for (modifier, name) in [
            (WIN, "Win+"),
            (CTRL, "Ctrl+"),
            (ALT, "Alt+"),
            (SHIFT, "Shift+"),
        ] {
            if self.modifiers & modifier != 0 {
                text += name;
            }
        }
        text + &name(self.key)
    }
}

/// What is printed on the key of a US keyboard. One that is not listed is
/// shown by its number rather than as another key.
fn name(key: u8) -> String {
    let named = match key {
        b'0'..=b'9' | b'A'..=b'Z' => return char::from(key).to_string(),
        0x60..=0x69 => return format!("Num {}", key - 0x60),
        0x70..=0x87 => return format!("F{}", key - 0x6F),
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x13 => "Pause",
        0x1B => "Esc",
        0x20 => "Space",
        0x21 => "PgUp",
        0x22 => "PgDn",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "←",
        0x26 => "↑",
        0x27 => "→",
        0x28 => "↓",
        0x2C => "PrtSc",
        0x2D => "Ins",
        0x2E => "Del",
        0x6A => "Num *",
        0x6B => "Num +",
        0x6D => "Num -",
        0x6E => "Num .",
        0x6F => "Num /",
        0xBA => ";",
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        0xBF => "/",
        0xC0 => "`",
        0xDB => "[",
        0xDC => "\\",
        0xDD => "]",
        0xDE => "'",
        _ => return format!("#{key}"),
    };
    named.into()
}

fn field<'a>(settings: &'a mut Settings, id: &str) -> Option<&'a mut Option<String>> {
    match id {
        "openSettings" => Some(&mut settings.shortcuts.open_settings),
        "togglePanel" => Some(&mut settings.shortcuts.toggle_panel),
        _ => None,
    }
}

/// None when there is none, or when what is saved is not one.
pub fn of(settings: &Settings, id: &str) -> Option<Keys> {
    let saved = match id {
        "openSettings" => &settings.shortcuts.open_settings,
        "togglePanel" => &settings.shortcuts.toggle_panel,
        _ => return None,
    };
    Keys::read(saved.as_deref()?)
}

/// Nothing removes it. False for what cannot be one.
pub fn put(settings: &mut Settings, id: &str, value: &str) -> bool {
    let keys = Keys::read(value);
    if keys.is_none() && !value.is_empty() {
        return false;
    }
    field(settings, id)
        .map(|field| *field = keys.map(Keys::written))
        .is_some()
}

pub fn wanted(settings: &Settings) -> Vec<ShortcutView> {
    IDS.into_iter()
        .filter_map(|id| {
            let Keys { key, modifiers } = of(settings, id)?;
            Some(ShortcutView { id, key, modifiers })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_combination_is_written_as_windows_writes_it() {
        for (text, shown) in [
            ("80:3", "Ctrl+Alt+P"),
            ("49:15", "Win+Ctrl+Alt+Shift+1"),
            ("112:2", "Ctrl+F1"),
            ("135:1", "Alt+F24"),
            ("32:9", "Win+Alt+Space"),
            ("105:2", "Ctrl+Num 9"),
            ("192:2", "Ctrl+`"),
            ("226:2", "Ctrl+#226"),
        ] {
            assert_eq!(Keys::read(text).unwrap().display(), shown);
        }
    }

    #[test]
    fn what_would_take_a_key_from_every_program_is_refused() {
        for text in [
            "", "80", "80:", ":3", "80:0", "80:4", "80:16", "0:2", "255:2", "300:2", "17:2",
            "91:8", "164:1", "P:2", "80:3:1", "-1:2",
        ] {
            assert_eq!(Keys::read(text), None, "{text}");
        }
    }

    #[test]
    fn it_is_kept_and_taken_away() {
        let mut settings = Settings::default();
        assert!(wanted(&settings).is_empty());
        assert!(put(&mut settings, "togglePanel", "80:3"));
        assert!(!put(&mut settings, "togglePanel", "80:4"));
        assert!(!put(&mut settings, "other", "80:3"));
        let saved = serde_json::to_string(&settings).unwrap();
        let mut settings: Settings = serde_json::from_str(&saved).unwrap();
        let asked = wanted(&settings);
        assert_eq!(asked.len(), 1);
        assert_eq!(
            (asked[0].id, asked[0].key, asked[0].modifiers),
            ("togglePanel", 80, 3)
        );
        assert!(put(&mut settings, "togglePanel", ""));
        assert!(wanted(&settings).is_empty());
        // Written by hand.
        settings.shortcuts.open_settings = Some("P".into());
        assert!(wanted(&settings).is_empty());
    }
}
