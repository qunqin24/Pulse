//! The window starter's part of the service: its rows, its switch, and running
//! what `crate::starter` says is due.
use super::{Core, lock, name_of};
use crate::{
    backend::MayStart,
    notices::NoticeView,
    options::{ChoiceView, Kind, OptionView, SectionView},
    starter::{Act, Primer, Rules, is_on},
    view::Teller,
};
use pulse_engine::window_primer::{PrimerHours, PrimerOutcome, PrimerRun, WindowPrimer};
use pulse_model::{AccountKey, Instant, ProviderId};
use pulse_native::settings::Settings;
use pulse_platform::Storage;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

type Ended = Arc<Mutex<Vec<(ProviderId, Instant, Option<PrimerOutcome>)>>>;

pub(super) struct Starting {
    pub primer: Primer,
    ended: Ended,
}

impl Starting {
    pub fn new(storage: &dyn Storage) -> Self {
        Self {
            primer: Primer::load(storage),
            ended: Ended::default(),
        }
    }
}

/// The first account of Claude Code or Codex: the tool sends as whoever it is
/// signed in as, which is that account.
fn starts_for(account: &AccountKey) -> bool {
    account.is_primary() && WindowPrimer::providers().contains(&account.provider)
}

const SWITCH: &str = "windowStarter";
const HOURS: &str = "starterHours";

fn hours(value: &str) -> Option<(u8, u8)> {
    let hour = |text: &str| text.parse().ok().filter(|hour| *hour < 24);
    let (first, end) = value.split_once('-')?;
    Some((hour(first)?, hour(end)?))
}

impl Core {
    /// Takes in what ended and starts what is due.
    pub(super) fn start_windows(&mut self) {
        let ended = std::mem::take(&mut *lock(&self.starter.ended));
        for (provider, at, outcome) in ended {
            self.ended(provider, at, outcome);
        }
        let rules = Rules::of(&self.backend.settings());
        let storage = self.backend.storage();
        let (now, zone) = (self.clock.now(), self.clock.zone());
        let acts = self
            .starter
            .primer
            .turn(storage.as_ref(), now, zone, &rules);
        for act in acts {
            match act {
                Act::Read(provider) => self.store.refresh_account(&AccountKey::primary(provider)),
                Act::Send {
                    provider,
                    at,
                    revoked,
                } => self.send(provider, at, revoked, rules.hours),
            }
        }
    }

    fn send(
        &self,
        provider: ProviderId,
        at: Instant,
        revoked: Arc<AtomicBool>,
        hours: PrimerHours,
    ) {
        let clock = self.clock.clone();
        let may_start: MayStart = Arc::new(move || {
            !revoked.load(Ordering::SeqCst) && hours.contains(clock.now(), clock.zone())
        });
        let task = tokio::spawn(self.backend.clone().start_window(provider, may_start));
        let (ended, done) = (self.starter.ended.clone(), self.done.clone());
        tokio::spawn(async move {
            // One that broke may have sent, so it counts as an attempt.
            let outcome = task.await.unwrap_or(Some(PrimerOutcome::Failed));
            lock(&ended).push((provider, at, outcome));
            done.notify_one();
        });
    }

    fn ended(&mut self, provider: ProviderId, at: Instant, outcome: Option<PrimerOutcome>) {
        let storage = self.backend.storage();
        let cancelled = self
            .starter
            .primer
            .finished(storage.as_ref(), provider, at, outcome);
        let Some(outcome) = outcome else { return };
        let settings = self.backend.settings();
        if !is_on(&settings, provider) {
            return;
        }
        // Switched on again while it ran: this attempt still covers the window.
        let began = at.timestamp_millis();
        let armed = settings.window_starter.armed_at.get(provider.raw());
        if armed.is_some_and(|armed| *armed > began) {
            self.backend.choose(&|settings| {
                let armed_at = &mut settings.window_starter.armed_at;
                armed_at.insert(provider.raw().to_owned(), began);
            });
        }
        if cancelled {
            return;
        }
        let account = AccountKey::primary(provider);
        if let Some(notice) = self.failure(
            &name_of(&settings, &self.backend.extensions(), &account),
            outcome,
        ) {
            self.notices.push(notice);
        }
        self.store.refresh_account(&account);
    }

    /// None for a message that went through.
    fn failure(&self, name: &str, outcome: PrimerOutcome) -> Option<NoticeView> {
        let text = match outcome {
            PrimerOutcome::Sent => return None,
            PrimerOutcome::TimedOut => {
                "The tool didn't answer in time. No retry until the next reset."
            }
            PrimerOutcome::Failed => {
                "The message didn't go through; check that the tool is signed in. No retry until the next reset."
            }
            PrimerOutcome::ToolMissing => {
                "The command-line tool wasn't found. No retry until the next reset."
            }
        };
        Some(NoticeView {
            title: format!("{name} · {}", self.words.say("Couldn't start the window")),
            text: self.words.say(text),
            recap: String::new(),
        })
    }

