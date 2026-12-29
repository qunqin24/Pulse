use super::super::{Command, Options, Service as Shell};
use crate::{
    backend::{Backend, Read},
    demo::Demo,
    updates::{Release, Unanswered},
};
use async_trait::async_trait;
use pulse_engine::{
    outage_memory::Component,
    prompt_cache::PromptCache,
    recorded_http::RecordedHttp,
    response_log::Failure,
    service_history::Service,
    service_status::{Feed, Source},
    usage_ledger::UsageLedger,
    usage_store::{BoxCredit, BoxFetch},
};
use pulse_model::{AccountKey, Instant, ProviderId, Unavailability};
use pulse_native::settings::{Account, Settings};
use pulse_platform::{Clock, Env, Http, Request, Response, Storage, replay::offline};
use pulse_providers::Site;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
        mpsc::{Receiver, channel},
    },
    time::Duration,
};

/// The sample accounts, one of which asks a server that sends back whatever
/// it is given.
struct Careless {
    demo: Arc<Demo>,
    pages_read: AtomicUsize,
    checks: AtomicUsize,
}

struct Echo;

#[async_trait]
impl Http for Echo {
    async fn send(&self, request: Request) -> Result<Response, Unavailability> {
        let sent: Vec<&str> = request.headers.values().map(String::as_str).collect();
        let body = format!(
            r#"{{"plan":"Pro","echo":"{} {}","session_token":"made-up-short"}}"#,
            request.url,
            sent.join(" ")
        );
        Ok(Response {
            status: 200,
            headers: [("Content-Type".to_owned(), "application/json".to_owned())].into(),
            body: body.into_bytes(),
        })
    }
}

impl Backend for Careless {
    fn extensions(&self) -> std::sync::Arc<crate::extensions::Found> {
        self.demo.extensions()
    }
    fn extensions_folder(&self) -> String {
        self.demo.extensions_folder()
    }
    fn settings(&self) -> Settings {
        self.demo.settings()
    }
    fn notice(&self) -> Option<&'static str> {
        None
    }
    fn change(&self, account: &AccountKey, change: &dyn Fn(&mut Account)) -> bool {
        self.demo.change(account, change)
    }
    fn choose(&self, change: &dyn Fn(&mut Settings)) -> bool {
        self.demo.choose(change)
    }
    fn site(&self, account: &AccountKey) -> Option<&'static Site> {
        self.demo.site(account)
    }
    fn has_key(&self, account: &AccountKey) -> bool {
        self.demo.has_key(account)
    }
    fn set_key(&self, account: &AccountKey, key: Option<&str>) -> bool {
        self.demo.set_key(account, key)
    }
    fn is_detected(&self, _: ProviderId) -> bool {
        false
    }
    fn storage(&self) -> Arc<dyn Storage> {
        self.demo.storage()
    }
    fn clock(&self) -> Arc<dyn Clock> {
        self.demo.clock()
    }
    fn reset_credits(self: Arc<Self>) -> BoxCredit {
        self.demo.clone().reset_credits()
    }
    fn service(self: Arc<Self>, _: Feed) -> Read<Option<Vec<Component>>> {
        Box::pin(async { None })
    }
    fn status_page(self: Arc<Self>, source: Source) -> Read<Result<Vec<Service>, Failure>> {
        self.pages_read.fetch_add(1, SeqCst);
        self.demo.clone().status_page(source)
    }
    fn ledger(self: Arc<Self>, provider: ProviderId) -> Read<Option<UsageLedger>> {
        self.demo.clone().ledger(provider)
    }
    fn prompt_cache(self: Arc<Self>, provider: ProviderId) -> Read<PromptCache> {
        self.demo.clone().prompt_cache(provider)
    }
    fn latest_release(
        self: Arc<Self>,
        current: &'static str,
    ) -> Read<Result<Option<Release>, Unanswered>> {
        self.demo.clone().latest_release(current)
    }
    fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch {
        Box::pin(async move {
            let env = Env {
                http: Arc::new(Echo),
                ..offline("/home/user".into(), Instant::UNIX_EPOCH)
            };
            let http = RecordedHttp::over(&env);
            let mut request = Request::get("https://api.example.invalid/usage?key=made-up-query");
            for (name, value) in [
                ("Authorization", "Bearer made-up-bearer"),
                ("Cookie", "sid=made-up-cookie; other=made-up-other"),
                ("X-Api-Key", "made-up-api-key"),
            ] {
                request.headers.insert(name.into(), value.into());
            }
            let _ = http.send(request).await;
            let mut usage = self.demo.clone().read(account).await;
            usage.responses = http.entries();
            // Each check is told apart by what came back.
            let check = self.checks.fetch_add(1, SeqCst);
            for reply in &mut usage.responses {
                reply.body.push_str(&format!(" check {check}"));
            }
            usage
        })
    }
}

