use super::super::{Core, Options};
use crate::{backend::Backend, demo::Demo};
use pulse_model::{AccountKey, ProviderId};
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Notify;

struct Window {
    demo: Arc<Demo>,
    core: Core,
    sent: String,
}

impl Window {
    fn new(on: &[&str]) -> Self {
        let demo = Arc::new(Demo::new());
        for id in on {
            demo.change(&id.parse().unwrap(), &|entry| entry.enabled = true);
        }
        let options = Options {
            culture: "en-US".into(),
            clock24: true,
            first_weekday: None,
            demo: true,
        };
        let core = Core::new(demo.clone(), &options, Arc::new(Notify::new()));
        Self {
            demo,
            core,
            sent: String::new(),
        }
    }

    fn send(&mut self, command: Value) {
        self.core.obey(serde_json::from_value(command).unwrap());
    }

    /// What the picture says about one account's sign-in.
    fn web(&mut self, account: &str) -> Value {
        let text = serde_json::to_string(&self.core.picture()).unwrap();
        self.sent.push_str(&text);
        let picture: Value = serde_json::from_str(&text).unwrap();
        let services = picture["services"].as_array().unwrap();
        services.iter().find(|one| one["id"] == account).unwrap()["web"].clone()
    }
}

fn cookie(domain: &str, name: &str, value: &str) -> Value {
    json!({"name": name, "value": value, "domain": domain, "path": "/", "secure": true})
}

#[tokio::test]
async fn what_the_window_holds_is_kept_like_a_pasted_cookie() {
    let id = "ollamaCloud";
    let mut window = Window::new(&[id]);
    let offered = window.web(id);
    assert_eq!(offered["url"], "https://ollama.com/settings");
    assert_eq!(offered["host"], "ollama.com");
    assert_eq!(offered["button"], "Sign in…");

    // Only another site's cookies: nobody signed in.
    window.send(json!({"do": "webSignIn", "id": id, "turn": 1, "cookies": [
        cookie("accounts.example.com", "wos-session", "made-up-other"),
        cookie(".notollama.com", "wos-session", "made-up-other"),
    ]}));
    let answer = window.web(id);
    assert_eq!(answer["turn"], 1);
    assert_eq!(answer["saved"], false);
    assert_eq!(
        answer["said"],
        "No Ollama session found. Sign in at ollama.com first."
    );
    let account = AccountKey::primary(ProviderId::OllamaCloud);
    assert!(!window.demo.has_key(&account));

    window.send(json!({"do": "webSignIn", "id": id, "turn": 2, "cookies": [
        cookie("ollama.com", "__Secure-session", "made-up-session"),
        cookie(".ollama.com", "_ga", "made-up-tracking"),
    ]}));
    let answer = window.web(id);
    assert_eq!(answer["turn"], 2);
    assert_eq!(answer["saved"], true);
    assert!(window.demo.has_key(&account));
    assert!(!window.sent.contains("made-up"));
}

#[tokio::test]
async fn nothing_is_kept_for_an_account_that_is_off_or_has_no_page() {
    let mut window = Window::new(&[]);
    for id in ["ollamaCloud", "devin"] {
        window.send(json!({"do": "webSignIn", "id": id, "turn": 1, "cookies": [
            cookie("ollama.com", "__Secure-session", "made-up"),
        ]}));
        assert!(!window.demo.has_key(&id.parse().unwrap()));
    }
    assert!(window.web("devin").is_null());
    assert!(window.web("claudeCode").is_null());
}
