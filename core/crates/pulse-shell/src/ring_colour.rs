//! A colour of the user's own for one account's rings, kept as "#RRGGBB"
//! (`RingTint` in Sources/Pulse/Panel/UsageTint.swift).
use crate::{
    options::{ChoiceView, Kind, OptionView},
    view::{AccountView, Tone},
    words::Words,
};
use pulse_native::settings::Account;

/// The Mac's. The first is what "Custom" starts with: something visibly chosen
/// rather than the colour that the automatic one happened to show.
pub const SUGGESTIONS: [&str; 5] = ["#4099FF", "#B380FF", "#FF70B8", "#FF8F33", "#33D1D1"];

/// None for anything that is not a plain colour.
pub fn read(text: &str) -> Option<String> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    (digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| format!("#{}", digits.to_ascii_uppercase()))
}

pub fn chosen(entry: Option<&Account>) -> Option<String> {
    entry?.ring_colour.as_deref().and_then(read)
}

/// Makes the change of one of the two rows. False when it says nothing known.
pub fn put(entry: &mut Account, id: &str, value: &str) -> bool {
    let wanted = match (id, value) {
        ("ringColour", "automatic") => None,
        ("ringColour", "custom") => {
            chosen(Some(entry)).or_else(|| SUGGESTIONS.first().map(|first| (*first).into()))
        }
        ("colour", value) => match read(value) {
            Some(colour) => Some(colour),
            None => return false,
        },
        _ => return false,
    };
    entry.ring_colour = wanted;
    true
}

/// "Ring colour", and the colour itself once there is one to change.
pub fn rows(words: &Words, account: &str, entry: Option<&Account>) -> Vec<OptionView> {
    let chosen = chosen(entry);
    let choice = |id: &str, name: String| ChoiceView {
        id: id.into(),
        name,
    };
    let note = if chosen.is_none() {
        "Coloured by how much is left."
    } else {
        "A colour of your own, whatever the usage."
    };
    let mut rows = vec![OptionView {
        id: "ringColour".into(),
        account: Some(account.into()),
        kind: Kind::Choice,
        icon: "line-palette".into(),
        name: words.say("Ring colour"),
        note: Some(words.say(note)),
        value: if chosen.is_none() {
            "automatic"
        } else {
            "custom"
        }
        .into(),
        choices: vec![
            choice("automatic", words.say("Automatic")),
            choice("custom", words.say("Custom")),
        ],
        enabled: true,
    }];
    if let Some(colour) = chosen {
        rows.push(OptionView {
            id: "colour".into(),
            account: Some(account.into()),
            kind: Kind::Colour,
            icon: "line-pipette".into(),
            name: words.say("Colour"),
            note: Some(colour.clone()),
            value: colour,
            choices: SUGGESTIONS
                .iter()
                .map(|colour| choice(colour, (*colour).into()))
                .collect(),
            enabled: true,
        });
    }
    rows
}

/// Colours the account's rings. A spent limit keeps its own colour: that it is
/// used up must be seen whatever was chosen.
pub fn dress(account: &mut AccountView, entry: Option<&Account>) {
    let chosen = chosen(entry);
    for ring in [&mut account.ring, &mut account.second]
        .into_iter()
        .flatten()
    {
        ring.colour = chosen.clone().filter(|_| ring.tone != Tone::Spent);
    }
}

/// What the sliver is coloured with while the rings are in the edge: the worst
/// of them, once one has reached the line at which it turns red.
pub fn alert(accounts: &[AccountView]) -> Option<Tone> {
    let has = |tone| {
        accounts
            .iter()
            .filter_map(|account| account.ring.as_ref())
            .any(|ring| ring.tone == tone)
    };
    [Tone::Spent, Tone::Warning]
        .into_iter()
        .find(|tone| has(*tone))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_kept_in_one_form_and_nonsense_is_refused() {
        assert_eq!(read(" 4099ff ").as_deref(), Some("#4099FF"));
        for text in ["", "#fff", "#4099FF80", "blue", "#40 9FF", "#4099Fé"] {
            assert_eq!(read(text), None, "{text}");
        }
        for text in SUGGESTIONS {
            assert_eq!(read(text).as_deref(), Some(text));
        }
    }

    #[test]
    fn custom_starts_with_a_colour_and_automatic_forgets_it() {
        let mut entry = Account::default();
        assert!(put(&mut entry, "ringColour", "custom"));
        assert_eq!(chosen(Some(&entry)).as_deref(), Some(SUGGESTIONS[0]));
        assert!(put(&mut entry, "colour", "#123abc"));
        // Choosing "Custom" once more changes nothing.
        assert!(put(&mut entry, "ringColour", "custom"));
        assert_eq!(chosen(Some(&entry)).as_deref(), Some("#123ABC"));
        assert!(!put(&mut entry, "colour", "red"));
        assert!(!put(&mut entry, "ringColour", "green"));
        let words = Words::keys();
        assert_eq!(rows(&words, "codex", Some(&entry)).len(), 2);
        for language in crate::words::LANGUAGES {
            let words = Words::new(language);
            for key in [
                "Ring colour",
                "Coloured by how much is left.",
                "A colour of your own, whatever the usage.",
                "Automatic",
                "Custom",
                "Colour",
            ] {
                assert!(words.has(key), "{language}: {key}");
            }
        }
        assert!(put(&mut entry, "ringColour", "automatic"));
        assert_eq!(rows(&words, "codex", Some(&entry)).len(), 1);
        // One written by hand that is no colour counts as none.
        entry.ring_colour = Some("green".into());
        assert_eq!(rows(&words, "codex", Some(&entry))[0].value, "automatic");
    }
}
