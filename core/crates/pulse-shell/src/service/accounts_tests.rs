use super::super::{Core, Options, usual_place};
use super::*;
use crate::{
    backend::{Read, SignIn},
    demo::Demo,
    updates::{Release, Unanswered},
    words::{LANGUAGES, Words},
};
use pulse_engine::{
    outage_memory::Component,
    prompt_cache::PromptCache,
    service_status::Feed,
    usage_ledger::UsageLedger,
    usage_store::{BoxCredit, BoxFetch},
};
use pulse_native::settings::Account;
use pulse_platform::{AccountCredentials, Clock, Storage};
use pulse_providers::Site;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::sync::oneshot;

type Outcome = Result<Granted, Failure>;

/// The samples, with sign-ins that end when the test says so.
struct Office {
    demo: Arc<Demo>,
    attempts: Mutex<VecDeque<(Option<Prompt>, oneshot::Receiver<Outcome>)>>,
    held: Mutex<BTreeMap<String, String>>,
    opened: Mutex<Vec<String>>,
    /// The disk cannot be written.
    stuck: AtomicBool,
}

impl Backend for Office {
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
        lock(&self.held).contains_key(&account.id())
    }
    fn set_key(&self, account: &AccountKey, key: Option<&str>) -> bool {
        match key {
            Some(key) => lock(&self.held).insert(account.id(), key.into()),
            None => lock(&self.held).remove(&account.id()),
        };
        true
    }
    fn is_detected(&self, _: ProviderId) -> bool {
        true
    }
    fn is_signed_in(&self, account: &AccountKey) -> bool {
        self.has_key(account)
    }
    fn sign_in(self: Arc<Self>, _: ProviderId, _: Pages, front: Arc<dyn Front>) -> SignIn {
        let (prompt, ended) = lock(&self.attempts).pop_front().unwrap();
        Box::pin(async move {
            if let Some(prompt) = prompt {
                let page = prompt.page.clone();
                front.show(prompt);
                assert!(front.open(&page).await);
            }
            ended.await.expect("the test broke the sign-in")
        })
    }
    fn open_page(&self, page: &str) -> bool {
        lock(&self.opened).push(page.into());
        true
    }
    fn keep(&self, account: &AccountKey, granted: Granted) -> bool {
        if self.stuck.load(Ordering::SeqCst) {
            return false;
        }
        let secret = match granted {
            Granted::Login(login) => login.access_token,
            Granted::Token(token) => token,
        };
        self.set_key(account, Some(&secret))
    }
    fn forget(&self, account: &AccountKey) -> bool {
        !self.stuck.load(Ordering::SeqCst) && self.set_key(account, None)
    }
    fn storage(&self) -> Arc<dyn Storage> {
        self.demo.storage()
    }
    fn clock(&self) -> Arc<dyn Clock> {
        self.demo.clock()
    }
    fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch {
        self.demo.clone().read(account)
    }
    fn reset_credits(self: Arc<Self>) -> BoxCredit {
        self.demo.clone().reset_credits()
    }
    fn service(self: Arc<Self>, feed: Feed) -> Read<Option<Vec<Component>>> {
        self.demo.clone().service(feed)
    }
    fn ledger(self: Arc<Self>, provider: ProviderId) -> Read<Option<UsageLedger>> {
        self.demo.clone().ledger(provider)
    }
    fn latest_release(
        self: Arc<Self>,
        current: &'static str,
    ) -> Read<Result<Option<Release>, Unanswered>> {
        self.demo.clone().latest_release(current)
    }
    fn prompt_cache(self: Arc<Self>, provider: ProviderId) -> Read<PromptCache> {
        self.demo.clone().prompt_cache(provider)
    }
}

struct Desktop {
    office: Arc<Office>,
    core: Core,
    done: Arc<Notify>,
    /// Everything the window was ever sent.
    sent: String,
}

fn options() -> Options {
    Options {
        culture: "en-US".into(),
        clock24: true,
        first_weekday: None,
        demo: true,
    }
}

impl Desktop {
    fn new() -> Self {
        let office = Arc::new(Office {
            demo: Arc::new(Demo::new()),
            attempts: Mutex::default(),
            held: Mutex::default(),
            opened: Mutex::default(),
            stuck: AtomicBool::new(false),
        });
        let done = Arc::new(Notify::new());
        let core = Core::new(office.clone(), &options(), done.clone());
        Self {
            office,
            core,
            done,
            sent: String::new(),
        }
    }

