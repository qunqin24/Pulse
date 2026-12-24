//! Looks up in this computer's records what `ElsewhereWatch` asks about.
use crate::backend::Backend;
use pulse_engine::elsewhere_watch::{ElsewhereWatch, Question};
use pulse_model::{Instant, ProviderUsage};
use pulse_platform::Storage;
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::sync::Notify;

type Answers = Arc<Mutex<Vec<(Question, f64, f64)>>>;

pub struct Elsewhere {
    watch: ElsewhereWatch,
    answers: Answers,
}

impl Elsewhere {
    pub fn load(storage: &dyn Storage, now: Instant) -> Self {
        Self {
            watch: ElsewhereWatch::load(storage, now),
            answers: Answers::default(),
        }
    }

    /// `may_read` is false while the user keeps Pulse out of the local records.
    pub fn observe(
        &mut self,
        backend: &Arc<dyn Backend>,
        reading: &ProviderUsage,
        may_read: bool,
        now: Instant,
        done: &Arc<Notify>,
    ) {
        for question in self.watch.observe(reading, now) {
            if !may_read {
                continue;
            }
            let read = tokio::spawn(backend.clone().ledger(question.provider));
            let (answers, done) = (self.answers.clone(), done.clone());
            tokio::spawn(async move {
                // Records that could not be read are no evidence either way.
                let Ok(Some(ledger)) = read.await else {
                    return;
                };
                let cost = ledger.cost(question.from, question.to);
                let tokens = ledger.tokens(question.from, question.to);
                answers
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((question, cost, tokens));
                done.notify_one();
            });
        }
    }

    /// Takes in what has been looked up since the last time.
    pub fn settle(&mut self, storage: &dyn Storage, now: Instant) {
        let answers =
            std::mem::take(&mut *self.answers.lock().unwrap_or_else(PoisonError::into_inner));
        for (question, cost, tokens) in answers {
            self.watch.answer(question, cost, tokens, storage, now);
        }
    }

    pub fn forget(&mut self, account: &pulse_model::AccountKey, storage: &dyn Storage) {
        self.watch.forget(account, storage);
    }

    /// The windows that take no value estimate.
    pub fn marked(&self, usage: &ProviderUsage) -> BTreeSet<String> {
        usage
            .windows
            .iter()
            .filter(|window| self.watch.used_elsewhere(window, &usage.account))
            .map(|window| window.id.clone())
            .collect()
    }
}
