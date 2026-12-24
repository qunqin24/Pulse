//! `pulse://` links, as the Mac's `PulseLink`. Any web page can send one, so
//! only these forms are read and a link only ever chooses a settings page.
use pulse_model::AccountKey;

/// Far more than an account's link needs.
const LIMIT: usize = 200;

#[derive(PartialEq, Eq)]
pub(crate) enum Link {
    Settings,
    Integrations,
    Account(AccountKey),
}

pub(crate) fn parse(link: &str) -> Option<Link> {
    if link.len() > LIMIT || !link.bytes().all(|byte| byte.is_ascii_graphic()) {
        return None;
    }
    let (scheme, rest) = link.split_once("://")?;
    // No query, fragment, user or other separator.
    if !scheme.eq_ignore_ascii_case("pulse") || rest.contains(['?', '#', '@', '\\']) {
        return None;
    }
    let (host, path) = match rest.split_once('/') {
        Some((host, path)) => (host, path),
        None => (rest, ""),
    };
    match host.to_ascii_lowercase().as_str() {
        "settings" if path.is_empty() => Some(Link::Settings),
        "integrations" if path.is_empty() => Some(Link::Integrations),
        "account" if !path.contains('/') => account(path).map(Link::Account),
        _ => None,
    }
}

/// The one part after `account/`, which must be exactly an account's id.
fn account(part: &str) -> Option<AccountKey> {
    let id = decoded(part)?;
    let plain = !id.is_empty()
        && !id.contains('/')
        && !id.chars().any(|c| c.is_whitespace() || c.is_control())
        && id.matches('#').count() <= 1;
    let account: AccountKey = plain.then(|| id.parse().ok()).flatten()?;
    (account.id() == id).then_some(account)
}

fn decoded(text: &str) -> Option<String> {
    let mut bytes = text.bytes();
    let mut out = Vec::new();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            out.push(byte);
            continue;
        }
        let digit = |byte: u8| char::from(byte).to_digit(16);
        let high = digit(bytes.next()?)?;
        let low = digit(bytes.next()?)?;
        out.push(u8::try_from(high * 16 + low).ok()?);
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::ProviderId;

    #[test]
    fn the_three_links_are_read() {
        for link in ["pulse://settings", "PULSE://Settings/"] {
            assert!(parse(link) == Some(Link::Settings), "{link}");
        }
        assert!(parse("pulse://integrations") == Some(Link::Integrations));
        let codex = AccountKey::primary(ProviderId::Codex);
        assert!(parse("pulse://account/codex") == Some(Link::Account(codex)));
        let work = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "work".into(),
        };
        assert!(parse("pulse://account/claudeCode%23work") == Some(Link::Account(work)));
    }

    #[test]
    fn anything_else_does_nothing() {
        for link in [
            "",
            "pulse:",
            "pulse:settings",
            "https://account/codex",
            "pulse://account/codex#work",
            "pulse://account/codex%23",
            "pulse://account/codex/extra",
            "pulse://account/codex%2Fextra",
            "pulse://account/codex%",
            "pulse://account/codex%zz",
            "pulse://account/codex%20",
            "pulse://account/codex?refresh=true",
            "pulse://account/unknown",
            "pulse://account/",
            "pulse://user@account/codex",
            "pulse://account:80/codex",
            "pulse://settings/extra",
            "pulse://settings//",
            "pulse://refresh/codex",
            "pulse://account/claudeCode%23work%23other",
            "pulse://settings\" --demo",
        ] {
            assert!(parse(link).is_none(), "{link}");
        }
        assert!(parse(&format!("pulse://account/codex%23{}", "a".repeat(200))).is_none());
    }
}
