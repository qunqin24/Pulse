//! Pacing and the value estimate, through the service, with made-up files.
use crate::{
    backend::{Backend, Read},
    demo::{self, Demo},
    service::{Options, Service},
    updates::{Release, Unanswered},
};
use chrono::TimeDelta;
use pulse_engine::{
    elsewhere_watch,
    outage_memory::Component,
    prompt_cache::PromptCache,
    service_status::Feed,
    usage_ledger::UsageLedger,
    usage_store::{BoxCredit, BoxFetch},
};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, UsageRoute, UsageScope,
    UsageWindow,
};
use pulse_native::settings::{Account, Settings};
use pulse_platform::{
    Clock, Files, Paths, Storage,
    replay::{FixedClock, MemoryFiles, WindowsPaths},
};
use pulse_providers::Site;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{Receiver, channel},
    },
    time::Duration,
};

/// The made-up files, counting how often they are looked at.
#[derive(Default)]
struct Counted {
    files: MemoryFiles,
    looks: AtomicUsize,
}

impl Files for Counted {
    fn read(&self, path: &Path) -> Option<Vec<u8>> {
        self.files.read(path)
    }
    fn list(&self, path: &Path) -> Vec<PathBuf> {
        self.looks.fetch_add(1, Ordering::SeqCst);
        self.files.list(path)
    }
    fn exists(&self, path: &Path) -> bool {
        self.files.exists(path)
    }
    fn modified(&self, path: &Path) -> Option<Instant> {
        self.files.modified(path)
    }
}

/// Claude Code alone, at a time the test moves, answering what it was told to.
struct Made {
    demo: Arc<Demo>,
    clock: Arc<FixedClock>,
    files: Arc<Counted>,
    start: Instant,
    reads: AtomicUsize,
    /// The share used rises between the first answer and the next.
    rises: bool,
    /// The next answers are of the desktop app's account.
    another: AtomicBool,
}

impl Made {
    fn new(session: Option<TimeDelta>, rises: bool) -> Arc<Self> {
        let start = chrono::Utc::now();
        let demo = Arc::new(Demo::new());
        for id in ["codex", "kimiCode", "deepSeek", "zai"] {
            if let Ok(account) = id.parse::<AccountKey>() {
                demo.change(&account, &|entry| entry.enabled = false);
            }
        }
        let mut files = Counted::default();
        if let Some(after) = session {
            let path = PathBuf::from("/home/.claude/projects/p/s.jsonl");
            let at = start + after;
            let line = json!({"type": "user", "timestamp": at, "message": {"content": "x"}});
            let held = (line.to_string().into_bytes(), at);
            files.files.0.insert(path, held);
        }
        Arc::new(Self {
            demo,
            clock: Arc::new(FixedClock::frozen(start)),
            files: Arc::new(files),
            start,
            reads: AtomicUsize::new(0),
            rises,
            another: AtomicBool::new(false),
        })
    }
}

impl Backend for Made {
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
    fn agent_files(&self) -> Option<(Arc<dyn Files>, Arc<dyn Paths>)> {
        Some((
            self.files.clone(),
            Arc::new(WindowsPaths::new("/home", "/data")),
        ))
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
    fn latest_release(
        self: Arc<Self>,
        _: &'static str,
    ) -> Read<Result<Option<Release>, Unanswered>> {
        Box::pin(async { Ok(None) })
    }
    fn storage(&self) -> Arc<dyn Storage> {
        self.demo.storage()
    }
    fn clock(&self) -> Arc<dyn Clock> {
        self.clock.clone()
    }
    fn read(self: Arc<Self>, account: AccountKey) -> BoxFetch {
        let later = self.reads.fetch_add(1, Ordering::SeqCst) > 0 && self.rises;
        let (used, at) = if later { (0.3, 300) } else { (0.1, 0) };
        let mut usage = ProviderUsage::new(
            account,
            State::Live,
            Some(self.start + TimeDelta::seconds(at - 600)),
        );
        usage.windows = vec![UsageWindow::new(
            "claudeCode.session.all",
            Kind::FiveHour,
            used,
            5 * 3600,
            Some(self.start + TimeDelta::hours(3)),
        )];
        if self.another.load(Ordering::SeqCst) {
            usage.source_scope = Some(UsageScope {
                route: UsageRoute::DesktopSession,
                organization: None,
                identity: Some("made-up".into()),
            });
        }
        Box::pin(async move { usage })
    }
    fn reset_credits(self: Arc<Self>) -> BoxCredit {
        self.demo.clone().reset_credits()
    }
    fn service(self: Arc<Self>, feed: Feed) -> Read<Option<Vec<Component>>> {
        self.demo.clone().service(feed)
    }
    /// The samples, with nothing spent in the half hour before the readings.
    fn ledger(self: Arc<Self>, provider: ProviderId) -> Read<Option<UsageLedger>> {
        let start = self.start;
        Box::pin(async move {
            let mut ledger = demo::ledger(provider, start);
            ledger
                .slots
                .retain(|slot| slot.start < start - TimeDelta::minutes(40));
            Some(ledger)
        })
    }
    fn prompt_cache(self: Arc<Self>, provider: ProviderId) -> Read<PromptCache> {
        self.demo.clone().prompt_cache(provider)
    }
}

fn open(backend: Arc<Made>) -> (Service, Receiver<Value>) {
    let (send, pictures) = channel();
    let options = Options {
        culture: "en-US".into(),
        clock24: true,
        first_weekday: None,
        demo: true,
    };
    let service = Service::over(
        move || Some(backend as Arc<dyn Backend>),
        options,
        move |text| {
            if let Ok(picture) = serde_json::from_str(text) {
                let _ = send.send(picture);
            }
        },
    )
    .unwrap();
    (service, pictures)
}

fn send(service: &Service, command: Value) {
    assert!(service.send(serde_json::from_value(command).unwrap()));
}

/// Asks with `command` until the picture says what is wanted.
fn until(
    service: &Service,
    pictures: &Receiver<Value>,
    command: &Value,
    wanted: impl Fn(&Value) -> bool,
) -> Value {
    let mut last = Value::Null;
    for _ in 0..400 {
        while let Ok(picture) = pictures.try_recv() {
            last = picture;
        }
        if wanted(&last) {
            return last;
        }
        send(service, command.clone());
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the picture never came: {last}");
}

fn row<'a>(picture: &'a Value, id: &str) -> Option<&'a Value> {
    picture["pages"]
        .as_array()?
        .iter()
        .flat_map(|page| page["sections"].as_array().into_iter().flatten())
        .flat_map(|section| section["rows"].as_array().into_iter().flatten())
        .find(|row| row["id"] == id)
}

