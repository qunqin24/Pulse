use super::*;
use crate::{
    backend::Backend,
    demo::Demo,
    service::{Options, Service},
};
use serde_json::{Value, json};
use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant as Clock},
};

struct Page {
    service: Service,
    told: Receiver<Value>,
}

impl Page {
    fn over(demo: Demo) -> Self {
        let (send, told) = channel();
        let service = Service::over(
            move || Some(Arc::new(demo) as Arc<dyn Backend>),
            Options {
                culture: "en-US".into(),
                clock24: true,
                first_weekday: None,
                demo: true,
            },
            move |text| {
                let is_page = text.starts_with("{\"spend\":");
                let value: Value = serde_json::from_str(text).unwrap();
                assert_eq!(is_page, value.get("spend").is_some());
                let _ = send.send(value);
            },
        )
        .unwrap();
        Self { service, told }
    }

    fn with(on: bool) -> Self {
        let demo = Demo::new();
        demo.choose(&|settings| settings.token_spend.on = on);
        Self::over(demo)
    }

    fn send(&self, command: Value) {
        assert!(self.service.send(serde_json::from_value(command).unwrap()));
    }

    fn act(&self, id: &str, value: &str) {
        self.send(json!({"do": "spend", "id": id, "value": value}));
    }

    /// The next page that is as wanted.
    fn until(&self, mut wanted: impl FnMut(&Value) -> bool) -> Value {
        let deadline = Clock::now() + Duration::from_secs(20);
        loop {
            let left = deadline.saturating_duration_since(Clock::now());
            let told = self.told.recv_timeout(left).expect("the page never came");
            if let Some(page) = told.get("spend").filter(|page| wanted(page)) {
                return page.clone();
            }
        }
    }

    /// Whether a page is told within a moment.
    fn is_silent(&self) -> bool {
        let deadline = Clock::now() + Duration::from_millis(400);
        loop {
            let left = deadline.saturating_duration_since(Clock::now());
            match self.told.recv_timeout(left) {
                Ok(told) if told.get("spend").is_some() => return false,
                Ok(_) => {}
                Err(_) => return true,
            }
        }
    }
}

fn block<'a>(page: &'a Value, id: &str) -> Option<&'a Value> {
    page["blocks"]
        .as_array()?
        .iter()
        .find(|block| block["id"] == id)
}

fn at(page: &Value) -> &str {
    page["at"].as_str().unwrap_or_default().trim()
}

#[test]
fn the_page_is_told_only_while_it_is_open() {
    let page = Page::with(true);
    assert!(page.is_silent());
    page.act("agent", "codex");
    assert!(page.is_silent());
    page.act("open", "1");
    let first = page.until(|page| block(page, "total").is_some());
    // What was asked before the page was open is not done.
    assert_eq!(at(&first), "");
    page.act("close", "");
    page.act("span", "today");
    assert!(page.is_silent());
    page.act("open", "0");
    let again = page.until(|page| block(page, "total").is_some());
    assert_eq!(again["span"]["value"], "week");
}

#[test]
fn nothing_is_read_until_it_is_switched_on() {
    let page = Page::with(false);
    page.act("open", "1");
    assert!(page.until(|_| true).is_null());
    assert!(page.is_silent());
    let switch = |id: &str, value: &str| {
        page.send(json!({"do": "set", "id": id, "value": value}));
    };
    switch("tokenSpend", "on");
    page.until(|page| block(page, "total").is_some());
    switch("tokenSpend", "off");
    page.until(Value::is_null);
    switch("tokenSpend", "on");
    page.until(|page| block(page, "total").is_some());
    // The switch above it goes for every record on this computer.
    switch("localUsage", "off");
    page.until(Value::is_null);
}

#[test]
fn agents_and_models_open_and_close() {
    let page = Page::with(true);
    page.act("open", "1");
    page.act("span", "month");
    let all =
        page.until(|page| block(page, "models").is_some() && page["span"]["value"] == "month");
    assert!(all["back"].is_null());
    page.act("agent", "claudeCode");
    let agent = page.until(|page| at(page) == "claudeCode" && block(page, "models").is_some());
    let model = block(&agent, "models").unwrap()["rows"][0]["press"]["value"].clone();
    page.act("model", model.as_str().unwrap());
    let model = page.until(|page| block(page, "trends").is_some());
    assert_eq!(model["depth"], 2);
    page.act("back", "");
    page.until(|page| at(page) == "claudeCode" && block(page, "models").is_some());
    page.act("back", "");
    page.until(|page| at(page).is_empty() && block(page, "agents").is_some());
}

