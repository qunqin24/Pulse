//! A JetBrains Account, for JetBrains AI's quota once the IDE no longer saves
//! it here. The client is the Junie CLI's; every value is the Mac's, whose
//! `JetBrainsLogin.swift` says where each comes from. The provider renews the
//! login itself while it reads.
use super::{
    Body, Failure, Front, Object, Pages, challenge, claims, described, form, loopback::Loopback,
    moment, post, send, token,
};
use pulse_platform::{AccountCredentials, Env};
use serde_json::Value;
use std::{ops::RangeInclusive, time::Duration};

const AUTHORIZE: &str = "https://junie.jetbrains.com/cli-auth";
const TOKEN: &str = "https://oauth.account.jetbrains.com/oauth2/token";
const CLIENT: &str = "junie-cli";
const SCOPES: &str = "offline_access openid jb-authn-service";
/// The client is registered for these and no others.
const PORTS: RangeInclusive<u16> = 62345..=62364;
const PATIENCE: Duration = Duration::from_secs(300);

pub(super) async fn sign_in(
    env: &Env,
    front: &dyn Front,
    pages: &Pages,
) -> Result<AccountCredentials, Failure> {
    let (verifier, state) = (token()?, token()?);
    let listener = bind(&state).await?;
    // Without a path, as the client is registered.
    let back = format!("http://localhost:{}", listener.port());
    let page = form(&[
        ("client_id", CLIENT),
        ("scope", SCOPES),
        ("state", &state),
        ("code_challenge", &challenge(&verifier)),
        ("code_challenge_method", "S256"),
        ("redirect_uri", &back),
    ]);
    if !front.open(&format!("{AUTHORIZE}?{page}")).await {
        return Err(Failure::BrowserMissing);
    }
    let code = listener.code(env, PATIENCE, pages).await?;
    let fields = [
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", &back),
        ("client_id", CLIENT),
        ("code_verifier", &verifier),
    ];
    let mut request = post(TOKEN.into(), Body::Form, &fields, 30);
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    let reply = send(env, request).await?;
    if reply.status != 200 {
        let said = reply
            .text("error_description")
            .or_else(|| reply.text("error"));
        return Err(Failure::Rejected {
            status: reply.status,
            detail: described("oauth2/token", Some(reply.status), said, &fields),
        });
    }
    reply
        .json
        .as_ref()
        .and_then(|json| login(env, json))
        .ok_or(Failure::UnreadableReply)
}

/// The first free one: another may be held by the Junie CLI's own sign-in.
async fn bind(state: &str) -> Result<Loopback, Failure> {
    for port in PORTS {
        if let Ok(listener) = Loopback::bind(Some(port), "/", state.to_owned()).await {
            return Ok(listener);
        }
    }
    Err(Failure::PortBusy)
}

fn login(env: &Env, json: &Object) -> Option<AccountCredentials> {
    let text = |name: &str| {
        let value = json.get(name)?.as_str()?;
        (!value.is_empty()).then(|| value.to_owned())
    };
    let lifetime = json.get("expires_in").and_then(Value::as_f64)?;
    let id_token = text("id_token");
    let claims = id_token.as_deref().and_then(claims);
    Some(AccountCredentials {
        access_token: text("access_token")?,
        // The quota is asked for with it, so there is no login without one.
        refresh_token: text("refresh_token")?,
        expires_at: moment(env.clock.now(), Some(lifetime).filter(|life| *life > 0.)?)?,
        account_id: None,
        account_name: claims
            .and_then(|claims| claims.get("email")?.as_str().map(str::to_owned))
            .filter(|email| !email.is_empty()),
        id_token,
        sign_in: token().ok()?,
    })
}

#[cfg(test)]
#[path = "jetbrains_tests.rs"]
mod tests;
