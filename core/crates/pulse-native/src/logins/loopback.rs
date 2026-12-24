//! The address on this computer that the browser is sent back to.
//!
//! On 127.0.0.1 only, for one answer, and closed as soon as it has come: this
//! is the one place where the code passes through something Pulse controls.
//! Dropping it closes it as well.
use super::{Failure, Pages};
use pulse_platform::Env;
use std::{
    net::Ipv4Addr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinSet,
};
use url::{Url, form_urlencoded};

/// Far above any address a service sends back.
const LONGEST_REQUEST: usize = 16 * 1024;
const LONGEST_READ: Duration = Duration::from_secs(30);
const LONGEST_WRITE: Duration = Duration::from_secs(2);
/// Browsers open a connection or two ahead of need, and send nothing on them.
const MOST_AT_ONCE: usize = 32;

type Outcome = Result<String, Failure>;

/// What the browser has to bring back.
struct Expected {
    path: &'static str,
    state: String,
    settled: AtomicBool,
    pages: Pages,
}

pub(super) struct Loopback {
    listener: TcpListener,
    port: u16,
    path: &'static str,
    state: String,
}

impl Loopback {
    pub async fn bind(
        port: Option<u16>,
        path: &'static str,
        state: String,
    ) -> Result<Self, Failure> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port.unwrap_or(0)))
            .await
            .map_err(|_| Failure::PortBusy)?;
        let port = listener.local_addr().map_err(|_| Failure::PortBusy)?.port();
        Ok(Self {
            listener,
            port,
            path,
            state,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Waits for the browser. Nothing tells a sign-in still being typed from
    /// one that ended on the service's own error page, so the wait ends.
    pub async fn code(self, env: &Env, patience: Duration, pages: &Pages) -> Outcome {
        let expected = Arc::new(Expected {
            path: self.path,
            state: self.state,
            settled: AtomicBool::new(false),
            pages: pages.clone(),
        });
        let mut over = env.clock.sleep(patience);
        // Its connections end with it.
        let mut served = JoinSet::new();
        loop {
            tokio::select! {
                Some(ended) = served.join_next(), if !served.is_empty() => {
                    if let Ok(Some(outcome)) = ended {
                        return outcome;
                    }
                }
                accepted = self.listener.accept(), if served.len() < MOST_AT_ONCE => match accepted {
                    Ok((stream, from)) if from.ip().is_loopback() => {
                        served.spawn(serve(stream, expected.clone()));
                    }
                    Ok(_) => {}
                    Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                },
                () = &mut over => return Err(Failure::TimedOut),
            }
        }
    }
}

/// Answers one connection. The outcome comes after the browser has its page.
async fn serve(mut stream: TcpStream, expected: Arc<Expected>) -> Option<Outcome> {
    let line = tokio::time::timeout(LONGEST_READ, request_line(&mut stream))
        .await
        .ok()??;
    let (said, outcome) = expected.judge(&line);
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Pulse</title>\n\
         <body style=\"font:16px system-ui,sans-serif;display:grid;place-items:center;height:90vh;margin:0\">\n\
         <p>{said}</p>\n"
    );
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = tokio::time::timeout(LONGEST_WRITE, async {
        stream.write_all(reply.as_bytes()).await?;
        stream.shutdown().await
    })
    .await;
    outcome
}

/// The first line, once the whole head has arrived, so that the browser is not
/// left writing to a connection nobody reads.
async fn request_line(stream: &mut TcpStream) -> Option<String> {
    let mut head = Vec::new();
    let mut part = [0; 2048];
    loop {
        let count = stream.read(&mut part).await.ok()?;
        head.extend_from_slice(part.get(..count)?);
        if count == 0 || head.windows(4).any(|end| end == b"\r\n\r\n") {
            break;
        }
        if head.len() > LONGEST_REQUEST {
            return None;
        }
    }
    let text = String::from_utf8(head).ok()?;
    text.lines().next().map(str::to_owned)
}

impl Expected {
    /// What to tell the browser, and how the sign-in ended if this ended it.
    fn judge(&self, line: &str) -> (&str, Option<Outcome>) {
        let target = line.split(' ').nth(1).filter(|t| t.starts_with('/'));
        let Some(url) = target
            .and_then(|target| Url::parse(&format!("http://localhost{target}")).ok())
            .filter(|url| url.path() == self.path)
        else {
            return (&self.pages.closed, None);
        };
        // Only the first answer counts: a browser may repeat it.
        if self.settled.swap(true, Ordering::SeqCst) {
            return (&self.pages.closed, None);
        }
        let query = url.query().unwrap_or_default();
        let value = |wanted: &str| {
            form_urlencoded::parse(query.as_bytes())
                .find(|(name, _)| name == wanted)
                .map(|(_, value)| value.into_owned())
        };
        if let Some(why) = value("error_description").or_else(|| value("error")) {
            let why = why.chars().filter(|c| !c.is_control()).take(300).collect();
            return (&self.pages.failed, Some(Err(Failure::Refused(why))));
        }
        // An answer without this sign-in's own state did not come from it, and
        // the code in it is not ours to use.
        match (value("code"), value("state")) {
            (Some(code), Some(state)) if state == self.state && !code.is_empty() => {
                (&self.pages.done, Some(Ok(code)))
            }
            _ => (&self.pages.failed, Some(Err(Failure::Cancelled))),
        }
    }
}

#[cfg(test)]
#[path = "loopback_tests.rs"]
mod tests;
