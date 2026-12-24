#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::todo,
        clippy::unimplemented,
        clippy::indexing_slicing
    )
)]
mod gateway;
mod profile_http;
mod providers;
pub use providers::claude_code::DESKTOP_STANDS_IN;
pub use providers::codex::account as codex_account;
pub use providers::deep_seek::{BalanceBasis, DeepSeekBaseline, Mark as DeepSeekMark};
pub use providers::hugging_face::token_file as hugging_face_token_file;
pub use providers::open_code_go::console_workspace;
pub use providers::qoder::{
    QoderCreditDay, QoderCreditDays, fetch_credit_days as fetch_qoder_credit_days,
};
pub mod browser_sessions;
pub mod registry;
use async_trait::async_trait;
use pulse_model::{AccountKey, ProviderId, ProviderUsage, UsageSource};
use pulse_platform::Env;
use serde_json::{Map, Value};

pub enum Billing {
    Subscription,
    Api,
}
pub enum Credential {
    ApiKey {
        optional: bool,
    },
    KeyAndAddress,
    LocalLogin,
    SessionCookie {
        host: &'static str,
        cookies: &'static [&'static str],
    },
    BrowserStorage {
        origin: &'static str,
        keys: &'static [&'static str],
    },
}
pub struct Site {
    pub id: &'static str,
    pub name: &'static str,
    pub host: &'static str,
    pub sign_in: &'static str,
    pub cookies: &'static [&'static str],
}
pub struct ProviderMeta {
    pub id: ProviderId,
    pub display_name: &'static str,
    pub billing: Billing,
    pub icon_resource: &'static str,
    pub brand_colour: Option<u32>,
    pub credential: Credential,
    pub routes: &'static [UsageSource],
    pub sites: &'static [Site],
    pub setup_slug: &'static str,
    pub discovery_paths: &'static [&'static str],
    pub reports_spendable_balance: bool,
    /// Raw profile setting; use `watches_local_spending()` for refresh pacing.
    pub spending_is_watched_locally: bool,
    pub expires_whole_buckets: bool,
    pub sends_browser_user_agent: bool,
    pub asks_its_app: bool,
    pub formats_unit_balance: bool,
}
impl ProviderMeta {
    pub fn watches_local_spending(&self) -> bool {
        self.spending_is_watched_locally && !self.reports_spendable_balance
    }
}
pub type ProviderSettings = Map<String, Value>;

/// Authentication, active organization and loopback transport belong to
/// macOS. Only the final quota body reaches the shared parsers.
pub fn desktop_reading(
    id: ProviderId,
    data: &[u8],
    plan: Option<String>,
    at: pulse_model::Instant,
) -> Option<ProviderUsage> {
    use pulse_model::{State, UsageRoute};
    let account = AccountKey::primary(id);
    let (mut usage, route) = match id {
        ProviderId::ClaudeCode => {
            let root = serde_json::from_slice(data).ok()?;
            (
                providers::claude_code::parse_reply(&root, &account, plan, at),
                UsageRoute::DesktopSession,
            )
        }
        ProviderId::Antigravity => {
            let windows = providers::antigravity::desktop_windows(data)?;
            if windows.is_empty() {
                return None;
            }
            let mut usage = ProviderUsage::new(account, State::Live, Some(at));
            usage.windows = windows;
            usage.plan = plan;
            (usage, UsageRoute::LanguageServer)
        }
        _ => return None,
    };
    usage.origin = Some(route);
    Some(usage)
}
pub struct FetchContext<'a> {
    pub account: AccountKey,
    pub credential: Option<String>,
    pub server_address: Option<String>,
    pub site: Option<&'a Site>,
    pub source: UsageSource,
    pub settings: &'a ProviderSettings,
    pub env: &'a Env,
}
impl FetchContext<'_> {
    pub fn trimmed_credential(&self) -> Option<&str> {
        self.credential
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
    }
}
#[async_trait]
pub trait UsageProvider: Send + Sync {
    fn meta(&self) -> &'static ProviderMeta;
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage;
}
