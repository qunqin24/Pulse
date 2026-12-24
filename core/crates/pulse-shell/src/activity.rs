//! Tells the store when a tool on this computer last wrote something, so that
//! automatic refresh asks sooner while one is at work.
use crate::backend::Backend;
use pulse_engine::{
    agent_activity::{self, AgentActivity},
    usage_store::UsageStore,
};
use pulse_model::{Instant, ProviderId};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::sync::Notify;

/// Seconds between two looks. The answer is only used when the next refresh is
/// scheduled, which is never less than two minutes away, so the Mac's two
/// seconds (for its activity mark) are not needed.
const LOOK_EVERY: i64 = 30;

type Found = Arc<Mutex<Option<(AgentActivity, Option<Instant>)>>>;

pub struct Watcher {
    /// Away while a look is under way.
    watch: Option<AgentActivity>,
    found: Found,
    asked: HashSet<ProviderId>,
    looked_at: Option<Instant>,
}

impl Default for Watcher {
    fn default() -> Self {
        Self {
            watch: Some(AgentActivity::default()),
            found: Found::default(),
            asked: HashSet::new(),
            looked_at: None,
        }
    }
}

impl Watcher {
    /// Called at every turn of the service's loop; the files are looked at on a
    /// thread of their own. `fixed` is an interval the user chose, which no
    /// activity changes, so then nothing is looked at.
    pub fn turn(
        &mut self,
        backend: &dyn Backend,
        store: &mut UsageStore,
        fixed: bool,
        now: Instant,
        done: &Arc<Notify>,
    ) {
        let providers: HashSet<ProviderId> = store
            .settings()
            .shown_accounts()
            .into_iter()
            .map(|account| account.provider)
            .filter(|provider| !fixed && agent_activity::is_watched(*provider))
            .collect();
        let found = self
            .found
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some((watch, at)) = found {
            self.watch = Some(watch);
            // An answer about another choice of providers is out of date.
            if providers == self.asked {
                store.note_agent_activity(at);
            }
        }
        if providers.is_empty() {
            store.note_agent_activity(None);
            self.asked.clear();
            self.looked_at = None;
            return;
        }
        let due = providers != self.asked
            || self
                .looked_at
                .is_none_or(|at| (now - at).num_seconds().abs() >= LOOK_EVERY);
        if !due {
            return;
        }
        let Some((files, paths)) = backend.agent_files() else {
            return;
        };
        let Some(mut watch) = self.watch.take() else {
            return;
        };
        self.asked.clone_from(&providers);
        self.looked_at = Some(now);
        let (found, done) = (self.found.clone(), done.clone());
        tokio::task::spawn_blocking(move || {
            let at = watch.last_write(files.as_ref(), paths.as_ref(), &providers, now);
            *found.lock().unwrap_or_else(PoisonError::into_inner) = Some((watch, at));
            done.notify_one();
        });
    }
}
