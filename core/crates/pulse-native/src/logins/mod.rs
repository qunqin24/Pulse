//! Signing Pulse in to an account of its own, and keeping it signed in.
//!
//! A port of the Mac's `OAuthLogin`, `GitHubDeviceLogin`, `CursorWebLogin`
//! and `JetBrainsLogin`.
//! Pulse cannot register with these services, so each sign-in drives the public
//! client of the service's own tool. Settings says so before it starts.
//!
//! The tools' own logins are neither read nor changed. Dropping the future
//! that `sign_in` returns cancels it, and closes the port it listened on.
mod cursor;
mod github;
mod jetbrains;
mod loopback;
mod oauth;
#[cfg(test)]
mod testing;

use async_trait::async_trait;
use base64::{
    Engine as _,
    engine::{
        DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig, general_purpose::URL_SAFE_NO_PAD,
    },
};
use pulse_model::{AccountKey, Instant, ProviderId, Unavailability};
use pulse_platform::{AccountCredentials, Env, Request, StoredLogin};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::time::Duration;

type Object = Map<String, Value>;

/// A code to type on the service's own page.
#[derive(Clone, PartialEq, Eq)]
pub struct Prompt {
    pub code: String,
    pub page: String,
    /// The page's address already carries the code. Only ever the service's
    /// own decision: Pulse does not put it there.
    pub prefilled: bool,
}

/// What a sign-in asks of the window.
#[async_trait]
pub trait Front: Send + Sync {
    /// Opens a page in the user's browser. False when nothing was opened.
    async fn open(&self, page: &str) -> bool;
    /// A code has come. Its page is opened next.
    fn show(&self, prompt: Prompt);
}

/// What the browser says when it comes back to Pulse, in the user's language.
#[derive(Clone, Default)]
pub struct Pages {
    pub done: String,
    pub failed: String,
    pub closed: String,
}

