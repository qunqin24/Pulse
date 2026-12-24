//! The latest completed check, kept apart from the reading the cache chose.
//! Mirrors Swift's `ConnectionDiagnostic` and `ConnectionRemedy` rules.
use crate::Instant;
use crate::usage_cache::{recording, route_raw};
use pulse_model::{
    AccountKey, ProviderId, ProviderUsage, State, Unavailability, UsageRoute, UsageSource,
};

#[derive(Clone, PartialEq)]
pub struct ConnectionDiagnostic {
    pub checked_at: Instant,
    pub state: State,
    pub attempts: Vec<pulse_model::Attempt>,
    pub last_successful_reading_at: Option<Instant>,
    pub responses: Vec<pulse_model::ResponseEntry>,
}

impl ConnectionDiagnostic {
    pub fn new(
        raw: &ProviderUsage,
        displayed: &ProviderUsage,
        previous: Option<&Self>,
        now: Instant,
    ) -> Self {
        let mut times = Vec::new();
        if let Some(previous) = previous {
            if let Some(at) = previous.last_successful_reading_at {
                times.push(at);
            }
        }
        if raw.reports_something() {
            if let Some(at) = raw.observed_at {
                times.push(at);
            }
        }
        if displayed.reports_something() {
            if let Some(at) = displayed.observed_at {
                times.push(at);
            }
        }
        Self {
            checked_at: now,
            state: raw.state,
            attempts: raw.attempts.clone(),
            last_successful_reading_at: times.into_iter().max(),
            responses: raw.responses.clone(),
        }
    }

    pub fn token(state: State) -> String {
        match state {
            State::Live => "live".into(),
            State::Stale => "stale".into(),
            State::Unavailable { reason } => unavailability_raw(reason).into(),
        }
    }

    pub fn attempt_token(attempt: &pulse_model::Attempt) -> String {
        if attempt.discarded_for_account_mismatch {
            "accountMismatch".into()
        } else {
            Self::token(attempt.state)
        }
    }

    pub fn report(
        account: &AccountKey,
        preference: UsageSource,
        displayed: &ProviderUsage,
        diagnostic: Option<&Self>,
        version: &str,
        now: Instant,
    ) -> String {
        let stamp = |date: Option<Instant>| {
            date.map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
                .unwrap_or_else(|| "unknown".into())
        };
        let mut lines = vec![
            "Pulse connection diagnostic (v1)".to_owned(),
            format!("version: {version}"),
            format!("generatedAt: {}", stamp(Some(now))),
            format!("provider: {}", account.provider.raw()),
            format!(
                "accountType: {}",
                if account.is_primary() {
                    "primary"
                } else {
                    "added"
                }
            ),
            format!(
                "preference: {}",
                if account.is_primary() {
                    source_raw(preference)
                } else {
                    "endpoint"
                }
            ),
            format!("checkedAt: {}", stamp(diagnostic.map(|d| d.checked_at))),
            format!(
                "checkResult: {}",
                diagnostic
                    .map(|d| Self::token(d.state))
                    .unwrap_or_else(|| "notChecked".into())
            ),
            format!("displayState: {}", Self::token(displayed.state)),
            format!(
                "displayOrigin: {}",
                displayed.origin.map(route_raw).unwrap_or("unknown")
            ),
            format!("displayUsesCache: {}", displayed.is_cached),
            format!("observedAt: {}", stamp(displayed.observed_at)),
            format!(
                "lastSuccessfulReadingAt: {}",
                stamp(
                    diagnostic
                        .and_then(|d| d.last_successful_reading_at)
                        .or(displayed.observed_at)
                )
            ),
        ];
        if let Some(diagnostic) = diagnostic {
            for (index, attempt) in diagnostic.attempts.iter().enumerate() {
                lines.push(format!(
                    "route[{}]: {} -> {}",
                    index + 1,
                    route_raw(attempt.route),
                    Self::attempt_token(attempt)
                ));
            }
        }
        lines.join("\n")
    }

    pub fn record_attempt(
        usage: ProviderUsage,
        route: UsageRoute,
        earlier: &[pulse_model::Attempt],
    ) -> ProviderUsage {
        recording(usage, route, earlier)
    }
}

