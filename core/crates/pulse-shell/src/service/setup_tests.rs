use super::*;
use crate::service::{Core, Options};
use crate::{
    backend::{Backend, Read},
    demo::Demo,
    updates::{Release, Unanswered},
    view::tests::same_fields,
    words::{LANGUAGES, Words},
};
use pulse_engine::{
    outage_memory::Component,
    prompt_cache::PromptCache,
    service_status::Feed,
    usage_ledger::UsageLedger,
    usage_store::{BoxCredit, BoxFetch},
};
use pulse_native::settings::{Account, Settings};
use pulse_platform::{Clock, Storage};
use pulse_providers::Site;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use tokio::sync::Notify;

/// The samples as a PC of somebody's own: no notice, and what is asked of it
/// is counted.
struct Fresh {
    demo: Arc<Demo>,
    reads: Mutex<Vec<String>>,
    saves: AtomicUsize,
}

impl Backend for Fresh {
    fn extensions(&self) -> Arc<crate::extensions::Found> {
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
        self.saves.fetch_add(1, Ordering::SeqCst);
        self.demo.change(account, change)
    }
    fn choose(&self, change: &dyn Fn(&mut Settings)) -> bool {
        self.saves.fetch_add(1, Ordering::SeqCst);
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
    fn is_detected(&self, provider: ProviderId) -> bool {
        self.demo.is_detected(provider)
    }
    fn storage(&self) -> Arc<dyn Storage> {
        self.demo.storage()
    }
    fn clock(&self) -> Arc<dyn Clock> {
        self.demo.clock()
    }
    fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch {
        self.reads.lock().unwrap().push(account.id());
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

/// A PC with these switched on and, where it has one, this list of services
/// its version had.
fn pc(on: &[&str], known: Option<&[&str]>) -> Arc<Fresh> {
    let demo = Arc::new(Demo::new());
    demo.choose(&|settings| {
        settings.accounts.clear();
        settings.offered_providers =
            known.map(|known| known.iter().map(|id| (*id).into()).collect());
    });
    for id in on {
        demo.change(&id.parse().unwrap(), &|entry| entry.enabled = true);
    }
    Arc::new(Fresh {
        demo,
        reads: Mutex::default(),
        saves: AtomicUsize::new(0),
    })
}

fn launch(backend: &Arc<Fresh>) -> Core {
    let options = Options {
        culture: "en-US".into(),
        clock24: true,
        demo: false,
        first_weekday: Some(0),
    };
    Core::new(backend.clone(), &options, Arc::new(Notify::new()))
}

fn command(core: &mut Core, id: &str, value: &str) {
    let command = json!({"do": "setup", "id": id, "value": value});
    core.obey(serde_json::from_value(command).unwrap());
}

/// What the window is told after "open".
fn opened(core: &mut Core) -> Option<Value> {
    command(core, "open", "");
    let text = core.turn_setup()?;
    assert!(text.starts_with("{\"setup\":"), "{text}");
    Some(serde_json::from_str::<Value>(&text).unwrap()["setup"].take())
}

fn rows(view: &Value) -> Vec<Value> {
    let groups = view["groups"].as_array().unwrap().iter();
    groups
        .flat_map(|group| group["rows"].as_array().unwrap().clone())
        .collect()
}

async fn turn(core: &mut Core) {
    for _ in 0..5 {
        core.store.drive();
        core.judge();
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn a_first_start_asks_and_reads_nothing_until_it_is_finished() {
    let backend = pc(&[], None);
    let mut core = launch(&backend);
    assert_eq!(core.open.as_deref(), Some("setup"));
    core.store.refresh(false);
    let view = opened(&mut core).unwrap();
    assert_eq!(view["initial"], true);
    assert_eq!(view["title"], "Choose services to monitor");
    assert_eq!(rows(&view).len(), registry::ALL.len());
    turn(&mut core).await;
    assert!(backend.reads.lock().unwrap().is_empty());

    // Nothing checked is no choice.
    let before = backend.saves.load(Ordering::SeqCst);
    command(&mut core, "finish", "");
    assert_eq!(backend.saves.load(Ordering::SeqCst), before);
    assert!(core.setup.open.is_some());

    command(&mut core, "finish", "zed,codex");
    assert_eq!(backend.saves.load(Ordering::SeqCst), before + 1);
    let on: Vec<String> = backend
        .settings()
        .enabled_accounts()
        .iter()
        .map(AccountKey::id)
        .collect();
    assert_eq!(on, ["codex", "zed"]);
    turn(&mut core).await;
    let read = backend.reads.lock().unwrap().clone();
    assert!(
        read.iter().all(|id| on.contains(id)) && !read.is_empty(),
        "{read:?}"
    );
    // Said once: a second press saves nothing, and the window keeps its step.
    command(&mut core, "finish", "claudeCode");
    assert_eq!(backend.saves.load(Ordering::SeqCst), before + 1);
    assert_eq!(core.turn_setup(), None);
    assert_eq!(launch(&backend).open, None);
}

#[tokio::test]
async fn not_now_is_asked_again_and_a_choice_made_in_settings_closes_it() {
    let backend = pc(&[], None);
    let mut core = launch(&backend);
    opened(&mut core).unwrap();
    command(&mut core, "close", "");
    assert_eq!(launch(&backend).open.as_deref(), Some("setup"));

    let mut core = launch(&backend);
    opened(&mut core).unwrap();
    backend.change(&"codex".parse().unwrap(), &|entry| entry.enabled = true);
    assert_eq!(core.turn_setup().as_deref(), Some("{\"setup\":null}"));
}

#[tokio::test]
async fn somebody_already_set_up_is_not_asked() {
    // A settings file from before the list was kept.
    let backend = pc(&["codex"], None);
    let mut core = launch(&backend);
    assert_eq!(core.open, None);
    assert_eq!(opened(&mut core), None);
    let known = backend.settings().offered_providers.unwrap();
    assert_eq!(known.len(), registry::ALL.len());
}

#[tokio::test]
async fn a_service_the_version_brought_is_offered_once() {
    // Claude Code is found on this PC and was not in the older version's list.
    let backend = pc(&["codex"], Some(&["codex", "zed"]));
    let mut core = launch(&backend);
    assert_eq!(core.open.as_deref(), Some("setup"));
    let view = opened(&mut core).unwrap();
    assert_eq!(view["initial"], false);
    assert_eq!(view["title"], "New services detected");
    assert!(view["place"].is_null());
    let ids: Vec<Value> = rows(&view).iter().map(|row| row["id"].clone()).collect();
    assert_eq!(ids, ["claudeCode"]);
    // Closed or not, the next launch does not ask.
    assert_eq!(launch(&backend).open, None);

    command(&mut core, "finish", "claudeCode");
    assert_eq!(backend.settings().enabled_accounts().len(), 2);
}

#[tokio::test]
async fn what_is_found_is_listed_first_and_said_to_be() {
    let backend = pc(&[], None);
    let mut core = launch(&backend);
    let view = opened(&mut core).unwrap();
    let first = &view["groups"][0]["rows"][0];
    assert_eq!(first["id"], "claudeCode");
    assert_eq!(first["detected"], "Detected on this PC");
    assert_eq!(first["ready"], true);
    let records = include_str!("../../../../../windows/PulseSettings/Setup.cs");
    same_fields(records, "SetupView", &view);
    same_fields(records, "SetupGroup", &view["groups"][0]);
    same_fields(records, "SetupRow", first);
    same_fields(records, "SetupPlace", &view["place"]);
    assert_eq!(view["place"]["edge"], "right");
    assert_eq!(view["place"]["docked"], true);
}

#[tokio::test]
async fn every_text_of_the_window_is_in_every_language() {
    for language in LANGUAGES {
        let words = Words::new(language);
        for provider in registry::ALL {
            let key = access(provider.meta());
            assert!(words.has(key), "{language}: {key}");
        }
    }
    let backend = pc(&[], None);
    let mut core = launch(&backend);
    core.words = Words::keys();
    let view = opened(&mut core).unwrap();
    let place = &view["place"];
    let said = [
        view["title"].clone(),
        view["explanation"].clone(),
        view["ready"].clone(),
        view["notNow"].clone(),
        view["done"].clone(),
        place["title"].clone(),
        place["text"].clone(),
        place["settings"].clone(),
        json!("New services detected"),
        json!("Subscriptions"),
        json!("API and pay-as-you-go"),
        json!("Detected on this PC"),
        json!("Detected on this PC; needs a key or sign-in in Settings"),
        json!(
            "This version supports more services found on this PC. Choose any to add; your current choices stay."
        ),
        json!(
            "It folds into a black strip when not in use. Point at the strip to unfold it, point at a ring to see its limits, and drag the panel to move it."
        ),
    ];
    for language in LANGUAGES {
        let words = Words::new(language);
        for key in &said {
            let key = key.as_str().unwrap();
            assert!(words.has(key), "{language}: {key}");
        }
    }
}
