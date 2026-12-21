//! A ring for an account that reports money and no allowance.
use crate::{
    AccountKey, BalanceDenominator, Estimate, Instant, Kind, ProviderId, ProviderUsage, State,
    UsageWindow,
};
use pulse_providers::{BalanceBasis, DeepSeekBaseline, DeepSeekMark};
use std::collections::BTreeMap;

pub struct BalanceRing;

impl BalanceRing {
    pub fn window(
        balance: f64,
        currency: &str,
        basis: BalanceBasis,
        budget: Option<f64>,
        peak: f64,
        is_exhausted: bool,
    ) -> Option<UsageWindow> {
        let measured: Option<(f64, Estimate, f64)> = match basis {
            BalanceBasis::BalanceOnly => None,
            BalanceBasis::SinceTopUp => DeepSeekBaseline::used_fraction(balance, peak)
                .map(|f| (f, Estimate::SinceTopUp, peak)),
            BalanceBasis::Budget => budget.and_then(|budget| {
                if budget.is_finite() && budget > 0. {
                    let raw = (budget - balance) / budget;
                    let fraction = if raw < 0. {
                        0.
                    } else if raw > 1. {
                        1.
                    } else {
                        raw
                    };
                    Some((fraction, Estimate::YourBudget, budget))
                } else {
                    None
                }
            }),
        };
        let (fraction, estimate, denominator) = measured?;
        let mut window = UsageWindow::new(
            "balance",
            Kind::Balance,
            fraction,
            30 * 86_400,
            None,
        );
        window.reports_length = false;
        window.estimate = Some(estimate);
        window.is_exhausted = is_exhausted;
        window.balance_denominator = Some(BalanceDenominator {
            amount: denominator,
            currency: currency.to_owned(),
        });
        Some(window)
    }

    pub fn applying(
        basis: BalanceBasis,
        budget: Option<f64>,
        usage: &ProviderUsage,
        baselines: &mut BalanceBaselines,
        now: Instant,
    ) -> ProviderUsage {
        if usage.state != State::Live
            || !usage.windows.is_empty()
            || usage.credit_remaining.is_none()
        {
            return usage.clone();
        }
        let Some(money) = &usage.credit_remaining else {
            return usage.clone();
        };
        let mark = baselines.advance(
            &usage.account,
            &money.currency,
            money.amount,
            now,
        );
        let Some(window) = Self::window(
            money.amount,
            &money.currency,
            basis,
            budget,
            mark.peak,
            usage.balance_exhausted,
        ) else {
            return usage.clone();
        };
        let mut ringed = usage.clone();
        ringed.windows = vec![window];
        ringed
    }
}

/// The watched peaks behind "since top-up", one mark per account and currency.
#[derive(Clone, Debug, Default)]
pub struct BalanceBaselines {
    pub marks: BTreeMap<String, DeepSeekMark>,
}

impl BalanceBaselines {
    pub fn new() -> Self {
        Self::default()
    }

    fn key(account: &AccountKey, currency: &str) -> String {
        if account == &AccountKey::primary(ProviderId::DeepSeek) {
            currency.to_owned()
        } else {
            format!("{}|{}", account.id(), currency)
        }
    }

    pub fn advance(
        &mut self,
        account: &AccountKey,
        currency: &str,
        balance: f64,
        at: Instant,
    ) -> DeepSeekMark {
        let key = Self::key(account, currency);
        let mark = DeepSeekBaseline::advanced(self.marks.get(&key).cloned(), balance, at);
        if self.marks.get(&key) != Some(&mark) {
            self.marks.insert(key, mark.clone());
        }
        mark
    }

    pub fn forget(&mut self, account: &AccountKey) {
        if account == &AccountKey::primary(ProviderId::DeepSeek) {
            self.marks.clear();
            return;
        }
        let prefix = format!("{}|", account.id());
        self.marks.retain(|key, _| !key.starts_with(&prefix));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CreditAmount, ProviderUsage};

    // BalanceRingTests and BalanceRingSpentTests, original expectations.
    fn start() -> Instant {
        Instant::from_timestamp(1_800_000_000, 0).unwrap()
    }

    fn account() -> AccountKey {
        AccountKey::primary(ProviderId::Moonshot)
    }

    fn balance(amount: f64, currency: &str) -> ProviderUsage {
        let mut usage = ProviderUsage::new(account(), State::Live, Some(start()));
        usage.credit_remaining = Some(CreditAmount {
            amount,
            currency: currency.into(),
        });
        usage
    }

