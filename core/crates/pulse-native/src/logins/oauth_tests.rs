use super::super::testing::{NOTHING, START, Service, Setting, Window, at, failure, jwt, pages};
use super::super::{current, renewal_failure};
use super::*;
use crate::secrets::tests::store;
use pulse_model::{AccountKey, Unavailability};
use pulse_platform::{SecretStore as _, StoredLogin};
use serde_json::json;
use std::sync::Arc;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use url::Url;

fn pairs(fields: &[(&str, &str)]) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

async fn run(
    setting: &Setting,
    provider: ProviderId,
    window: &Window,
) -> Result<AccountCredentials, Failure> {
    sign_in(&setting.env, provider, window, &pages()).await
}

/// Goes back to Pulse as a browser would, with this state or the right one.
async fn come_back(window: &Window, state: Option<&str>) -> Vec<(String, String)> {
    let page = loop {
        if let Some(page) = window.opened.lock().unwrap().first() {
            break page.clone();
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    };
    let page = Url::parse(&page).unwrap();
    let query: Vec<(String, String)> = page.query_pairs().into_owned().collect();
    let value = |name: &str| query.iter().find(|(n, _)| n == name).unwrap().1.clone();
    let back = Url::parse(&value("redirect_uri")).unwrap();
    let state = state.map_or_else(|| value("state"), str::to_owned);
    let mut stream = TcpStream::connect(("127.0.0.1", back.port().unwrap()))
        .await
        .unwrap();
    let head = format!(
        "GET {}?code=made-up-code&state={state} HTTP/1.1\r\n\r\n",
        back.path()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.read_to_end(&mut Vec::new()).await.unwrap();
    query
}

#[tokio::test]
async fn claude_code_signs_in_through_the_browser() {
    let setting = Setting::stopped(&[(
        200,
        r#"{"access_token":"made-up-access","refresh_token":"made-up-refresh",
            "expires_in":28800,"account":{"email_address":"somebody@example.com"}}"#,
    )]);
    let window = Window::default();
    let (login, query) = tokio::join!(
        run(&setting, ProviderId::ClaudeCode, &window),
        come_back(&window, None)
    );
    let login = login.unwrap_or_else(|failure| panic!("{failure:?}"));
    assert_eq!(login.access_token, "made-up-access");
    assert_eq!(login.refresh_token, "made-up-refresh");
    assert_eq!(login.account_name.as_deref(), Some("somebody@example.com"));
    assert_eq!(login.expires_at, at(START + 28800));
    assert!(!login.sign_in.is_empty());

    let page = window.opened.lock().unwrap()[0].clone();
    assert!(page.starts_with("https://claude.com/cai/oauth/authorize?code=true&client_id="));
    let value = |name: &str| query.iter().find(|(n, _)| n == name).unwrap().1.clone();
    assert_eq!(value("client_id"), "9d1c250a-e61b-44d9-88ed-5944d1962f5e");
    assert_eq!(value("response_type"), "code");
    assert_eq!(value("scope"), "user:profile");
    assert_eq!(value("code_challenge_method"), "S256");
    assert!(value("redirect_uri").starts_with("http://localhost:"));

    let asked = setting.service.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].url, "https://platform.claude.com/v1/oauth/token");
    assert_eq!(asked[0].header("Content-Type"), Some("application/json"));
    assert_eq!(asked[0].timeout, std::time::Duration::from_secs(30));
    let body = Service::json(&asked[0]);
    // The proof key belongs to the challenge, and only it leaves Pulse now.
    assert_eq!(
        challenge(body["code_verifier"].as_str().unwrap()),
        value("code_challenge")
    );
    assert_eq!(
        body,
        json!({
            "grant_type": "authorization_code",
            "code": "made-up-code",
            "redirect_uri": value("redirect_uri"),
            "client_id": "9d1c250a-e61b-44d9-88ed-5944d1962f5e",
            "code_verifier": body["code_verifier"],
            "state": value("state"),
        })
    );
}

