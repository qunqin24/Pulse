//! A Cursor account, for Grok Bot. Not OAuth: Cursor's page takes a challenge
//! and a number, and an endpoint hands out the tokens once the page is done.
//! Read out of Cursor's own client, and not a public interface.
use super::{Failure, Front, challenge, claims, described, form, new_slot, send, token};
use chrono::DateTime;
use pulse_model::Instant;
use pulse_platform::{AccountCredentials, Env, Request};
use std::time::Duration;

const PAGE: &str = "https://cursor.com/loginDeepControl";
const POLL: &str = "https://api2.cursor.sh/auth/poll";
const PATIENCE: i64 = 300;
const INTERVAL: Duration = Duration::from_secs(2);

pub(super) async fn sign_in(env: &Env, front: &dyn Front) -> Result<AccountCredentials, Failure> {
    let verifier = token()?;
    let number = new_slot().ok_or(Failure::Unsupported)?;
    let page = form(&[
        ("challenge", &challenge(&verifier)),
        ("uuid", &number),
        ("mode", "login"),
        // Cursor's own name for Grok Bot.
        ("redirectTarget", "sand"),
        ("supportsSelectedTeamLogin", "true"),
    ]);
    let started = env.clock.now();
    if !front.open(&format!("{PAGE}?{page}")).await {
        return Err(Failure::BrowserMissing);
    }
    let fields = [("uuid", number.as_str()), ("verifier", verifier.as_str())];
    while (env.clock.now() - started).num_seconds() < PATIENCE {
        env.clock.sleep(INTERVAL).await;
        if let Some(login) = poll(env, &fields).await? {
            return Ok(login);
        }
    }
    Err(Failure::TimedOut)
}

/// None until the browser has finished. 404 is "not yet", and any other
/// stumble is asked again: only a 403 that gives a reason ends the attempt.
async fn poll(env: &Env, fields: &[(&str, &str)]) -> Result<Option<AccountCredentials>, Failure> {
    let mut request = Request::get(format!("{POLL}?{}", form(fields)));
    request.timeout = Duration::from_secs(20);
    for name in ["Content-Type", "Accept"] {
        request
            .headers
            .insert(name.into(), "application/json".into());
    }
    let Ok(reply) = send(env, request).await else {
        return Ok(None);
    };
    if let (403, Some(said)) = (reply.status, reply.text("error")) {
        let why = described("auth/poll", None, Some(said), fields);
        return Err(Failure::Refused(why.replacen(" — ", ": ", 1)));
    }
    if reply.status != 200 {
        return Ok(None);
    }
    let (Some(access), Some(refresh)) = (reply.text("accessToken"), reply.text("refreshToken"))
    else {
        return Err(Failure::UnreadableReply);
    };
    Ok(Some(AccountCredentials {
        access_token: access.into(),
        refresh_token: refresh.into(),
        id_token: None,
        // The reply states no lifetime; the token does.
        expires_at: expiry(access).ok_or(Failure::UnreadableReply)?,
        account_id: None,
        // Nor does either of them name the account.
        account_name: None,
        sign_in: token()?,
    }))
}

fn expiry(access: &str) -> Option<Instant> {
    let seconds = claims(access)?.get("exp")?.as_f64()?;
    DateTime::from_timestamp_millis((seconds * 1000.) as i64)
}

#[cfg(test)]
#[path = "cursor_tests.rs"]
mod tests;
