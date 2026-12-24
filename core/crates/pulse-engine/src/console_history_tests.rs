use super::*;
use async_trait::async_trait;
use pulse_model::Unavailability;
use pulse_platform::{Headers, Http, replay};
use std::sync::Arc;

/// Invented answers, chosen by the address.
struct Desk {
    answer: fn(&url::Url) -> (u16, String),
    asked: Mutex<Vec<String>>,
}

#[async_trait]
impl Http for Desk {
    async fn send(&self, request: Request) -> Result<Response, Unavailability> {
        self.asked.lock().unwrap().push(request.url.clone());
        let (status, body) = (self.answer)(&url::Url::parse(&request.url).unwrap());
        Ok(Response {
            status,
            headers: Headers::new(),
            body: body.into_bytes(),
        })
    }
}

/// 2026-12-24 12:00 UTC.
const NOW: i64 = 1_798_113_600;

fn env(answer: fn(&url::Url) -> (u16, String)) -> (Env, Arc<Desk>) {
    let desk = Arc::new(Desk {
        answer,
        asked: Mutex::new(Vec::new()),
    });
    let now = chrono::DateTime::from_timestamp(NOW, 0).unwrap();
    let mut env = replay::offline("/invented".into(), now);
    env.http = desk.clone();
    (env, desk)
}

fn deep_seek_answers(url: &url::Url) -> (u16, String) {
    // Midnight of the day, and a day's width.
    let day = NOW - 43_200;
    let body = if url.path().ends_with("/amount") {
        format!(
            r#"{{"bucket":86400,"series":[{{"model":"deepseek-chat","buckets":[{{"time":{day},"usage":{{"PROMPT_CACHE_HIT_TOKEN":"70","PROMPT_CACHE_MISS_TOKEN":20,"RESPONSE_TOKEN":10}}}}]}}]}}"#
        )
    } else {
        format!(
            r#"{{"data":[{{"currency":"USD","series":[]}},{{"currency":"CNY","series":[{{"buckets":[{{"time":{day},"cost":"1.5"}}]}}]}}]}}"#
        )
    };
    (
        200,
        format!(r#"{{"code":0,"data":{{"biz_code":0,"biz_data":{body}}}}}"#),
    )
}

#[tokio::test]
async fn deep_seek_takes_the_currency_that_was_charged() {
    let (env, desk) = env(deep_seek_answers);
    let Read::Answered(ledger) = deep_seek(&env, "made-up", Some("USD")).await else {
        panic!("answered");
    };
    assert_eq!(ledger.days.len(), 30);
    let today = ledger.days.last().unwrap();
    assert_eq!((today.tokens, today.tally.cache_read), (100, 70));
    assert_eq!(today.cost, 1.5);
    assert_eq!(ledger.currency.as_deref(), Some("CNY"));
    assert!(ledger.has_aggregate_timing && ledger.slots.is_empty());
    // Reused for a minute.
    let asked = desk.asked.lock().unwrap().len();
    deep_seek(&env, "made-up", Some("USD")).await;
    assert_eq!(desk.asked.lock().unwrap().len(), asked);
}

#[tokio::test]
async fn a_refused_deep_seek_token_is_signed_out() {
    let (env, _) = env(|_| (200, r#"{"code":40003,"data":null}"#.into()));
    assert!(matches!(
        deep_seek(&env, "made-up", None).await,
        Read::SignedOut
    ));
}

fn entry(id: &str, at: i64, product: &str) -> String {
    format!(
        r#"{{"id":"{id}","startedAt":{at},"product":"{product}","model":"glm","inputTokens":5,"outputTokens":1,"cacheReadTokens":4,"cost":0.25}}"#
    )
}

fn open_code_answers(url: &url::Url) -> (u16, String) {
    if url.path().ends_with("/orgs") {
        return (200, r#"[{"id":"w1","name":"Mine"}]"#.into());
    }
    let asked: HashMap<_, _> = url.query_pairs().into_owned().collect();
    let now = NOW * 1000;
    let first = asked["until"] == now.to_string();
    let body = if first {
        // A page with more behind it, spread over two seconds.
        format!(
            r#"{{"items":[{},{},{}],"nextCursor":"more"}}"#,
            entry("a", now - 1_000, "go"),
            entry("b", now - 3_000, "go"),
            entry("z", now - 2_000, "zen"),
        )
    } else {
        format!(
            r#"{{"items":[{}],"nextCursor":null}}"#,
            entry("c", asked["until"].parse::<i64>().unwrap() - 1, "go")
        )
    };
    (200, body)
}

#[tokio::test]
async fn open_code_walks_the_log_and_keeps_it() {
    let (env, desk) = env(open_code_answers);
    let read = open_code_retrying(&env, "made-up", Duration::ZERO).await;
    let Read::Answered(ledger) = read else {
        panic!("answered");
    };
    assert!(!ledger.has_partial_counts);
    assert_eq!(ledger.days.len(), 32);
    // Only Go's requests; the split ranges share their ends.
    let (tokens, cost, _) = ledger.all_time();
    assert_eq!(tokens % 10, 0);
    assert!(tokens >= 30 && cost >= 0.75);
    assert!(env.storage.load(LOG_FILE).is_some());
    let asked = desk.asked.lock().unwrap().len();
    open_code_retrying(&env, "made-up", Duration::ZERO).await;
    assert_eq!(desk.asked.lock().unwrap().len(), asked);
    forget_open_code(&env);
    assert!(env.storage.load(LOG_FILE).is_none());
}

#[tokio::test]
async fn a_page_that_is_turned_away_is_signed_out() {
    let (env, _) = env(|url| {
        if url.path().ends_with("/orgs") {
            (200, r#"[{"id":"w1"}]"#.into())
        } else {
            (401, String::new())
        }
    });
    assert!(matches!(
        open_code_retrying(&env, "made-up", Duration::ZERO).await,
        Read::SignedOut
    ));
}

#[test]
fn a_page_is_split_about_one_page_before_its_older_edge() {
    let item = |at: i64| Item {
        id: at.to_string(),
        started_at: at as f64,
        product: None,
        model: None,
        input_tokens: None,
        output_tokens: None,
        cache_read_tokens: None,
        cache_write_tokens: None,
        cost: None,
    };
    let range = Range {
        since: 0,
        until: 100_000,
    };
    let parts = split(range, &[item(90_000), item(80_000)]).unwrap();
    assert_eq!(
        parts[0],
        Range {
            since: 70_000,
            until: 80_000
        }
    );
    assert_eq!(
        parts[1],
        Range {
            since: 0,
            until: 70_000
        }
    );
    // A burst within a second cannot be split by time.
    assert!(split(range, &[item(90_000), item(89_500)]).is_none());
}
