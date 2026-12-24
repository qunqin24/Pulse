//! Stand-ins for the services, the browser and the clock. Every value in the
//! tests is made up.
use super::*;
use pulse_platform::{Clock, Http, Response, replay};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use url::{Url, form_urlencoded};

pub const START: i64 = 1_800_000_000;

pub fn at(seconds: i64) -> Instant {
    chrono::DateTime::from_timestamp(seconds, 0).unwrap()
}

/// Answers in order, and keeps what it was asked. Unreachable once it has run
/// out of answers.
#[derive(Default)]
pub struct Service {
    answers: Mutex<VecDeque<(u16, Vec<u8>)>>,
    asked: Mutex<Vec<Request>>,
}

/// An answer that never arrived.
pub const NOTHING: (u16, &str) = (0, "");

impl Service {
    pub fn asked(&self) -> Vec<Request> {
        self.asked.lock().unwrap().clone()
    }
    /// A request's body or query as pairs, in the order they were sent.
    pub fn form(request: &Request) -> Vec<(String, String)> {
        let sent = match &request.body {
            Some(body) => body.clone(),
            None => request.url.split_once('?').unwrap().1.into(),
        };
        form_urlencoded::parse(&sent).into_owned().collect()
    }
    pub fn json(request: &Request) -> Value {
        serde_json::from_slice(request.body.as_deref().unwrap()).unwrap()
    }
}

#[async_trait]
impl Http for Service {
    async fn send(&self, request: Request) -> Result<Response, Unavailability> {
        self.asked.lock().unwrap().push(request);
        match self.answers.lock().unwrap().pop_front() {
            None | Some((0, _)) => Err(Unavailability::Unreachable),
            Some((status, body)) => Ok(Response {
                status,
                body,
                headers: Default::default(),
            }),
        }
    }
}

/// Time stands still, and nothing that waits for it is ever over.
pub struct Stopped;

#[async_trait]
impl Clock for Stopped {
    fn now(&self) -> Instant {
        at(START)
    }
    async fn sleep(&self, _delay: Duration) {
        std::future::pending().await
    }
}

pub struct Setting {
    pub env: Env,
    pub service: Arc<Service>,
}

impl Setting {
    /// Waiting is over at once, and moves the clock.
    pub fn new(answers: &[(u16, &str)]) -> Self {
        let service = Arc::new(Service {
            answers: Mutex::new(
                answers
                    .iter()
                    .map(|(status, body)| (*status, body.as_bytes().to_vec()))
                    .collect(),
            ),
            ..Service::default()
        });
        let mut env = replay::offline(PathBuf::from("/nowhere"), at(START));
        env.http = service.clone();
        env.clock = Arc::new(replay::FixedClock::new(at(START)));
        Self { env, service }
    }
    pub fn stopped(answers: &[(u16, &str)]) -> Self {
        let mut setting = Self::new(answers);
        setting.env.clock = Arc::new(Stopped);
        setting
    }
    pub fn waited(&self) -> i64 {
        (self.env.clock.now() - at(START)).num_seconds()
    }
}

#[derive(Default)]
pub struct Window {
    pub opened: Mutex<Vec<String>>,
    pub shown: Mutex<Vec<Prompt>>,
    pub no_browser: bool,
}

#[async_trait]
impl Front for Window {
    async fn open(&self, page: &str) -> bool {
        self.opened.lock().unwrap().push(page.into());
        !self.no_browser
    }
    fn show(&self, prompt: Prompt) {
        self.shown.lock().unwrap().push(prompt);
    }
}

pub fn pages() -> Pages {
    Pages {
        done: "Done.".into(),
        failed: "Failed.".into(),
        closed: "Close.".into(),
    }
}

/// An unsigned token with these claims.
pub fn jwt(claims: &Value) -> String {
    let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
    format!(
        "{}.{}.made-up-signature",
        part(&serde_json::json!({"alg": "none"})),
        part(claims)
    )
}

pub fn failure<T>(result: Result<T, Failure>) -> Failure {
    match result {
        Ok(_) => panic!("expected a failure"),
        Err(failure) => failure,
    }
}

pub fn login(account: &str, expires: i64) -> AccountCredentials {
    AccountCredentials {
        access_token: format!("made-up-access-{account}"),
        refresh_token: format!("made-up-refresh-{account}"),
        id_token: None,
        expires_at: at(expires),
        account_id: None,
        account_name: Some(format!("{account}@example.com")),
        sign_in: format!("sign-in-{account}"),
    }
}

/// Goes back to Pulse as a browser would, with this state or the right one.
pub async fn come_back(window: &Window, state: Option<&str>) -> Vec<(String, String)> {
    let page = loop {
        if let Some(page) = window.opened.lock().unwrap().first() {
            break page.clone();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let page = Url::parse(&page).unwrap();
    let query: Vec<(String, String)> = page.query_pairs().into_owned().collect();
    let value = |name: &str| query.iter().find(|(n, _)| n == name).unwrap().1.clone();
    let back = Url::parse(&value("redirect_uri")).unwrap();
    let state = state.map_or_else(|| value("state"), str::to_owned);
    let mut stream = TcpStream::connect(("127.0.0.1", back.port().unwrap()))
        .await
        .unwrap();
    let head = format!(
        "GET {}?code=made-up-code&state={state} HTTP/1.1\r\n\r\n",
        back.path()
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    stream.read_to_end(&mut Vec::new()).await.unwrap();
    query
}
