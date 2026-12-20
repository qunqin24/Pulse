use pulse_model::{Instant, Unavailability};
use pulse_platform::{replay::*, *};
use std::{path::Path, time::Duration};

#[test]
fn request_rules() {
    let mut a = Request::get("https://example.invalid/q?a=1&b=2&a=3");
    let mut b = Request::get("https://example.invalid/q?b=2&a=3&a=1");
    b.headers.insert("User-Agent".into(), "ignored".into());
    assert!(compare(&a, &b).is_ok());
    a.headers.insert("Accept".into(), "application/json".into());
    assert_eq!(compare(&a, &b), Err(Difference::Header));
    b.headers.insert("accept".into(), "application/json".into());
    for (mime, x, y, same) in [
        (
            "application/json; charset=utf-8",
            r#"{"a":1,"b":2}"#,
            r#"{"b":2,"a":1}"#,
            true,
        ),
        ("application/json", "[1,2]", "[2,1]", false),
        (
            "application/x-www-form-urlencoded",
            "a=b+c&d=e",
            "d=e&a=b%20c",
            true,
        ),
        ("text/plain", "a=b&d=e", "d=e&a=b", false),
    ] {
        a.headers.insert("Content-Type".into(), mime.into());
        b.headers.insert("content-type".into(), mime.into());
        a.body = Some(x.as_bytes().to_vec());
        b.body = Some(y.as_bytes().to_vec());
        assert_eq!(compare(&a, &b).is_ok(), same);
    }
    b.url = "https://example.invalid/q?b=2&a=1".into();
    assert_eq!(compare(&a, &b), Err(Difference::Url));
}
#[tokio::test]
async fn mismatch_cannot_be_swallowed() {
    let req = Request::get("https://example.invalid/");
    let tape = ReplayHttp::new(vec![(req.clone(), Err(Unavailability::ServerError))]);
    assert_eq!(tape.finish().err(), Some((1, Difference::MissingRequest)));
    let mut bad = req.clone();
    bad.method = "POST".into();
    assert!(tape.send(bad).await.is_err());
    assert!(tape.send(req).await.is_err());
    assert_eq!(tape.finish().err(), Some((1, Difference::Method)));
}
#[tokio::test]
async fn isolated_platform() {
    let clock = FixedClock::new(Instant::UNIX_EPOCH);
    clock.sleep(Duration::from_secs(1)).await;
    assert_eq!(clock.now().timestamp(), 1);
    assert_eq!(
        clock.local_day(clock.now()),
        Instant::UNIX_EPOCH.date_naive()
    );
    assert_ne!(
        clock.local_day(clock.now()),
        clock.local_day(clock.now() + Duration::from_secs(86_400))
    );
    let mut files = MemoryFiles::default();
    files.0.insert("/home/a/b".into(), (vec![], clock.now()));
    assert!(files.exists(Path::new("/home/a")));
    assert_eq!(files.list(Path::new("/home")).len(), 1);
    assert!(files.read(Path::new("/other")).is_none());
    let cmd = Command {
        command: "example".into(),
        arguments: vec![],
        stdin: None,
    };
    let p = ReplayProcesses::new(vec![Invocation {
        command: cmd.clone(),
        result: Err(ProcessError::Failed),
        duration: Duration::from_secs(2),
    }]);
    assert_eq!(
        p.run(cmd, Duration::from_secs(1)).await.err(),
        Some(ProcessError::TimedOut)
    );
    assert!(p.finish().is_ok());
    let store = MemoryStore::default();
    store.set("slot", Some(vec![]));
    store.set("slot", None);
    assert!(store.get("slot").is_none());
    let memo = MemoryMemo::default();
    memo.set("region", Some("cn".into()));
    assert!(MemoryMemo::default().snapshot().is_empty());
    let events = Notifications::default();
    events.notify("spent");
    assert_eq!(events.events(), ["spent"]);
}