    /// Lets the next sign-in be ended by what is returned.
    fn attempt(&self, code: Option<&str>) -> oneshot::Sender<Outcome> {
        let (end, ended) = oneshot::channel();
        let prompt = code.map(|code| Prompt {
            code: code.into(),
            page: "https://example.com/device".into(),
            prefilled: false,
        });
        lock(&self.office.attempts).push_back((prompt, ended));
        end
    }

    fn send(&mut self, command: Value) {
        self.core.obey(serde_json::from_value(command).unwrap());
    }

    /// Presses the button of a row, as the settings window does.
    fn press(&mut self, account: &str, row: &str) {
        let shown = self.picture();
        let row = found(&shown, account, row).clone();
        assert_eq!(row["kind"], "button");
        assert_eq!(row["enabled"], true, "{row}");
        self.send(
            json!({"do": "set", "id": row["id"], "account": row["account"],
            "value": row["choices"][0]["id"]}),
        );
    }

    /// The same for a button that starts a sign-in, which has then begun.
    async fn begin(&mut self, account: &str, row: &str) {
        self.press(account, row);
        for _ in 0..2000 {
            if lock(&self.office.attempts).is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("the sign-in never began")
    }

    fn picture(&mut self) -> Value {
        self.core.hear_sign_in();
        self.core.store.drive();
        self.core.judge();
        let text = serde_json::to_string(&self.core.picture()).unwrap();
        self.sent.push_str(&text);
        serde_json::from_str(&text).unwrap()
    }

    /// Turns the loop until the window shows this.
    async fn until(&mut self, wanted: impl Fn(&Value) -> bool) -> Value {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while std::time::Instant::now() < deadline {
            let picture = self.picture();
            if wanted(&picture) {
                return picture;
            }
            let _ = tokio::time::timeout(Duration::from_millis(5), self.done.notified()).await;
            self.core.store.tick();
        }
        panic!("the picture never came")
    }
}

fn login(token: &str, name: Option<&str>) -> Outcome {
    Ok(Granted::Login(AccountCredentials {
        access_token: token.into(),
        refresh_token: format!("{token}-refresh"),
        id_token: None,
        expires_at: chrono::Utc::now() + chrono::TimeDelta::hours(8),
        account_id: None,
        account_name: name.map(str::to_owned),
        sign_in: token.into(),
    }))
}

fn page<'a>(picture: &'a Value, account: &str) -> Option<&'a Value> {
    let mut services = picture["services"].as_array().unwrap().iter();
    services.find(|service| service["id"] == account)
}

fn rows(service: &Value) -> impl Iterator<Item = &Value> {
    let groups = service["groups"].as_array().unwrap().iter();
    groups.flat_map(|group| group["rows"].as_array().unwrap())
}

fn row<'a>(picture: &'a Value, account: &str, id: &str) -> Option<&'a Value> {
    rows(page(picture, account)?).find(|row| row["id"] == id)
}

fn found<'a>(picture: &'a Value, account: &str, id: &str) -> &'a Value {
    row(picture, account, id).unwrap_or_else(|| panic!("no {id} on {account}"))
}

fn said<'a>(row: &'a Value, field: &str) -> &'a str {
    row[field].as_str().unwrap()
}

/// The added account whose name is this.
fn called(picture: &Value, name: &str) -> Option<String> {
    let services = picture["services"].as_array().unwrap();
    let one = services
        .iter()
        .find(|service| service["name"] == name && said(service, "id").contains('#'))?;
    Some(said(one, "id").to_owned())
}

fn failed(picture: &Value, account: &str) -> bool {
    row(picture, account, "signInFailed").is_some()
}

