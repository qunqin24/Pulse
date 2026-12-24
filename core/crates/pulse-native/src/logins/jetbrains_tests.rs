use super::super::testing::{START, Service, Setting, Window, at, come_back, failure, jwt, pages};
use super::*;

const ACCESS: &str = "made-up-access";

fn reply(change: &[(&str, Value)]) -> String {
    let id = jwt(&serde_json::json!({"email": "somebody@example.com"}));
    let mut reply = serde_json::json!({"access_token": ACCESS, "refresh_token": "made-up-refresh",
        "expires_in": 3600, "id_token": id});
    for (name, value) in change {
        reply[*name] = value.clone();
    }
    reply.to_string()
}

async fn run(status: u16, body: &str) -> (Setting, Window, Result<AccountCredentials, Failure>) {
    let setting = Setting::stopped(&[(status, body)]);
    let window = Window::default();
    let pages = pages();
    let (login, _) = tokio::join!(
        sign_in(&setting.env, &window, &pages),
        come_back(&window, None)
    );
    (setting, window, login)
}

/// JetBrainsLoginTests: the values, their order, and what is left out.
#[tokio::test]
async fn the_junie_cli_s_page_and_exchange_are_used() {
    let (setting, window, login) = run(200, &reply(&[])).await;
    let login = login.unwrap_or_else(|failure| panic!("{failure:?}"));
    assert_eq!(login.access_token, ACCESS);
    assert_eq!(login.refresh_token, "made-up-refresh");
    assert_eq!(login.expires_at, at(START + 3600));
    assert_eq!(login.account_name.as_deref(), Some("somebody@example.com"));
    assert!(login.id_token.is_some() && !login.sign_in.is_empty());

    let page = window.opened.lock().unwrap()[0].clone();
    assert!(page.starts_with("https://junie.jetbrains.com/cli-auth?client_id=junie-cli&scope="));
    let query: Vec<(String, String)> = url::Url::parse(&page)
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect();
    let names: Vec<&str> = query.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "client_id",
            "scope",
            "state",
            "code_challenge",
            "code_challenge_method",
            "redirect_uri"
        ]
    );
    let value = |name: &str| query.iter().find(|(n, _)| n == name).unwrap().1.clone();
    assert_eq!(value("scope"), "offline_access openid jb-authn-service");
    let back = value("redirect_uri");
    let port: u16 = back
        .strip_prefix("http://localhost:")
        .unwrap()
        .parse()
        .unwrap();
    assert!(PORTS.contains(&port));

    let asked = setting.service.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].url, TOKEN);
    let sent = Service::form(&asked[0]);
    let verifier = sent[4].1.clone();
    assert_eq!(challenge(&verifier), value("code_challenge"));
    let expected = [
        ("grant_type", "authorization_code"),
        ("code", "made-up-code"),
        ("redirect_uri", &back),
        ("client_id", CLIENT),
        ("code_verifier", &verifier),
    ];
    let expected = expected.map(|(name, value)| (name.to_owned(), value.to_owned()));
    assert_eq!(sent, expected);
}

#[tokio::test]
async fn a_reply_that_is_not_a_login_is_refused() {
    for change in [
        ("access_token", Value::from("")),
        ("refresh_token", Value::Null),
        ("expires_in", Value::from(0)),
        ("expires_in", Value::from("3600")),
    ] {
        let (_, _, login) = run(200, &reply(&[change])).await;
        assert_eq!(failure(login), Failure::UnreadableReply);
    }
    // What was sent is not repeated.
    let (_, _, login) = run(400, r#"{"error_description":"bad made-up-code"}"#).await;
    let refused = Failure::Rejected {
        status: 400,
        detail: "oauth2/token: HTTP 400".into(),
    };
    assert_eq!(failure(login), refused);
}

#[tokio::test]
async fn a_port_in_use_is_passed_over() {
    let first = bind("state").await.unwrap_or_else(|_| panic!("no port"));
    let second = bind("state").await.unwrap_or_else(|_| panic!("no port"));
    assert_ne!(first.port(), second.port());
    assert!(PORTS.contains(&first.port()) && PORTS.contains(&second.port()));
}
