use super::super::testing::{NOTHING, START, Service, Setting, Window, at, failure, jwt};
use super::*;
use serde_json::json;

fn done(claims: &serde_json::Value) -> String {
    json!({"accessToken": jwt(claims), "refreshToken": "made-up-refresh"}).to_string()
}

#[tokio::test]
async fn the_page_is_opened_and_the_tokens_are_asked_for() {
    let reply = done(&json!({"exp": START + 5000}));
    let setting = Setting::new(&[
        (404, ""),
        NOTHING,
        (500, "<html>"),
        (403, ""),
        (200, &reply),
    ]);
    let window = Window::default();
    let login = sign_in(&setting.env, &window).await.ok().unwrap();
    assert_eq!(login.expires_at, at(START + 5000));
    assert_eq!(login.refresh_token, "made-up-refresh");
    assert!(login.account_name.is_none() && login.account_id.is_none());
    assert_eq!(setting.waited(), 10);
    // Nothing to type.
    assert!(window.shown.lock().unwrap().is_empty());

    let page = window.opened.lock().unwrap()[0].clone();
    let (address, query) = page.split_once('?').unwrap();
    assert_eq!(address, "https://cursor.com/loginDeepControl");
    let query: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    assert_eq!(
        query[2..],
        [
            ("mode", "login"),
            ("redirectTarget", "sand"),
            ("supportsSelectedTeamLogin", "true")
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
    );
    let asked = setting.service.asked();
    assert!(
        asked[0]
            .url
            .starts_with("https://api2.cursor.sh/auth/poll?uuid=")
    );
    assert_eq!(asked[0].header("Accept"), Some("application/json"));
    let sent = Service::form(&asked[0]);
    assert_eq!(sent[0], query[1]);
    assert_eq!(challenge(&sent[1].1), query[0].1);
    // The page never carries what proves the sign-in is ours.
    assert!(!page.contains(&sent[1].1));
}

#[tokio::test]
async fn a_refusal_or_an_odd_reply_ends_it() {
    let odd = done(&json!({"sub": "nobody"}));
    for (answer, expected) in [
        (
            (403, r#"{"error":"Team login is required"}"#),
            Failure::Refused("auth/poll: Team login is required".into()),
        ),
        ((200, "{}"), Failure::UnreadableReply),
        ((200, odd.as_str()), Failure::UnreadableReply),
    ] {
        let setting = Setting::new(&[answer]);
        let ended = sign_in(&setting.env, &Window::default()).await;
        assert_eq!(failure(ended), expected);
    }
}

#[tokio::test]
async fn an_abandoned_page_or_a_missing_browser_ends_it() {
    let setting = Setting::new(&[]);
    let ended = sign_in(&setting.env, &Window::default()).await;
    assert_eq!(failure(ended), Failure::TimedOut);
    assert_eq!(setting.waited(), 300);
    let window = Window {
        no_browser: true,
        ..Window::default()
    };
    let ended = sign_in(&Setting::new(&[]).env, &window).await;
    assert_eq!(failure(ended), Failure::BrowserMissing);
}