// No Debug: this is the secret itself.
pub enum Granted {
    Login(AccountCredentials),
    /// GitHub's, which is kept as a key.
    Token(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Pulse has no way to sign in to this service.
    Unsupported,
    /// The one port the service's client accepts is in use.
    PortBusy,
    Cancelled,
    BrowserMissing,
    /// The browser never came back.
    TimedOut,
    /// Nobody typed the code while it was good.
    CodeExpired,
    /// In the service's own words.
    Refused(String),
    UnreadableReply,
    Unreachable,
    /// The token endpoint's answer other than 200. Apart from `Refused`, so a
    /// renewal can tell a busy service from a refused login.
    Rejected {
        status: u16,
        detail: String,
    },
}

/// Text to translate, or a service's own.
#[derive(Debug, PartialEq, Eq)]
pub enum Said<'a> {
    Ours(&'static str),
    Theirs(&'a str),
}

impl Failure {
    pub fn said(&self) -> Said<'_> {
        Said::Ours(match self {
            Self::Unsupported => "This provider can't be signed in to from Pulse.",
            Self::PortBusy => "Finish or close the sign-in already running, then try again.",
            Self::Cancelled => "Sign-in was cancelled.",
            Self::BrowserMissing => "Pulse couldn't open the browser.",
            Self::TimedOut => "The browser didn't come back. If it showed an error, try again.",
            Self::CodeExpired => "The browser didn't come back.",
            Self::UnreadableReply => "Couldn't read the reply.",
            Self::Unreachable => "The service didn't respond.",
            Self::Refused(why) | Self::Rejected { detail: why, .. } => return Said::Theirs(why),
        })
    }
}

/// Runs one sign-in to its end.
pub async fn sign_in(
    env: &Env,
    provider: ProviderId,
    front: &dyn Front,
    pages: &Pages,
) -> Result<Granted, Failure> {
    match provider {
        ProviderId::Copilot => github::sign_in(env, front).await.map(Granted::Token),
        ProviderId::GrokBot => cursor::sign_in(env, front).await.map(Granted::Login),
        ProviderId::JetBrainsAI => jetbrains::sign_in(env, front, pages)
            .await
            .map(Granted::Login),
        _ => oauth::sign_in(env, provider, front, pages)
            .await
            .map(Granted::Login),
    }
}

/// Whether a second account of this provider can be signed in to.
pub fn adds_by_sign_in(provider: ProviderId) -> bool {
    matches!(
        provider,
        ProviderId::ClaudeCode | ProviderId::Codex | ProviderId::Grok | ProviderId::GrokBot
    )
}

/// Whether a second account of this provider is another server's address and
/// key, typed in.
pub fn adds_by_address(provider: ProviderId) -> bool {
    matches!(provider, ProviderId::Sub2api | ProviderId::NewAPI)
}

/// Whether Pulse reads this account with a login of its own, in `accounts.dat`.
pub fn keeps_login(account: &AccountKey) -> bool {
    if account.is_primary() {
        account.provider == ProviderId::GrokBot
    } else {
        adds_by_sign_in(account.provider)
    }
}

/// Whether a login of Pulse's own may be held for it, in `accounts.dat`.
/// JetBrains AI's is asked for only when the IDE saved no quota, and the
/// provider reads and renews it itself.
pub fn may_keep_login(account: &AccountKey) -> bool {
    keeps_login(account) || (account.is_primary() && account.provider == ProviderId::JetBrainsAI)
}

/// Whether the account is put right by signing in from Settings, rather than
/// in the provider's own tool.
pub fn signs_in_here(account: &AccountKey) -> bool {
    may_keep_login(account) || (account.is_primary() && account.provider == ProviderId::Copilot)
}

/// A new account's slot. Never used again, so that a later account cannot
/// inherit a removed one's settings.
pub fn new_slot() -> Option<String> {
    let mut bytes = random::<16>()?;
    // A version 4 UUID, as the Mac writes.
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Some(
        [&hex[..4], &hex[4..6], &hex[6..8], &hex[8..10], &hex[10..]]
            .map(|part| part.concat())
            .join("-"),
    )
}

/// The login to read an account with, renewed first when it is about to
/// expire. Nothing else renews it: a tool keeps only its own login fresh.
pub async fn current(
    env: &Env,
    account: &AccountKey,
) -> Result<AccountCredentials, Unavailability> {
    let StoredLogin::Login(login) = env.secrets.login(account) else {
        return Err(Unavailability::SignedOut);
    };
    if is_fresh(&login, env.clock.now()) {
        return Ok(login);
    }
    let renewed = oauth::refresh(env, account.provider, &login)
        .await
        .map_err(|failure| renewal_failure(&failure))?;
    // Compare-and-set under the store's lock. Refused when a newer login is
    // already there, and that one is used from the next reading on; refused as
    // well when the account was removed, whose tokens are then not used either.
    if !env.secrets.renew(account, renewed.clone())
        && matches!(env.secrets.login(account), StoredLogin::Absent)
    {
        return Err(Unavailability::SignedOut);
    }
    Ok(renewed)
}

/// A minute's headroom: a token that expires on its way comes back refused.
fn is_fresh(login: &AccountCredentials, now: Instant) -> bool {
    (login.expires_at - now).num_milliseconds() > 60_000
}

/// Only a refused login is signed out: that drops the last reading, which a
/// dropped network or a busy service must not.
fn renewal_failure(failure: &Failure) -> Unavailability {
    match failure {
        Failure::Unreachable => Unavailability::Unreachable,
        Failure::Rejected { status: 429, .. } => Unavailability::RateLimited,
        Failure::Rejected {
            status: 500..=599, ..
        } => Unavailability::ServerError,
        Failure::UnreadableReply => Unavailability::UnreadableReply,
        _ => Unavailability::SignedOut,
    }
}

// What the sign-ins share.

/// None when the system has no randomness to give. The proof key and the state
/// both rest on it, so there is no weaker source to fall back to.
fn random<const LENGTH: usize>() -> Option<[u8; LENGTH]> {
    let mut bytes = [0; LENGTH];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes)
}

/// 32 bytes as base64url: a PKCE verifier, or a state.
fn token() -> Result<String, Failure> {
    random::<32>()
        .map(|bytes| URL_SAFE_NO_PAD.encode(bytes))
        .ok_or(Failure::Unsupported)
}

/// PKCE's S256: of the encoded text, not of the bytes behind it.
fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// Everything but the unreserved set, which is what a form body wants.
fn form_encoded(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(name, value)| format!("{name}={}", form_encoded(value)))
        .collect::<Vec<_>>()
        .join("&")
}

fn json(fields: &[(&str, &str)]) -> Vec<u8> {
    let object: Object = fields
        .iter()
        .map(|(name, value)| ((*name).to_owned(), Value::from(*value)))
        .collect();
    Value::Object(object).to_string().into_bytes()
}

struct Reply {
    status: u16,
    /// None when the body is not a JSON object.
    json: Option<Object>,
    body: Vec<u8>,
}

impl Reply {
    fn text(&self, name: &str) -> Option<&str> {
        self.json.as_ref()?.get(name)?.as_str()
    }
}

async fn send(env: &Env, request: Request) -> Result<Reply, Failure> {
    let reply = env
        .http
        .send(request)
        .await
        .map_err(|_| Failure::Unreachable)?;
    Ok(Reply {
        status: reply.status,
        json: serde_json::from_slice(&reply.body).ok(),
        body: reply.body,
    })
}

enum Body {
    /// `application/x-www-form-urlencoded`.
    Form,
    Json,
}

