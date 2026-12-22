use pulse_model::{AccountKey, Instant, ProviderId, Unavailability};
use pulse_platform::{replay::*, *};
use std::{path::Path, time::Duration};

#[test]
fn local_calendar_and_file_ranges() {
    let clock = FixedClock::in_zone(Instant::UNIX_EPOCH, chrono_tz::America::New_York);
    let day = chrono::NaiveDate::from_ymd_opt(2026, 3, 8).unwrap();
    let start = clock.start_of_day(day).unwrap();
    let end = clock.start_of_day(day.succ_opt().unwrap()).unwrap();
    assert_eq!((end - start).num_hours(), 23);
    assert!(
        clock
            .local_instant(day.and_hms_opt(2, 30, 0).unwrap())
            .is_none()
    );
    assert_eq!(clock.local_day(start), day);
    let mut files = MemoryFiles::default();
    let path = Path::new("sample");
    files
        .0
        .insert(path.into(), (vec![1, 2, 3], Instant::UNIX_EPOCH));
    assert_eq!(files.length(path), Some(3));
    assert_eq!(files.read_range(path, 1, usize::MAX), Some(vec![2, 3]));
    assert_eq!(files.read_range(path, 3, 2), Some(vec![]));
    assert!(files.read_range(path, u64::MAX, 1).is_none());
}

#[test]
fn runtime_is_scoped_to_an_environment() {
    use std::sync::Arc;
    #[derive(Default)]
    struct Session;
    let env = offline("/home/sample".into(), Instant::UNIX_EPOCH);
    let session = env.runtime.shared::<Session>();
    assert!(Arc::ptr_eq(
        &session,
        &env.clone().runtime.shared::<Session>()
    ));
    let other = offline("/home/sample".into(), Instant::UNIX_EPOCH);
    assert!(!Arc::ptr_eq(&session, &other.runtime.shared::<Session>()));
    let day = env.clock.local_day(Instant::UNIX_EPOCH);
    assert_eq!(env.clock.start_of_day(day), Some(Instant::UNIX_EPOCH));
    assert!(!env.processes.may_prompt());
}

#[test]
fn renew_only_the_same_active_login() {
    let store = MemoryStore::default();
    let account = AccountKey::primary(ProviderId::JetBrainsAI);
    let login = AccountCredentials {
        access_token: "test-access".into(),
        refresh_token: "test-refresh".into(),
        id_token: None,
        expires_at: Instant::UNIX_EPOCH,
        account_id: Some("first".into()),
        account_name: None,
        sign_in: "session-1".into(),
    };
    let next = AccountCredentials {
        expires_at: login.expires_at + Duration::from_secs(3600),
        ..login.clone()
    };
    assert!(!store.renew(&account, next.clone()));
    store.set_login(&account, StoredLogin::Unreadable);
    assert!(!store.renew(&account, next.clone()));
    assert!(matches!(store.login(&account), StoredLogin::Unreadable));
    store.set_login(&account, StoredLogin::Login(login.clone()));
    assert!(!store.renew(
        &account,
        AccountCredentials {
            sign_in: "session-2".into(),
            ..next.clone()
        }
    ));
    assert!(!store.renew(
        &account,
        AccountCredentials {
            account_id: Some("second".into()),
            ..next.clone()
        }
    ));
    let other = AccountKey {
        slot: "other".into(),
        ..account.clone()
    };
    assert!(!store.renew(&other, next.clone()));
    assert!(store.renew(&account, next.clone()));
    assert!(!store.renew(&account, next.clone()));
    assert!(!store.renew(&account, login));
    assert!(
        matches!(store.login(&account), StoredLogin::Login(current) if current.expires_at == next.expires_at)
    );
    store.set_login(&account, StoredLogin::Absent);
    assert!(!store.renew(&account, next));
}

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
async fn interactive_replay() -> Result<(), ProcessError> {
    let cmd = Command {
        command: "sample".into(),
        arguments: vec![],
        stdin: None,
    };
    let tape = || {
        ReplayProcesses::new(vec![Invocation {
            command: Command {
                stdin: Some(b"open\nread\n".to_vec()),
                ..cmd.clone()
            },
            result: Ok(Output {
                stdout: b"ready\nanswer\npartial".to_vec(),
                stderr: vec![],
                exit_code: 0,
            }),
            duration: Duration::ZERO,
        }])
    };
    let timeout = Duration::from_secs(1);
    let p = tape();
    let mut session = p.start(cmd.clone()).await?;
    session.write(b"open\n").await?;
    assert_eq!(
        session.read_line(timeout).await?.as_deref(),
        Some(b"ready".as_slice())
    );
    assert!(p.finish().is_err());
    session.write(b"read\n").await?;
    assert_eq!(
        session.read_line(timeout).await?.as_deref(),
        Some(b"answer".as_slice())
    );
    assert!(session.read_line(timeout).await?.is_none());
    assert_eq!(session.exit_code(), Some(0));
    assert!(p.finish().is_ok());
    let p = tape();
    let mut session = p.start(cmd.clone()).await?;
    assert!(session.write(b"wrong\n").await.is_err());
    assert!(p.finish().is_err());
    let clock = FixedClock::frozen(Instant::UNIX_EPOCH);
    clock.sleep(timeout).await;
    assert_eq!(clock.now(), Instant::UNIX_EPOCH);
    let p = ReplayProcesses::default();
    assert!(p.run_bounded(cmd, timeout, 1, &|| false).await.is_err());
    assert!(p.finish().is_ok());
    Ok(())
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
