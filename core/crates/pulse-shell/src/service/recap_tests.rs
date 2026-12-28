use super::*;
use crate::{
    backend::Backend,
    demo::Demo,
    service::{Options, Service},
};
use chrono::Datelike;
use serde_json::{Value, json};
use std::{
    sync::mpsc::{Receiver, channel},
    time::{Duration, Instant as Clock},
};

struct Window {
    service: Service,
    told: Receiver<Value>,
}

impl Window {
    fn with(on: bool) -> Self {
        let demo = Demo::new();
        demo.choose(&|settings| settings.token_spend.on = on);
        let (send, told) = channel();
        let service = Service::over(
            move || Some(Arc::new(demo) as Arc<dyn Backend>),
            Options {
                culture: "en-US".into(),
                clock24: true,
                first_weekday: Some(0),
                demo: true,
            },
            move |text| {
                let is_recap = text.starts_with("{\"recap\":");
                let value: Value = serde_json::from_str(text).unwrap();
                assert_eq!(is_recap, value.get("recap").is_some());
                let _ = send.send(value);
            },
        )
        .unwrap();
        Self { service, told }
    }

    fn act(&self, id: &str, value: &str) {
        let command = json!({"do": "recap", "id": id, "value": value});
        assert!(self.service.send(serde_json::from_value(command).unwrap()));
    }

    fn until(&self, mut wanted: impl FnMut(&Value) -> bool) -> Value {
        let deadline = Clock::now() + Duration::from_secs(20);
        loop {
            let left = deadline.saturating_duration_since(Clock::now());
            let told = self.told.recv_timeout(left).expect("the recap never came");
            if let Some(view) = told.get("recap").filter(|view| wanted(view)) {
                return view.clone();
            }
        }
    }

    fn is_silent(&self) -> bool {
        let deadline = Clock::now() + Duration::from_millis(400);
        loop {
            let left = deadline.saturating_duration_since(Clock::now());
            match self.told.recv_timeout(left) {
                Ok(told) if told.get("recap").is_some() => return false,
                Ok(_) => {}
                Err(_) => return true,
            }
        }
    }
}

fn ids(view: &Value) -> Vec<String> {
    view["cards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|card| card["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn nothing_is_told_until_the_window_is_opened() {
    let window = Window::with(true);
    window.act("period", "2026");
    assert!(window.is_silent());
}

#[test]
fn the_window_is_told_a_month_and_a_year_of_the_sample() {
    let window = Window::with(true);
    window.act("open", "");
    let month = window.until(|view| view["state"] == "ready");
    assert_eq!(month["kind"], "month");
    assert_eq!(month["price"], "200");
    assert!(ids(&month).contains(&"payback".to_owned()));

    window.act("kind", "year");
    let year = window.until(|view| view["kind"] == "year" && view["state"] == "ready");
    assert!(ids(&year).contains(&"yearCalendar".to_owned()));

    window.act("price", "nonsense");
    window.act("price", "");
    let free = window.until(|view| view["price"] == "");
    assert!(!ids(&free).contains(&"payback".to_owned()));

    window.act("close", "");
    window.act("kind", "month");
    assert!(window.is_silent());
}

/// The pictures of the design take the sample's day and week, so there must
/// be work in them.
#[test]
fn the_window_is_told_a_day_and_a_week_of_the_sample() {
    let window = Window::with(true);
    window.act("open", "");
    window.until(|view| view["state"] == "ready");

    window.act("kind", "week");
    let week = window.until(|view| view["kind"] == "week" && view["state"] == "ready");
    assert_eq!(week["title"], "Weekly Recap");
    assert!(!ids(&week).contains(&"calendar".to_owned()));
    // The culture's week starts on Sunday here.
    let start = week["period"]
        .as_str()
        .unwrap()
        .strip_prefix("week-")
        .unwrap();
    let start: chrono::NaiveDate = start.parse().unwrap();
    assert_eq!(start.weekday(), chrono::Weekday::Sun);

    window.act("kind", "day");
    let day = window.until(|view| view["kind"] == "day" && view["state"] == "ready");
    assert_eq!(day["title"], "Daily Recap");
    assert!(ids(&day).contains(&"poster".to_owned()));
}

#[test]
fn a_named_period_is_opened_and_an_empty_one_says_so() {
    let window = Window::with(true);
    let today = chrono::Utc::now().date_naive();
    window.act("open", &(today.year() - 3).to_string());
    let view = window.until(|view| view["state"] == "empty");
    assert!(
        view["heading"]
            .as_str()
            .unwrap()
            .starts_with("No records for ")
    );
    assert!(view["cards"].as_array().unwrap().is_empty());
}

#[test]
fn without_token_spend_it_asks_for_it() {
    let window = Window::with(false);
    window.act("open", "");
    let view = window.until(|_| true);
    assert_eq!(view["state"], "needsReading");
    assert_eq!(view["button"], "Turn on and continue");
    window.act("turnOn", "");
    window.until(|view| view["state"] == "ready");
}

/// The notification of a finished month, in the first days of the next.
#[test]
fn the_notification_of_a_recap_names_its_month() {
    use crate::{notices, words::Words};
    let notice = notices::recap(&Words::new("en"), "September", "2026-09".into());
    assert_eq!(notice.title, "Monthly Recap");
    assert_eq!(notice.text, "Your September recap is ready");
    assert_eq!(notice.recap, "2026-09");
}