fn open() -> (Shell, Receiver<String>, Arc<Careless>) {
    let backend = Arc::new(Careless {
        demo: Arc::new(Demo::new()),
        pages_read: AtomicUsize::new(0),
        checks: AtomicUsize::new(0),
    });
    let (send, told) = channel();
    let over = backend.clone();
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
    (shell, told, backend)
}

fn say(shell: &Shell, command: Value) {
    assert!(shell.send(serde_json::from_value::<Command>(command).unwrap()));
}

/// Everything said until something is as wanted, the last of it first.
fn until(told: &Receiver<String>, wanted: impl Fn(&Value) -> bool) -> (Value, Vec<String>) {
    let mut heard = Vec::new();
    loop {
        let text = told
            .recv_timeout(Duration::from_secs(20))
            .expect("it was never said");
        let value: Value = serde_json::from_str(&text).unwrap();
        heard.push(text);
        if wanted(&value) {
            return (value, heard);
        }
    }
}

fn is_ready(value: &Value) -> bool {
    value["diagnostics"]["message"] == "Reading received"
        && value["curve"].is_object()
        && value["status"]["reading"] == false
}

#[test]
fn a_page_is_told_about_only_while_it_is_open() {
    let (shell, told, backend) = open();
    let (_, heard) = until(&told, |value| {
        value["refreshing"] == false && value["accounts"][1]["figure"] == "100%"
    });
    assert!(heard.iter().all(|text| !text.starts_with("{\"detail\":")));
    assert_eq!(backend.pages_read.load(SeqCst), 0);

    say(&shell, json!({"do": "watch", "id": "claudeCode"}));
    let (detail, heard) = until(&told, is_ready);
    assert!(
        heard
            .last()
            .unwrap()
            .starts_with("{\"detail\":\"claudeCode\"")
    );
    assert_eq!(detail["status"]["value"], "Degraded performance");
    assert_eq!(detail["status"]["colour"], "#FAA72A");
    assert_eq!(
        detail["status"]["rows"][0]["days"]
            .as_array()
            .unwrap()
            .len(),
        90
    );
    assert_eq!(detail["status"]["rows"][0]["uptime"], "99.62% uptime");
    assert_eq!(detail["status"]["rows"][0]["from"], "90 days ago");
    assert_eq!(detail["curve"]["windows"].as_array().unwrap().len(), 3);
    assert_eq!(detail["curve"]["span"], "currentWindow");
    assert_eq!(detail["card"]["note"], "11 of 11 shown.");
    assert_eq!(backend.pages_read.load(SeqCst), 1);

    say(
        &shell,
        json!({"do": "set", "id": "curveSpan", "account": "claudeCode", "value": "week"}),
    );
    say(
        &shell,
        json!({"do": "set", "id": "curveWindow", "account": "claudeCode", "value": "five"}),
    );
    let (detail, _) = until(&told, |value| {
        value["curve"]["span"] == "week" && value["curve"]["window"] == "five"
    });
    // The limit started again some thirty times in a week.
    assert!(detail["curve"]["lines"].as_array().unwrap().len() > 20);
    assert_eq!(detail["curve"]["ticks"].as_array().unwrap().len(), 4);

    say(&shell, json!({"do": "checkStatus"}));
    until(&told, |value| value["status"]["reading"] == false);
    assert_eq!(backend.pages_read.load(SeqCst), 2);

    say(&shell, json!({"do": "watch", "id": null}));
    say(&shell, json!({"do": "refresh"}));
    // The first may take a while on a busy machine; the rest follow it closely.
    let mut last = told.recv_timeout(Duration::from_secs(20)).unwrap();
    while let Ok(text) = told.recv_timeout(Duration::from_millis(400)) {
        last = text;
    }
    assert!(!last.starts_with("{\"detail\":"));
    assert_eq!(backend.pages_read.load(SeqCst), 2);
}

