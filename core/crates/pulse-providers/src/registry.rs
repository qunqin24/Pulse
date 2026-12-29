use crate::{UsageProvider, providers};
use pulse_model::ProviderId;

pub static ALL: &[&dyn UsageProvider] = &[
    &providers::abacus::Abacus,
    &providers::aixy::Aixy,
    &providers::alibaba_coding_plan::AlibabaCodingPlan,
    &providers::alibaba_token_plan::AlibabaTokenPlan,
    &providers::amp::Amp,
    &providers::antigravity::Antigravity,
    &providers::atlas_cloud::AtlasCloud,
    &providers::augment::Augment,
    &providers::bifrost::Bifrost,
    &providers::chutes::Chutes,
    &providers::claude_code::ClaudeCode,
    &providers::claw_router::ClawRouter,
    &providers::cline_pass::ClinePass,
    &providers::codebuff::Codebuff,
    &providers::codex::Codex,
    &providers::command_code::CommandCode,
    &providers::copilot::Copilot,
    &providers::cursor::Cursor,
    &providers::deep_infra::DeepInfra,
    &providers::deep_seek::DeepSeek,
    &providers::dev_pass::DevPass,
    &providers::devin::Devin,
    &providers::dim_agent::DimAgent,
    &providers::eleven_labs::ElevenLabs,
    &providers::factory::Factory,
    &providers::gemini::Gemini,
    &providers::git_kraken::GitKraken,
    &providers::glm_coding::GlmCoding,
    &providers::grok::Grok,
    &providers::grok_bot::GrokBot,
    &providers::helmcode::Helmcode,
    &providers::hugging_face::HuggingFace,
    &providers::hyper::Hyper,
    &providers::ibm_bob::IbmBob,
    &providers::jetbrains_ai::JetBrainsAI,
    &providers::kilo_code::KiloCode,
    &providers::kimi_code::KimiCode,
    &providers::kiro::Kiro,
    &providers::lite_llm::LiteLLM,
    &providers::llm_proxy::LLMProxy,
    &providers::long_cat::LongCat,
    &providers::manus::Manus,
    &providers::meshy::Meshy,
    &providers::minimax::MiniMax,
    &providers::mistral::Mistral,
    &providers::moonshot::Moonshot,
    &providers::muse::Muse,
    &providers::neuralwatt::Neuralwatt,
    &providers::new_api::NewAPI,
    &providers::notion_ai::NotionAI,
    &providers::nous_portal::NousPortal,
    &providers::ollama_cloud::OllamaCloud,
    &providers::omp_pass::OmpPass,
    &providers::open_ai_platform::OpenAIPlatform,
    &providers::open_code_go::OpenCodeGo,
    &providers::open_design::OpenDesign,
    &providers::perplexity::Perplexity,
    &providers::poe::Poe,
    &providers::qoder::Qoder,
    &providers::qwen_cloud::QwenCloud,
    &providers::raycast_ai::RaycastAI,
    &providers::replicate::Replicate,
    &providers::sakana::Sakana,
    &providers::silicon_flow::SiliconFlow,
    &providers::silicon_flow_china::SiliconFlowChina,
    &providers::step_fun::StepFun,
    &providers::sub2api::Sub2API,
    &providers::synthetic::Synthetic,
    &providers::t3_chat::T3Chat,
    &providers::tripo::Tripo,
    &providers::trusted_router::TrustedRouter,
    &providers::type_safe::TypeSafe,
    &providers::v0::V0,
    &providers::v2ex::V2ex,
    &providers::venice::Venice,
    &providers::vercel_ai_gateway::VercelAIGateway,
    &providers::volcengine::Volcengine,
    &providers::warp::Warp,
    &providers::windsurf::Windsurf,
    &providers::work_buddy::WorkBuddy,
    &providers::xai_api::XaiAPI,
    &providers::xiaomi_mimo::XiaomiMiMo,
    &providers::xkiro::XKiro,
    &providers::zai::Zai,
    &providers::zed::Zed,
    &providers::zen_mux::ZenMux,
    &providers::zoom_mate::ZoomMate,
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
        for id in [
            ProviderId::LiteLLM,
            ProviderId::Moonshot,
            ProviderId::Bifrost,
            ProviderId::LlmProxy,
            ProviderId::Sub2api,
            ProviderId::NewAPI,
        ] {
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

    #[test]
    fn routes_and_refresh_pacing() {
        use ProviderId::*;
        use UsageSource::*;
        assert_eq!(ALL.len(), 87);
        for &id in ProviderId::ALL {
            assert_eq!(lookup(id).is_some(), id != PulseExtension, "{id:?}");
        }
        let mut seen = std::collections::HashSet::new();
        for provider in ALL {
            let meta = provider.meta();
            assert!(seen.insert(meta.id), "{:?}", meta.id);
            assert_eq!(meta.routes.first(), Some(&Automatic), "{:?}", meta.id);
            if meta.reports_spendable_balance {
                assert!(!meta.watches_local_spending(), "{:?}", meta.id);
            }
        }
        // UsageSource.options includes fallbacks even for key-only replay.
        for id in [OpenCodeGo, DeepSeek] {
            assert_eq!(
                lookup(id).unwrap().meta().routes,
                [Automatic, ApiKey, BrowserSession]
            );
        }
        for id in [CommandCode, GlmCoding, Codebuff, HuggingFace, KiloCode] {
            assert_eq!(
                lookup(id).unwrap().meta().routes,
                [Automatic, ApiKey, SavedLogin]
            );
        }
        for id in [Devin, Volcengine] {
            assert_eq!(
                lookup(id).unwrap().meta().routes,
                [Automatic, Endpoint, Tooling]
            );
        }
        assert_eq!(
            lookup(GrokBot).unwrap().meta().routes,
            [Automatic, PulseSignIn, SavedLogin]
        );
        assert!(!lookup(V2ex).unwrap().meta().watches_local_spending());
        assert!(lookup(KimiCode).unwrap().meta().watches_local_spending());
    }
}
