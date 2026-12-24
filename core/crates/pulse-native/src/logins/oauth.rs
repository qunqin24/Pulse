//! Claude Code, Codex and Grok: the public OAuth clients of their own tools,
//! with the parameters those tools use. One of them wrong fails in a way that
//! looks like the user's fault, so none is a guess: see
//! `Docs/providers/authentication.md`.
use super::{
    Body, Failure, Front, Object, Pages, Prompt, Reply, challenge, claims, described, form,
    interval, loopback::Loopback, moment, post, send, token,
};
use crate::browser;
use pulse_model::ProviderId;
use pulse_platform::{AccountCredentials, Env};
use serde_json::Value;
use std::time::Duration;

/// How long the browser may take to come back: enough to find a password and a
/// second factor, and not for ever when the sign-in was abandoned.
const PATIENCE: Duration = Duration::from_secs(300);
/// How long a code is good for.
const CODE_LIFE: i64 = 15 * 60;

/// These are not variations on one flow. RFC 8628 polls the token endpoint and
/// gets tokens; OpenAI's polls an endpoint of its own and gets an authorization
/// code together with the proof key it made itself.
enum Device {
    Standard(&'static str),
    OpenAi(&'static str),
}

struct Configuration {
    authorize: &'static str,
    token: &'static str,
    client: &'static str,
    scopes: &'static str,
    /// The only port the client is registered for, when there is one.
    port: Option<u16>,
    path: &'static str,
    extra: &'static [(&'static str, &'static str)],
    /// Anthropic's token endpoint takes JSON, the others a form. Neither
    /// accepts the other.
    sends_json: bool,
    /// Anthropic's exchange carries the state back. OpenAI refuses a field it
    /// does not expect.
    exchanges_state: bool,
    device: Option<Device>,
}

static CLAUDE_CODE: Configuration = Configuration {
    authorize: "https://claude.com/cai/oauth/authorize",
    token: "https://platform.claude.com/v1/oauth/token",
    client: "9d1c250a-e61b-44d9-88ed-5944d1962f5e",
    // The tool also asks to use the plan, which Pulse is only to report on.
    scopes: "user:profile",
    port: None,
    path: "/callback",
    extra: &[("code", "true")],
    sends_json: true,
    exchanges_state: true,
    device: None,
};

static CODEX: Configuration = Configuration {
    authorize: "https://auth.openai.com/oauth/authorize",
    token: "https://auth.openai.com/oauth/token",
    client: "app_EMoamEEZ73f0CkXaXp7hrann",
    // The full set: with fewer, the sign-in ends on OpenAI's error page.
    scopes: "openid profile email offline_access api.connectors.read api.connectors.invoke",
    port: Some(1455),
    path: "/auth/callback",
    extra: &[
        ("id_token_add_organizations", "true"),
        ("codex_cli_simplified_flow", "true"),
        ("originator", "codex_cli_rs"),
    ],
    sends_json: false,
    exchanges_state: false,
    device: Some(Device::OpenAi("https://auth.openai.com/api/accounts")),
};

static GROK: Configuration = Configuration {
    authorize: "https://auth.x.ai/oauth2/authorize",
    token: "https://auth.x.ai/oauth2/token",
    client: "b1a00492-073a-47ea-816f-4c329264a828",
    // Without the tool's scopes for conversations and workspaces, which would
    // let Pulse read the account's chats.
    scopes: "openid email offline_access grok-cli:access",
    port: None,
    path: "/callback",
    extra: &[],
    sends_json: false,
    exchanges_state: false,
    device: Some(Device::Standard("https://auth.x.ai/oauth2/device/code")),
};

fn configuration(provider: ProviderId) -> Option<&'static Configuration> {
    match provider {
        ProviderId::ClaudeCode => Some(&CLAUDE_CODE),
        ProviderId::Codex => Some(&CODEX),
        ProviderId::Grok => Some(&GROK),
        _ => None,
    }
}

pub(super) async fn sign_in(
    env: &Env,
    provider: ProviderId,
    front: &dyn Front,
    pages: &Pages,
) -> Result<AccountCredentials, Failure> {
    let chosen = configuration(provider).ok_or(Failure::Unsupported)?;
    match chosen.device {
        Some(Device::Standard(endpoint)) => standard_device(env, chosen, endpoint, front).await,
        Some(Device::OpenAi(base)) => openai_device(env, chosen, base, front).await,
        None => redirect(env, chosen, front, pages).await,
    }
}

// The browser comes back to this computer.

async fn redirect(
    env: &Env,
    chosen: &Configuration,
    front: &dyn Front,
    pages: &Pages,
) -> Result<AccountCredentials, Failure> {
    let (verifier, state) = (token()?, token()?);
    // First, since the port is part of the address the browser is sent to.
    let listener = Loopback::bind(chosen.port, chosen.path, state.clone()).await?;
    let back = format!("http://localhost:{}{}", listener.port(), chosen.path);
    let page = authorize_page(chosen, &back, &challenge(&verifier), &state);
    if !front.open(&page).await {
        return Err(Failure::BrowserMissing);
    }
    let code = listener.code(env, PATIENCE, pages).await?;
    let mut fields = vec![
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", &back),
        ("client_id", chosen.client),
        ("code_verifier", &verifier),
    ];
    if chosen.exchanges_state {
        fields.push(("state", &state));
    }
    exchange(env, chosen, &fields).await
}

fn authorize_page(chosen: &Configuration, back: &str, challenge: &str, state: &str) -> String {
    let mut fields = chosen.extra.to_vec();
    fields.extend([
        ("client_id", chosen.client),
        ("response_type", "code"),
        ("redirect_uri", back),
        ("scope", chosen.scopes),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
    ]);
    format!("{}?{}", chosen.authorize, form(&fields))
}

// A code is typed on the service's page, and nothing comes back here.

/// A refusal's words, as RFC 6749 names them.
fn error(reply: &Reply) -> Option<&str> {
    reply
        .text("error_description")
        .or_else(|| reply.text("error"))
}

fn last_part(url: &str) -> &str {
    url.rsplit('/').next().unwrap_or(url)
}

async fn show(front: &dyn Front, prompt: Prompt) -> Result<(), Failure> {
    if !browser::is_page(&prompt.page) {
        return Err(Failure::UnreadableReply);
    }
    let page = prompt.page.clone();
    front.show(prompt);
    // The page can be opened again beside the code, so a browser that did not
    // start is not the end.
    front.open(&page).await;
    Ok(())
}

async fn standard_device(
    env: &Env,
    chosen: &Configuration,
    endpoint: &str,
    front: &dyn Front,
) -> Result<AccountCredentials, Failure> {
    let ask = |url: &str, fields: &[(&str, &str)]| {
        let mut request = post(url.to_owned(), Body::Form, fields, 30);
        request
            .headers
            .insert("Accept".into(), "application/json".into());
        request
    };
    let fields = [("client_id", chosen.client), ("scope", chosen.scopes)];
    let reply = send(env, ask(endpoint, &fields)).await?;
    if reply.status != 200 {
        return Err(Failure::Refused(described(
            last_part(endpoint),
            Some(reply.status),
            error(&reply),
            &[],
        )));
    }
    let (Some(code), Some(handle), Some(page)) = (
        reply.text("user_code"),
        reply.text("device_code"),
        reply.text("verification_uri"),
    ) else {
        return Err(Failure::UnreadableReply);
    };
    let complete = reply.text("verification_uri_complete");
    let mut wait = interval(reply.json.as_ref().and_then(|json| json.get("interval")));
    let started = env.clock.now();
    show(
        front,
        Prompt {
            code: code.into(),
            page: complete.unwrap_or(page).into(),
            prefilled: complete.is_some(),
        },
    )
    .await?;

    let fields = [
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ("device_code", handle),
        ("client_id", chosen.client),
    ];
    while (env.clock.now() - started).num_seconds() < CODE_LIFE {
        env.clock.sleep(wait).await;
        let reply = send(env, ask(chosen.token, &fields)).await?;
        if reply.status == 200 {
            let json = reply.json.as_ref().ok_or(Failure::UnreadableReply)?;
            return login(env, json);
        }
        // "Not yet" and a refusal are both a 400: only the body tells them
        // apart.
        match reply.text("error") {
            Some("authorization_pending") => {}
            Some("slow_down") => wait += Duration::from_secs(5),
            _ => {
                return Err(Failure::Refused(described(
                    "oauth/token",
                    Some(reply.status),
                    error(&reply),
                    &fields,
                )));
            }
        }
    }
    Err(Failure::TimedOut)
}

/// OpenAI's own words, which come under several names, or else its page's.
fn openai_refusal(step: &str, reply: &Reply, sent: &[(&str, &str)]) -> Failure {
    let named = ["error_description", "detail", "message", "error"]
        .into_iter()
        .find_map(|name| reply.text(name));
    // A JSON body without any of them may hold anything, a token included.
    let page = reply
        .json
        .is_none()
        .then(|| String::from_utf8_lossy(&reply.body))
        .map(|text| text.trim().chars().take(160).collect::<String>());
    Failure::Refused(described(
        step,
        Some(reply.status),
        named.or(page.as_deref()),
        sent,
    ))
}

async fn openai_device(
    env: &Env,
    chosen: &Configuration,
    base: &str,
    front: &dyn Front,
) -> Result<AccountCredentials, Failure> {
    let ask = |step: &str, fields: &[(&str, &str)]| {
        post(format!("{base}/deviceauth/{step}"), Body::Json, fields, 30)
    };
    let reply = send(env, ask("usercode", &[("client_id", chosen.client)])).await?;
    if reply.status != 200 {
        return Err(openai_refusal("usercode", &reply, &[]));
    }
    let (Some(code), Some(handle)) = (
        reply.text("user_code").or_else(|| reply.text("usercode")),
        reply.text("device_auth_id"),
    ) else {
        return Err(Failure::UnreadableReply);
    };
    let wait = interval(reply.json.as_ref().and_then(|json| json.get("interval")));
    let started = env.clock.now();
    show(
        front,
        Prompt {
            code: code.into(),
            page: "https://auth.openai.com/codex/device".into(),
            prefilled: false,
        },
    )
    .await?;

    let fields = [("device_auth_id", handle), ("user_code", code)];
    while (env.clock.now() - started).num_seconds() < CODE_LIFE {
        let reply = send(env, ask("token", &fields)).await?;
        match reply.status {
            // "Not yet", by OpenAI's own convention.
            403 | 404 => env.clock.sleep(wait).await,
            200 => {
                let (Some(code), Some(verifier)) = (
                    reply.text("authorization_code"),
                    reply.text("code_verifier"),
                ) else {
                    return Err(Failure::UnreadableReply);
                };
                let fields = [
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    (
                        "redirect_uri",
                        "https://auth.openai.com/deviceauth/callback",
                    ),
                    ("client_id", chosen.client),
                    ("code_verifier", verifier),
                ];
                return exchange(env, chosen, &fields).await;
            }
            _ => return Err(openai_refusal("deviceauth/token", &reply, &fields)),
        }
    }
    Err(Failure::TimedOut)
}

// Tokens.

/// The renewed login, still under the sign-in it came from. A service that
/// sends no new refresh token leaves the old one valid.
pub(super) async fn refresh(
    env: &Env,
    provider: ProviderId,
    held: &AccountCredentials,
) -> Result<AccountCredentials, Failure> {
    let chosen = configuration(provider).ok_or(Failure::Unsupported)?;
    let fields = [
        ("grant_type", "refresh_token"),
        ("refresh_token", held.refresh_token.as_str()),
        ("client_id", chosen.client),
        ("scope", chosen.scopes),
    ];
    let mut next = exchange(env, chosen, &fields).await?;
    if next.refresh_token.is_empty() {
        next.refresh_token.clone_from(&held.refresh_token);
    }
    next.account_name = next.account_name.or_else(|| held.account_name.clone());
    next.account_id = next.account_id.or_else(|| held.account_id.clone());
    next.id_token.clone_from(&held.id_token);
    next.sign_in.clone_from(&held.sign_in);
    Ok(next)
}

async fn exchange(
    env: &Env,
    chosen: &Configuration,
    fields: &[(&str, &str)],
) -> Result<AccountCredentials, Failure> {
    let body = if chosen.sends_json {
        Body::Json
    } else {
        Body::Form
    };
    let reply = send(env, post(chosen.token.into(), body, fields, 30)).await?;
    // Before the body: a refusal can be a page.
    if reply.status != 200 {
        return Err(Failure::Rejected {
            status: reply.status,
            detail: described("oauth/token", Some(reply.status), error(&reply), fields),
        });
    }
    login(env, reply.json.as_ref().ok_or(Failure::UnreadableReply)?)
}

fn login(env: &Env, json: &Object) -> Result<AccountCredentials, Failure> {
    let text = |name: &str| json.get(name).and_then(Value::as_str);
    let access = text("access_token").ok_or(Failure::UnreadableReply)?;
    let expires_at = json
        .get("expires_in")
        .and_then(Value::as_f64)
        .and_then(|seconds| moment(env.clock.now(), seconds))
        .ok_or(Failure::UnreadableReply)?;
    Ok(AccountCredentials {
        access_token: access.into(),
        refresh_token: text("refresh_token").unwrap_or_default().into(),
        id_token: None,
        expires_at,
        account_id: account_id(access),
        account_name: account_name(json),
        sign_in: token()?,
    })
}

/// What tells two accounts of one provider apart. OpenAI and xAI put an email
/// in the ID token, Anthropic in the reply.
fn account_name(json: &Object) -> Option<String> {
    let filled = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .filter(|email| !email.is_empty())
            .map(str::to_owned)
    };
    let held = json
        .get("id_token")
        .and_then(Value::as_str)
        .and_then(claims);
    filled(held.as_ref().and_then(|claims| claims.get("email")))
        .or_else(|| filled(json.get("account")?.get("email_address")))
}

/// Codex's usage endpoint wants it in a header, and only the token has it.
fn account_id(access: &str) -> Option<String> {
    claims(access)?
        .get("https://api.openai.com/auth")?
        .get("chatgpt_account_id")?
        .as_str()
        .map(str::to_owned)
}

#[cfg(test)]
#[path = "oauth_tests.rs"]
mod tests;