#[test]
fn replies_wait_to_be_opened_and_hold_no_secret() {
    let (shell, told, _) = open();
    say(&shell, json!({"do": "watch", "id": "kimiCode"}));
    let (detail, mut all) = until(&told, is_ready);
    assert_eq!(detail["diagnostics"]["replies"]["rows"], json!([]));
    assert!(!all.iter().any(|text| text.contains("api.example.invalid")));
    // Not even by asking for them.
    say(&shell, json!({"do": "copy", "what": "replies"}));

    say(
        &shell,
        json!({"do": "watch", "id": "kimiCode", "replies": true}),
    );
    let (detail, heard) = until(&told, |value| {
        value["diagnostics"]["replies"]["rows"][0].is_object()
    });
    assert!(heard.iter().all(|text| !text.contains("\"copy\":{")));
    all.extend(heard);
    let reply = &detail["diagnostics"]["replies"]["rows"][0];
    assert_eq!(reply["status"], "HTTP 200");
    assert_eq!(reply["tone"], "fine");
    assert!(reply["body"].as_str().unwrap().contains("Pro"));

    say(&shell, json!({"do": "copy", "what": "replies"}));
    let (copied, heard) = until(&told, |value| value["copy"].is_object());
    all.extend(heard);
    assert!(
        copied["copy"]["text"]
            .as_str()
            .unwrap()
            .contains("\nHTTP 200 · application/json\n")
    );

    say(&shell, json!({"do": "copy", "what": "report"}));
    let (report, heard) = until(&told, |value| value["copy"]["what"] == "report");
    all.extend(heard);
    let report = report["copy"]["text"].as_str().unwrap();
    assert!(report.starts_with("Pulse connection diagnostic (v1)"));
    assert!(!report.contains("example.invalid"));

    // Another check, and every account's picture with it.
    say(&shell, json!({"do": "refresh"}));
    let (_, heard) = until(&told, |value| value["refreshing"] == true);
    all.extend(heard);
    for text in &all {
        assert!(!text.contains("made-up"), "{text}");
    }
}

#[test]
fn a_provider_that_is_off_is_not_asked_about() {
    let (shell, told, backend) = open();
    say(&shell, json!({"do": "watch", "id": "copilot"}));
    say(&shell, json!({"do": "watch", "id": "claudeCode"}));
    until(&told, is_ready);
    let read = backend.pages_read.load(SeqCst);
    say(
        &shell,
        json!({"do": "enable", "id": "claudeCode", "on": false}),
    );
    let (detail, _) = until(&told, |value| {
        value["detail"] == "claudeCode" && value["status"].is_null()
    });
    for part in ["card", "curve", "diagnostics"] {
        assert!(detail[part].is_null(), "{part}");
    }
    say(&shell, json!({"do": "checkStatus"}));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(backend.pages_read.load(SeqCst), read);
}

