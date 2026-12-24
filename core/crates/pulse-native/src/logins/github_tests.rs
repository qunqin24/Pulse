use super::super::testing::{Service, Setting, Window, failure};
use super::*;
use serde_json::json;

const START: (u16, &str) = (
    200,
    r#"{"user_code":"MADE-UPGH","device_code":"made-up-handle",
        "verification_uri":"https://github.com/login/device","interval":5}"#,
);
const PENDING: (u16, &str) = (200, r#"{"error":"authorization_pending"}"#);

async fn run(answers: &[(u16, &str)]) -> (Result<String, Failure>, Setting, Window) {
    let (setting, window) = (Setting::new(answers), Window::default());
    let ended = sign_in(&setting.env, &window).await;
    (ended, setting, window)
}

#[tokio::test]
async fn the_code_is_typed_and_the_token_comes() {
    let (token, setting, window) = run(&[
        START,
        PENDING,
        (200, r#"{"error":"slow_down","interval":12}"#),
        (200, "{}"),
        (
            200,
            r#"{"access_token":"made-up-token","scope":"read:user"}"#,
        ),
    ])
    .await;
    assert_eq!(token.unwrap(), "made-up-token");
    assert_eq!(setting.waited(), 5 + 5 + 12 + 12);
    let prompt = window.shown.lock().unwrap()[0].clone();
    assert_eq!(prompt.code, "MADE-UPGH");
    // Nothing is put into the link: GitHub sent none that carries the code.
    assert!(!prompt.prefilled);
    assert_eq!(
        *window.opened.lock().unwrap(),
        ["https://github.com/login/device"]
    );
    let asked = setting.service.asked();
    assert_eq!(asked[0].url, "https://github.com/login/device/code");
    assert_eq!(asked[0].header("Accept"), Some("application/json"));
    assert_eq!(asked[0].timeout, Duration::from_secs(20));
    assert_eq!(
        Service::json(&asked[0]),
        json!({"client_id": "Iv1.b507a08c87ecfe98", "scope": "read:user"})
    );
    assert_eq!(asked[1].url, "https://github.com/login/oauth/access_token");
    assert_eq!(
        Service::json(&asked[1]),
        json!({
            "client_id": "Iv1.b507a08c87ecfe98",
            "device_code": "made-up-handle",
            "grant_type": "urn:ietf:params:oauth:grant-type:device_code",
        })
    );
}

#[tokio::test]
async fn each_refusal_says_what_happened() {
    for (answers, expected) in [
        (
            vec![START, (200, r#"{"error":"access_denied"}"#)],
            Failure::Cancelled,
        ),
        (
            vec![START, (200, r#"{"error":"expired_token"}"#)],
            Failure::CodeExpired,
        ),
        (
            vec![
                START,
                (
                    200,
                    r#"{"error":"bad","error_description":"No such device"}"#,
                ),
            ],
            Failure::Refused("login/oauth/access_token — No such device".into()),
        ),
        (
            vec![(200, r#"{"error":"device_flow_disabled"}"#)],
            Failure::Refused("login/device/code — device_flow_disabled".into()),
        ),
        (
            vec![(503, "<html>")],
            Failure::Refused("code: HTTP 503".into()),
        ),
        (
            vec![START, (429, r#"{"error":"made-up-handle is busy"}"#)],
            Failure::Refused("access_token: HTTP 429".into()),
        ),
        (vec![(200, "<html>")], Failure::UnreadableReply),
        (vec![], Failure::Unreachable),
        (vec![START], Failure::Unreachable),
    ] {
        assert_eq!(failure(run(&answers).await.0), expected);
    }
}

#[tokio::test]
async fn a_code_nobody_types_runs_out() {
    let mut answers = vec![START];
    answers.resize(400, PENDING);
    let (ended, setting, _) = run(&answers).await;
    assert_eq!(failure(ended), Failure::CodeExpired);
    assert_eq!(setting.waited(), 900);
}
