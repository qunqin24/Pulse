//! Watches the tools on this computer: whether one is working, for the mark on
//! its ring, and when one last wrote something, so that automatic refresh asks
//! sooner while one is at work.
use crate::backend::Backend;
use pulse_engine::{
    agent_activity::{self, AgentActivity, Look, Written},
    usage_store::UsageStore,
};
use pulse_model::{Instant, ProviderId};
use pulse_native::folders::Watch;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::{sync::Notify, task::JoinHandle, time::sleep};

/// Seconds between two looks while nothing is going on. For the pace alone that
/// is often enough: it is used when the next refresh is scheduled, which is
/// never less than two minutes away.
const LOOK_EVERY: i64 = 30;
/// The Mac's two seconds, while a turn may be in flight. A session file kept
/// open is not reported as written until Windows gets round to it, so it is
/// asked about.
const LIVELY: Duration = Duration::from_secs(2);

/// What is watched, and what for.
#[derive(Clone, Default, PartialEq)]
struct Ask {
    providers: HashSet<ProviderId>,
    /// The mark is shown, so the turns are followed as well.
    marks: bool,
}

#[derive(Default)]
struct Shared {
    look: Mutex<Look>,
    written: Mutex<Written>,
    wake: Notify,
    /// When each provider's turn was last seen to end.
    finished: Mutex<HashMap<ProviderId, Instant>>,
}

fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
pub struct Watcher {
    asked: Ask,
    shared: Arc<Shared>,
    task: Option<JoinHandle<()>>,
    looked_at: Option<Instant>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Watcher {
    fn stop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        // What an old look still finds goes nowhere.
        self.shared = Arc::default();
        self.looked_at = None;
    }

    pub fn is_working(&self, provider: ProviderId) -> bool {
        lock(&self.shared.look).working.contains(&provider)
    }

    /// Whether a turn ended in the last six seconds, which the robot in a
    /// ring nods at. Only one seen here: stopping to watch is no finish.
    pub fn just_finished(&self, provider: ProviderId, now: Instant) -> bool {
        lock(&self.shared.finished)
            .get(&provider)
            .is_some_and(|at| (0..=6_000).contains(&(now - *at).num_milliseconds()))
    }

    /// Called at every turn of the service's loop. `fixed` is an interval the
    /// user chose, which no activity changes, and `marks` whether the ring may
    /// show who is working. With neither, nothing is looked at.
    pub fn turn(
        &mut self,
        backend: &Arc<dyn Backend>,
        store: &mut UsageStore,
        fixed: bool,
        marks: bool,
        done: &Arc<Notify>,
    ) {
        let providers: HashSet<ProviderId> = store
            .settings()
            .shown_accounts()
            .into_iter()
            .map(|account| account.provider)
            .filter(|provider| (marks || !fixed) && agent_activity::is_watched(*provider))
            .collect();
        let ask = Ask { providers, marks };
        if ask != self.asked {
            self.stop();
            self.asked = ask;
            if !self.asked.providers.is_empty() {
                self.task = Some(tokio::spawn(follow(
                    backend.clone(),
                    self.asked.clone(),
                    self.shared.clone(),
                    done.clone(),
                )));
            }
        }
        let now = backend.clock().now();
        // The computer may have slept, or its clock been set.
        if self
            .looked_at
            .is_none_or(|at| (now - at).num_seconds().abs() >= LOOK_EVERY)
        {
            self.looked_at = Some(now);
            self.shared.wake.notify_one();
        }
        let last = lock(&self.shared.look).last_write;
        store.note_agent_activity(if fixed { None } else { last });
    }
}

/// The folders that are being watched.
#[derive(Default)]
struct Folders {
    watched: Vec<(PathBuf, Watch)>,
    walked: Option<std::time::Instant>,
}

impl Folders {
    /// Watches what has appeared since, and says what there is to look at.
    fn turn(
        &mut self,
        backend: &dyn Backend,
        roots: &[PathBuf],
        exists: impl Fn(&Path) -> bool,
        shared: &Arc<Shared>,
    ) -> Written {
        self.watched.retain(|(_, watch)| !watch.is_over());
        let mut blind = false;
        let mut new = false;
        for root in roots {
            if self.watched.iter().any(|(known, _)| known == root) || !exists(root) {
                continue;
            }
            let shared = shared.clone();
            let tell = move |paths: Option<Vec<PathBuf>>| note(&shared, paths);
            match backend.watch(root, Box::new(tell)) {
                Some(watch) => {
                    self.watched.push((root.clone(), watch));
                    new = true;
                }
                None => blind = true,
            }
        }
        let mut written = std::mem::take(&mut *lock(&shared.written));
        let due = self
            .walked
            .is_none_or(|at| at.elapsed().as_secs() >= LOOK_EVERY as u64);
        written.walk |= new || (blind && due);
        if written.walk {
            self.walked = Some(std::time::Instant::now());
        }
        written
    }
}

/// Only what may be a session counts: these folders hold much else.
fn note(shared: &Shared, paths: Option<Vec<PathBuf>>) {
    {
        let mut written = lock(&shared.written);
        match paths {
            None => written.walk = true,
            Some(paths) => {
                let before = written.paths.len();
                for path in paths {
                    let session = path.extension().is_some_and(|kind| kind == "jsonl");
                    if session && !written.paths.contains(&path) {
                        written.paths.push(path);
                    }
                }
                if written.paths.len() == before {
                    return;
                }
            }
        }
    }
    shared.wake.notify_one();
}

/// Looks until it is aborted, and wakes the service when who is working has
/// changed. While nothing is written it only looks once in `LOOK_EVERY`.
async fn follow(backend: Arc<dyn Backend>, ask: Ask, shared: Arc<Shared>, done: Arc<Notify>) {
    let Some((files, paths)) = backend.agent_files() else {
        return;
    };
    let roots: Vec<PathBuf> = ask
        .providers
        .iter()
        .filter_map(|provider| agent_activity::folder(paths.as_ref(), *provider))
        .collect();
    let mut kept = (AgentActivity::default(), Folders::default());
    let mut first = true;
    let backend_now = backend.clock();
    loop {
        let (backend, files, paths) = (backend.clone(), files.clone(), paths.clone());
        let (ask, roots, found) = (ask.clone(), roots.clone(), shared.clone());
        let look = tokio::task::spawn_blocking(move || {
            let written = if ask.marks {
                let exists = |root: &Path| files.exists(root);
                kept.1.turn(backend.as_ref(), &roots, exists, &found)
            } else {
                Written::default()
            };
            let now = backend.clock().now();
            let look = kept.0.look(
                files.as_ref(),
                paths.as_ref(),
                &ask.providers,
                &written,
                ask.marks,
                now,
            );
            (kept, look)
        });
        let Ok((back, look)) = look.await else {
            return;
        };
        kept = back;
        let lively = look.lively && ask.marks;
        let changed = {
            let mut held = lock(&shared.look);
            let changed = held.working != look.working;
            let now = backend_now.now();
            let mut finished = lock(&shared.finished);
            for provider in held.working.difference(&look.working) {
                finished.insert(*provider, now);
            }
            *held = look;
            changed
        };
        if changed || std::mem::take(&mut first) {
            done.notify_one();
        }
        sleep(LIVELY).await;
        if !lively {
            tokio::select! {
                () = shared.wake.notified() => {}
                () = sleep(Duration::from_secs(LOOK_EVERY as u64)) => {}
            }
        }
    }
}
