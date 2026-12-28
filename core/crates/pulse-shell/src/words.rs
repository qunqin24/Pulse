//! What the window says, in the six languages. The Mac app's translations are
//! read as they are; `words/` adds only what Windows says differently.
use std::collections::HashMap;

macro_rules! tables {
    ($($id:literal),+) => {
        &[$(($id,
            include_str!(concat!("../../../../Sources/Pulse/Resources/", $id, ".lproj/Localizable.strings")),
            include_str!(concat!("../words/", $id, ".strings")),
        )),+]
    };
}
const TABLES: &[(&str, &str, &str)] = tables!("en", "zh-Hans", "zh-Hant", "ja", "ko", "ru");

pub struct Words {
    pub language: &'static str,
    entries: HashMap<String, String>,
}

/// The language to show for a Windows culture name such as `zh-TW`.
pub fn language(culture: &str) -> &'static str {
    let name = culture.to_ascii_lowercase().replace('_', "-");
    let mut parts = name.split('-');
    match parts.next().unwrap_or_default() {
        "zh" => {
            if parts.any(|part| matches!(part, "hant" | "tw" | "hk" | "mo" | "cht")) {
                "zh-Hant"
            } else {
                "zh-Hans"
            }
        }
        "ja" => "ja",
        "ko" => "ko",
        "ru" => "ru",
        _ => "en",
    }
}

fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(c) = characters.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match characters.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// The text between quotes at the start, and what follows the closing quote.
fn quoted(text: &str) -> Option<(String, &str)> {
    let body = text.strip_prefix('"')?;
    let mut escaped = false;
    for (at, c) in body.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return Some((unescaped(body.get(..at)?), body.get(at + 1..)?)),
            _ => {}
        }
    }
    None
}

/// One entry to a line, which is how every table in this repository is written.
fn entry(line: &str) -> Option<(String, String)> {
    let (key, rest) = quoted(line.trim_start())?;
    let (value, _) = quoted(rest.trim_start().strip_prefix('=')?.trim_start())?;
    Some((key, value))
}

impl Words {
    /// Says every key as it is, to see which keys are asked for.
    #[cfg(test)]
    pub fn keys() -> Self {
        Self {
            language: "en",
            entries: HashMap::new(),
        }
    }

    pub fn new(culture: &str) -> Self {
        let language = language(culture);
        let mut entries = HashMap::new();
        for (id, shared, own) in TABLES {
            if *id == language {
                entries.extend(shared.lines().chain(own.lines()).filter_map(entry));
            }
        }
        Self { language, entries }
    }

    pub fn say(&self, key: &str) -> String {
        self.entries.get(key).map_or(key, String::as_str).to_owned()
    }

    /// `%@` takes the next value, `%1$@` the numbered one.
    pub fn fill(&self, key: &str, values: &[&str]) -> String {
        let mut text = self.say(key);
        for (index, value) in values.iter().enumerate() {
            let numbered = format!("%{}$@", index + 1);
            text = if text.contains(&numbered) {
                text.replace(&numbered, value)
            } else {
                text.replacen("%@", value, 1)
            };
        }
        text
    }
}

#[cfg(test)]
pub(crate) const LANGUAGES: [&str; 6] = ["en", "zh-Hans", "zh-Hant", "ja", "ko", "ru"];

#[cfg(test)]
impl Words {
    pub(crate) fn has(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_cultures_find_their_language() {
        for (culture, expected) in [
            ("zh-CN", "zh-Hans"),
            ("zh-SG", "zh-Hans"),
            ("zh-TW", "zh-Hant"),
            ("zh-Hant-HK", "zh-Hant"),
            ("ja-JP", "ja"),
            ("de-DE", "en"),
            ("", "en"),
        ] {
            assert_eq!(language(culture), expected, "{culture}");
        }
    }

    #[test]
    fn values_go_where_the_language_puts_them() {
        assert_eq!(Words::new("en").fill("%@ Used", &["85%"]), "85% Used");
        let chinese = Words::new("zh-CN");
        assert_eq!(chinese.fill("%@ Used", &["85%"]), "已用 85%");
        assert_eq!(
            chinese.fill("From %@: %@ credits expire in turn", &["10月18日", "400"]),
            "其中 400 积分 10月18日起陆续到期"
        );
    }

    /// A text the Mac no longer has would be shown by its key.
    #[test]
    fn every_text_named_in_the_code_is_in_the_tables() {
        fn sources(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    sources(&path, found);
                } else if path.extension().is_some_and(|kind| kind == "rs")
                    && !path.ends_with("words.rs")
                {
                    found.push(path);
                }
            }
        }
        let mut files = Vec::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let words = Words::new("en");
        let mut seen = 0;
        let mut missing = Vec::new();
        for file in files {
            let source = std::fs::read_to_string(&file).unwrap();
            for call in ["say(", "fill("] {
                for (at, _) in source.match_indices(call) {
                    let Some(rest) = source[at + call.len()..].trim_start().strip_prefix('"')
                    else {
                        continue;
                    };
                    let key = rest.split('"').next().unwrap();
                    // What a test names, or a key with a quotation mark in it.
                    if key.ends_with('\\') {
                        continue;
                    }
                    seen += 1;
                    if !words.has(key) {
                        missing.push(format!("{}: {key}", file.display()));
                    }
                }
            }
        }
        assert!(seen > 250);
        assert!(missing.is_empty(), "{missing:#?}");
    }

    #[test]
    fn every_windows_text_is_in_every_language() {
        let keys = |own: &str| own.lines().filter_map(entry).collect::<Vec<_>>();
        let english = keys(TABLES[0].2);
        assert!(!english.is_empty());
        for (id, _, own) in TABLES {
            let table = keys(own);
            assert_eq!(table.len(), english.len(), "{id}");
            for ((key, value), (expected, _)) in table.iter().zip(&english) {
                assert_eq!(key, expected, "{id}");
                assert_eq!(
                    value.matches("%@").count(),
                    key.matches("%@").count(),
                    "{id}: {key}"
                );
            }
        }
    }
}