#[test]
fn the_card_shows_what_was_chosen() {
    let (shell, told, backend) = open();
    let ready =
        |value: &Value| value["refreshing"] == false && value["accounts"][1]["figure"] == "100%";
    let (picture, _) = until(&told, ready);
    let claude = &picture["accounts"][1];
    // Only an open card has its curve.
    assert!(claude["curve"].is_null());
    assert_eq!(claude["trace"], json!([]));
    assert_eq!(claude["share"]["rows"][3]["percent"], "<1%");
    assert!(claude["limits"][0]["forecast"]["text"].is_string());
    // One already used up has nothing left to expect.
    assert!(claude["limits"][2]["forecast"].is_null());
    say(&shell, json!({"do": "card", "id": "claudeCode"}));
    let (picture, _) = until(&told, |value| {
        value["accounts"][1]["curve"].is_object() && value["accounts"][0]["credits"][1].is_object()
    });
    assert!(picture["accounts"][1]["curve"]["message"].is_null());
    // The panel's line follows the limit in large figures.
    assert!(picture["accounts"][1]["trace"][0].as_array().unwrap().len() > 1);
    assert_eq!(picture["accounts"][0]["credits"][0]["text"], "2 available");

    for part in ["forecast", "usageCurve", "plan", "productShare"] {
        let id = format!("card.{part}");
        say(
            &shell,
            json!({"do": "set", "id": id, "account": "claudeCode", "value": "off"}),
        );
    }
    let (picture, _) = until(&told, |value| value["accounts"][1]["share"].is_null());
    let claude = &picture["accounts"][1];
    assert!(claude["curve"].is_null() && claude["plan"].is_null());
    assert!(claude["limits"][0]["forecast"].is_null());
    let saved = backend.settings();
    let saved = saved
        .account(&AccountKey::primary(ProviderId::ClaudeCode))
        .unwrap();
    assert_eq!(
        saved.card_parts.as_ref().unwrap().first().unwrap(),
        "updated"
    );
    // Another provider's part is not written down.
    say(
        &shell,
        json!({"do": "set", "id": "card.promptCache", "account": "kimiCode", "value": "on"}),
    );
    say(
        &shell,
        json!({"do": "set", "id": "card.plan", "account": "kimiCode", "value": "off"}),
    );
    eventually(|| {
        backend
            .settings()
            .account(&AccountKey::primary(ProviderId::KimiCode))
            .unwrap()
            .card_parts
            .as_ref()
            .is_some_and(|parts| {
                let has = |name: &str| parts.iter().any(|part| part == name);
                has("updated") && !has("plan") && !has("promptCache")
            })
    });
}

#[test]
fn readings_are_kept_for_the_curve_and_go_with_the_login() {
    let (shell, told, backend) = open();
    until(&told, |value| {
        value["refreshing"] == false && value["accounts"][2]["figure"] == "27%"
    });
    let kept = || {
        let bytes = backend.storage().load("quota-history.json").unwrap();
        let saved: Value = serde_json::from_slice(&bytes).unwrap();
        saved["kimiCode"]["windows"]["week"]
            .as_array()
            .map_or(0, Vec::len)
    };
    // The sample's own, and the reading just taken after them.
    assert!(kept() > 100);
    // Another key may be another account's, which starts over.
    say(
        &shell,
        json!({"do": "key", "id": "kimiCode", "value": "made-up"}),
    );
    eventually(|| kept() < 3);
}

