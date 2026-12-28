use super::super::{Core, Options};
use super::*;
use crate::{
    backend::{Backend, Read},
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
use pulse_platform::{Clock, Storage};
use pulse_providers::Site;
use serde_json::{Value, json};
use std::{collections::VecDeque, time::Duration};
use tokio::sync::{Notify, oneshot};

type Answer = Outcome<Option<String>>;

/// The samples, with browsers that answer when the test says so.
struct Library {
    demo: Arc<Demo>,
    installed: Mutex<Installed>,
    reads: Mutex<VecDeque<oneshot::Receiver<Answer>>>,
    keys: Mutex<BTreeMap<String, String>>,
}

impl Backend for Library {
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
        lock(&self.keys).contains_key(&account.id())
    }
    fn set_key(&self, account: &AccountKey, key: Option<&str>) -> bool {
        match key {
            Some("cannot be written") => return false,
            Some(key) => lock(&self.keys).insert(account.id(), key.into()),
            None => lock(&self.keys).remove(&account.id()),
        };
        true
    }
    fn is_detected(&self, _: ProviderId) -> bool {
        false
    }
    fn browsers(self: Arc<Self>, account: AccountKey) -> Read<Option<Installed>> {
        let site = self.site(&account);
        let read = browser_sessions::session(account.provider, site);
        let installed = read.map(|_| lock(&self.installed).clone());
        Box::pin(async move { installed })
    }
    fn read_browser(self: Arc<Self>, _: AccountKey) -> Read<Answer> {
        let answer = lock(&self.reads).pop_front().unwrap();
        Box::pin(async move { answer.await.expect("the test broke the read") })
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

struct Window {
    library: Arc<Library>,
    core: Core,
    done: Arc<Notify>,
    /// Everything the window was ever sent.
    sent: String,
}

impl Window {
    async fn new(browsers: &[Browser], default: Option<Browser>, on: &[&str]) -> Self {
        let library = Arc::new(Library {
            demo: Arc::new(Demo::new()),
            installed: Mutex::new(Installed {
                browsers: browsers.to_vec(),
                default,
            }),
            reads: Mutex::default(),
            keys: Mutex::default(),
        });
        for id in on {
            library.change(&id.parse().unwrap(), &|entry| entry.enabled = true);
        }
        let options = Options {
            culture: "en-US".into(),
            clock24: true,
            first_weekday: None,
            demo: true,
        };
        let done = Arc::new(Notify::new());
        let core = Core::new(library.clone(), &options, done.clone());
        let mut window = Self {
            library,
            core,
            done,
            sent: String::new(),
        };
        for id in on {
            window.until(|p| !row(p, id, READ)["note"].is_null()).await;
        }
        window
    }

    fn send(&mut self, command: Value) {
        self.core.obey(serde_json::from_value(command).unwrap());
    }
    fn set(&mut self, account: &str, id: &str, value: &str) {
        self.send(json!({"do": "set", "id": id, "account": account, "value": value}));
    }

    /// Presses "Read" and gives back what ends the read.
    fn read(&mut self, account: &str) -> oneshot::Sender<Answer> {
        assert_eq!(row(&self.picture(), account, READ)["enabled"], true);
        let (end, ended) = oneshot::channel();
        lock(&self.library.reads).push_back(ended);
        self.set(account, READ, "");
        assert_eq!(row(&self.picture(), account, READ)["enabled"], false);
        end
    }
    /// What the row says once this has come back.
    async fn after(&mut self, account: &str, answer: Answer) -> String {
        assert!(self.read(account).send(answer).is_ok());
        let picture = self
            .until(|p| row(p, account, READ)["enabled"] == true)
            .await;
        note(&picture, account)
    }

    fn picture(&mut self) -> Value {
        self.core.hear_browsers();
        self.core.store.drive();
        self.core.judge();
        let text = serde_json::to_string(&self.core.picture()).unwrap();
        self.sent.push_str(&text);
        serde_json::from_str(&text).unwrap()
    }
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
    fn key(&self, account: &str) -> Option<String> {
        lock(&self.library.keys).get(account).cloned()
    }
}

fn service<'a>(picture: &'a Value, account: &str) -> &'a Value {
    let mut services = picture["services"].as_array().unwrap().iter();
    services.find(|one| one["id"] == account).unwrap()
}

fn row(picture: &Value, account: &str, id: &str) -> Value {
    let groups = service(picture, account)["groups"].as_array().unwrap();
    let mut rows = groups.iter().flat_map(|g| g["rows"].as_array().unwrap());
    rows.find(|row| row["id"] == id)
        .cloned()
        .unwrap_or_default()
}

