//! When the window starter sends, as the Mac's `WindowPrimer`. The rules are
//! `pulse-engine`'s; this holds what was seen and what was sent, and says what
//! to do. It runs nothing itself.
use pulse_engine::window_primer::{
    PrimerHours, PrimerOutcome, PrimerReset, PrimerRun, REFRESH_RETRY_SECONDS, WindowPrimer,
    WindowState,
};
use pulse_model::{AccountKey, Instant, ProviderId, ProviderUsage, State, UsageWindow};
use pulse_native::settings::Settings;
use pulse_platform::Storage;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

pub const FILE: &str = "window-starter.json";

/// The wait before a start that is already due, as the Mac's timer has it.
const LEAST_WAIT: i64 = 5;

/// What the settings allow at this moment.
pub(crate) struct Rules {
    /// The providers whose switch and first account are both on.
    pub starting: Vec<ProviderId>,
    pub hours: PrimerHours,
    armed_at: BTreeMap<String, i64>,
}

impl Rules {
    pub fn of(settings: &Settings) -> Self {
        let chosen = &settings.window_starter;
        let usual = PrimerHours::default();
        let hour =
            |saved: Option<u8>, usual| saved.filter(|hour| *hour < 24).map_or(usual, i32::from);
        Self {
            starting: WindowPrimer::providers()
                .into_iter()
                .filter(|provider| {
                    is_on(settings, *provider)
                        && settings.is_enabled(&AccountKey::primary(*provider))
                })
                .collect(),
            hours: PrimerHours::new(
                hour(chosen.first_hour, usual.start),
                hour(chosen.end_hour, usual.end),
            ),
            armed_at: chosen.armed_at.clone(),
        }
    }
}