fn post(url: String, body: Body, fields: &[(&str, &str)], seconds: u64) -> Request {
    let mut request = Request::get(url);
    request.method = "POST".into();
    request.timeout = Duration::from_secs(seconds);
    let (kind, body) = match body {
        Body::Form => (
            "application/x-www-form-urlencoded",
            form(fields).into_bytes(),
        ),
        Body::Json => ("application/json", json(fields)),
    };
    request.headers.insert("Content-Type".into(), kind.into());
    request.body = Some(body);
    request
}

/// A refusal in enough detail to act on: which step, what status, and the
/// service's own words. Left out when they repeat something that was `sent`,
/// so that no code or token is shown.
fn described(step: &str, status: Option<u16>, said: Option<&str>, sent: &[(&str, &str)]) -> String {
    const LONGEST: usize = 300;
    let step = status.map_or_else(
        || step.to_owned(),
        |status| format!("{step}: HTTP {status}"),
    );
    let said = said.map(str::trim).filter(|said| {
        !said.is_empty()
            && !sent
                .iter()
                .any(|(_, value)| value.len() >= 8 && said.contains(value))
    });
    match said {
        Some(said) => format!(
            "{step} — {}",
            said.chars().take(LONGEST).collect::<String>()
        ),
        None => step,
    }
}

/// The seconds between two questions, written as a number or as text.
fn interval(value: Option<&Value>) -> Duration {
    let seconds = match value {
        Some(Value::String(text)) => text.parse().ok(),
        Some(value) => value.as_f64(),
        None => None,
    };
    // No code lives longer than fifteen minutes.
    Duration::try_from_secs_f64(seconds.unwrap_or(5.).clamp(1., 900.))
        .unwrap_or(Duration::from_secs(5))
}

fn moment(now: Instant, seconds: f64) -> Option<Instant> {
    let span = chrono::TimeDelta::try_milliseconds((seconds * 1000.) as i64)?;
    now.checked_add_signed(span)
}

/// What a token says about itself. Not checked: it is only read for a name and
/// a date, and the service that takes the token checks it.
fn claims(token: &str) -> Option<Object> {
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::URL_SAFE,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let mut parts = token.split('.').filter(|part| !part.is_empty());
    let (_, body, _) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let body = body.replace('+', "-").replace('/', "_");
    serde_json::from_slice(&LENIENT.decode(body).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_slot_is_a_fresh_version_4_number() {
        let (one, other) = (new_slot().unwrap(), new_slot().unwrap());
        assert_ne!(one, other);
        let parts: Vec<usize> = one.split('-').map(str::len).collect();
        assert_eq!(parts, [8, 4, 4, 4, 12]);
        assert_eq!(one.as_bytes()[14], b'4');
        assert!(b"89ab".contains(&one.as_bytes()[19]));
    }

    #[test]
    fn forms_escape_everything_that_means_something() {
        assert_eq!(
            form(&[("a", "b+c/d=e f&g"), ("c", "~._-")]),
            "a=b%2Bc%2Fd%3De%20f%26g&c=~._-"
        );
    }

    #[test]
    fn a_wait_is_read_from_a_number_or_text_and_kept_sensible() {
        for (value, seconds) in [
            (serde_json::json!(7), 7),
            (serde_json::json!("8"), 8),
            (serde_json::json!(0), 1),
            (serde_json::json!(-3), 1),
            (serde_json::json!(1e300), 900),
            (serde_json::json!("soon"), 5),
            (serde_json::json!(null), 5),
        ] {
            assert_eq!(
                interval(Some(&value)),
                Duration::from_secs(seconds),
                "{value}"
            );
        }
        assert_eq!(interval(None), Duration::from_secs(5));
    }

    #[test]
    fn only_a_whole_token_is_read() {
        let token = testing::jwt(&serde_json::json!({"email": "é@example.com"}));
        assert_eq!(claims(&token).unwrap()["email"], "é@example.com");
        for broken in ["", "a.b", "a.b.c", &format!("{token}.more"), "a.!!!.c"] {
            assert!(claims(broken).is_none(), "{broken}");
        }
    }

    // GatewayAccountsTests.whichProviders, and who signs in.
    #[test]
    fn who_takes_another_account_and_how() {
        for provider in ProviderId::ALL.iter().copied() {
            assert!(!(adds_by_sign_in(provider) && adds_by_address(provider)));
            let account = AccountKey::primary(provider);
            assert_eq!(keeps_login(&account), provider == ProviderId::GrokBot);
            assert_eq!(
                may_keep_login(&account),
                matches!(provider, ProviderId::GrokBot | ProviderId::JetBrainsAI)
            );
            assert_eq!(
                signs_in_here(&account),
                may_keep_login(&account) || provider == ProviderId::Copilot
            );
        }
    }
}