#[tokio::test]
async fn a_second_account_is_signed_in_to_and_read() {
    let mut desk = Desktop::new();
    let picture = desk.picture();
    let note = said(found(&picture, "codex", "addAccount"), "note").to_owned();
    // Both are said before anything starts.
    assert!(note.contains("The page names Codex,"));
    assert!(note.contains("not an official integration"));

    let end = desk.attempt(Some("MADE-UP"));
    desk.begin("codex", "addAccount").await;
    let picture = desk
        .until(|p| row(p, "codex", "openSignInPage").is_some())
        .await;
    let code = found(&picture, "codex", "openSignInPage");
    assert_eq!(code["kind"], "code");
    assert_eq!(code["value"], "MADE-UP");
    assert_eq!(code["choices"][1]["name"], "Open page");
    assert_eq!(
        found(&picture, "codex", "addAccount")["choices"][0]["name"],
        "Cancel"
    );
    // One at a time, and nothing of it on another provider's page.
    assert_eq!(
        found(&picture, "claudeCode", "addAccount")["enabled"],
        false
    );
    assert!(row(&picture, "claudeCode", "openSignInPage").is_none());
    desk.send(json!({"do": "addAccount", "id": "claudeCode"}));

    desk.send(json!({"do": "set", "id": "openSignInPage", "account": "codex", "value": ""}));
    while lock(&desk.office.opened).len() < 2 {
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    assert_eq!(
        *lock(&desk.office.opened),
        ["https://example.com/device", "https://example.com/device"]
    );

    assert!(
        end.send(login("made-up-secret", Some("somebody@example.com")))
            .is_ok()
    );
    let picture = desk.until(|p| called(p, "somebody").is_some()).await;
    let id = called(&picture, "somebody").unwrap();
    assert!(row(&picture, "codex", "openSignInPage").is_none());
    assert!(!failed(&picture, "codex"));
    let service = page(&picture, &id).unwrap();
    assert_eq!(
        (&service["enabled"], &service["needs"]),
        (&json!(true), &json!("signIn"))
    );
    let last = picture["accounts"].as_array().unwrap().last().unwrap();
    assert_eq!(
        (&last["id"], &last["name"]),
        (&json!(id), &json!("somebody"))
    );
    assert_eq!(lock(&desk.office.held)[&id], "made-up-secret");
    // The samples have a reading for their own second account only.
    desk.until(|p| {
        let accounts = p["accounts"].as_array().unwrap();
        accounts.last().unwrap()["message"] == "Sign in to this account again in Settings."
    })
    .await;

    // One without a name gets the next free number.
    let end = desk.attempt(None);
    desk.begin("codex", "addAccount").await;
    assert!(end.send(login("made-up-secret-2", None)).is_ok());
    desk.until(|p| called(p, "Codex 2").is_some()).await;
    assert!(!desk.sent.contains("made-up-secret"));
    assert!(!desk.sent.contains("somebody@"));
}

#[tokio::test]
async fn a_cancelled_sign_in_is_over_and_a_late_answer_is_dropped() {
    let mut desk = Desktop::new();
    let mut end = desk.attempt(None);
    desk.begin("claudeCode", "addAccount").await;
    let picture = desk.picture();
    assert_eq!(
        found(&picture, "claudeCode", "addAccount")["note"],
        "Finish signing in on the page in your browser."
    );
    desk.press("claudeCode", "addAccount");
    end.closed().await;
    let picture = desk.picture();
    assert!(!failed(&picture, "claudeCode"));
    assert_eq!(found(&picture, "codex", "addAccount")["enabled"], true);

    // Its answer was on the way when it was cancelled, and another has begun.
    let _end = desk.attempt(None);
    desk.begin("codex", "addAccount").await;
    lock(&desk.core.desk.told).push((1, News::Ended(login("made-up-late", None))));
    let picture = desk.picture();
    assert_eq!(
        found(&picture, "codex", "addAccount")["choices"][0]["name"],
        "Cancel"
    );
    assert!(lock(&desk.office.held).is_empty());
    assert_eq!(desk.office.settings().accounts.len(), 6);
}

#[tokio::test]
async fn a_failure_is_said_on_the_page_it_belongs_to() {
    let mut desk = Desktop::new();
    for (failure, text) in [
        (
            Failure::TimedOut,
            "The browser didn't come back. If it showed an error, try again.",
        ),
        (
            Failure::PortBusy,
            "Finish or close the sign-in already running, then try again.",
        ),
        (Failure::Cancelled, "Sign-in was cancelled."),
        (
            Failure::Refused("oauth/token: HTTP 400 — invalid_grant".into()),
            "oauth/token: HTTP 400 — invalid_grant",
        ),
    ] {
        let end = desk.attempt(None);
        desk.begin("codex", "addAccount").await;
        // Starting again takes the last one's error away.
        assert!(!failed(&desk.picture(), "codex"));
        assert!(end.send(Err(failure)).is_ok());
        let picture = desk.until(|p| failed(p, "codex")).await;
        assert_eq!(found(&picture, "codex", "signInFailed")["note"], text);
        assert!(!failed(&picture, "codex#sample") && !failed(&picture, "claudeCode"));
    }
    // A sign-in that broke ends as well.
    drop(desk.attempt(None));
    desk.begin("codex", "addAccount").await;
    desk.until(|p| failed(p, "codex")).await;

    // Nothing is listed when its login could not be kept.
    desk.office.stuck.store(true, Ordering::SeqCst);
    let end = desk.attempt(None);
    desk.begin("codex", "addAccount").await;
    assert!(end.send(login("made-up", None)).is_ok());
    let picture = desk
        .until(|p| {
            row(p, "codex", "signInFailed")
                .is_some_and(|row| row["note"] == "Couldn't save the login on this PC.")
        })
        .await;
    assert!(called(&picture, "Codex 2").is_none());
}

#[tokio::test]
async fn an_account_removed_during_its_sign_in_stays_removed() {
    let mut desk = Desktop::new();
    let mut end = desk.attempt(None);
    desk.begin("codex#sample", "signIn").await;
    desk.press("codex#sample", "removeAccount");
    end.closed().await;
    let picture = desk.picture();
    assert!(page(&picture, "codex#sample").is_none());
    assert_eq!(found(&picture, "codex", "addAccount")["enabled"], true);

    // Even when the login had already come.
    let place = Place {
        account: parsed("codex#sample").unwrap(),
        adds: false,
    };
    let Outcome::Ok(granted) = login("made-up", None) else {
        panic!()
    };
    assert!(desk.core.signed_in(&place, granted).is_none());
    assert!(lock(&desk.office.held).is_empty());
    assert_eq!(desk.office.settings().accounts.len(), 5);
}

/// AppSettingsRemoveAccountTests, for everything Windows keeps by account.
#[tokio::test]
async fn a_removed_account_leaves_nothing_behind() {
    let mut desk = Desktop::new();
    desk.office
        .set_key(&parsed("codex#sample").unwrap(), Some("made-up"));
    desk.office
        .set_key(&parsed("codex").unwrap(), Some("made-up-first"));
    for (id, value) in [
        ("threshold", "75"),
        ("tellReset", "on"),
        ("tellFailure", "on"),
    ] {
        desk.send(json!({"do": "set", "id": id, "value": value}));
    }
    for (id, value) in [
        ("name", "Second"),
        ("ring", "week"),
        ("lowBalance", "5"),
        ("move", "up"),
    ] {
        desk.send(json!({"do": "set", "id": id, "account": "codex#sample", "value": value}));
    }
    desk.core.store.refresh(false);
    let files = [
        "last-readings.json",
        "alerts.json",
        "reset-reminders.json",
        "balance-baseline.json",
    ];
    let written = |desk: &Desktop| {
        files
            .iter()
            .filter_map(|name| desk.office.storage().load(name))
            .any(|bytes| String::from_utf8_lossy(&bytes).contains("codex#sample"))
    };
    desk.until(|p| {
        let accounts = p["accounts"].as_array().unwrap();
        accounts
            .iter()
            .any(|a| a["id"] == "codex#sample" && a["figure"] == "58%")
    })
    .await;
    assert!(written(&desk));

    // Not while its login cannot be deleted.
    desk.office.stuck.store(true, Ordering::SeqCst);
    desk.press("codex#sample", "removeAccount");
    let picture = desk.picture();
    assert!(picture["notice"].is_string());
    assert!(page(&picture, "codex#sample").is_some());

    desk.office.stuck.store(false, Ordering::SeqCst);
    desk.press("codex#sample", "removeAccount");
    let picture = desk.picture();
    assert!(picture["notice"].is_null());
    assert!(!picture.to_string().contains("codex#sample"));
    assert!(!written(&desk));
    let settings = serde_json::to_string(&desk.office.settings()).unwrap();
    assert!(!settings.contains("sample") && !settings.contains("Second"));
    // The other one is as it was.
    assert_eq!(lock(&desk.office.held).len(), 1);
    assert!(desk.office.settings().is_enabled(&parsed("codex").unwrap()));

    // A name that was still being typed does not bring it back, nor does
    // anything else.
    for command in [
        json!({"do": "set", "id": "name", "account": "codex#sample", "value": "Again"}),
        json!({"do": "enable", "id": "codex#sample", "on": true}),
        json!({"do": "key", "id": "codex#sample", "value": "made-up"}),
        json!({"do": "address", "id": "codex#sample", "value": "https://example.com"}),
        json!({"do": "signIn", "id": "codex#sample"}),
        json!({"do": "removeAccount", "id": "codex#sample"}),
        // The first account cannot be removed, only switched off.
        json!({"do": "removeAccount", "id": "codex"}),
    ] {
        desk.send(command);
    }
    assert_eq!(desk.office.settings().accounts.len(), 5);
    assert_eq!(lock(&desk.office.held).len(), 1);
}

/// GatewayAccountsTests: numbering, separate addresses, removal.
#[tokio::test]
async fn another_gateway_is_typed_in() {
    let mut desk = Desktop::new();
    desk.press("sub2api", "addAccount");
    desk.press("sub2api", "addAccount");
    let picture = desk.picture();
    let second = called(&picture, "sub2api 2").unwrap();
    let third = called(&picture, "sub2api 3").unwrap();
    assert_eq!(page(&picture, &second).unwrap()["needs"], "keyAndAddress");
    assert!(row(&picture, &second, "signIn").is_none());
    assert_eq!(
        found(&picture, &second, "removeAccount")["note"],
        "Forgets its address and key and takes it off the rail."
    );
    // The first need not be in use.
    assert_eq!(page(&picture, "sub2api").unwrap()["enabled"], false);

    desk.send(json!({"do": "address", "id": second, "value": "https://two.example.com"}));
    desk.send(json!({"do": "key", "id": second, "value": "made-up-key"}));
    let picture = desk.picture();
    let two = page(&picture, &second).unwrap();
    assert_eq!(two["address"], "https://two.example.com");
    assert_eq!(two["saved"], "API key saved");
    let three = page(&picture, &third).unwrap();
    assert!(three["address"] == "" && three["saved"].is_null());

    desk.press(&second, "removeAccount");
    assert!(lock(&desk.office.held).is_empty());
    // Its number is free again, and nothing of it comes with the number.
    desk.press("sub2api", "addAccount");
    let picture = desk.picture();
    let again = called(&picture, "sub2api 2").unwrap();
    assert_ne!(again, second);
    assert_eq!(page(&picture, &again).unwrap()["address"], "");
    // Named by nobody, it is its provider's.
    desk.send(json!({"do": "set", "id": "name", "account": again, "value": " "}));
    assert_eq!(page(&desk.picture(), &again).unwrap()["name"], "sub2api");
}

#[tokio::test]
async fn an_added_account_is_switched_and_moved_like_any_other() {
    let mut desk = Desktop::new();
    desk.office
        .set_key(&parsed("codex#sample").unwrap(), Some("made-up"));
    desk.send(json!({"do": "set", "id": "enabled", "account": "codex#sample", "value": "off"}));
    let shown = |p: &Value| -> Vec<String> {
        let accounts = p["accounts"].as_array().unwrap();
        accounts.iter().map(|a| said(a, "id").to_owned()).collect()
    };
    assert!(!shown(&desk.picture()).contains(&"codex#sample".to_owned()));

    // Off when Pulse started, it can still be switched on.
    desk.core = Core::new(desk.office.clone(), &options(), desk.done.clone());
    desk.send(json!({"do": "set", "id": "enabled", "account": "codex#sample", "value": "on"}));
    desk.until(|p| {
        let accounts = p["accounts"].as_array().unwrap();
        accounts
            .iter()
            .any(|a| a["id"] == "codex#sample" && a["figure"] == "58%")
    })
    .await;
    for _ in 0..5 {
        desk.send(json!({"do": "set", "id": "move", "account": "codex#sample", "value": "up"}));
    }
    assert_eq!(shown(&desk.picture())[..2], ["codex#sample", "codex"]);
    desk.send(json!({"do": "set", "id": "resetOrder", "value": ""}));
    assert_eq!(shown(&desk.picture()).last().unwrap(), "zai");
    let places = desk.office.settings().enabled_accounts();
    assert!(places.is_sorted_by_key(|account| usual_place(Some(account.clone()))));
    let at = |id: &str| {
        places
            .iter()
            .position(|account| account.id() == id)
            .unwrap()
    };
    assert_eq!(at("codex#sample"), at("codex") + 1);
}

#[tokio::test]
async fn a_first_account_is_signed_in_to_and_out_of() {
    let mut desk = Desktop::new();
    for (id, name, holds) in [
        (
            "copilot",
            "GitHub account",
            "Signed in. Pulse holds a read-only token on this PC.",
        ),
        (
            "grokBot",
            "Grok Build account",
            "Signed in. Pulse holds the token on this PC.",
        ),
        (
            "jetBrainsAI",
            "JetBrains account",
            "Signed in. Pulse holds the token on this PC.",
        ),
    ] {
        // As on the Mac, the connection comes with switching it on.
        assert!(row(&desk.picture(), id, "signIn").is_none());
        desk.send(json!({"do": "set", "id": "enabled", "account": id, "value": "on"}));
        let picture = desk
            .until(|p| {
                let accounts = p["accounts"].as_array().unwrap();
                accounts
                    .iter()
                    .any(|a| a["id"] == id && a["message"] == "Sign in from Settings to see usage.")
            })
            .await;
        assert_eq!(page(&picture, id).unwrap()["needs"], "signIn");
        assert_eq!(found(&picture, id, "signIn")["name"], name);
        assert_eq!(
            page(&picture, id).unwrap()["groups"][0]["title"],
            "Connection"
        );

        let end = desk.attempt(None);
        desk.begin(id, "signIn").await;
        let granted = if id == "copilot" {
            Ok(Granted::Token("made-up-token".into()))
        } else {
            login("made-up-token", None)
        };
        assert!(end.send(granted).is_ok());
        // The samples have no reading for either, so the store still says that
        // it is signed out: with a login held, that is a login refused.
        let picture = desk.until(|p| row(p, id, "signOut").is_some()).await;
        let out = found(&picture, id, "signOut");
        assert!(out["note"] == holds || row(&picture, id, "signIn").is_some());
        desk.press(id, "signOut");
        assert!(lock(&desk.office.held).is_empty());
        assert!(row(&desk.picture(), id, "signOut").is_none());

        // Switched off, its button would be gone, so its sign-in ends.
        let mut end = desk.attempt(None);
        desk.begin(id, "signIn").await;
        desk.send(json!({"do": "set", "id": "enabled", "account": id, "value": "off"}));
        end.closed().await;
    }
    assert!(!desk.sent.contains("made-up-token"));
}

/// Every row in every state, in all six languages and with an icon.
#[tokio::test]
async fn nothing_about_accounts_is_left_in_english() {
    let mut desk = Desktop::new();
    desk.core.words = Words::keys();
    for id in ["copilot", "grokBot", "jetBrainsAI"] {
        desk.send(json!({"do": "set", "id": "enabled", "account": id, "value": "on"}));
    }
    desk.press("newAPI", "addAccount");
    let mut asked = Vec::new();
    let mut look = |desk: &mut Desktop| {
        let picture = desk.picture();
        // An extension's rows hold its own name and paths; its own tests read them.
        let ours = |service: &&Value| service["needs"] != "extension";
        for service in picture["services"].as_array().unwrap().iter().filter(ours) {
            for group in service["groups"].as_array().unwrap() {
                asked.push(said(group, "title").to_owned());
            }
            for row in rows(service) {
                const LINES: &str = include_str!("../../../../../windows/PulseSettings/lines.txt");
                assert!(LINES.contains(&format!("{}|", said(row, "icon"))), "{row}");
                asked.push(said(row, "name").to_owned());
                // When the window starter last ran is a time.
                let ran = row["id"] == "starterLast" && row["note"] != "Not started yet";
                let note = row["note"].as_str().filter(|_| !ran).unwrap_or_default();
                asked.extend(note.lines().map(str::to_owned));
                // Hours of the day are numbers, not words.
                let spans = row["kind"] == "span";
                for choice in row["choices"].as_array().unwrap().iter().filter(|_| !spans) {
                    asked.push(said(choice, "name").to_owned());
                }
            }
        }
    };
    look(&mut desk);
    for prefilled in [true, false] {
        let end = desk.attempt(Some("MADE-UP"));
        if let Some((Some(prompt), _)) = lock(&desk.office.attempts).back_mut() {
            prompt.prefilled = prefilled;
        }
        desk.begin("codex", "addAccount").await;
        desk.until(|p| row(p, "codex", "openSignInPage").is_some())
            .await;
        look(&mut desk);
        assert!(end.send(Err(Failure::Unreachable)).is_ok());
        desk.until(|p| failed(p, "codex")).await;
    }
    let place = Place {
        account: AccountKey::primary(ProviderId::Codex),
        adds: true,
    };
    for trouble in [
        Trouble::NotKept,
        Trouble::Failed(Failure::Unsupported),
        Trouble::Failed(Failure::PortBusy),
        Trouble::Failed(Failure::Cancelled),
        Trouble::Failed(Failure::BrowserMissing),
        Trouble::Failed(Failure::TimedOut),
        Trouble::Failed(Failure::CodeExpired),
        Trouble::Failed(Failure::UnreadableReply),
        Trouble::Failed(Failure::Unreachable),
    ] {
        desk.core.desk.trouble = Some((place.clone(), trouble));
        look(&mut desk);
    }
    desk.core.desk.trouble = None;
    for id in ["copilot", "grokBot", "jetBrainsAI"] {
        desk.office.set_key(&parsed(id).unwrap(), Some("made-up"));
        look(&mut desk);
        desk.core.forget_answer(&parsed(id).unwrap());
        look(&mut desk);
    }
    asked.extend(
        [
            "Signed in. You can close this page and go back to Pulse.",
            "Sign-in failed. You can close this page.",
            "This page can be closed.",
            "Sign in from Settings to see usage.",
            "Sign in to this account again in Settings.",
            "Signed in. Pulse holds the token on this PC.",
            "Signed in. Pulse holds a read-only token on this PC.",
            "The saved login has expired or was refused. Sign in again.",
        ]
        .map(str::to_owned),
    );
    for provider in ProviderId::ALL {
        let name = format!("names {},", named_on_page(*provider));
        for text in &mut asked {
            *text = text.replace(&name, "names %@,");
        }
    }
    for language in LANGUAGES {
        let words = Words::new(language);
        for key in &asked {
            assert!(words.has(key), "{language}: {key}");
            let text = words.say(key);
            assert!(!text.contains("Mac"), "{language}: {text}");
        }
    }
}

fn connection<'a>(picture: &'a Value, account: &str, id: &str) -> Option<&'a Value> {
    let rows = page(picture, account)?["rows"].as_array().unwrap();
    rows.iter().find(|row| row["id"] == id)
}

