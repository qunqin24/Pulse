//! GitHub, for Copilot's quota, by the device flow GitHub documents.
//!
//! A sign-in rather than a pasted token: the token `gh` holds would work, and
//! carries the run of somebody's source code. This asks for `read:user`.
use super::{Body, Failure, Front, Prompt, Reply, described, post, send};
use crate::browser;
use pulse_platform::Env;
use serde_json::Value;
use std::time::Duration;

/// The public client of the Copilot plugin.
const CLIENT: &str = "Iv1.b507a08c87ecfe98";
const SCOPE: &str = "read:user";
const CODE: &str = "https://github.com/login/device/code";
const TOKEN: &str = "https://github.com/login/oauth/access_token";
/// Seconds GitHub's codes last.
const CODE_LIFE: i64 = 900;

pub(super) async fn sign_in(env: &Env, front: &dyn Front) -> Result<String, Failure> {
    let reply = ask(env, CODE, &[("client_id", CLIENT), ("scope", SCOPE)]).await?;
    let (Some(code), Some(handle), Some(page)) = (
        reply.text("user_code"),
        reply.text("device_code"),
        reply.text("verification_uri"),
    ) else {
        return Err(refused("login/device/code", None, &reply, &[]));
    };
    // Only when GitHub sends one, which it does not: a link that carries a
    // code is how somebody else's gets approved.
    let complete = reply.text("verification_uri_complete");
    let page = complete.unwrap_or(page);
    if !browser::is_page(page) {
        return Err(Failure::UnreadableReply);
    }
    let started = env.clock.now();
    front.show(Prompt {
        code: code.into(),
        page: page.into(),
        prefilled: complete.is_some(),
    });
    front.open(page).await;

    let fields = [
        ("client_id", CLIENT),
        ("device_code", handle),
        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
    ];
    let mut wait = pause(&reply, 5);
    while (env.clock.now() - started).num_seconds() < CODE_LIFE {
        env.clock.sleep(wait).await;
        let reply = ask(env, TOKEN, &fields).await?;
        if let Some(token) = reply.text("access_token").filter(|token| !token.is_empty()) {
            return Ok(token.into());
        }
        match reply.text("error") {
            None | Some("authorization_pending") => {}
            Some("slow_down") => wait = pause(&reply, 10),
            Some("access_denied") => return Err(Failure::Cancelled),
            Some("expired_token") => return Err(Failure::CodeExpired),
            Some(_) => return Err(refused("login/oauth/access_token", None, &reply, &fields)),
        }
    }
    Err(Failure::CodeExpired)
}

/// Asking sooner than GitHub says earns a `slow_down`.
fn pause(reply: &Reply, usual: i64) -> Duration {
    let seconds = reply
        .json
        .as_ref()
        .and_then(|json| json.get("interval"))
        .and_then(Value::as_i64)
        .unwrap_or(usual);
    Duration::from_secs(seconds.clamp(1, 60).unsigned_abs())
}

async fn ask(env: &Env, url: &str, fields: &[(&str, &str)]) -> Result<Reply, Failure> {
    let mut request = post(url.into(), Body::Json, fields, 20);
    // Without this GitHub answers with a form.
    request
        .headers
        .insert("Accept".into(), "application/json".into());
    let reply = send(env, request).await?;
    // It answers 200 while it waits, so only a failure has another status.
    if reply.status >= 400 {
        let step = url.rsplit('/').next().unwrap_or(url);
        return Err(refused(step, Some(reply.status), &reply, fields));
    }
    if reply.json.is_none() {
        return Err(Failure::UnreadableReply);
    }
    Ok(reply)
}

fn refused(step: &str, status: Option<u16>, reply: &Reply, sent: &[(&str, &str)]) -> Failure {
    let said = reply
        .text("error_description")
        .or_else(|| reply.text("error"));
    Failure::Refused(described(step, status, said, sent))
}

#[cfg(test)]
#[path = "github_tests.rs"]
mod tests;
