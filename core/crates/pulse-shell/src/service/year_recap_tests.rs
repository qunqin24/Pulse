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

struct Window {
    service: Service,
    told: Receiver<Value>,
}

impl Window {
    fn with(on: bool) -> Self {
        let demo = Arc::new(Demo::new());
        demo.choose(&|settings| settings.token_spend.on = on);
        let (send, told) = channel();
        let service = Service::over(
            move || Some(demo.clone() as Arc<dyn Backend>),
            Options {
                culture: "en-US".into(),
                clock24: true,
                first_weekday: None,
                demo: true,
            },
            move |text| {
                let _ = send.send(serde_json::from_str(text).unwrap());
            },
        )
        .unwrap();
        Self { service, told }
    }

    fn act(&self, id: &str, value: &str) {
        let command = json!({"do": "yearRecap", "id": id, "value": value});
        assert!(self.service.send(serde_json::from_value(command).unwrap()));
    }

    fn until(&self, mut wanted: impl FnMut(&Value) -> bool) -> Value {
        let deadline = Clock::now() + Duration::from_secs(20);
        loop {
            let left = deadline.saturating_duration_since(Clock::now());
            let told = self.told.recv_timeout(left).expect("it never came");
            if wanted(&told) {
                return told;
            }
        }
    }

    /// The next line for its window in this state.
    fn view(&self, state: &str) -> Value {
        self.until(|told| told["year"]["state"] == state)["year"].clone()
    }

    fn banner(&self, there: bool) -> Value {
        self.until(|told| told["pages"].is_array() && told["year"]["banner"] == there)
    }
}

#[test]
fn the_window_is_given_its_year_once() {
    let window = Window::with(true);
    window.act("open", "");
    let ready = window.view("ready");
    assert_eq!(ready["language"], "en");
    assert!(ready["title"].as_str().unwrap().ends_with("Year in Review"));
    let story = &ready["story"];
    assert!(story["tokens"].as_i64().unwrap() > 0);
    assert!(story["paid"].as_f64().unwrap() > 0.);
    assert!(ready["kept"].is_null());

    // Asked for again, it comes forward and plays on.
    window.act("open", "");
    let again = window.view("playing");
    assert_eq!(again["raised"], 2);
    assert!(again["story"].is_null());

    // Closed and opened, it starts over, with the line that was kept.
    window.act("keep", "  See you next year  ");
    window.act("keep", "   ");
    window.act("close", "");
    window.act("open", "");
    let kept = window.view("ready");
    assert_eq!(kept["kept"], "See you next year");
    assert_eq!(kept["raised"], 3);
}

#[test]
fn a_line_is_kept_only_while_it_plays_and_only_so_long() {
    let window = Window::with(true);
    window.act("keep", "nobody asked");
    window.act("open", "");
    window.view("ready");
    window.act("keep", &"长".repeat(500));
    window.act("close", "");
    window.act("open", "");
    let kept = window.view("ready")["kept"].clone();
    assert_eq!(kept.as_str().unwrap().chars().count(), LONGEST_LINE);
}

#[test]
fn without_token_spend_it_asks_for_it_and_goes_on_by_itself() {
    let window = Window::with(false);
    window.act("open", "");
    let view = window.view("needsReading");
    assert_eq!(view["button"], "Turn on and continue");
    window.act("turnOn", "");
    window.view("ready");
}

#[test]
fn its_place_on_the_pages_can_be_closed_and_the_menu_keeps_it() {
    let window = Window::with(true);
    let offered = window.banner(true);
    window.act("dismiss", "");
    let after = window.banner(false);
    assert_eq!(after["year"]["title"], offered["year"]["title"]);
}

/// Both sides of the JSON name the same fields.
#[test]
fn the_window_reads_every_field() {
    const RECORDS: &str = include_str!("../../../../../windows/PulseSettings/YearRecap.cs");
    let records = RECORDS.replace("internal sealed record", "public sealed record");
    let view = serde_json::to_value(YearView::default()).unwrap();
    crate::view::tests::same_fields(&records, "YearView", &view);
}
