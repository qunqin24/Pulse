//! "A note from the developer", after an update: not the release notes, but
//! whatever the maintainer wrote for this version on `main`. The Mac's rules
//! (Docs/update-message.md): due on every launch after an update until "Don't
//! show again", never on a first install, and nothing when there is no message
//! or no answer. The text is remote, so only the marks the Mac renders are
//! read, and everything else is shown as typed.
use crate::{backend::Read, words::Words};
use pulse_native::browser;
use pulse_platform::{Env, Request, Storage};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::sync::Notify;

const BASE: &str = "https://raw.githubusercontent.com/qunqin24/Pulse/main/Messages";
const FILE: &str = "update-message.json";
/// Far above any message.
const BODY_CEILING: usize = 64 * 1024;

/// What one launch leaves for the next.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Saved {
    last_launched: Option<String>,
    pending: Option<String>,
    dismissed: Option<String>,
}

fn load(storage: &dyn Storage) -> Saved {
    storage
        .load(FILE)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save(storage: &dyn Storage, saved: &Saved) {
    if let Ok(bytes) = serde_json::to_vec(saved) {
        storage.save(FILE, Some(bytes));
    }
}

/// Records this launch and gives the version whose message is due.
/// `ran_before` covers the first version to record itself, which would
/// otherwise look like a first install, and must be asked before this launch
/// writes anything.
pub fn note_launch(storage: &dyn Storage, current: &str, ran_before: bool) -> Option<String> {
    let mut saved = load(storage);
    if saved.last_launched.as_deref() != Some(current) {
        let updated = saved.last_launched.is_some() || ran_before;
        saved.pending = updated.then(|| current.to_owned());
        saved.last_launched = Some(current.to_owned());
        save(storage, &saved);
    }
    let due =
        saved.pending.as_deref() == Some(current) && saved.dismissed.as_deref() != Some(current);
    due.then(|| current.to_owned())
}

/// "Don't show again", for this version only.
fn dismiss(storage: &dyn Storage, version: &str) {
    let mut saved = load(storage);
    saved.dismissed = Some(version.to_owned());
    save(storage, &saved);
}

/// Separated by a blank line, each keeping its own line breaks.
fn paragraphs(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .split("\n\n")
        .map(str::trim)
        .filter(|paragraph| !paragraph.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The message in the reader's language, else in English.
pub async fn fetch(env: &Env, version: &str, language: &str) -> Option<Vec<String>> {
    let fallback = (language != "en").then_some("en");
    for language in std::iter::once(language).chain(fallback) {
        let mut request = Request::get(format!("{BASE}/{version}/{language}.md"));
        request.timeout = Duration::from_secs(15);
        request.headers.insert("User-Agent".into(), "Pulse".into());
        let Ok(reply) = env.http.send(request).await else {
            continue;
        };
        if reply.status != 200 || reply.body.len() > BODY_CEILING {
            continue;
        }
        let Ok(text) = String::from_utf8(reply.body) else {
            continue;
        };
        let found = paragraphs(&text);
        if !found.is_empty() {
            return Some(found);
        }
    }
    None
}

/// A run of text drawn one way.
#[derive(Clone, Default, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    /// An `https` address. Any other stays as typed.
    pub link: Option<String>,
}

/// Bold, italics, code and links; anything else is text.
fn spans(text: &str, style: &Span, depth: u8, out: &mut Vec<Span>) {
    let mut plain = String::new();
    let mut at = 0;
    while let Some(rest) = text.get(at..).filter(|rest| !rest.is_empty()) {
        let before = text.get(..at).and_then(|before| before.chars().next_back());
        let found = (depth < 4).then(|| marked(rest, style, before)).flatten();
        if let Some((inner, next, used)) = found {
            flush(&mut plain, style, out);
            if next.code {
                out.push(Span {
                    text: inner.to_owned(),
                    ..next
                });
            } else {
                spans(inner, &next, depth + 1, out);
            }
            at += used;
        } else if let Some(c) = rest.chars().next() {
            plain.push(c);
            at += c.len_utf8();
        }
    }
    flush(&mut plain, style, out);
}

fn flush(plain: &mut String, style: &Span, out: &mut Vec<Span>) {
    if !plain.is_empty() {
        out.push(Span {
            text: std::mem::take(plain),
            ..style.clone()
        });
    }
}

/// The marked run that `rest` starts with: what is inside, how it is drawn,
/// and how many bytes the whole takes.
fn marked<'a>(rest: &'a str, style: &Span, before: Option<char>) -> Option<(&'a str, Span, usize)> {
    let mut next = style.clone();
    if let Some(from) = rest.strip_prefix('[') {
        let (words, after) = from.split_once("](")?;
        let (address, _) = after.split_once(')')?;
        if words.is_empty() || words.contains('[') || !browser::is_page(address) {
            return None;
        }
        next.link = Some(address.to_owned());
        return Some((words, next, words.len() + address.len() + 4));
    }
    let mark = ["`", "**", "__", "*", "_"]
        .into_iter()
        .find(|mark| rest.starts_with(mark))?;
    // An underscore inside a word is part of the word.
    if mark.starts_with('_') && before.is_some_and(char::is_alphanumeric) {
        return None;
    }
    let (inner, _) = rest.get(mark.len()..)?.split_once(mark)?;
    if inner.is_empty() || (mark != "`" && inner.trim() != inner) {
        return None;
    }
    match mark {
        "`" => next.code = true,
        "**" | "__" => next.bold = true,
        _ => next.italic = true,
    }
    Some((inner, next, inner.len() + 2 * mark.len()))
}

fn drawn(paragraph: &str) -> Vec<Span> {
    let mut out = Vec::new();
    spans(paragraph, &Span::default(), 0, &mut out);
    out
}

/// The window's contents, in the language of the moment.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageView {
    pub title: String,
    pub heading: String,
    pub dismiss: String,
    pub close: String,
    pub paragraphs: Vec<Vec<Span>>,
}