fn pace(picture: &Value) -> &str {
    row(picture, "interval")
        .and_then(|row| row["note"].as_str())
        .unwrap_or_default()
}

fn refresh() -> Value {
    json!({"do": "refresh"})
}

/// An hour after the only change, with no file or with one just written.
fn after_an_hour(session: Option<TimeDelta>, expected: &str) {
    let made = Made::new(session, false);
    let (service, pictures) = open(made.clone());
    // With the first reading in: one that came after the hour would be a change then.
    until(&service, &pictures, &refresh(), |p| {
        p["accounts"][0]["figure"] == "10%" && pace(p).ends_with("Now: 2 minutes.")
    });
    assert!(made.clock.advance(TimeDelta::hours(1)));
    until(&service, &pictures, &refresh(), |p| {
        pace(p).ends_with(expected)
    });
}

#[test]
fn a_tool_at_work_brings_the_refresh_forward() {
    let just_now = TimeDelta::minutes(59);
    after_an_hour(Some(just_now), "Now: 2 minutes.");
}

#[test]
fn no_activity_keeps_the_schedule_as_it_was() {
    after_an_hour(None, "Now: 15 minutes.");
}

#[test]
fn a_chosen_interval_is_kept_and_nothing_is_looked_at() {
    let made = Made::new(Some(TimeDelta::zero()), false);
    made.demo.choose(&|settings| {
        assert!(crate::options::put(settings, "interval", "300"));
        // Neither the pace nor a mark on a ring asks for it.
        assert!(crate::options::put(settings, "ringMotion", "off"));
    });
    let (service, pictures) = open(made.clone());
    until(&service, &pictures, &refresh(), |p| {
        row(p, "interval").is_some_and(|row| row["value"] == "300")
    });
    assert_eq!(made.files.looks.load(Ordering::SeqCst), 0);
}

/// False also while there is no picture yet to say so.
fn works(picture: &Value, wanted: bool) -> bool {
    picture["accounts"][0]["working"] == wanted
}

#[test]
fn a_ring_shows_its_tool_at_work_until_the_turn_must_be_over() {
    let made = Made::new(Some(TimeDelta::zero()), false);
    made.demo
        .choose(&|settings| assert!(crate::options::put(settings, "interval", "300")));
    let (service, pictures) = open(made.clone());
    let set = |value: &str| json!({"do": "set", "id": "ringMotion", "value": value});
    until(&service, &pictures, &json!({"do": "looked"}), |p| {
        works(p, true)
    });
    // Off, nothing is looked at, so nothing is known.
    until(&service, &pictures, &set("off"), |p| works(p, false));
    until(&service, &pictures, &set("on"), |p| works(p, true));
    // Nothing more was written, and no answer takes that long.
    assert!(made.clock.advance(TimeDelta::seconds(95)));
    until(&service, &pictures, &json!({"do": "looked"}), |p| {
        works(p, false)
    });
}

#[test]
fn a_limit_spent_on_another_computer_loses_its_estimate() {
    let made = Made::new(None, true);
    let (service, pictures) = open(made.clone());
    let card = json!({"do": "card", "id": "claudeCode"});
    let value = |p: &Value| p["accounts"][0]["limits"][0]["value"].clone();
    // One answer so far, and the records say what the limit is worth.
    until(&service, &pictures, &card, |p| value(p).is_string());
    until(&service, &pictures, &refresh(), |p| {
        p["accounts"][0]["history"]["days"].is_array() && value(p).is_null()
    });
    assert!(made.storage().load(elsewhere_watch::FILE).is_some());
}

#[test]
fn another_person_s_limit_is_not_valued_by_the_records_here() {
    let made = Made::new(None, false);
    let (service, pictures) = open(made.clone());
    let card = json!({"do": "card", "id": "claudeCode"});
    let value = |p: &Value| p["accounts"][0]["limits"][0]["value"].clone();
    until(&service, &pictures, &card, |p| value(p).is_string());
    made.another.store(true, Ordering::SeqCst);
    until(&service, &pictures, &refresh(), |p| {
        p["accounts"][0]["limits"][0].is_object() && value(p).is_null()
    });
    made.another.store(false, Ordering::SeqCst);
    until(&service, &pictures, &refresh(), |p| value(p).is_string());
}