pub fn unavailability_raw(reason: Unavailability) -> &'static str {
    match reason {
        Unavailability::Loading => "loading",
        Unavailability::NotConnected => "notConnected",
        Unavailability::AwaitingResponse => "awaitingResponse",
        Unavailability::NoLimitsReported => "noLimitsReported",
        Unavailability::SignInRequired => "signInRequired",
        Unavailability::ClaudeSignInRequired => "claudeSignInRequired",
        Unavailability::ClaudeLoginExpired => "claudeLoginExpired",
        Unavailability::ClaudeDesktopNotSignedIn => "claudeDesktopNotSignedIn",
        Unavailability::ClaudeDesktopKeyRefused => "claudeDesktopKeyRefused",
        Unavailability::ClaudeDesktopSessionExpired => "claudeDesktopSessionExpired",
        Unavailability::CodexNotInstalled => "codexNotInstalled",
        Unavailability::CodexServerFailed => "codexServerFailed",
        Unavailability::KiroNotInstalled => "kiroNotInstalled",
        Unavailability::KiroVersionUnsupported => "kiroVersionUnsupported",
        Unavailability::KiroSignInRequired => "kiroSignInRequired",
        Unavailability::AntigravityNotRunning => "antigravityNotRunning",
        Unavailability::AntigravityNotAnswering => "antigravityNotAnswering",
        Unavailability::CursorSignInRequired => "cursorSignInRequired",
        Unavailability::CursorLoginExpired => "cursorLoginExpired",
        Unavailability::CursorKeyRefused => "cursorKeyRefused",
        Unavailability::GrokSignInRequired => "grokSignInRequired",
        Unavailability::GrokLoginExpired => "grokLoginExpired",
        Unavailability::GrokBotNotIncluded => "grokBotNotIncluded",
        Unavailability::SignedOut => "signedOut",
        Unavailability::NotSignedIn => "notSignedIn",
        Unavailability::OllamaSessionMissing => "ollamaSessionMissing",
        Unavailability::OllamaSessionExpired => "ollamaSessionExpired",
        Unavailability::OllamaPageChanged => "ollamaPageChanged",
        Unavailability::VolcengineCLIMissing => "volcengineCLIMissing",
        Unavailability::AntigravityCLIMissing => "antigravityCLIMissing",
        Unavailability::AntigravityCLIOutdated => "antigravityCLIOutdated",
        Unavailability::AntigravityCLIOutdatedOnWindows => "antigravityCLIOutdated",
        Unavailability::VolcengineSignInRequired => "volcengineSignInRequired",
        Unavailability::ZaiNoCodingPlan => "zaiNoCodingPlan",
        Unavailability::DevinAppMissing => "devinAppMissing",
        Unavailability::DevinPlanUnread => "devinPlanUnread",
        Unavailability::DevinOrganizationMissing => "devinOrganizationMissing",
        Unavailability::XiaomiSessionMissing => "xiaomiSessionMissing",
        Unavailability::XiaomiSessionExpired => "xiaomiSessionExpired",
        Unavailability::XiaomiNoCodingPlan => "xiaomiNoCodingPlan",
        Unavailability::QoderSessionMissing => "qoderSessionMissing",
        Unavailability::QoderSessionExpired => "qoderSessionExpired",
        Unavailability::QoderNoCredits => "qoderNoCredits",
        Unavailability::StepFunSessionMissing => "stepFunSessionMissing",
        Unavailability::StepFunSessionExpired => "stepFunSessionExpired",
        Unavailability::StepFunNoPlan => "stepFunNoPlan",
        Unavailability::ServerAddressMissing => "serverAddressMissing",
        Unavailability::ServerAddressRefused => "serverAddressRefused",
        Unavailability::ApiKeyMissing => "apiKeyMissing",
        Unavailability::ApiKeyRefused => "apiKeyRefused",
        Unavailability::Unreachable => "unreachable",
        Unavailability::SystemProxyOff => "systemProxyOff",
        Unavailability::UnreadableReply => "unreadableReply",
        Unavailability::RateLimited => "rateLimited",
        Unavailability::ServerError => "serverError",
        Unavailability::ExtensionMissing => "extensionMissing",
        Unavailability::ExtensionTimedOut => "extensionTimedOut",
        Unavailability::ExtensionFailed => "extensionFailed",
        Unavailability::ExtensionSignedOut => "extensionSignedOut",
        Unavailability::SessionMissing => "sessionMissing",
        Unavailability::SessionExpired => "sessionExpired",
        Unavailability::LocalLoginMissing => "localLoginMissing",
        Unavailability::LocalLoginExpired => "localLoginExpired",
        Unavailability::LocalAppMissing => "localAppMissing",
        Unavailability::LocalAppClosed => "localAppClosed",
        Unavailability::LocalAppNotRunning => "localAppNotRunning",
        Unavailability::LocalQuotaUnsaved => "localQuotaUnsaved",
        Unavailability::NoPlan => "noPlan",
    }
}