#[tokio::test]
async fn another_state_is_never_exchanged() {
    let setting = Setting::stopped(&[]);
    let window = Window::default();
    let (login, _) = tokio::join!(
        run(&setting, ProviderId::ClaudeCode, &window),
        come_back(&window, Some("another"))
    );
    assert_eq!(failure(login), Failure::Cancelled);
    assert!(setting.service.asked().is_empty());
}

#[tokio::test]
async fn without_a_browser_or_an_answer_the_sign_in_ends() {
    let setting = Setting::new(&[]);
    let window = Window {
        no_browser: true,
        ..Window::default()
    };
    assert_eq!(
        failure(run(&setting, ProviderId::ClaudeCode, &window).await),
        Failure::BrowserMissing
    );
    assert_eq!(
        failure(run(&setting, ProviderId::ClaudeCode, &Window::default()).await),
        Failure::TimedOut
    );
    assert_eq!(setting.waited(), 300);
    assert_eq!(
        failure(run(&setting, ProviderId::Cursor, &window).await),
        Failure::Unsupported
    );
}

#[test]
fn the_addresses_carry_what_each_client_is_registered_for() {
    let page = authorize_page(&CODEX, "http://localhost:1455/auth/callback", "c", "s");
    assert_eq!(
        page,
        "https://auth.openai.com/oauth/authorize?id_token_add_organizations=true\
         &codex_cli_simplified_flow=true&originator=codex_cli_rs\
         &client_id=app_EMoamEEZ73f0CkXaXp7hrann&response_type=code\
         &redirect_uri=http%3A%2F%2Flocalhost%3A1455%2Fauth%2Fcallback\
         &scope=openid%20profile%20email%20offline_access%20api.connectors.read%20api.connectors.invoke\
         &code_challenge=c&code_challenge_method=S256&state=s"
    );
    assert_eq!((CODEX.port, CODEX.path), (Some(1455), "/auth/callback"));
    assert_eq!((CLAUDE_CODE.port, GROK.port), (None, None));
    let page = authorize_page(&GROK, "http://localhost:9/callback", "c", "s");
    assert!(page.starts_with(
        "https://auth.x.ai/oauth2/authorize?client_id=b1a00492-073a-47ea-816f-4c329264a828&"
    ));
    assert!(page.contains("scope=openid%20email%20offline_access%20grok-cli%3Aaccess&"));
}

/// The example in RFC 7636, appendix B.
#[test]
fn the_challenge_is_the_hash_of_the_encoded_text() {
    assert_eq!(
        challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
    );
    let (one, other) = (token().unwrap(), token().unwrap());
    assert_eq!(one.len(), 43);
    assert_ne!(one, other);
}

const GROK_CODE: &str = r#"{"user_code":"MADE-UP","device_code":"made-up-handle",
    "verification_uri":"https://x.ai/device","interval":"7"}"#;

