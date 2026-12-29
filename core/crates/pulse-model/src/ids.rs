use serde::{Deserialize, Serialize};
use std::str::FromStr;

macro_rules! providers {
    ($($name:ident => $raw:literal),+ $(,)?) => {
        #[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,Serialize,Deserialize)]
        pub enum ProviderId { $(#[serde(rename=$raw)] $name),+ }
        impl ProviderId {
            pub const ALL:&[Self]=&[$(Self::$name),+];
            pub const fn raw(self)->&'static str { match self { $(Self::$name=>$raw),+ } }
        }
        impl FromStr for ProviderId {
            type Err=UnknownProvider;
            fn from_str(s:&str)->Result<Self,Self::Err>{
                match s { $($raw=>Ok(Self::$name),)+ _=>Err(UnknownProvider) }
            }
        }
    }
}
#[derive(Debug)]
pub struct UnknownProvider;
providers! {
    ClaudeCode=>"claudeCode",Codex=>"codex",Kiro=>"kiro",Antigravity=>"antigravity",Cursor=>"cursor",
    OpenCodeGo=>"openCodeGo",KimiCode=>"kimiCode",OllamaCloud=>"ollamaCloud",Zai=>"zai",GlmCoding=>"glmCoding",
    Minimax=>"minimax",Copilot=>"copilot",Grok=>"grok",GrokBot=>"grokBot",Volcengine=>"volcengine",
    CommandCode=>"commandCode",DeepSeek=>"deepSeek",Devin=>"devin",XiaomiMiMo=>"xiaomiMiMo",Sub2api=>"sub2api",
    NewAPI=>"newAPI",V2ex=>"v2ex",Qoder=>"qoder",StepFun=>"stepFun",ClinePass=>"clinePass",DimAgent=>"dimAgent",
    AlibabaCodingPlan=>"alibabaCodingPlan",AlibabaTokenPlan=>"alibabaTokenPlan",QwenCloud=>"qwenCloud",Factory=>"factory",
    Gemini=>"gemini",KiloCode=>"kiloCode",Augment=>"augment",JetBrainsAI=>"jetBrainsAI",T3Chat=>"t3Chat",
    Synthetic=>"synthetic",ElevenLabs=>"elevenLabs",Warp=>"warp",Windsurf=>"windsurf",Bifrost=>"bifrost",
    Chutes=>"chutes",LongCat=>"longCat",ZoomMate=>"zoomMate",NotionAI=>"notionAI",IbmBob=>"ibmBob",
    NousPortal=>"nousPortal",RaycastAI=>"raycastAI",GitKraken=>"gitKraken",XKiro=>"xKiro",Abacus=>"abacus",
    Moonshot=>"moonshot",Hyper=>"hyper",AtlasCloud=>"atlasCloud",Poe=>"poe",Venice=>"venice",OpenAIPlatform=>"openAIPlatform",
    Amp=>"amp",Zed=>"zed",Sakana=>"sakana",Mistral=>"mistral",Codebuff=>"codebuff",LlmProxy=>"llmProxy",
    LiteLLM=>"liteLLM",Aixy=>"aixy",Neuralwatt=>"neuralwatt",ClawRouter=>"clawRouter",ZenMux=>"zenMux",V0=>"v0",
    DevPass=>"devPass",Perplexity=>"perplexity",Manus=>"manus",HuggingFace=>"huggingFace",DeepInfra=>"deepInfra",
    XaiAPI=>"xaiAPI",Replicate=>"replicate",TypeSafe=>"typeSafe",VercelAIGateway=>"vercelAIGateway",OpenDesign=>"openDesign",
    TrustedRouter=>"trustedRouter",SiliconFlow=>"siliconFlow",Tripo=>"tripo",WorkBuddy=>"workBuddy",Helmcode=>"helmcode",
    SiliconFlowChina=>"siliconFlowChina",Meshy=>"meshy",Muse=>"muse",OmpPass=>"ompPass",PulseExtension=>"extension",
}
#[derive(Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AccountKey {
    pub provider: ProviderId,
    pub slot: String,
}
impl AccountKey {
    pub fn primary(provider: ProviderId) -> Self {
        Self {
            provider,
            slot: String::new(),
        }
    }
    pub fn is_primary(&self) -> bool {
        self.slot.is_empty()
    }
    pub fn id(&self) -> String {
        let raw = self.provider.raw();
        if self.is_primary() {
            raw.to_owned()
        } else {
            format!("{raw}#{}", self.slot)
        }
    }
}
impl FromStr for AccountKey {
    type Err = UnknownProvider;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (id, slot) = s.split_once('#').unwrap_or((s, ""));
        Ok(Self {
            provider: id.parse()?,
            slot: slot.into(),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UsageSource {
    Automatic,
    Endpoint,
    Tooling,
    DesktopApp,
    ApiKey,
    BrowserSession,
    SavedLogin,
    PulseSignIn,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UsageRoute {
    Endpoint,
    StatusLine,
    DesktopSession,
    AppServer,
    KiroACP,
    LanguageServer,
    WebSession,
    ArkCLI,
    AntigravityCLI,
    AppCache,
    #[serde(rename = "extension")]
    ExtensionProgram,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Unavailability {
    Loading,
    NotConnected,
    AwaitingResponse,
    NoLimitsReported,
    SignInRequired,
    ClaudeSignInRequired,
    ClaudeLoginExpired,
    ClaudeDesktopNotSignedIn,
    ClaudeDesktopKeyRefused,
    ClaudeDesktopSessionExpired,
    CodexNotInstalled,
    CodexServerFailed,
    KiroNotInstalled,
    KiroVersionUnsupported,
    KiroSignInRequired,
    AntigravityNotRunning,
    AntigravityNotAnswering,
    CursorSignInRequired,
    CursorLoginExpired,
    CursorKeyRefused,
    GrokSignInRequired,
    GrokLoginExpired,
    GrokBotNotIncluded,
    SignedOut,
    NotSignedIn,
    OllamaSessionMissing,
    OllamaSessionExpired,
    OllamaPageChanged,
    VolcengineCLIMissing,
    AntigravityCLIMissing,
    AntigravityCLIOutdated,
    /// As above, where a newer one is needed.
    AntigravityCLIOutdatedOnWindows,
    VolcengineSignInRequired,
    ZaiNoCodingPlan,
    DevinAppMissing,
    DevinPlanUnread,
    DevinOrganizationMissing,
    XiaomiSessionMissing,
    XiaomiSessionExpired,
    XiaomiNoCodingPlan,
    QoderSessionMissing,
    QoderSessionExpired,
    QoderNoCredits,
    StepFunSessionMissing,
    StepFunSessionExpired,
    StepFunNoPlan,
    ServerAddressMissing,
    ServerAddressRefused,
    ApiKeyMissing,
    ApiKeyRefused,
    Unreachable,
    SystemProxyOff,
    UnreadableReply,
    RateLimited,
    ServerError,
    ExtensionMissing,
    ExtensionTimedOut,
    ExtensionFailed,
    ExtensionSignedOut,
    SessionMissing,
    SessionExpired,
    LocalLoginMissing,
    LocalLoginExpired,
    LocalAppMissing,
    LocalAppClosed,
    LocalAppNotRunning,
    LocalQuotaUnsaved,
    NoPlan,
}