pub fn source_raw(source: UsageSource) -> &'static str {
    match source {
        UsageSource::Automatic => "automatic",
        UsageSource::Endpoint => "endpoint",
        UsageSource::Tooling => "tooling",
        UsageSource::DesktopApp => "desktopApp",
        UsageSource::ApiKey => "apiKey",
        UsageSource::BrowserSession => "browserSession",
        UsageSource::SavedLogin => "savedLogin",
        UsageSource::PulseSignIn => "pulseSignIn",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionRemedy {
    SignIn,
    FirstSignIn,
    EditCredential,
    EditAddress,
    ReadBrowser,
    ConnectStatusLine,
    OpenApp(String),
    CopyCommand(String),
    Retry,
    Help,
}

fn display_name(provider: ProviderId) -> String {
    if let Some(meta) = pulse_providers::registry::lookup(provider) {
        return meta.meta().display_name.to_owned();
    }
    match provider {
        ProviderId::WorkBuddy => "WorkBuddy".into(),
        ProviderId::JetBrainsAI => "JetBrains AI".into(),
        ProviderId::PulseExtension => "Pulse Extension".into(),
        _ => provider.raw().into(),
    }
}

impl ConnectionRemedy {
    pub fn for_reason(reason: Unavailability, account: &AccountKey) -> Option<Self> {
        use ConnectionRemedy::*;
        if !account.is_primary()
            && matches!(
                reason,
                Unavailability::SignedOut
                    | Unavailability::ClaudeLoginExpired
                    | Unavailability::SignInRequired
                    | Unavailability::GrokLoginExpired
                    | Unavailability::CursorLoginExpired
                    | Unavailability::CursorSignInRequired
            )
        {
            return Some(SignIn);
        }
        if account.provider == ProviderId::JetBrainsAI
            && reason == Unavailability::LocalQuotaUnsaved
        {
            return Some(FirstSignIn);
        }
        Some(match reason {
            Unavailability::Loading | Unavailability::AwaitingResponse => return None,
            Unavailability::NotConnected => ConnectStatusLine,
            Unavailability::ClaudeSignInRequired | Unavailability::ClaudeLoginExpired => {
                CopyCommand("claude auth login".into())
            }
            Unavailability::SignInRequired => CopyCommand("codex login".into()),
            Unavailability::KiroSignInRequired => CopyCommand("kiro-cli login".into()),
            Unavailability::GrokSignInRequired | Unavailability::GrokLoginExpired => {
                CopyCommand("grok".into())
            }
            Unavailability::VolcengineSignInRequired => CopyCommand("arkcli auth login".into()),
            Unavailability::ClaudeDesktopNotSignedIn
            | Unavailability::ClaudeDesktopSessionExpired => OpenApp("Claude".into()),
            Unavailability::CursorSignInRequired | Unavailability::CursorLoginExpired => {
                OpenApp("Grok Build".into())
            }
            Unavailability::AntigravityNotRunning | Unavailability::AntigravityNotAnswering => {
                OpenApp("Antigravity".into())
            }
            Unavailability::LocalAppNotRunning => OpenApp(display_name(account.provider)),
            Unavailability::DevinAppMissing | Unavailability::DevinPlanUnread => {
                OpenApp("Devin".into())
            }
            Unavailability::NotSignedIn | Unavailability::SignedOut => SignIn,
            Unavailability::ApiKeyMissing
            | Unavailability::ApiKeyRefused
            | Unavailability::DevinOrganizationMissing => EditCredential,
            Unavailability::ServerAddressMissing | Unavailability::ServerAddressRefused => {
                EditAddress
            }
            Unavailability::OllamaSessionMissing
            | Unavailability::OllamaSessionExpired
            | Unavailability::XiaomiSessionMissing
            | Unavailability::XiaomiSessionExpired
            | Unavailability::QoderSessionMissing
            | Unavailability::QoderSessionExpired
            | Unavailability::StepFunSessionMissing
            | Unavailability::StepFunSessionExpired => ReadBrowser,
            Unavailability::ClaudeDesktopKeyRefused
            | Unavailability::CursorKeyRefused
            | Unavailability::Unreachable
            | Unavailability::SystemProxyOff
            | Unavailability::RateLimited
            | Unavailability::ServerError
            | Unavailability::CodexServerFailed
            | Unavailability::ExtensionTimedOut
            | Unavailability::ExtensionFailed => Retry,
            Unavailability::ExtensionMissing | Unavailability::ExtensionSignedOut => Help,
            Unavailability::SessionMissing
            | Unavailability::SessionExpired
            | Unavailability::LocalAppClosed => ReadBrowser,
            Unavailability::LocalLoginMissing
            | Unavailability::LocalLoginExpired
            | Unavailability::LocalAppMissing
            | Unavailability::LocalQuotaUnsaved
            | Unavailability::NoPlan => Help,
            Unavailability::CodexNotInstalled
            | Unavailability::KiroNotInstalled
            | Unavailability::KiroVersionUnsupported
            | Unavailability::VolcengineCLIMissing
            | Unavailability::AntigravityCLIMissing
            | Unavailability::AntigravityCLIOutdated
            | Unavailability::AntigravityCLIOutdatedOnWindows
            | Unavailability::NoLimitsReported
            | Unavailability::GrokBotNotIncluded
            | Unavailability::ZaiNoCodingPlan
            | Unavailability::XiaomiNoCodingPlan
            | Unavailability::QoderNoCredits
            | Unavailability::StepFunNoPlan
            | Unavailability::OllamaPageChanged
            | Unavailability::UnreadableReply => Help,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usage_cache::UsageCache;
    use pulse_model::{
        AccountKey, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageRoute, UsageWindow,
    };
    use pulse_platform::replay::MemoryStorage;
    use std::sync::Arc;

    fn reading(account: AccountKey, at: Instant, state: State) -> ProviderUsage {
        let mut usage = ProviderUsage::new(account, state, Some(at));
        usage.windows = vec![UsageWindow::new("weekly", Kind::Weekly, 0.5, 604_800, None)];
        usage.plan = Some("private-plan".into());
        usage.has_balance = true;
        usage
    }

    fn now() -> Instant {
        chrono::DateTime::parse_from_rfc3339("2026-12-20T08:00:00Z")
            .map(|d| d.with_timezone(&chrono::Utc))
            .unwrap_or(Instant::UNIX_EPOCH)
    }

    // ConnectionDiagnosticTests.failureThroughCache
    #[test]
    fn failure_through_cache() {
        let storage = Arc::new(MemoryStorage::default());
        let account = AccountKey::primary(ProviderId::ClaudeCode);
        let observed_at = now() - chrono::TimeDelta::seconds(300);
        let mut cache = UsageCache::new(storage.clone());
        let banked = recording(
            reading(account.clone(), observed_at, State::Live),
            UsageRoute::DesktopSession,
            &[],
        );
        let _ = cache.reconciled(banked, now());
        let raw = recording(
            ProviderUsage::unavailable(account.clone(), Unavailability::RateLimited),
            UsageRoute::Endpoint,
            &[],
        );
        let displayed = cache.reconciled(raw.clone(), now());
        let diagnostic = ConnectionDiagnostic::new(&raw, &displayed, None, now());
        assert!(displayed.is_cached);
        assert_eq!(displayed.origin, Some(UsageRoute::DesktopSession));
        assert_eq!(
            diagnostic.state,
            State::Unavailable {
                reason: Unavailability::RateLimited
            }
        );
        assert_eq!(
            diagnostic.attempts.first().map(|a| a.route),
            Some(UsageRoute::Endpoint)
        );
        assert_eq!(diagnostic.last_successful_reading_at, Some(observed_at));
        let mut restarted = UsageCache::new(storage);
        let restored = restarted.last_reading(&account, now()).expect("restored");
        assert_eq!(restored.origin, Some(UsageRoute::DesktopSession));
        assert!(restored.is_cached);
        assert!(restored.attempts.is_empty());
    }

    // ConnectionDiagnosticTests.captureDoesNotTurnIntoFailure
    #[test]
    fn capture_does_not_turn_into_failure() {
        let storage = Arc::new(MemoryStorage::default());
        let account = AccountKey::primary(ProviderId::ClaudeCode);
        let newer = now();
        let mut cache = UsageCache::new(storage);
        let _ = cache.reconciled(
            recording(
                reading(account.clone(), newer, State::Live),
                UsageRoute::Endpoint,
                &[],
            ),
            newer,
        );
        let raw = recording(
            reading(
                account.clone(),
                newer - chrono::TimeDelta::seconds(60),
                State::Live,
            ),
            UsageRoute::StatusLine,
            &[],
        );
        let displayed = cache.reconciled(raw.clone(), newer);
        let diagnostic = ConnectionDiagnostic::new(&raw, &displayed, None, newer);
        assert_eq!(diagnostic.state, State::Live);
        assert_eq!(displayed.origin, Some(UsageRoute::Endpoint));
        assert_eq!(
            diagnostic.attempts.first().map(|a| a.route),
            Some(UsageRoute::StatusLine)
        );
        assert_eq!(diagnostic.last_successful_reading_at, Some(newer));
    }

    // ConnectionDiagnosticTests.staleIsNotCache
    #[test]
    fn stale_is_not_cache() {
        let mut cache = UsageCache::new(Arc::new(MemoryStorage::default()));
        let raw = recording(
            reading(
                AccountKey::primary(ProviderId::ClaudeCode),
                now(),
                State::Stale,
            ),
            UsageRoute::StatusLine,
            &[],
        );
        let displayed = cache.reconciled(raw, now());
        assert!(!displayed.is_cached);
        assert_eq!(displayed.origin, Some(UsageRoute::StatusLine));
    }

    // ConnectionDiagnosticTests.redactedReport
    #[test]
    fn redacted_report() {
        let account = AccountKey {
            provider: ProviderId::ClaudeCode,
            slot: "private-email@example.com".into(),
        };
        let earlier = recording(
            ProviderUsage::unavailable(account.clone(), Unavailability::ClaudeLoginExpired),
            UsageRoute::Endpoint,
            &[],
        );
        let raw = recording(
            reading(account.clone(), now(), State::Live),
            UsageRoute::DesktopSession,
            &earlier.attempts,
        );
        let diagnostic = ConnectionDiagnostic::new(&raw, &raw, None, now());
        let report = ConnectionDiagnostic::report(
            &account,
            UsageSource::Automatic,
            &raw,
            Some(&diagnostic),
            "test",
            now(),
        );
        assert!(!report.contains("private-"));
        assert!(report.contains("accountType: added"));
        assert!(report.contains("endpoint -> claudeLoginExpired"));
        assert!(report.contains("desktopSession -> live"));
        assert!(!report.contains("0.5"));
    }

    // ConnectionDiagnosticTests.remediesRespectAccountIdentity
    #[test]
    fn remedies_respect_account_identity() {
        for (provider, reason) in [
            (ProviderId::ClaudeCode, Unavailability::ClaudeLoginExpired),
            (ProviderId::Codex, Unavailability::SignInRequired),
            (ProviderId::Grok, Unavailability::GrokLoginExpired),
            (ProviderId::GrokBot, Unavailability::CursorLoginExpired),
        ] {
            let added = AccountKey {
                provider,
                slot: "work".into(),
            };
            assert_eq!(
                ConnectionRemedy::for_reason(reason, &added),
                Some(ConnectionRemedy::SignIn)
            );
            assert_ne!(
                ConnectionRemedy::for_reason(reason, &AccountKey::primary(provider)),
                Some(ConnectionRemedy::SignIn)
            );
        }
        assert_eq!(
            ConnectionRemedy::for_reason(
                Unavailability::AwaitingResponse,
                &AccountKey::primary(ProviderId::ClaudeCode)
            ),
            None
        );
        assert_eq!(
            ConnectionRemedy::for_reason(
                Unavailability::NotSignedIn,
                &AccountKey::primary(ProviderId::GrokBot)
            ),
            Some(ConnectionRemedy::SignIn)
        );
        assert_eq!(
            ConnectionRemedy::for_reason(
                Unavailability::SignedOut,
                &AccountKey::primary(ProviderId::GrokBot)
            ),
            Some(ConnectionRemedy::SignIn)
        );
        assert_eq!(
            ConnectionRemedy::for_reason(
                Unavailability::ApiKeyRefused,
                &AccountKey::primary(ProviderId::DeepSeek)
            ),
            Some(ConnectionRemedy::EditCredential)
        );
        assert_eq!(
            ConnectionRemedy::for_reason(
                Unavailability::ClaudeDesktopKeyRefused,
                &AccountKey::primary(ProviderId::ClaudeCode)
            ),
            Some(ConnectionRemedy::Retry)
        );
        assert_eq!(
            ConnectionRemedy::for_reason(
                Unavailability::CursorKeyRefused,
                &AccountKey::primary(ProviderId::Cursor)
            ),
            Some(ConnectionRemedy::Retry)
        );
    }
}