#[tokio::test]
async fn the_route_is_chosen_on_the_page_of_a_provider() {
    let mut desk = Desktop::new();
    for account in ["claudeCode", "cursor"] {
        desk.send(json!({"do": "set", "id": "enabled", "account": account, "value": "on"}));
    }
    let picture = desk.picture();
    let choice = connection(&picture, "claudeCode", "source").unwrap();
    assert_eq!(choice["kind"], "choice");
    assert_eq!(choice["value"], "");
    assert!(connection(&picture, "claudeCode", "statusLine").is_some());

    desk.send(json!({"do": "set", "id": "source", "account": "claudeCode", "value": "endpoint"}));
    let picture = desk.picture();
    let choice = connection(&picture, "claudeCode", "source").unwrap();
    assert_eq!(choice["value"], "endpoint");
    assert_eq!(
        choice["note"],
        "Reads your account's limits with the login Claude Code saved."
    );
    assert!(connection(&picture, "claudeCode", "statusLine").is_none());
    let key: AccountKey = "claudeCode".parse().unwrap();
    let saved = desk.office.settings();
    assert_eq!(
        saved.account(&key).unwrap().source(),
        pulse_model::UsageSource::Endpoint
    );

    // One route is named, and there is nothing to choose.
    let stated = connection(&picture, "cursor", "source").unwrap();
    assert_eq!(stated["kind"], "value");
    assert_eq!(stated["value"], "Grok Build's own login");
}
