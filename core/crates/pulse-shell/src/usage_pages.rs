//! Each provider's own page for an account's usage or billing, where one is
//! known. The Mac's list is `UsagePages.swift`, and a test keeps the two the
//! same. Only pages a person opens to look at usage are listed: a provider
//! missing here gets no button, not a guessed link.
use pulse_model::ProviderId;

const PAGES: [(ProviderId, &str); 22] = [
    (ProviderId::ClaudeCode, "https://claude.ai/settings/usage"),
    (
        ProviderId::Codex,
        "https://chatgpt.com/codex/settings/usage",
    ),
    (ProviderId::Cursor, "https://cursor.com/dashboard?tab=usage"),
    (ProviderId::Copilot, "https://github.com/settings/copilot"),
    (ProviderId::DeepSeek, "https://platform.deepseek.com/usage"),
    (
        ProviderId::OpenAIPlatform,
        "https://platform.openai.com/usage",
    ),
    (ProviderId::KimiCode, "https://www.kimi.com/code/console"),
    (ProviderId::OllamaCloud, "https://ollama.com/settings"),
    (
        ProviderId::XiaomiMiMo,
        "https://mimo.mi.com/platform/console/plan-manage",
    ),
    (
        ProviderId::Replicate,
        "https://replicate.com/account/billing",
    ),
    (
        ProviderId::QwenCloud,
        "https://home.qwencloud.com/billing/subscription/token-plan-individual",
    ),
    (
        ProviderId::Perplexity,
        "https://www.perplexity.ai/account/usage",
    ),
    (
        ProviderId::GitKraken,
        "https://gitkraken.dev/account#ai-usage",
    ),
    (
        ProviderId::Neuralwatt,
        "https://portal.neuralwatt.com/dashboard",
    ),
    (ProviderId::Amp, "https://ampcode.com/settings"),
    (
        ProviderId::TypeSafe,
        "https://console.typesafe.ai/settings/billing",
    ),
    (
        ProviderId::Mistral,
        "https://admin.mistral.ai/organization/usage",
    ),
    (ProviderId::XaiAPI, "https://console.x.ai"),
    (
        ProviderId::WorkBuddy,
        "https://www.workbuddy.cn/profile/plans-usage",
    ),
    (
        ProviderId::SiliconFlowChina,
        "https://cloud.siliconflow.cn/me/expensebill",
    ),
    (ProviderId::Muse, "https://muse.ai/subscriptions"),
    (ProviderId::OmpPass, "https://cloud.stencil.so/usage"),
];

pub fn of(provider: ProviderId) -> Option<&'static str> {
    PAGES
        .iter()
        .find(|(listed, _)| *listed == provider)
        .map(|(_, page)| *page)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Mac's list, by the provider's raw name. A page kept beside its
    /// service is only named there, so its address is not compared.
    #[test]
    fn the_mac_lists_the_same_pages() {
        let swift = include_str!("../../../../Sources/Pulse/Providers/UsagePages.swift");
        let list = swift
            .split("usagePages: [Provider: String] = [")
            .nth(1)
            .unwrap();
        let mut listed = Vec::new();
        for line in list.split("\n    ]").next().unwrap().lines() {
            let Some((name, page)) = line.trim().split_once(": ") else {
                continue;
            };
            let name = name.trim_start_matches('.').to_lowercase();
            let provider = PAGES
                .iter()
                .find(|(provider, _)| format!("{provider:?}").to_lowercase() == name)
                .unwrap_or_else(|| panic!("{name} is missing"));
            if let Some(address) = page.trim_end_matches(',').strip_prefix('"') {
                assert_eq!(provider.1, address.trim_end_matches('"'));
            }
            listed.push(name);
        }
        assert_eq!(listed.len(), PAGES.len());
    }
}
