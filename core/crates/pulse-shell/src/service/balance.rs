//! What the ring of an account that reports only money measures against: the
//! Mac's "Ring measures" and "Full tank". Three choices, because a full
//! balance is one Pulse saw, one the user names, or none (`BalanceRing`).
use super::Core;
use crate::options::{self, ChoiceView, Kind, OptionView};
use pulse_model::{AccountKey, Estimate, ProviderId, ProviderUsage};
use pulse_native::settings::Account;
use pulse_providers::{BalanceBasis, Billing, registry};

pub(super) const BASIS: &str = "balanceBasis";
pub(super) const BUDGET: &str = "balanceBudget";

fn named(raw: &str) -> Option<BalanceBasis> {
    BalanceBasis::ALL
        .into_iter()
        .find(|basis| basis.raw() == raw)
}

fn says(basis: BalanceBasis) -> (&'static str, &'static str) {
    match basis {
        BalanceBasis::SinceTopUp => (
            "Since top-up",
            "How much of the balance Pulse last saw you top up to is gone.",
        ),
        BalanceBasis::BalanceOnly => (
            "Balance only",
            "The money left, with no ring. There is no allowance to measure against.",
        ),
        BalanceBasis::Budget => ("My budget", "How much of the figure you set is gone."),
    }
}

/// Whether the account's ring is about its balance. One whose reading has
/// limits of its own draws those, and a choice here would change nothing.
fn rings_a_balance(account: &AccountKey, usage: Option<&ProviderUsage>) -> bool {
    let takes_ring = matches!(
        account.provider,
        ProviderId::PulseExtension | ProviderId::XiaomiMiMo
    ) || registry::lookup(account.provider)
        .is_some_and(|provider| matches!(provider.meta().billing, Billing::Api));
    takes_ring
        && usage.is_none_or(|usage| {
            usage.windows.iter().all(|window| {
                matches!(
                    window.estimate,
                    Some(Estimate::SinceTopUp | Estimate::YourBudget)
                )
            })
        })
}

impl Core {
    pub(super) fn balance_rows(
        &self,
        account: &AccountKey,
        entry: Option<&Account>,
        readings: &[(ProviderUsage, Option<String>)],
    ) -> Vec<OptionView> {
        let usage = readings
            .iter()
            .map(|(usage, _)| usage)
            .find(|usage| usage.account == *account);
        if !rings_a_balance(account, usage) {
            return Vec::new();
        }
        let basis = entry
            .and_then(|entry| named(entry.balance_basis.as_deref()?))
            .unwrap_or_default();
        let mut rows = vec![OptionView {
            note: Some(self.words.say(says(basis).1)),
            value: basis.raw().into(),
            choices: BalanceBasis::ALL
                .map(|basis| ChoiceView {
                    id: basis.raw().into(),
                    name: self.words.say(says(basis).0),
                })
                .into(),
            ..self.row(account, Kind::Choice, BASIS, "ruler", "Ring measures")
        }];
        if basis == BalanceBasis::Budget {
            rows.push(OptionView {
                note: Some(self.words.say("The balance the ring counts as full.")),
                value: entry
                    .and_then(|entry| entry.balance_budget)
                    .map(|figure| figure.to_string())
                    .unwrap_or_default(),
                ..self.row(account, Kind::Text, BUDGET, "fuel", "Full tank")
            });
        }
        rows
    }

    /// False when it could not be saved.
    pub(super) fn choose_basis(&mut self, account: &AccountKey, value: &str) -> bool {
        let Some(basis) = named(value) else {
            return true;
        };
        let done = self.backend.change(account, &|entry| {
            entry.balance_basis =
                (basis != BalanceBasis::default()).then(|| basis.raw().to_owned());
        });
        if done {
            self.store.set_balance_basis(basis, account);
        }
        done
    }

    /// Anything that is not an amount clears it, and the ring goes with it.
    pub(super) fn choose_budget(&mut self, account: &AccountKey, value: &str) -> bool {
        let figure = options::money(value);
        let done = self
            .backend
            .change(account, &|entry| entry.balance_budget = figure);
        if done {
            self.store.set_balance_budget(figure, account);
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::UsageWindow;

    #[test]
    fn an_account_with_limits_of_its_own_has_nothing_to_choose() {
        let account = AccountKey::primary(ProviderId::DeepSeek);
        let now = chrono::Utc::now();
        let mut usage = ProviderUsage::new(account.clone(), pulse_model::State::Live, Some(now));
        assert!(rings_a_balance(&account, Some(&usage)));
        assert!(rings_a_balance(&account, None));
        let codex = AccountKey::primary(ProviderId::Codex);
        assert!(!rings_a_balance(&codex, None));
        let kind = pulse_model::Kind::Weekly;
        usage.windows = vec![UsageWindow::new("week", kind, 0.5, 604_800, None)];
        assert!(!rings_a_balance(&account, Some(&usage)));
        usage.windows[0].estimate = Some(Estimate::YourBudget);
        assert!(rings_a_balance(&account, Some(&usage)));
    }
}