/// This launch's message, from the question to the closing of its window.
pub struct Letter {
    version: Option<String>,
    asked: bool,
    answer: Arc<Mutex<Option<Vec<String>>>>,
    open: Option<Vec<Vec<Span>>>,
}

impl Letter {
    pub fn due(version: Option<String>) -> Self {
        Self {
            version,
            asked: false,
            answer: Arc::default(),
            open: None,
        }
    }

    /// Asks once a launch, away from the start, and takes the answer in.
    pub fn turn(
        &mut self,
        read: impl FnOnce(String) -> Read<Option<Vec<String>>>,
        done: &Arc<Notify>,
    ) {
        let answer = self
            .answer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(found) = answer {
            self.open = Some(found.iter().map(|paragraph| drawn(paragraph)).collect());
        }
        let Some(version) = self.version.clone().filter(|_| !self.asked) else {
            return;
        };
        self.asked = true;
        let read = tokio::spawn(read(version));
        let (answer, done) = (self.answer.clone(), done.clone());
        tokio::spawn(async move {
            if let Ok(Some(found)) = read.await {
                *answer.lock().unwrap_or_else(PoisonError::into_inner) = Some(found);
                done.notify_one();
            }
        });
    }

    pub fn view(&self, words: &Words) -> Option<MessageView> {
        let (version, paragraphs) = (self.version.as_ref()?, self.open.as_ref()?);
        Some(MessageView {
            title: words.say("A note from the developer"),
            heading: format!("Pulse {version}"),
            dismiss: words.say("Don't show again"),
            close: words.say("Close"),
            paragraphs: paragraphs.clone(),
        })
    }

    /// The window was closed: it comes back on the next launch.
    pub fn close(&mut self) {
        self.open = None;
    }

    pub fn dismiss(&mut self, storage: &dyn Storage) {
        if let Some(version) = self.version.as_ref().filter(|_| self.open.is_some()) {
            dismiss(storage, version);
        }
        self.close();
    }