#[test]
fn rows_are_sorted_and_turned() {
    let page = Page::with(true);
    page.act("open", "1");
    page.act("span", "quarter");
    page.until(|page| block(page, "days").is_some_and(|days| days["pager"].is_object()));
    page.act("dayPage", "1");
    page.until(|page| block(page, "days").is_some_and(|days| days["pager"]["page"] == 1));
    let sorted = |page: &Value, column: usize| {
        let days = block(page, "days")?;
        assert_eq!(days["pager"]["page"], 0);
        days["table"]["columns"][column]["sorted"]
            .as_str()
            .map(str::to_owned)
    };
    page.act("sort", "date");
    page.until(|page| sorted(page, 0).as_deref() == Some("up"));
    page.act("sort", "fresh");
    page.until(|page| sorted(page, 1).as_deref() == Some("down"));
    page.act("daySize", "50");
    page.act("daySize", "7");
    page.act("sessionPage", "2");
    let told = page.until(|page| {
        block(page, "sessions").is_some_and(|sessions| sessions["pager"]["page"] == 2)
    });
    assert_eq!(block(&told, "days").unwrap()["pager"]["size"], "50");
}

#[test]
fn a_price_of_the_users_counts_until_it_is_forgotten() {
    let page = Page::with(true);
    page.act("open", "1");
    page.act("span", "month");
    let name = |page: &Value| {
        let rows = block(page, "models")?["rows"].as_array()?.clone();
        let row = rows.into_iter().find(|row| row["icon"] == "line-cpu")?;
        Some(row["press"]["value"].as_str()?.to_owned())
    };
    let first = page.until(|page| name(page).is_some());
    page.act("model", &name(&first).unwrap());
    let amount = |page: &Value| block(page, "total").map(|b| b["total"]["amount"]["quiet"].clone());
    page.until(|page| block(page, "price").is_some() && amount(page) == Some(true.into()));

    page.act("typePrice", "");
    page.until(|page| block(page, "price").is_some_and(|b| b["form"].is_object()));
    page.act("savePrice", "3\nx\n\n");
    let refused = page.until(|page| {
        block(page, "price")
            .is_some_and(|b| b["form"]["note"].as_str().unwrap().starts_with("Enter"))
    });
    // What was typed stays.
    assert_eq!(
        block(&refused, "price").unwrap()["form"]["fields"][1]["value"],
        "x"
    );
    page.act("savePrice", "3\n15\n\n");
    page.until(|page| amount(page) == Some(false.into()));

    page.act("back", "");
    page.until(|page| block(page, "prices").is_some());
    page.act("restoreAllPrices", "");
    page.until(|page| page["depth"] == 0 && block(page, "prices").is_none());
}

#[test]
fn a_chosen_range_keeps_its_ends_in_order() {
    let today: NaiveDate = "2026-12-24".parse().unwrap();
    let mut saved = TokenSpend::default();
    let ends = |saved: &TokenSpend| {
        let (first, last) = spend::chosen_days(saved, today);
        format!("{first} {last}")
    };
    assert!(put(&mut saved, "firstDay", "2026-12-20", today));
    assert_eq!(ends(&saved), "2026-12-20 2026-12-24");
    assert!(put(&mut saved, "lastDay", "2026-12-10", today));
    assert_eq!(ends(&saved), "2026-12-10 2026-12-10");
    assert!(put(&mut saved, "firstDay", "2027-02-01", today));
    assert_eq!(ends(&saved), "2026-12-24 2026-12-24");
    for (id, value) in [
        ("firstDay", "yesterday"),
        ("span", "decade"),
        ("activity", "hourly"),
        ("on", "on"),
    ] {
        assert!(!put(&mut saved, id, value, today), "{id}");
    }
}