    /// False when the row is not one of the window starter's.
    pub(super) fn set_starter(&mut self, account: &AccountKey, id: &str, value: &str) -> bool {
        if id != SWITCH && id != HOURS {
            return false;
        }
        if !starts_for(account) {
            return true;
        }
        let provider = account.provider;
        let now = self.clock.now().timestamp_millis();
        let done = match (id, value, hours(value)) {
            // Only the confirmation sends "confirmed".
            (SWITCH, "confirmed" | "off", _) => {
                let on = value == "confirmed";
                self.backend.choose(&|settings| {
                    let was = is_on(settings, provider);
                    let starter = &mut settings.window_starter;
                    match provider {
                        ProviderId::ClaudeCode => starter.claude_code = on,
                        _ => starter.codex = on,
                    }
                    if on && !was {
                        starter.armed_at.insert(provider.raw().to_owned(), now);
                    }
                })
            }
            (HOURS, _, Some((first, end))) => self.backend.choose(&|settings| {
                settings.window_starter.first_hour = Some(first);
                settings.window_starter.end_hour = Some(end);
            }),
            _ => {
                self.tell_again = true;
                return true;
            }
        };
        self.save_failed = !done;
        true
    }

    /// Swift's `WindowStarterGroup`.
    pub(super) fn starter_group(
        &self,
        account: &AccountKey,
        settings: &Settings,
        teller: &Teller,
    ) -> Option<SectionView> {
        if !starts_for(account) || !settings.is_enabled(account) {
            return None;
        }
        let say = |key: &str| self.words.say(key);
        let choice = |id: &str, name: String| ChoiceView {
            id: id.into(),
            name,
        };
        let row = |id: &str, kind, icon: &str, name: &str, value: String| OptionView {
            id: id.into(),
            account: Some(account.id()),
            kind,
            icon: format!("line-{icon}"),
            name: say(name),
            note: None,
            value,
            choices: Vec::new(),
            enabled: true,
        };
        let claude = account.provider == ProviderId::ClaudeCode;
        let on = is_on(settings, account.provider);
        let about = if claude {
            "When the 5-hour window isn't counting down, sends “hi” to Haiku through Claude Code. Nothing is saved. A failure is notified once and not retried until the next reset."
        } else {
            "When the 5-hour or weekly window isn't counting down, sends “hi” to the cheapest model through Codex. Nothing is saved. A failure is notified once and not retried until the next reset."
        };
        // Names the one company whose account is at stake.
        let risk = if claude {
            "This is not an Anthropic feature. Starting windows automatically may be treated as getting around usage limits, and your account could be restricted or suspended. Pulse sends one short message through Claude Code and is not responsible for what happens to your account."
        } else {
            "This is not an OpenAI feature. Starting windows automatically may be treated as getting around usage limits, and your account could be restricted or suspended. Pulse sends one short message through Codex and is not responsible for what happens to your account."
        };
        let mut rows = vec![OptionView {
            note: Some(say(about)),
            choices: vec![
                choice("title", say("Use at your own risk")),
                choice("text", say(risk)),
                choice("confirm", say("I understand the risk, turn it on")),
                choice("cancel", say("Cancel")),
            ],
            ..row(
                SWITCH,
                Kind::Confirm,
                "timer",
                "Start a new window",
                if on { "on" } else { "off" }.into(),
            )
        }];
        if on {
            let chosen = Rules::of(settings).hours;
            rows.push(OptionView {
                note: Some(say(
                    "Starts outside these hours wait until they begin. Shared by Claude Code and Codex.",
                )),
                choices: (0..24)
                    .map(|hour| choice(&hour.to_string(), format!("{hour:02}:00")))
                    .collect(),
                ..row(
                    HOURS,
                    Kind::Span,
                    "clock",
                    "Only between",
                    format!("{}-{}", chosen.start, chosen.end),
                )
            });
            let last = self.starter.primer.last_run(account.provider);
            rows.push(OptionView {
                note: Some(self.status(last, teller)),
                ..row(
                    "starterLast",
                    Kind::Fact,
                    "history",
                    "Last started",
                    String::new(),
                )
            });
        }
        Some(SectionView {
            title: Some(say("Start windows automatically")),
            rows,
        })
    }

    fn status(&self, last: Option<PrimerRun>, teller: &Teller) -> String {
        let Some(run) = last else {
            return self.words.say("Not started yet");
        };
        let when = teller.moment(run.date);
        let why = match run.outcome {
            PrimerOutcome::Sent => return when,
            PrimerOutcome::ToolMissing => "%@ · the command-line tool was not found",
            PrimerOutcome::Failed => "%@ · it did not go through; check the tool is signed in",
            PrimerOutcome::TimedOut => "%@ · it did not answer in time",
        };
        self.words.fill(why, &[&when])
    }
}