fn note(picture: &Value, account: &str) -> String {
    row(picture, account, READ)["note"].as_str().unwrap().into()
}

fn names(row: &Value) -> Vec<&str> {
    let choices = row["choices"].as_array().unwrap().iter();
    choices.map(|one| one["name"].as_str().unwrap()).collect()
}

const ALL: [Browser; 2] = [Browser::Firefox, Browser::Edge];

#[tokio::test]
async fn a_session_is_read_and_saved_like_a_pasted_one() {
    let mut window = Window::new(&ALL, Some(Browser::Edge), &["ollamaCloud"]).await;
    let picture = window.picture();
    let browser = row(&picture, "ollamaCloud", BROWSER);
    assert_eq!(
        names(&browser),
        ["Default browser (Edge)", "Firefox", "Edge"]
    );
    assert_eq!(browser["value"], "");
    assert_eq!(note(&picture, "ollamaCloud"), "Only Edge.");
    // Only for what is read from a browser, and only once it is on.
    assert!(row(&picture, "zai", READ).is_null());
    assert!(row(&picture, "qoder", READ).is_null());

    let found = Outcome::Found(Browser::Edge, Some("a=made-up-secret".into()));
    let said = window.after("ollamaCloud", found).await;
    assert_eq!(said, "Read from Edge.");
    assert_eq!(window.key("ollamaCloud").unwrap(), "a=made-up-secret");
    let picture = window.picture();
    assert_eq!(service(&picture, "ollamaCloud")["saved"], "Cookie saved");

    window.set("ollamaCloud", BROWSER, "firefox");
    let picture = window.picture();
    assert_eq!(row(&picture, "ollamaCloud", BROWSER)["value"], "firefox");
    assert_eq!(note(&picture, "ollamaCloud"), "Only Firefox.");
    window.set("ollamaCloud", BROWSER, "netscape");
    let picture = window.picture();
    assert_eq!(row(&picture, "ollamaCloud", BROWSER)["value"], "");
    assert!(!window.sent.contains("made-up-secret"));
}

#[tokio::test]
async fn why_nothing_came_is_said() {
    let on = ["ollamaCloud", "qoder", "perplexity", "devin", "windsurf"];
    let mut window = Window::new(&ALL, Some(Browser::Edge), &on).await;
    window.set("qoder", "site", "cn");
    for (account, said) in [
        (
            "ollamaCloud",
            "No Ollama session found. Sign in at ollama.com first.",
        ),
        (
            "perplexity",
            "No session found. Sign in at www.perplexity.ai first.",
        ),
        (
            "devin",
            "No Devin session found. Sign in at app.devin.ai first.",
        ),
        (
            "windsurf",
            "No session found. Sign in at windsurf.com first.",
        ),
    ] {
        assert_eq!(window.after(account, Outcome::Nothing).await, said);
    }
    let qoder = window.after("qoder", Outcome::Nothing).await;
    assert!(qoder.starts_with("No Qoder session found. Sign in at qoder.com"));
    let chrome = Browser::Chrome;
    let closed = window.after("ollamaCloud", Outcome::Closed(chrome)).await;
    assert!(closed.contains("Chrome doesn't let other apps") && closed.contains("Firefox"));
    let locked = window.after("ollamaCloud", Outcome::Locked(chrome)).await;
    assert!(locked.contains("Close it"));
    assert_eq!(window.key("ollamaCloud"), None);

    // Devin's is only said to be there.
    let found = Outcome::Found(Browser::Edge, None);
    assert_eq!(window.after("devin", found).await, "Read from Edge.");
    assert_eq!(window.key("devin"), None);
    // The window says itself that a change could not be saved.
    let stuck = Outcome::Found(Browser::Edge, Some("cannot be written".into()));
    assert_eq!(window.after("ollamaCloud", stuck).await, "Only Edge.");
    assert!(window.core.save_failed);
}

#[tokio::test]
async fn without_a_browser_to_ask_that_is_said_at_once() {
    let mut window = Window::new(&ALL, None, &["ollamaCloud"]).await;
    let unknown = "Pulse can't read your default browser. Choose a browser from the list.";
    let picture = window.picture();
    assert_eq!(note(&picture, "ollamaCloud"), unknown);
    let choices = row(&picture, "ollamaCloud", BROWSER);
    assert_eq!(names(&choices)[0], "Default browser");
    window.set("ollamaCloud", BROWSER, "edge");
    assert_eq!(note(&window.picture(), "ollamaCloud"), "Only Edge.");

    let mut window = Window::new(&[], None, &["ollamaCloud", "devin"]).await;
    let picture = window.picture();
    let none = "No browser cookie store was found.";
    assert_eq!(note(&picture, "ollamaCloud"), none);
    let none = "No Chromium browser was found.";
    assert_eq!(note(&picture, "devin"), none);
    // One is installed, and the panel opened.
    *lock(&window.library.installed) = Installed {
        browsers: vec![Browser::Edge],
        default: Some(Browser::Edge),
    };
    window.send(json!({"do": "looked"}));
    window
        .until(|p| note(p, "ollamaCloud") == "Only Edge.")
        .await;
}