    /// Whether the message on show has this link: nothing else is opened.
    pub fn links_to(&self, address: &str) -> bool {
        self.open
            .iter()
            .flatten()
            .flatten()
            .any(|span| span.link.as_deref() == Some(address))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use pulse_model::Unavailability;
    use pulse_platform::{
        Http, Response,
        replay::{MemoryStorage, offline},
    };
    use std::collections::BTreeMap;

    #[test]
    fn due_after_an_update_on_every_launch_until_dismissed() {
        let storage = MemoryStorage::default();
        // A first install, and its second launch.
        assert_eq!(note_launch(&storage, "1.0.0", false), None);
        assert_eq!(note_launch(&storage, "1.0.0", true), None);
        for _ in 0..2 {
            assert_eq!(
                note_launch(&storage, "1.1.0", true).as_deref(),
                Some("1.1.0")
            );
        }
        dismiss(&storage, "1.1.0");
        assert_eq!(note_launch(&storage, "1.1.0", true), None);
        assert_eq!(
            note_launch(&storage, "1.2.0", true).as_deref(),
            Some("1.2.0")
        );
    }

    #[test]
    fn the_first_version_to_record_itself_counts_as_an_update() {
        let storage = MemoryStorage::default();
        assert_eq!(
            note_launch(&storage, "1.1.0", true).as_deref(),
            Some("1.1.0")
        );
        storage.save(FILE, Some(b"{".to_vec()));
        assert_eq!(note_launch(&storage, "1.1.0", false), None);
    }

    /// Answers each address with its reply, else not at all.
    struct Pages {
        replies: BTreeMap<String, (u16, Vec<u8>)>,
        asked: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Http for Pages {
        async fn send(&self, request: Request) -> Result<Response, Unavailability> {
            self.asked.lock().unwrap().push(request.url.clone());
            let (status, body) = self
                .replies
                .get(&request.url)
                .ok_or(Unavailability::Unreachable)?;
            Ok(Response {
                status: *status,
                headers: Default::default(),
                body: body.clone(),
            })
        }
    }

    async fn fetched(
        replies: &[(&str, u16, &[u8])],
        language: &str,
    ) -> (Option<Vec<String>>, usize) {
        let pages = Arc::new(Pages {
            replies: replies
                .iter()
                .map(|(name, status, body)| {
                    let address = format!("{BASE}/1.1.0/{name}.md");
                    (address, (*status, body.to_vec()))
                })
                .collect(),
            asked: Mutex::default(),
        });
        let mut env = offline("/nobody".into(), pulse_model::Instant::UNIX_EPOCH);
        env.http = pages.clone();
        let found = fetch(&env, "1.1.0", language).await;
        let asked = pages.asked.lock().unwrap().len();
        (found, asked)
    }

    #[tokio::test]
    async fn the_readers_language_else_english_else_nothing() {
        let ja: &[u8] = "こんにちは\r\n\r\n二つ目".as_bytes();
        let both = [("ja", 200, ja), ("en", 200, b"Hello".as_slice())];
        let (found, asked) = fetched(&both, "ja").await;
        assert_eq!(found.unwrap(), ["こんにちは", "二つ目"]);
        assert_eq!(asked, 1);
        for missing in [(404, b"404".as_slice()), (200, b" \n\n "), (200, &[0xff])] {
            let replies = [
                ("ja", missing.0, missing.1),
                ("en", 200, b"Hello".as_slice()),
            ];
            assert_eq!(fetched(&replies, "ja").await.0.unwrap(), ["Hello"]);
        }
        assert_eq!(fetched(&[], "ja").await, (None, 2));
        assert_eq!(fetched(&[], "en").await, (None, 1));
        let huge = vec![b'a'; BODY_CEILING + 1];
        assert_eq!(fetched(&[("en", 200, &huge)], "en").await.0, None);
    }

    #[test]
    fn only_the_marks_the_mac_draws_are_read() {
        let span = |text: &str| Span {
            text: text.into(),
            ..Span::default()
        };
        assert_eq!(
            drawn("See **the [notes](https://example.com/a)** and `a*b*` *now*."),
            [
                span("See "),
                Span {
                    bold: true,
                    ..span("the ")
                },
                Span {
                    bold: true,
                    link: Some("https://example.com/a".into()),
                    ..span("notes")
                },
                span(" and "),
                Span {
                    code: true,
                    ..span("a*b*")
                },
                span(" "),
                Span {
                    italic: true,
                    ..span("now")
                },
                span("."),
            ]
        );
        for typed in [
            "<b>bold</b> <script>x</script>",
            "[x](file:///C:/a.exe) [y](javascript:alert(1)) [z](http://example.com)",
            "# heading\n- item ![image]",
            "snake_case_name, 2 * 3 * 4, a ** b",
            "**open [half](",
        ] {
            assert_eq!(drawn(typed), [span(typed)], "{typed}");
        }
        // Deep nesting ends rather than recursing for ever.
        assert!(!drawn(&"*_".repeat(4000)).is_empty());
    }

    #[tokio::test]
    async fn asked_once_shown_until_closed_and_only_its_links_open() {
        let storage = MemoryStorage::default();
        note_launch(&storage, "1.0.0", false);
        let done = Arc::<Notify>::default();
        let mut letter = Letter::due(note_launch(&storage, "1.1.0", true));
        let words = Words::new("en");
        let read = |version: String| -> Read<Option<Vec<String>>> {
            assert_eq!(version, "1.1.0");
            Box::pin(async { Some(vec!["[a](https://example.com/)".to_owned()]) })
        };
        letter.turn(read, &done);
        assert!(letter.view(&words).is_none());
        done.notified().await;
        letter.turn(|_| panic!("asked twice"), &done);
        let view = letter.view(&words).unwrap();
        assert_eq!(view.heading, "Pulse 1.1.0");
        assert!(letter.links_to("https://example.com/"));
        assert!(!letter.links_to("https://example.org/"));
        letter.close();
        assert!(letter.view(&words).is_none());
        assert_eq!(
            note_launch(&storage, "1.1.0", true).as_deref(),
            Some("1.1.0")
        );
        let mut again = Letter::due(Some("1.1.0".into()));
        again.turn(read, &done);
        done.notified().await;
        again.turn(read, &done);
        again.dismiss(&storage);
        assert_eq!(note_launch(&storage, "1.1.0", true), None);
    }
}
