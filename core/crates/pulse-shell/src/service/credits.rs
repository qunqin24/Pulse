//! Asks for Qoder's credit history while its page is open: on opening, on
//! Refresh and after the sign-in changes, never on a timer.
use super::{Core, lock};
use crate::credits::{CreditsView, Read};
use crate::view::Teller;
use pulse_model::{AccountKey, ProviderId};
use pulse_providers::QoderCreditDays;
use std::sync::{Arc, Mutex};

pub(super) const REFRESH: &str = "creditsRefresh";

#[derive(Default)]
enum State {
    #[default]
    Unasked,
    Reading,
    NoSession,
    Read(Option<QoderCreditDays>),
}

#[derive(Default)]
struct Held {
    state: State,
    /// Counts the reads, so that a late answer for another is dropped.
    turn: u64,
}

#[derive(Default)]
pub(super) struct Credits(Arc<Mutex<Held>>);

impl Credits {
    pub(super) fn forget(&self) {
        let mut held = lock(&self.0);
        held.turn += 1;
        held.state = State::Unasked;
    }
}

fn qoder() -> AccountKey {
    AccountKey::primary(ProviderId::Qoder)
}

impl Core {
    pub(super) fn look_at_credits(&mut self) {
        let account = qoder();
        if self.insight.watched() != Some(&account) || !self.backend.settings().is_enabled(&account)
        {
            // Read again when the page is opened again.
            if !matches!(lock(&self.credits.0).state, State::Unasked) {
                self.credits.forget();
            }
            return;
        }
        let mut held = lock(&self.credits.0);
        if !matches!(held.state, State::Unasked) {
            return;
        }
        if !self.backend.has_key(&account) {
            held.state = State::NoSession;
            return;
        }
        held.state = State::Reading;
        let turn = held.turn;
        drop(held);
        let read = tokio::spawn(self.backend.clone().qoder_credits());
        let (shared, done) = (self.credits.0.clone(), self.done.clone());
        tokio::spawn(async move {
            let days = read.await.ok().flatten();
            let mut held = lock(&shared);
            if held.turn == turn {
                held.state = State::Read(days);
                done.notify_one();
            }
        });
    }

    pub(super) fn credits_view(
        &self,
        account: &AccountKey,
        teller: &Teller,
    ) -> Option<CreditsView> {
        if *account != qoder() || !self.backend.settings().is_enabled(account) {
            return None;
        }
        let held = lock(&self.credits.0);
        Some(teller.credits(match &held.state {
            State::Unasked | State::Reading => Read::Reading,
            State::NoSession => Read::NoSession,
            State::Read(None) => Read::Failed,
            State::Read(Some(days)) => Read::Days(days),
        }))
    }
}