#[tokio::test]
async fn grok_waits_for_the_code_to_be_typed() {
    let id = jwt(&json!({"email": "somebody@example.com"}));
    let done = json!({"access_token": "made-up-access", "refresh_token": "made-up-refresh",
        "expires_in": 3600, "id_token": id})
    .to_string();
    let setting = Setting::new(&[
        (200, GROK_CODE),
        (400, r#"{"error":"authorization_pending"}"#),
        (400, r#"{"error":"slow_down"}"#),
        (200, &done),
    ]);
    let window = Window::default();
    let login = run(&setting, ProviderId::Grok, &window).await.ok().unwrap();
    assert_eq!(login.account_name.as_deref(), Some("somebody@example.com"));
    // 7, 7, then 5 more.
    assert_eq!(setting.waited(), 26);
    let prompt = window.shown.lock().unwrap()[0].clone();
    assert!(prompt.code == "MADE-UP" && !prompt.prefilled);
    assert_eq!(*window.opened.lock().unwrap(), ["https://x.ai/device"]);

    let asked = setting.service.asked();
    assert_eq!(asked[0].url, "https://auth.x.ai/oauth2/device/code");
    assert_eq!(asked[0].header("Accept"), Some("application/json"));
    assert_eq!(
        Service::form(&asked[0]),
        pairs(&[
            ("client_id", "b1a00492-073a-47ea-816f-4c329264a828"),
            ("scope", "openid email offline_access grok-cli:access"),
        ])
    );
    assert_eq!(asked[1].url, "https://auth.x.ai/oauth2/token");
    assert_eq!(
        Service::form(&asked[1]),
        pairs(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", "made-up-handle"),
            ("client_id", "b1a00492-073a-47ea-816f-4c329264a828"),
        ])
    );
}

#[tokio::test]
async fn the_page_that_carries_the_code_is_used_when_offered() {
    let offered = GROK_CODE.replace(
        "\"interval\"",
        "\"verification_uri_complete\":\"https://x.ai/device?code=MADE-UP\",\"interval\"",
    );
    let setting = Setting::new(&[
        (200, &offered),
        (
            400,
            r#"{"error":"access_denied","error_description":"Denied by you"}"#,
        ),
    ]);
    let window = Window {
        no_browser: true,
        ..Window::default()
    };
    // A browser that did not start is not the end: the page can be opened again.
    assert_eq!(
        failure(run(&setting, ProviderId::Grok, &window).await),
        Failure::Refused("oauth/token: HTTP 400 — Denied by you".into())
    );
    assert!(window.shown.lock().unwrap()[0].prefilled);
    assert_eq!(
        *window.opened.lock().unwrap(),
        ["https://x.ai/device?code=MADE-UP"]
    );
}

#[tokio::test]
async fn a_code_nobody_types_runs_out() {
    let mut answers = vec![(200, GROK_CODE)];
    answers.resize(500, (400, r#"{"error":"authorization_pending"}"#));
    let setting = Setting::new(&answers);
    assert_eq!(
        failure(run(&setting, ProviderId::Grok, &Window::default()).await),
        Failure::TimedOut
    );
    assert_eq!(setting.waited(), 903);
}

#[tokio::test]
async fn a_page_that_is_not_one_is_refused() {
    let setting = Setting::new(&[(
        200,
        r#"{"user_code":"MADE-UP","device_code":"h","verification_uri":"file:///C:/calc.exe"}"#,
    )]);
    let window = Window::default();
    assert_eq!(
        failure(run(&setting, ProviderId::Grok, &window).await),
        Failure::UnreadableReply
    );
    assert!(window.opened.lock().unwrap().is_empty() && window.shown.lock().unwrap().is_empty());
}

#[tokio::test]
async fn codex_exchanges_the_code_openai_hands_it() {
    let access = jwt(&json!({
        "https://api.openai.com/auth": {"chatgpt_account_id": "made-up-account"}
    }));
    let done = json!({"access_token": access, "expires_in": 60}).to_string();
    let setting = Setting::new(&[
        (
            200,
            r#"{"usercode":"ABCD-EFGH","device_auth_id":"made-up-auth","interval":5}"#,
        ),
        (403, ""),
        (404, "{}"),
        (
            200,
            r#"{"authorization_code":"made-up-code","code_verifier":"made-up-proof"}"#,
        ),
        (200, &done),
    ]);
    let window = Window::default();
    let login = run(&setting, ProviderId::Codex, &window)
        .await
        .ok()
        .unwrap();
    assert_eq!(login.account_id.as_deref(), Some("made-up-account"));
    assert_eq!(login.refresh_token, "");
    assert_eq!(setting.waited(), 10);
    assert_eq!(
        *window.opened.lock().unwrap(),
        ["https://auth.openai.com/codex/device"]
    );
    let asked = setting.service.asked();
    let base = "https://auth.openai.com/api/accounts/deviceauth";
    assert_eq!(asked[0].url, format!("{base}/usercode"));
    assert_eq!(
        Service::json(&asked[0]),
        json!({"client_id": "app_EMoamEEZ73f0CkXaXp7hrann"})
    );
    assert_eq!(asked[1].url, format!("{base}/token"));
    assert_eq!(
        Service::json(&asked[1]),
        json!({"device_auth_id": "made-up-auth", "user_code": "ABCD-EFGH"})
    );
    assert_eq!(asked[4].url, "https://auth.openai.com/oauth/token");
    assert_eq!(
        asked[4].header("Content-Type"),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(
        Service::form(&asked[4]),
        pairs(&[
            ("grant_type", "authorization_code"),
            ("code", "made-up-code"),
            (
                "redirect_uri",
                "https://auth.openai.com/deviceauth/callback"
            ),
            ("client_id", "app_EMoamEEZ73f0CkXaXp7hrann"),
            ("code_verifier", "made-up-proof"),
        ])
    );
}

#[tokio::test]
async fn failures_say_which_step_and_what_the_service_said() {
    let codex = |answers: Vec<(u16, &'static str)>| async move {
        let setting = Setting::new(&answers);
        failure(run(&setting, ProviderId::Codex, &Window::default()).await)
    };
    let refused = |text: &str| Failure::Refused(text.into());
    assert_eq!(codex(vec![NOTHING]).await, Failure::Unreachable);
    assert_eq!(codex(vec![(200, "{}")]).await, Failure::UnreadableReply);
    assert_eq!(
        codex(vec![(429, r#"{"detail":"Slow down"}"#)]).await,
        refused("usercode: HTTP 429 — Slow down")
    );
    let page = "x".repeat(400);
    assert_eq!(
        codex(vec![(502, Box::leak(page.into_boxed_str()))]).await,
        refused(&format!("usercode: HTTP 502 — {}", "x".repeat(160)))
    );
    let start = (
        200,
        r#"{"user_code":"ABCD-EFGH","device_auth_id":"made-up-auth"}"#,
    );
    // A body that names no reason is not shown, whatever is in it.
    assert_eq!(
        codex(vec![start, (500, r#"{"token":"made-up-secret"}"#)]).await,
        refused("deviceauth/token: HTTP 500")
    );
    // Nor is one that repeats what was sent.
    assert_eq!(
        codex(vec![start, (400, r#"{"error":"unknown made-up-auth"}"#)]).await,
        refused("deviceauth/token: HTTP 400")
    );
    let granted = (
        200,
        r#"{"authorization_code":"made-up-code","code_verifier":"made-up-proof"}"#,
    );
    assert_eq!(
        codex(vec![start, granted, (400, r#"{"error":"invalid_grant"}"#)]).await,
        Failure::Rejected {
            status: 400,
            detail: "oauth/token: HTTP 400 — invalid_grant".into()
        }
    );
    assert_eq!(
        codex(vec![start, granted, (403, "<html>")]).await,
        Failure::Rejected {
            status: 403,
            detail: "oauth/token: HTTP 403".into()
        }
    );
    for unreadable in ["<html>", r#"{"access_token":"a"}"#, r#"{"expires_in":5}"#] {
        assert_eq!(
            codex(vec![start, granted, (200, unreadable)]).await,
            Failure::UnreadableReply
        );
    }
}

// Renewal.

fn account(provider: ProviderId) -> AccountKey {
    AccountKey {
        provider,
        slot: "work".into(),
    }
}

/// The setting with a real sealed store that holds a login expiring then.
fn holding(
    answers: &[(u16, &str)],
    provider: ProviderId,
    expires: i64,
) -> (
    Setting,
    Arc<crate::secrets::NativeSecrets>,
    tempfile::TempDir,
) {
    let folder = tempfile::tempdir().unwrap();
    let secrets = Arc::new(store(folder.path()));
    let mut login = super::super::testing::login("work", expires);
    login.account_id = Some("made-up-account".into());
    assert!(secrets.set_login(&account(provider), Some(login)));
    let mut setting = Setting::new(answers);
    setting.env.secrets = secrets.clone();
    (setting, secrets, folder)
}

#[tokio::test]
async fn a_login_is_renewed_a_minute_before_it_expires() {
    let provider = ProviderId::Codex;
    let (setting, _, _folder) = holding(&[], provider, START + 61);
    let login = current(&setting.env, &account(provider))
        .await
        .ok()
        .unwrap();
    assert_eq!(login.access_token, "made-up-access-work");
    assert!(setting.service.asked().is_empty());

    let renewed = r#"{"access_token":"made-up-newer","expires_in":3600}"#;
    let (setting, secrets, _folder) = holding(&[(200, renewed)], provider, START + 60);
    let login = current(&setting.env, &account(provider))
        .await
        .ok()
        .unwrap();
    assert_eq!(login.access_token, "made-up-newer");
    let StoredLogin::Login(held) = secrets.login(&account(provider)) else {
        panic!("the login is gone")
    };
    assert_eq!(held.access_token, "made-up-newer");
    // What the reply left out stays as it was.
    assert_eq!(held.refresh_token, "made-up-refresh-work");
    assert_eq!(held.account_id.as_deref(), Some("made-up-account"));
    assert_eq!(held.account_name.as_deref(), Some("work@example.com"));
    assert_eq!(held.sign_in, "sign-in-work");
    assert_eq!(
        Service::form(&setting.service.asked()[0]),
        pairs(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", "made-up-refresh-work"),
            ("client_id", "app_EMoamEEZ73f0CkXaXp7hrann"),
            (
                "scope",
                "openid profile email offline_access api.connectors.read api.connectors.invoke"
            ),
        ])
    );
}

#[tokio::test]
async fn only_a_refused_renewal_reads_as_signed_out() {
    let provider = ProviderId::ClaudeCode;
    for (answer, reason) in [
        (NOTHING, Unavailability::Unreachable),
        ((429, "{}"), Unavailability::RateLimited),
        ((503, "{}"), Unavailability::ServerError),
        ((200, "<html>"), Unavailability::UnreadableReply),
        ((400, "{}"), Unavailability::SignedOut),
        ((401, "{}"), Unavailability::SignedOut),
    ] {
        let (setting, secrets, _folder) = holding(&[answer], provider, START);
        let failed = current(&setting.env, &account(provider)).await.err();
        assert_eq!(failed, Some(reason), "{answer:?}");
        assert!(matches!(
            secrets.login(&account(provider)),
            StoredLogin::Login(_)
        ));
    }
    assert_eq!(
        renewal_failure(&Failure::Unsupported),
        Unavailability::SignedOut
    );
}

/// The account goes, or is signed in to again, while the renewal is under way.
struct Meanwhile<F: Fn() + Send + Sync>(F);

#[async_trait::async_trait]
impl<F: Fn() + Send + Sync> pulse_platform::Http for Meanwhile<F> {
    async fn send(
        &self,
        _: pulse_platform::Request,
    ) -> Result<pulse_platform::Response, Unavailability> {
        (self.0)();
        Ok(pulse_platform::Response {
            status: 200,
            body: br#"{"access_token":"made-up-late","expires_in":3600}"#.to_vec(),
            headers: Default::default(),
        })
    }
}

#[tokio::test]
async fn a_late_renewal_does_not_bring_back_a_removed_account() {
    let provider = ProviderId::Grok;
    let (mut setting, secrets, _folder) = holding(&[], provider, START);
    let store = secrets.clone();
    setting.env.http = Arc::new(Meanwhile(move || {
        assert!(store.set_login(&account(ProviderId::Grok), None));
    }));
    assert_eq!(
        current(&setting.env, &account(provider)).await.err(),
        Some(Unavailability::SignedOut)
    );
    assert!(matches!(
        secrets.login(&account(provider)),
        StoredLogin::Absent
    ));
}

#[tokio::test]
async fn a_late_renewal_does_not_replace_a_new_sign_in() {
    let provider = ProviderId::Grok;
    let (mut setting, secrets, _folder) = holding(&[], provider, START);
    let store = secrets.clone();
    setting.env.http = Arc::new(Meanwhile(move || {
        let newer = super::super::testing::login("other", START + 60);
        assert!(store.set_login(&account(ProviderId::Grok), Some(newer)));
    }));
    assert!(current(&setting.env, &account(provider)).await.is_ok());
    let StoredLogin::Login(held) = secrets.login(&account(provider)) else {
        panic!("the login is gone")
    };
    assert_eq!(held.access_token, "made-up-access-other");
}
