use crate::{
    demo::Demo,
    service::{Command, Options, Service as Shell},
    words::{LANGUAGES, Words},
};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    time::Duration,
};

fn open() -> (Shell, Receiver<String>) {
    let (send, told) = channel();
    let demo = Arc::new(Demo::new());
    let shell = Shell::over(
        move || Some(demo),
        Options {
            culture: "en-US".into(),
            clock24: true,
            first_weekday: None,
            demo: true,
        },
        move |text| {
            let _ = send.send(text.to_owned());
        },
    )
    .unwrap();
    (shell, told)
}

fn say(shell: &Shell, command: Value) {
    assert!(shell.send(serde_json::from_value::<Command>(command).unwrap()));
}

#[track_caller]
fn until(told: &Receiver<String>, wanted: impl Fn(&Value) -> bool) -> Value {
    loop {
        let text = told
            .recv_timeout(Duration::from_secs(20))
            .expect("it was never said");
        let value: Value = serde_json::from_str(&text).unwrap();
        if wanted(&value) {
            return value;
        }
    }
}

fn find<'a>(list: &'a Value, id: &str) -> Option<&'a Value> {
    list.as_array()?.iter().find(|one| one["id"] == id)
}

fn console(picture: &Value) -> Option<&Value> {
    find(&picture["services"], "deepSeek")?["groups"]
        .as_array()?
        .iter()
        .find(|group| group["title"] == "DeepSeek console")
}

#[test]
fn the_console_s_records_are_shown_until_it_is_removed() {
    let (shell, told) = open();
    let picture = until(&told, |p| console(p).is_some());
    let rows = &console(&picture).unwrap()["rows"];
    assert!(find(rows, "removeConsole").is_some());
    assert_eq!(find(rows, "readBrowser").unwrap()["name"], "Account usage");
    assert!(find(&picture["services"], "deepSeek").unwrap()["web"]["url"].is_string());

    say(&shell, json!({"do": "card", "id": "deepSeek"}));
    let history = |p: &Value| find(&p["accounts"], "deepSeek").unwrap()["history"].clone();
    let picture = until(&told, |p| {
        history(p)["days"].as_array().is_some_and(|d| !d.is_empty())
    });
    assert_eq!(history(&picture)["title"], "Whole account");

    say(
        &shell,
        json!({"do": "set", "id": "removeConsole", "account": "deepSeek", "value": ""}),
    );
    let picture = until(&told, |p| {
        console(p).is_some_and(|group| find(&group["rows"], "removeConsole").is_none())
    });
    assert!(history(&picture).is_null());
}

#[test]
fn every_sentence_of_a_console_is_in_every_language() {
    for language in LANGUAGES.iter().filter(|language| **language != "en") {
        let words = Words::new(language);
        for key in [
            "DeepSeek console",
            "OpenCode console",
            "Account usage",
            "Account request log",
            "Sign-in",
            "Whole account",
            "Counts may be incomplete.",
            "Kept. The detailed card reads the whole account with it.",
            "Kept. The detailed card reads every request on the account with it.",
            "No DeepSeek console sign-in found. Sign in at platform.deepseek.com first.",
            "No OpenCode console session found. Sign in at opencode.ai first.",
            "Microsoft Edge WebView2 Runtime isn't installed on this PC.",
        ] {
            assert_ne!(words.say(key), key, "{language}: {key}");
        }
    }
}