fn eventually(is_so: impl Fn() -> bool) {
    for _ in 0..100 {
        if is_so() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("it never happened");
}

/// The settings window reads every field that is sent, and no other.
#[test]
fn the_window_reads_every_field_of_a_page() {
    const RECORDS: &str = include_str!("../../../../../windows/PulseSettings/Detail.cs");
    const LINES: &str = include_str!("../../../../../windows/Pulse/Lines.cs");
    assert!(LINES.contains(r#"Detail = "{\"detail\":""#));
    let (shell, told, _) = open();
    say(
        &shell,
        json!({"do": "watch", "id": "claudeCode", "replies": true}),
    );
    until(&told, |value| {
        is_ready(value)
            && value["diagnostics"]["replies"]["rows"][0].is_object()
            && value["caches"]["rows"][0].is_object()
    });
    say(&shell, json!({"do": "copy", "what": "report"}));
    let (page, _) = until(&told, |value| value["copy"].is_object());
    for (record, sent) in [
        ("PageDetail", &page),
        ("PromptCaches", &page["caches"]),
        ("PromptCacheRow", &page["caches"]["rows"][0]),
        ("CopiedText", &page["copy"]),
        ("CardContents", &page["card"]),
        ("UsageCurve", &page["curve"]),
        ("CurvePoint", &page["curve"]["lines"][0][0]),
        ("ServiceStatus", &page["status"]),
        ("StatusRow", &page["status"]["rows"][0]),
        ("StatusDay", &page["status"]["rows"][0]["days"][0]),
        ("Diagnostics", &page["diagnostics"]),
        ("Fact", &page["diagnostics"]["share"]),
        ("Routes", &page["diagnostics"]["routes"]),
        ("Replies", &page["diagnostics"]["replies"]),
        ("Reply", &page["diagnostics"]["replies"]["rows"][0]),
        ("NextStep", &next_step()),
    ] {
        crate::view::tests::same_fields(RECORDS, record, sent);
    }
}

/// Soonest to lapse first, and gone once it has; for the first account only.
#[test]
fn the_page_lists_the_conversations_that_hold_a_cache() {
    use chrono::{TimeDelta, TimeZone, Utc};
    use pulse_engine::prompt_cache::{HOUR, Lapse, Session};
    let words = crate::words::Words::new("en");
    let now = Utc.with_ymd_and_hms(2026, 12, 28, 14, 0, 0).unwrap();
    let session = |name: Option<&str>, project: Option<&str>, minutes| Session {
        name: name.map(str::to_owned),
        project: project.map(str::to_owned),
        lapse: Lapse {
            last_request: now - TimeDelta::minutes(minutes),
            lifetime: HOUR,
        },
    };
    let read = PromptCache {
        live: vec![
            session(Some("Fix the panel"), Some("pulse"), 56),
            session(None, None, 10),
        ],
        last_lapsed: None,
    };
    let at = |now| {
        crate::view::Teller {
            words: &words,
            now,
            zone: chrono_tz::UTC,
            clock24: true,
            money: Default::default(),
            choices: crate::view::Choices {
                remaining: false,
                warning: 0.75,
                second_ring: false,
                clock: None,
            },
        }
        .caches(Some(&read))
    };
    let view = at(now);
    let rows: Vec<_> = view
        .rows
        .iter()
        .map(|row| {
            (
                row.name.as_str(),
                row.note.as_str(),
                row.left.as_str(),
                row.late,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "Fix the panel",
                "pulse · 1 hr cache · Last used 13:04",
                "4 min left",
                true
            ),
            (
                "Untitled conversation",
                "1 hr cache · Last used 13:50",
                "50 min left",
                false
            ),
        ]
    );
    assert!(view.message.is_none());
    assert_eq!(at(now + TimeDelta::minutes(5)).rows.len(), 1);
    let over = at(now + TimeDelta::hours(1));
    assert!(over.rows.is_empty() && over.message.is_some());
    assert_eq!(
        over.reason.as_deref(),
        Some("The latest one's cache lapsed at 14:50.")
    );
}

fn next_step() -> Value {
    checked(ProviderId::KimiCode, Unavailability::ApiKeyRefused, true)
}

/// What is suggested to an account whose check failed.
fn checked(provider: ProviderId, reason: Unavailability, takes_key: bool) -> Value {
    mended(provider, reason, takes_key, Default::default())
}

fn mended(
    provider: ProviderId,
    reason: Unavailability,
    takes_key: bool,
    repairs: crate::detail::Repairs,
) -> Value {
    let words = crate::words::Words::new("en");
    let teller = crate::view::Teller {
        words: &words,
        now: Instant::UNIX_EPOCH,
        zone: chrono_tz::UTC,
        clock24: true,
        money: Default::default(),
        choices: crate::view::Choices {
            remaining: false,
            warning: 0.75,
            second_ring: false,
            clock: None,
        },
    };
    let account = AccountKey::primary(provider);
    let shown = pulse_model::ProviderUsage::unavailable(account.clone(), reason);
    let view = teller.diagnostics(&crate::detail::Checked {
        account: &account,
        shown: &shown,
        diagnostic: None,
        can_retry: true,
        replies: false,
        takes_key,
        signs_in: pulse_native::logins::signs_in_here(&account),
        repairs,
    });
    serde_json::to_value(view.next).unwrap()
}

#[test]
fn a_failed_check_suggests_what_can_be_done_from_here() {
    use Unavailability::*;
    let step = next_step();
    assert_eq!(step["button"], "Edit credential");
    assert_eq!(step["action"], "editKey");
    let step = checked(ProviderId::Codex, SignInRequired, false);
    assert_eq!(
        (step["action"].as_str(), step["value"].as_str()),
        (Some("copy"), Some("codex login"))
    );
    assert_eq!(
        step["after"],
        "Copied — run codex login in your terminal, then retry."
    );
    let step = checked(ProviderId::Copilot, SignedOut, false);
    assert_eq!(step["action"], "signIn");
    // Nothing is pressed where Pulse can't find the app.
    let step = checked(ProviderId::Antigravity, AntigravityNotRunning, false);
    assert_eq!(step["button"], "");
    assert_eq!(step["text"], "Open Antigravity to see its usage.");
    let step = checked(ProviderId::Zed, LocalLoginMissing, false);
    assert_eq!(
        step["value"],
        "https://qunqin24.github.io/Pulse/docs/setup/zed/"
    );
    // Only trying again helps, and that button is always there.
    assert!(checked(ProviderId::KimiCode, Unreachable, true).is_null());
}

fn line(value: &str) -> crate::options::OptionView {
    crate::options::OptionView {
        id: "statusLine".into(),
        account: Some("claudeCode".into()),
        kind: crate::options::Kind::Confirm,
        icon: String::new(),
        name: String::new(),
        note: None,
        value: value.into(),
        choices: Vec::new(),
        enabled: true,
    }
}

#[test]
fn the_status_line_and_the_browser_are_put_right_from_the_page() {
    use crate::detail::Repairs;
    use Unavailability::*;
    let claude = |repairs| mended(ProviderId::ClaudeCode, NotConnected, false, repairs);
    let step = claude(Repairs {
        line: Some((line("off"), None)),
        ..Default::default()
    });
    assert_eq!(step["button"], "Connect status line");
    assert_eq!(step["action"], "confirm");
    assert_eq!(step["confirm"]["id"], "statusLine");
    // Once it is connected there is nothing left to press.
    let step = claude(Repairs {
        line: Some((line("on"), None)),
        ..Default::default()
    });
    assert_eq!(step["button"], "");
    assert_eq!(
        step["text"],
        "Connected. Use Claude Code to send a new reading."
    );
    assert!(step["confirm"].is_null());

    let ollama = |repairs| mended(ProviderId::OllamaCloud, OllamaSessionExpired, true, repairs);
    let step = ollama(Repairs {
        browser: true,
        ..Default::default()
    });
    assert_eq!(
        (step["button"].as_str(), step["action"].as_str()),
        (Some("Read from browser"), Some("readBrowser"))
    );
    // A browser that cannot be read leaves what was there, under what it said.
    let step = ollama(Repairs {
        said: Some("It is closed.".into()),
        ..Default::default()
    });
    assert_eq!(step["action"], "editKey");
    assert_eq!(step["text"], "It is closed.");
    assert_eq!(ollama(Repairs::default())["action"], "editKey");
}

/// Every text in these files that could be shown is in every language. A text
/// is what starts with a capital, a figure or "%@" and is no name.
#[test]
fn nothing_on_these_pages_is_left_in_english() {
    const SOURCES: [&str; 3] = [
        include_str!("../card_parts.rs"),
        include_str!("../detail.rs"),
        include_str!("insight.rs"),
    ];
    const NAMES: [&str; 5] = ["B", "KB", "MB", "GET", "UTC"];
    let mut keys = std::collections::BTreeSet::new();
    for source in SOURCES {
        let source = source.split("#[cfg(test)]").next().unwrap();
        for line in source.lines().map(str::trim) {
            if line.starts_with("//") {
                continue;
            }
            for (at, text) in line.split('"').enumerate() {
                let begins = text.starts_with("%@")
                    || text.starts_with(|c: char| c.is_ascii_uppercase())
                    || text.starts_with("about ")
                    || text.starts_with("under ")
                    || text.starts_with("codex not");
                let is_format = text.contains('{') || text.contains("HTTP ");
                if at % 2 == 1 && begins && !is_format && !NAMES.contains(&text) {
                    keys.insert(text);
                }
            }
        }
    }
    assert!(keys.contains("Checked at") && keys.contains("Won't last the window"));
    keys.insert("The page answered HTTP %@.");
    assert!(keys.len() > 90, "{}", keys.len());
    for language in crate::words::LANGUAGES {
        let words = crate::words::Words::new(language);
        for key in &keys {
            assert!(words.has(key), "{language}: {key}");
            let text = words.say(key);
            assert!(!text.contains("macOS") && !text.contains("Mac"), "{text}");
        }
    }
}
