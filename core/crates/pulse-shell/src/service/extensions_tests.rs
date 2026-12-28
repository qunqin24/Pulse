use crate::{
    backend::Backend,
    demo::Demo,
    extensions::{SAMPLE, account, why},
    service::{Command, Options, Service as Shell},
    words::{LANGUAGES, Words},
};
use pulse_native::extensions::{Problem, Reason};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        mpsc::{Receiver, channel},
    },
    time::Duration,
};

const ID: &str = "extension#sample-relay";

fn open(demo: &Arc<Demo>) -> (Shell, Receiver<String>) {
    let (send, told) = channel();
    let over = demo.clone();
    let shell = Shell::over(
        move || Some(over),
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
    let from = std::panic::Location::caller();
    let mut last = String::new();
    loop {
        let text = told
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| panic!("it was never said, from line {}: {last}", from.line()));
        last.clone_from(&text);
        let value: Value = serde_json::from_str(&text).unwrap();
        if wanted(&value) {
            return value;
        }
    }
}

fn find<'a>(list: &'a Value, id: &str) -> Option<&'a Value> {
    list.as_array()?.iter().find(|one| one["id"] == id)
}

fn manage(picture: &Value) -> Value {
    find(&picture["pages"], "extensions").unwrap().clone()
}

#[test]
fn one_that_is_found_is_off_until_it_is_switched_on() {
    let demo = Arc::new(Demo::new());
    let (shell, told) = open(&demo);
    let picture = until(&told, |p| p["refreshing"] == false);
    assert!(find(&picture["accounts"], ID).is_none());
    let service = find(&picture["services"], ID).unwrap();
    assert_eq!(service["enabled"], false);
    assert_eq!(service["needs"], "extension");
    assert_eq!(service["name"], "Sample relay");
    // The warning, and the program it is about.
    let note = service["rows"][0]["note"].as_str().unwrap();
    assert!(note.starts_with("Runs a program from your extensions folder"));
    assert_eq!(service["groups"][0]["rows"][0]["id"], "openExtension");
    assert_eq!(service["groups"][0]["rows"][1]["value"], "20 seconds");

    let page = manage(&picture);
    assert_eq!(page["sections"][2]["rows"][0]["note"], "Off");
    assert_eq!(
        page["sections"][3]["rows"][0]["note"],
        "Written for extension schema 2, which this version of Pulse doesn't read."
    );

    say(
        &shell,
        json!({"do": "set", "id": "enabled", "account": ID, "value": "on"}),
    );
    let picture = until(&told, |p| {
        find(&p["accounts"], ID).is_some_and(|a| a["figure"] == "62%")
    });
    let card = find(&picture["accounts"], ID).unwrap();
    assert_eq!(card["name"], "Sample relay");
    assert_eq!(card["icon"], "extension");
    assert_eq!(card["metrics"][0]["value"], "320 ms");
    assert_eq!(card["metrics"][0]["line"][0].as_array().unwrap().len(), 8);
    assert_eq!(card["metrics"][1]["value"], "99.2%");
    assert!(card["metrics"][1]["line"].as_array().unwrap().is_empty());
    let service = find(&picture["services"], ID).unwrap();
    assert!(find(&service["rows"], "ring").is_some());
    assert!(find(&service["rows"], "lowBalance").is_some());
    assert!(find(&service["rows"], "name").is_none());

    say(&shell, json!({"do": "watch", "id": ID}));
    let detail = until(&told, |v| v["detail"] == ID && v["metrics"].is_object());
    assert_eq!(
        detail["metrics"]["rows"][0]["points"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    assert!(detail["status"].is_null());
}

#[test]
fn one_that_has_gone_is_switched_off() {
    let demo = Arc::new(Demo::new());
    let gone = account("removed");
    demo.change(&gone, &|entry| entry.enabled = true);
    demo.change(&account(SAMPLE), &|entry| entry.enabled = true);
    let (shell, told) = open(&demo);
    let picture = until(&told, |p| {
        p["refreshing"] == false && find(&p["accounts"], ID).is_some()
    });
    assert!(find(&picture["services"], "extension#removed").is_none());
    assert!(!demo.settings().is_enabled(&gone));
    assert!(demo.settings().is_enabled(&account(SAMPLE)));
    drop(shell);
}

/// The page's and the rows' own sentences; names and paths are not among them.
#[test]
fn nothing_about_extensions_is_left_in_english() {
    let problems = [
        Reason::NoManifest,
        Reason::UnreadableManifest,
        Reason::UnsupportedSchema(2),
        Reason::InvalidId,
        Reason::MissingName,
        Reason::ProgramOutside,
        Reason::ProgramMissing,
        Reason::DuplicateId("a".into()),
    ];
    let mut keys: Vec<&str> = problems
        .into_iter()
        .map(|reason| {
            why(&Problem {
                folder: String::new(),
                reason,
            })
            .0
        })
        .collect();
    keys.extend([
        "An extension is a program you add that reports one account's usage. Pulse draws its output as a ring, runs it only once you switch it on, and gives it no credentials.",
        "Runs a program from your extensions folder on the refresh schedule. Pulse passes it no credentials; what it reads and where it connects are up to the program.",
        "%@ seconds",
        "%@. Lowest %@, highest %@.",
        "Couldn't be used",
        "Each extension is a folder of its own, holding pulse-extension.json and its program.",
        "Extension",
        "Extensions",
        "Extensions folder",
        "Folder",
        "Found",
        "From pulse-extension.json. Pulse saves this extension's settings under it.",
        "How to write an extension",
        "Id",
        "Look again",
        "Manage extensions",
        "Metrics",
        "None yet",
        "Off",
        "Open",
        "Program",
        "Pulse reads this folder when it starts. After adding or changing an extension, look again.",
        "Settings…",
        "Show in Explorer",
        "Shown in the panel",
        "Stopped if it hasn't answered by then.",
        "Time limit",
    ]);
    for language in LANGUAGES {
        let words = Words::new(language);
        for key in &keys {
            assert!(words.has(key), "{language}: {key}");
        }
    }
}
