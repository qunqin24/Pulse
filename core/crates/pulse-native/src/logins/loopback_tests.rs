use super::super::testing::{Setting, failure, pages};
use super::*;
use tokio::task::JoinHandle;

async fn waiting(port: Option<u16>) -> (u16, JoinHandle<Outcome>) {
    let listener = Loopback::bind(port, "/callback", "the-state".into())
        .await
        .unwrap();
    let at = listener.port();
    let wait = tokio::spawn(async move {
        listener
            .code(
                &Setting::stopped(&[]).env,
                Duration::from_secs(300),
                &pages(),
            )
            .await
    });
    (at, wait)
}

async fn ask(port: u16, target: &str) -> String {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let head = format!("GET {target} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n");
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).await.unwrap();
    reply
}

async fn closed(port: u16) -> bool {
    for _ in 0..100 {
        if TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .is_err()
        {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    false
}

#[tokio::test]
async fn the_code_is_taken_once_and_the_port_closes() {
    let (port, wait) = waiting(None).await;
    let reply = ask(port, "/callback?code=made%2Dup+code&state=the-state").await;
    assert!(reply.starts_with("HTTP/1.1 200 OK\r\n"));
    assert!(reply.contains("Done.") && !reply.contains("made"));
    assert_eq!(wait.await.unwrap().unwrap(), "made-up code");
    assert!(closed(port).await);
}

#[tokio::test]
async fn an_answer_with_another_state_or_none_gives_nothing() {
    for target in [
        "/callback?code=made-up&state=another",
        "/callback?code=made-up",
        "/callback?code=made-up&state=",
        "/callback?code=&state=the-state",
        "/callback?state=the-state",
        "/callback",
    ] {
        let (port, wait) = waiting(None).await;
        assert!(ask(port, target).await.contains("Failed."), "{target}");
        assert_eq!(failure(wait.await.unwrap()), Failure::Cancelled, "{target}");
        assert!(closed(port).await);
    }
}

#[tokio::test]
async fn a_refusal_is_told_in_the_services_words() {
    let (port, wait) = waiting(None).await;
    let reply = ask(
        port,
        "/callback?error=access_denied&error_description=Not+%3Cb%3Eallowed%3C%2Fb%3E%0A",
    )
    .await;
    // Pulse's own page only: the service's words are not written into it.
    assert!(reply.contains("Failed.") && !reply.contains("allowed"));
    assert_eq!(
        failure(wait.await.unwrap()),
        Failure::Refused("Not <b>allowed</b>".into())
    );
}

#[tokio::test]
async fn other_requests_do_not_end_the_wait() {
    let (port, wait) = waiting(None).await;
    // A connection opened ahead of need, on which nothing is said.
    let _silent = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    assert!(ask(port, "/favicon.ico").await.contains("Close."));
    assert!(ask(port, "/callback/more?code=x").await.contains("Close."));
    assert!(ask(port, "nonsense").await.contains("Close."));
    // More than is read of any request.
    let long = format!("/callback?code={}", "x".repeat(LONGEST_REQUEST * 2));
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
        .await
        .unwrap();
    let _ = stream
        .write_all(format!("GET {long} HTTP/1.1").as_bytes())
        .await;
    assert!(!wait.is_finished());
    ask(port, "/callback?code=made-up&state=the-state").await;
    assert_eq!(wait.await.unwrap().unwrap(), "made-up");
}

#[test]
fn a_second_answer_changes_nothing() {
    let expected = Expected {
        path: "/callback",
        state: "the-state".into(),
        settled: AtomicBool::new(false),
        pages: pages(),
    };
    let first = expected.judge("GET /callback?code=one&state=the-state HTTP/1.1");
    assert_eq!(first, ("Done.", Some(Ok("one".into()))));
    let second = expected.judge("GET /callback?code=two&state=the-state HTTP/1.1");
    assert_eq!(second, ("Close.", None));
}

#[tokio::test]
async fn a_port_in_use_says_so() {
    let (port, wait) = waiting(None).await;
    let second = Loopback::bind(Some(port), "/callback", String::new()).await;
    assert_eq!(second.err(), Some(Failure::PortBusy));
    // Cancelling frees it.
    wait.abort();
    assert!(closed(port).await);
    assert!(
        Loopback::bind(Some(port), "/callback", String::new())
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn the_wait_ends() {
    let setting = Setting::new(&[]);
    let listener = Loopback::bind(None, "/callback", String::new())
        .await
        .unwrap();
    let port = listener.port();
    let ended = listener
        .code(&setting.env, Duration::from_secs(300), &pages())
        .await;
    assert_eq!(failure(ended), Failure::TimedOut);
    assert_eq!(setting.waited(), 300);
    assert!(closed(port).await);
}

#[tokio::test]
async fn only_this_computer_can_reach_it() {
    let listener = Loopback::bind(None, "/callback", String::new())
        .await
        .unwrap();
    assert_eq!(
        listener.listener.local_addr().unwrap().ip(),
        Ipv4Addr::LOCALHOST
    );
}