pub(crate) fn is_on(settings: &Settings, provider: ProviderId) -> bool {
    match provider {
        ProviderId::ClaudeCode => settings.window_starter.claude_code,
        ProviderId::Codex => settings.window_starter.codex,
        _ => false,
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Saved {
    /// Countdowns seen, by "provider|window".
    resets: BTreeMap<String, PrimerReset>,
    /// The last attempt, by provider.
    runs: BTreeMap<String, SavedRun>,
}

#[derive(Clone, Serialize, Deserialize)]
struct SavedRun {
    /// When it began, in Unix milliseconds.
    at: i64,
    outcome: String,
}

fn name(outcome: PrimerOutcome) -> &'static str {
    match outcome {
        PrimerOutcome::Sent => "sent",
        PrimerOutcome::ToolMissing => "toolMissing",
        PrimerOutcome::Failed => "failed",
        PrimerOutcome::TimedOut => "timedOut",
    }
}

fn outcome(name: &str) -> Option<PrimerOutcome> {
    Some(match name {
        "sent" => PrimerOutcome::Sent,
        "toolMissing" => PrimerOutcome::ToolMissing,
        "failed" => PrimerOutcome::Failed,
        "timedOut" => PrimerOutcome::TimedOut,
        _ => return None,
    })
}

pub(crate) enum Act {
    /// The account has to be read before an idle window is started.
    Read(ProviderId),
    Send {
        provider: ProviderId,
        at: Instant,
        /// Set once the start is no longer allowed.
        revoked: Arc<AtomicBool>,
    },
}

#[derive(Default)]
pub(crate) struct Primer {
    windows: BTreeMap<String, WindowState>,
    saved: Saved,
    /// The first accounts' last live fetch: the windows and when they came.
    readings: HashMap<ProviderId, (Vec<UsageWindow>, Instant)>,
    attempts: HashMap<ProviderId, Arc<AtomicBool>>,
    /// When a fresh read was asked for.
    asked: HashMap<ProviderId, Instant>,
    wake: Option<Instant>,
}

impl Primer {
    pub fn load(storage: &dyn Storage) -> Self {
        let saved: Saved = storage
            .load(FILE)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            windows: saved
                .resets
                .iter()
                .map(|(key, reset)| (key.clone(), WindowState::new(Some(*reset))))
                .collect(),
            saved,
            ..Self::default()
        }
    }

    /// A fetch as it came back, before the cache stood in for a failure.
    pub fn heard(&mut self, raw: &ProviderUsage, now: Instant) {
        let provider = raw.provider();
        if !raw.account.is_primary() || !WindowPrimer::providers().contains(&provider) {
            return;
        }
        if raw.state == State::Live {
            self.readings.insert(provider, (raw.windows.clone(), now));
        } else {
            self.readings.remove(&provider);
        }
    }

    /// The account's readings are of somebody else from here on, or are gone.
    pub fn forget(&mut self, account: &AccountKey) {
        if account.is_primary() {
            self.readings.remove(&account.provider);
        }
    }

    pub fn last_run(&self, provider: ProviderId) -> Option<PrimerRun> {
        let run = self.saved.runs.get(provider.raw())?;
        Some(PrimerRun {
            date: Instant::from_timestamp_millis(run.at)?,
            outcome: outcome(&run.outcome)?,
        })
    }

    /// The attempt that still decides: not one from before the switch was
    /// last turned on.
    fn governing(&self, provider: ProviderId, rules: &Rules) -> Option<PrimerRun> {
        let armed = rules.armed_at.get(provider.raw());
        self.last_run(provider)
            .filter(|run| armed.is_none_or(|armed| run.date.timestamp_millis() >= *armed))
    }

    /// A message is on its way through the tool.
    pub fn sending(&self) -> bool {
        !self.attempts.is_empty()
    }

    /// When the loop has to look again.
    pub fn wake(&self) -> Option<Instant> {
        self.wake
    }

    /// Follows the readings, switches and hours, and says what is due.
    pub fn turn(
        &mut self,
        storage: &dyn Storage,
        now: Instant,
        zone: chrono_tz::Tz,
        rules: &Rules,
    ) -> Vec<Act> {
        for (provider, revoked) in &self.attempts {
            if !rules.starting.contains(provider) || !rules.hours.contains(now, zone) {
                revoked.store(true, Ordering::SeqCst);
            }
        }
        self.asked
            .retain(|provider, _| rules.starting.contains(provider));
        self.record(now, rules);
        let mut acts = Vec::new();
        if self.wake.is_some_and(|at| at <= now) {
            self.wake = None;
            self.fire(now, zone, rules, &mut acts);
        }
        // What a send used up is on disk before it goes out. If it can't be
        // written, it could be sent again after a restart, so it is not sent.
        let sending = acts.iter().any(|act| matches!(act, Act::Send { .. }));
        if !self.save(storage, sending) {
            acts.retain(|act| match act {
                Act::Send { provider, .. } => {
                    self.attempts.remove(provider);
                    false
                }
                Act::Read(_) => true,
            });
        }
        self.schedule(now, zone, rules);
        acts
    }

    fn record(&mut self, now: Instant, rules: &Rules) {
        self.windows = WindowPrimer::kept(&self.windows, &rules.starting);
        for &provider in &rules.starting {
            let reading = self.readings.get(&provider);
            let received = reading.map_or(now, |(_, at)| *at);
            let current: BTreeMap<String, &UsageWindow> = reading
                .into_iter()
                .flat_map(|(windows, _)| windows)
                .filter(|window| WindowPrimer::eligible(window, provider))
                .map(|window| (format!("{}|{}", provider.raw(), window.id), window))
                .collect();
            let last = self.governing(provider, rules);
            let known: Vec<String> = WindowPrimer::kept(&self.windows, &[provider])
                .into_keys()
                .chain(current.keys().cloned())
                .collect();
            for key in known {
                let row = current.get(&key).copied();
                self.windows
                    .entry(key)
                    .or_default()
                    .record(row, received, now, last.as_ref());
            }
        }
    }

    fn starts(
        &self,
        provider: ProviderId,
        now: Instant,
        zone: chrono_tz::Tz,
        rules: &Rules,
    ) -> BTreeMap<String, Instant> {
        let last = self.governing(provider, rules);
        WindowPrimer::kept(&self.windows, &[provider])
            .into_iter()
            .filter_map(|(key, window)| {
                let at = window.next_start(last.as_ref(), now, rules.hours, zone)?;
                Some((key, at))
            })
            .collect()
    }

    fn fire(&mut self, now: Instant, zone: chrono_tz::Tz, rules: &Rules, acts: &mut Vec<Act>) {
        for &provider in &rules.starting {
            if self.attempts.contains_key(&provider) {
                continue;
            }
            let starts = self.starts(provider, now, zone, rules);
            if !starts.values().any(|at| *at <= now) {
                continue;
            }
            let last = self.governing(provider, rules);
            let by_clock = starts.iter().filter(|(_, at)| **at <= now).any(|(key, _)| {
                self.windows.get(key).is_some_and(|window| {
                    window.due_by_clock(last.as_ref(), now, rules.hours, zone)
                })
            });
            let received = self.readings.get(&provider).map(|(_, at)| *at);
            if WindowPrimer::needs_fresh_reading(by_clock, received, now) {
                if self
                    .asked
                    .get(&provider)
                    .is_none_or(|at| (now - *at).num_seconds() >= REFRESH_RETRY_SECONDS)
                {
                    self.asked.insert(provider, now);
                    acts.push(Act::Read(provider));
                }
                continue;
            }
            self.asked.remove(&provider);
            if !WindowPrimer::take_due(&starts, now, &mut self.windows) {
                continue;
            }
            let revoked = Arc::new(AtomicBool::new(false));
            self.attempts.insert(provider, revoked.clone());
            acts.push(Act::Send {
                provider,
                at: now,
                revoked,
            });
        }
    }

    fn schedule(&mut self, now: Instant, zone: chrono_tz::Tz, rules: &Rules) {
        let soonest = rules
            .starting
            .iter()
            .filter(|provider| !self.attempts.contains_key(provider))
            .filter_map(|&provider| {
                let soonest = self
                    .starts(provider, now, zone, rules)
                    .into_values()
                    .min()?;
                Some(match self.asked.get(&provider) {
                    // Its answer brings the loop round; this covers none coming.
                    Some(asked) => {
                        soonest.max(*asked + chrono::TimeDelta::seconds(REFRESH_RETRY_SECONDS))
                    }
                    None => soonest,
                })
            })
            .min();
        self.wake = soonest.map(|soonest| {
            let least = soonest.max(now + chrono::TimeDelta::seconds(LEAST_WAIT));
            // Kept, or looking again and again would push it away for good.
            self.wake.map_or(least, |wake| wake.min(least)).max(soonest)
        });
    }

    /// An attempt is over. `outcome` is None when nothing was run. True when
    /// the start was no longer allowed by then: no notice and no new read.
    pub fn finished(
        &mut self,
        storage: &dyn Storage,
        provider: ProviderId,
        at: Instant,
        outcome: Option<PrimerOutcome>,
    ) -> bool {
        let cancelled = self
            .attempts
            .remove(&provider)
            .is_none_or(|revoked| revoked.load(Ordering::SeqCst));
        if let Some(outcome) = outcome {
            let run = SavedRun {
                at: at.timestamp_millis(),
                outcome: name(outcome).to_owned(),
            };
            self.saved.runs.insert(provider.raw().to_owned(), run);
            self.save(storage, false);
        }
        cancelled
    }

    /// `write` even when nothing changed, to find out that it can be.
    fn save(&mut self, storage: &dyn Storage, write: bool) -> bool {
        self.saved.resets = self
            .windows
            .iter()
            .filter_map(|(key, window)| Some((key.clone(), window.reset?)))
            .collect();
        let Ok(bytes) = serde_json::to_vec(&self.saved) else {
            return false;
        };
        // Nothing to keep yet, and no file to bring up to date.
        let held = storage.load(FILE);
        let empty = self.saved.resets.is_empty() && self.saved.runs.is_empty();
        if !write && (held.as_deref() == Some(&bytes[..]) || (held.is_none() && empty)) {
            return true;
        }
        storage.save(FILE, Some(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::Kind;
    use pulse_platform::replay::MemoryStorage;

    const UTC: chrono_tz::Tz = chrono_tz::UTC;

    /// Seconds after 2026-10-01 10:00 UTC.
    fn at(seconds: i64) -> Instant {
        Instant::from_timestamp(1_790_848_800 + seconds, 0).unwrap()
    }

    fn settings(on: bool) -> Settings {
        let mut settings = Settings::default();
        settings
            .entry(&AccountKey::primary(ProviderId::Codex))
            .enabled = true;
        settings.window_starter.codex = on;
        settings.window_starter.first_hour = Some(0);
        settings.window_starter.end_hour = Some(0);
        settings
    }

    fn reading(resets: Option<Instant>) -> ProviderUsage {
        let mut usage =
            ProviderUsage::new(AccountKey::primary(ProviderId::Codex), State::Live, None);
        usage.windows = vec![UsageWindow::new("five", Kind::FiveHour, 0., 18_000, resets)];
        usage
    }

    struct Rig {
        primer: Primer,
        storage: MemoryStorage,
        settings: Settings,
    }

    impl Rig {
        fn new() -> Self {
            let storage = MemoryStorage::default();
            Self {
                primer: Primer::load(&storage),
                storage,
                settings: settings(true),
            }
        }
        fn turn(&mut self, seconds: i64) -> Vec<Act> {
            let rules = Rules::of(&self.settings);
            self.primer.turn(&self.storage, at(seconds), UTC, &rules)
        }
        fn heard(&mut self, resets: Option<Instant>, seconds: i64) {
            self.primer.heard(&reading(resets), at(seconds));
        }
        fn finish(&mut self, seconds: i64, outcome: PrimerOutcome) -> bool {
            self.primer
                .finished(&self.storage, ProviderId::Codex, at(seconds), Some(outcome))
        }
    }

    fn sends(acts: &[Act]) -> usize {
        acts.iter()
            .filter(|act| matches!(act, Act::Send { .. }))
            .count()
    }

    #[test]
    fn off_or_unread_sends_nothing() {
        let mut rig = Rig::new();
        rig.settings = settings(false);
        rig.heard(None, 0);
        assert!(rig.turn(0).is_empty());
        assert!(rig.turn(600).is_empty());
        assert!(rig.primer.wake().is_none());
        assert!(rig.storage.load(FILE).is_none());

        // The switch is on and the account off.
        rig.settings = settings(true);
        rig.settings
            .entry(&AccountKey::primary(ProviderId::Codex))
            .enabled = false;
        assert!(rig.turn(1200).is_empty() && rig.primer.wake().is_none());

        // Unread, and a reading that is not live, say nothing.
        let mut rig = Rig::new();
        assert!(rig.turn(0).is_empty() && rig.primer.wake().is_none());
        let mut stale = reading(None);
        stale.state = State::Stale;
        rig.primer.heard(&stale, at(0));
        assert!(rig.turn(600).is_empty() && rig.primer.wake().is_none());
    }

    #[test]
    fn an_idle_window_is_started_once_after_a_minute() {
        let mut rig = Rig::new();
        rig.heard(None, 0);
        assert!(rig.turn(0).is_empty());
        assert_eq!(rig.primer.wake(), Some(at(60)));
        // Looking again in between does not push it away.
        assert!(rig.turn(30).is_empty());
        assert_eq!(rig.primer.wake(), Some(at(60)));
        assert_eq!(sends(&rig.turn(60)), 1);
        // Not while the attempt runs, and not after it on the same idle window.
        assert_eq!(sends(&rig.turn(3600)), 0);
        assert!(!rig.finish(60, PrimerOutcome::Sent));
        for later in [70, 400, 4000, 90_000] {
            rig.heard(None, later);
            assert_eq!(sends(&rig.turn(later)), 0);
            assert_eq!(sends(&rig.turn(later + 120)), 0);
        }
        // Nor after a restart.
        let mut again = Rig {
            primer: Primer::load(&rig.storage),
            ..rig
        };
        again.heard(None, 200_000);
        assert_eq!(sends(&again.turn(200_000)), 0);
        assert_eq!(sends(&again.turn(200_100)), 0);
    }

    #[test]
    fn a_reset_seen_coming_is_started_a_minute_after_it() {
        let mut rig = Rig::new();
        rig.heard(Some(at(1000)), 0);
        assert!(rig.turn(0).is_empty());
        assert_eq!(rig.primer.wake(), Some(at(1060)));
        // The row is gone from a later reading; the clock still rings.
        rig.primer.heard(
            &ProviderUsage::new(AccountKey::primary(ProviderId::Codex), State::Live, None),
            at(500),
        );
        assert!(rig.turn(500).is_empty());
        assert_eq!(sends(&rig.turn(1060)), 1);
    }

    #[test]
    fn a_failure_waits_for_a_later_reset_or_the_switch() {
        let mut rig = Rig::new();
        rig.heard(None, 0);
        rig.turn(0);
        assert_eq!(sends(&rig.turn(60)), 1);
        assert!(!rig.finish(60, PrimerOutcome::Failed));
        rig.heard(None, 500);
        assert_eq!(sends(&rig.turn(500)) + sends(&rig.turn(1000)), 0);
        assert!(rig.primer.wake().is_none());

        // A countdown seen afterwards, and past: one more.
        rig.heard(Some(at(2000)), 1100);
        rig.turn(1100);
        assert_eq!(sends(&rig.turn(2060)), 1);
        assert!(!rig.finish(2060, PrimerOutcome::TimedOut));

        // Turning the switch on again tries the idle window once more.
        rig.heard(None, 3000);
        assert_eq!(sends(&rig.turn(3000)) + sends(&rig.turn(3200)), 0);
        rig.settings
            .window_starter
            .armed_at
            .insert("codex".into(), at(3300).timestamp_millis());
        rig.heard(None, 3300);
        rig.turn(3300);
        assert_eq!(sends(&rig.turn(3360)), 1);
        assert_eq!(
            rig.primer
                .last_run(ProviderId::Codex)
                .map(|run| run.outcome),
            Some(PrimerOutcome::TimedOut)
        );
    }

    #[test]
    fn switching_off_revokes_and_the_late_result_is_still_kept() {
        let mut rig = Rig::new();
        rig.heard(None, 0);
        rig.turn(0);
        let acts = rig.turn(60);
        let Some(Act::Send { revoked, .. }) = acts.first() else {
            panic!("nothing was sent")
        };
        rig.settings.window_starter.codex = false;
        rig.turn(61);
        assert!(revoked.load(Ordering::SeqCst));
        // Back on while it runs: still the one attempt.
        rig.settings.window_starter.codex = true;
        rig.heard(None, 62);
        assert_eq!(sends(&rig.turn(62)) + sends(&rig.turn(300)), 0);
        assert!(rig.finish(60, PrimerOutcome::Sent));
        assert!(rig.primer.last_run(ProviderId::Codex).is_some());
        assert_eq!(sends(&rig.turn(301)) + sends(&rig.turn(400)), 0);
    }

    #[test]
    fn closed_hours_wait_and_an_old_reading_is_read_again() {
        let mut rig = Rig::new();
        rig.settings.window_starter.first_hour = Some(12);
        rig.settings.window_starter.end_hour = Some(14);
        rig.heard(None, 0);
        assert!(rig.turn(0).is_empty());
        // 12:00 is two hours on.
        assert_eq!(rig.primer.wake(), Some(at(7200)));
        let acts = rig.turn(7200);
        assert!(matches!(acts.as_slice(), [Act::Read(ProviderId::Codex)]));
        assert_eq!(rig.primer.wake(), Some(at(7260)));
        // No answer: asked again a minute on.
        assert!(matches!(rig.turn(7260).as_slice(), [Act::Read(_)]));
        rig.heard(None, 7270);
        rig.turn(7270);
        assert_eq!(sends(&rig.turn(7320)), 1);
    }

    #[test]
    fn nothing_is_sent_when_it_cannot_be_written_down() {
        struct Full;
        impl Storage for Full {
            fn load(&self, _: &str) -> Option<Vec<u8>> {
                None
            }
            fn save(&self, _: &str, _: Option<Vec<u8>>) -> bool {
                false
            }
        }
        let mut primer = Primer::load(&Full);
        let rules = Rules::of(&settings(true));
        primer.heard(&reading(None), at(0));
        primer.turn(&Full, at(0), UTC, &rules);
        assert_eq!(sends(&primer.turn(&Full, at(60), UTC, &rules)), 0);
    }
}
