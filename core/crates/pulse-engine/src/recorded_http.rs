//! Keeps what the servers answered during one account's check, through
//! `response_log`, which hides the credentials before anything is held. Swift
//! records in its own `URLSession`; here it is a layer over the usual `Http`.
use crate::response_log::{self, Collector, Entry, ErrorInfo};
use async_trait::async_trait;
use pulse_model::Unavailability;
use pulse_platform::{Clock, Env, Http, Request, Response};
use std::sync::Arc;

pub struct RecordedHttp {
    over: Arc<dyn Http>,
    clock: Arc<dyn Clock>,
    heard: Collector,
}

impl RecordedHttp {
    pub fn over(env: &Env) -> Arc<Self> {
        Arc::new(Self {
            over: env.http.clone(),
            clock: env.clock.clone(),
            heard: Collector::default(),
        })
    }

    /// Oldest first. Memory only: never written to a file or a log.
    pub fn entries(&self) -> Vec<Entry> {
        self.heard.entries()
    }
}

#[async_trait]
impl Http for RecordedHttp {
    async fn send(&self, request: Request) -> Result<Response, Unavailability> {
        let asked = request.clone();
        let answer = self.over.send(request).await;
        let heard = Some(&self.heard);
        let now = self.clock.now();
        match &answer {
            Ok(reply) => {
                response_log::record(heard, &asked, Some(reply), Some(&reply.body), None, now);
            }
            Err(_) => {
                // The transport gives no cause, since a cause can carry the URL.
                let error = ErrorInfo {
                    domain: "Pulse".into(),
                    code: 0,
                    description: "no answer".into(),
                };
                response_log::record(heard, &asked, None, None, Some(&error), now);
            }
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_platform::replay::offline;

    /// Answers with everything it was sent, as a careless server might.
    struct Echo;

    #[async_trait]
    impl Http for Echo {
        async fn send(&self, request: Request) -> Result<Response, Unavailability> {
            if request.url.contains("nowhere") {
                return Err(Unavailability::Unreachable);
            }
            let sent: Vec<&str> = request.headers.values().map(String::as_str).collect();
            let body = format!(
                r#"{{"plan":"Pro","echo":"{} {}","access_token":"short"}}"#,
                request.url,
                sent.join(" ")
            );
            Ok(Response {
                status: 200,
                headers: [("Content-Type".to_owned(), "application/json".to_owned())].into(),
                body: body.into_bytes(),
            })
        }
    }

    #[tokio::test]
    async fn what_was_sent_does_not_come_back_in_what_is_kept() {
        let mut env = offline("/home/user".into(), pulse_model::Instant::UNIX_EPOCH);
        env.http = Arc::new(Echo);
        let http = RecordedHttp::over(&env);
        for place in ["api.example.invalid", "nowhere.invalid"] {
            let mut request = Request::get(format!("https://{place}/usage?user=made-up-query"));
            for (name, value) in [
                ("Authorization", "Bearer made-up-bearer"),
                ("Cookie", "sid=made-up-cookie; theme=made-up-theme"),
                ("X-Api-Key", "made-up-api-key"),
            ] {
                request.headers.insert(name.into(), value.into());
            }
            let _ = http.send(request).await;
        }
        let entries = http.entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].status, Some(200));
        assert_eq!(entries[1].status, None);
        assert_eq!(entries[1].address, "https://nowhere.invalid/usage");
        let kept: String = entries
            .iter()
            .map(|entry| format!("{} {}\n", entry.address, entry.body))
            .collect();
        assert!(kept.contains("Pro"));
        assert!(!kept.contains("made-up"), "{kept}");
        assert!(!kept.contains("short"), "{kept}");
    }
}