/// ProviderCredentialModel.canKeepSessionRead.
#[tokio::test]
async fn a_read_that_was_overtaken_keeps_nothing() {
    let mut window = Window::new(&ALL, Some(Browser::Edge), &["qoder", "ollamaCloud"]).await;
    let changes = [
        json!({"do": "set", "id": "site", "account": "qoder", "value": "cn"}),
        json!({"do": "set", "id": "browser", "account": "qoder", "value": "edge"}),
        json!({"do": "key", "id": "qoder", "value": "by hand"}),
        json!({"do": "enable", "id": "qoder", "on": false}),
    ];
    for change in changes {
        window.library.set_key(&"qoder".parse().unwrap(), None);
        let end = window.read("qoder");
        let by_hand = change["do"] == "key";
        let off = change["do"] == "enable";
        window.send(change);
        let late = Outcome::Found(Browser::Edge, Some("late".into()));
        assert!(end.send(late).is_ok());
        // Another one comes back after it.
        window.after("ollamaCloud", Outcome::Nothing).await;
        tokio::time::sleep(Duration::from_millis(20)).await;
        let picture = window.picture();
        assert_eq!(window.key("qoder").as_deref(), by_hand.then_some("by hand"));
        if !off {
            assert_eq!(note(&picture, "qoder"), "Only Edge.");
        }
    }
    // Off, it is not read at all.
    window.set("qoder", READ, "");
    window.set("zai", READ, "");
    window.picture();
}

#[tokio::test]
async fn nothing_about_browsers_is_left_in_english() {
    let on = [
        "ollamaCloud",
        "xiaomiMiMo",
        "qoder",
        "stepFun",
        "perplexity",
        "devin",
        "windsurf",
    ];
    let mut window = Window::new(&ALL, Some(Browser::Edge), &on).await;
    window.core.words = Words::keys();
    let mut asked = Vec::new();
    for id in on {
        for outcome in [
            Outcome::Nothing,
            Outcome::NoBrowser,
            Outcome::Locked(Browser::Edge),
            Outcome::Closed(Browser::Edge),
            Outcome::Found(Browser::Edge, None),
        ] {
            // The placeholder is asked for, not what stands in it.
            asked.push(window.after(id, outcome).await);
        }
        let picture = window.picture();
        let service = service(&picture, id);
        assert_eq!(
            service["groups"][0]["rows"][1]["choices"][0]["name"],
            "Read"
        );
        for text in [
            &service["keyName"],
            &service["groups"][0]["rows"][0]["name"],
        ] {
            asked.push(text.as_str().unwrap().to_owned());
        }
    }
    let places = [
        "Edge",
        "qoder.com",
        "platform.stepfun.com",
        "www.perplexity.ai",
        "windsurf.com",
    ];
    for text in &mut asked {
        for place in places {
            if !text.contains("app.devin") {
                *text = text.replace(place, "%@");
            }
        }
    }
    asked.extend(
        [
            "Default browser",
            "Default browser (%@)",
            "Only %@.",
            "Saved",
        ]
        .map(str::to_owned),
    );
    for language in LANGUAGES {
        let words = Words::new(language);
        for key in &asked {
            assert!(words.has(key), "{language}: {key}");
            assert!(!words.say(key).contains("Mac"), "{language}: {key}");
        }
    }
}

#[tokio::test]
async fn a_read_is_offered_as_a_remedy_until_the_browser_proves_closed() {
    let mut window = Window::new(&ALL, Some(Browser::Edge), &["ollamaCloud"]).await;
    let account: AccountKey = "ollamaCloud".parse().unwrap();
    assert_eq!(window.core.browser_repair(&account), (true, None));
    window
        .after("ollamaCloud", Outcome::Closed(Browser::Edge))
        .await;
    let (possible, said) = window.core.browser_repair(&account);
    assert!(!possible && said.unwrap().contains("Edge doesn't let other apps"));
    // Another browser may well be read.
    window.set("ollamaCloud", BROWSER, "firefox");
    window.picture();
    assert_eq!(window.core.browser_repair(&account), (true, None));

    let other = Window::new(&ALL, None, &["ollamaCloud"]).await;
    assert!(!other.core.browser_repair(&account).0);
}
