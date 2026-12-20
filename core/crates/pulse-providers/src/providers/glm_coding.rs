use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, providers::zai};
use async_trait::async_trait;
use pulse_model::{ProviderId, ProviderUsage, UsageSource};

pub struct GlmCoding;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::GlmCoding,
    display_name: "Zhipu",
    billing: Billing::Subscription,
    icon_resource: "zai",
    credential: Credential::ApiKey { optional: false },
    brand_colour: Some(0x3A7BF7),
    routes: &[
        UsageSource::Automatic,
        UsageSource::ApiKey,
        UsageSource::SavedLogin,
    ],
    sites: &[],
    setup_slug: "zai",
    discovery_paths: &[
        ".coding-relay/glm-api-key",
        ".config/bigmodel/api_key",
        ".config/zhipu/api_key",
    ],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

#[async_trait]
impl UsageProvider for GlmCoding {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        zai::fetch(ctx, ProviderId::GlmCoding).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::UsageProvider;
    use crate::providers::zai::Zai;

    // ZaiErrorTests.namesDisambiguate, ZhipuProviderTests.bothStorefrontsShareTheZaiMark
    #[test]
    fn metadata() {
        assert_eq!(META.display_name, "Zhipu");
        assert_eq!(META.id, ProviderId::GlmCoding);
        assert_eq!(META.icon_resource, Zai.meta().icon_resource);
    }
}