    // BalanceRingTests.sinceTopUp
    #[test]
    fn since_top_up() {
        let mut baselines = BalanceBaselines::new();
        let first = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(100., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(first.windows.first().unwrap().used_fraction, 0.);
        assert_eq!(first.windows.first().unwrap().estimate, Some(Estimate::SinceTopUp));
        assert!(!first.windows.first().unwrap().reports_length);
        let spent = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(25., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(spent.windows.first().unwrap().used_fraction, 0.75);
        let topped = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(200., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(topped.windows.first().unwrap().used_fraction, 0.);
    }

    // BalanceRingTests.perCurrency
    #[test]
    fn per_currency() {
        let mut baselines = BalanceBaselines::new();
        let _ = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(1000., "CNY"),
            &mut baselines,
            start(),
        );
        let usd = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(10., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(usd.windows.first().unwrap().used_fraction, 0.);
    }

    // BalanceRingTests.budget
    #[test]
    fn budget() {
        let mut baselines = BalanceBaselines::new();
        let ringed = BalanceRing::applying(
            BalanceBasis::Budget,
            Some(50.),
            &balance(20., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(ringed.windows.first().unwrap().used_fraction, 0.6);
        assert_eq!(
            ringed.windows.first().unwrap().estimate,
            Some(Estimate::YourBudget)
        );
        for missing in [None, Some(0.), Some(-5.), Some(f64::INFINITY)] {
            let out = BalanceRing::applying(
                BalanceBasis::Budget,
                missing,
                &balance(20., "USD"),
                &mut baselines,
                start(),
            );
            assert!(out.windows.is_empty());
        }
    }

    // BalanceRingTests.balanceOnly
    #[test]
    fn balance_only() {
        let mut baselines = BalanceBaselines::new();
        let only = BalanceRing::applying(
            BalanceBasis::BalanceOnly,
            None,
            &balance(80., "USD"),
            &mut baselines,
            start(),
        );
        assert!(only.windows.is_empty());
        let later = BalanceRing::applying(
            BalanceBasis::SinceTopUp,
            None,
            &balance(40., "USD"),
            &mut baselines,
            start(),
        );
        assert_eq!(later.windows.first().unwrap().used_fraction, 0.5);
    }

    // BalanceRingTests.untouched
    #[test]
    fn untouched() {
        let mut baselines = BalanceBaselines::new();
        let mut limited = balance(10., "USD");
        limited.windows = vec![UsageWindow::new("w", Kind::Monthly, 0.2, 30 * 86_400, None)];
        assert!(
            BalanceRing::applying(
                BalanceBasis::SinceTopUp,
                None,
                &limited,
                &mut baselines,
                start()
            ) == limited
        );
        let failed = ProviderUsage::unavailable(
            account(),
            crate::Unavailability::Unreachable,
        );
        assert!(
            BalanceRing::applying(
                BalanceBasis::SinceTopUp,
                None,
                &failed,
                &mut baselines,
                start()
            ) == failed
        );
    }

    // BalanceRingSpentTests.zeroIsNotSpent
    #[test]
    fn zero_is_not_spent() {
        let mut baselines = BalanceBaselines::new();
        for amount in [0., -12.5] {
            let mut usage = ProviderUsage::new(account(), State::Live, None);
            usage.credit_remaining = Some(CreditAmount {
                amount,
                currency: "USD".into(),
            });
            let ringed = BalanceRing::applying(
                BalanceBasis::Budget,
                Some(10.),
                &usage,
                &mut baselines,
                start(),
            );
            let window = ringed.windows.first().unwrap();
            assert_eq!(window.used_fraction, 1.);
            assert!(!window.is_exhausted);
        }
    }

    // BalanceRingTests.perAccountSettings: key separation for DeepSeek marks.
    #[test]
    fn per_account_marks() {
        let mut baselines = BalanceBaselines::new();
        let deepseek = AccountKey::primary(ProviderId::DeepSeek);
        let _ = baselines.advance(&deepseek, "USD", 100., start());
        let other = AccountKey::primary(ProviderId::Moonshot);
        let mark = baselines.advance(&other, "USD", 10., start());
        assert_eq!(mark.peak, 10.);
        baselines.forget(&other);
        assert!(baselines.marks.contains_key("USD"));
        baselines.forget(&deepseek);
        assert!(baselines.marks.is_empty());
    }
}
