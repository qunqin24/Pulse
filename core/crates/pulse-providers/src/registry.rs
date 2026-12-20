use crate::{UsageProvider, providers};
use pulse_model::ProviderId;

pub static ALL: &[&dyn UsageProvider] = &[
    &providers::ibm_bob::IbmBob,
    &providers::kilo_code::KiloCode,
    &providers::lite_llm::LiteLLM,
    &providers::moonshot::Moonshot,
    &providers::neuralwatt::Neuralwatt,
    &providers::open_ai_platform::OpenAIPlatform,
    &providers::open_code_go::OpenCodeGo,
    &providers::synthetic::Synthetic,
    &providers::trusted_router::TrustedRouter,
    &providers::venice::Venice,
    &providers::warp::Warp,
];

pub fn lookup(id: ProviderId) -> Option<&'static dyn UsageProvider> {
    ALL.iter().copied().find(|p| p.meta().id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Billing, Credential};
    use pulse_model::{AccountKey, ProviderUsage, Unavailability, UsageSource};

    // BillingTests.kinds, BillingTests.apiBalances, ProviderProfileContractTests.profileContract
    #[test]
    fn profile_contract() {
        for id in [ProviderId::LiteLLM, ProviderId::Moonshot] {
            let meta = lookup(id).unwrap().meta();
            assert!(matches!(meta.billing, Billing::Api));
            assert_eq!(meta.routes, [UsageSource::Automatic]);
            let usage =
                ProviderUsage::unavailable(AccountKey::primary(id), Unavailability::Loading);
            assert_eq!(
                usage.requires_scope_match(),
                matches!(meta.credential, Credential::KeyAndAddress)
            );
        }
        assert!(
            lookup(ProviderId::Moonshot)
                .unwrap()
                .meta()
                .reports_spendable_balance
        );
    }
}
