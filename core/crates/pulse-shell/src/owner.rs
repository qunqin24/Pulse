//! Whose limits Claude Code's ring shows. Its command line and its desktop app
//! can be signed in as different people, and whichever can be read is shown, so
//! the figures may pass from one person to the other and back.
use pulse_engine::{Instant, usage_cache::UsageCache};
use pulse_model::{AccountKey, ProviderId, ProviderUsage, State};

/// The reading is of the desktop app's account, not of the command line's,
/// whose records are the ones on this computer.
pub(crate) fn is_another(reading: &ProviderUsage) -> bool {
    reading.provider() == ProviderId::ClaudeCode && reading.source_scope.is_some()
}

/// Who the last reading was of. None until there is one.
pub(crate) struct Owner(Option<Option<String>>);

impl Owner {
    /// From the reading kept when Pulse last ran.
    pub fn load(cache: &mut UsageCache, now: Instant) -> Self {
        let account = AccountKey::primary(ProviderId::ClaudeCode);
        Self(cache.last_reading(&account, now).map(|kept| who(&kept)))
    }

    /// True when a reading is of somebody else than the one before: nothing
    /// remembered may then be compared with it.
    pub fn changed(&mut self, reading: &ProviderUsage) -> bool {
        if reading.account != AccountKey::primary(ProviderId::ClaudeCode)
            || reading.state != State::Live
        {
            return false;
        }
        let now = who(reading);
        self.0
            .replace(now.clone())
            .is_some_and(|before| before != now)
    }
}

fn who(reading: &ProviderUsage) -> Option<String> {
    reading.source_scope.as_ref()?.identity.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::{UsageRoute, UsageScope};

    #[test]
    fn a_change_of_person_is_noticed_once() {
        let reading = |provider, identity: Option<&str>, state| {
            let account = AccountKey::primary(provider);
            let mut usage = ProviderUsage::new(account, state, None);
            usage.source_scope = identity.map(|identity| UsageScope {
                route: UsageRoute::DesktopSession,
                organization: None,
                identity: Some(identity.into()),
            });
            usage
        };
        let claude = |identity| reading(ProviderId::ClaudeCode, identity, State::Live);
        let mut owner = Owner(None);
        assert!(!owner.changed(&claude(None)));
        assert!(owner.changed(&claude(Some("a"))));
        assert!(!owner.changed(&claude(Some("a"))));
        // An old reading, or another provider's, says nothing of who it is now.
        assert!(!owner.changed(&reading(ProviderId::ClaudeCode, None, State::Stale)));
        assert!(!owner.changed(&reading(ProviderId::Qoder, Some("b"), State::Live)));
        assert!(owner.changed(&claude(None)));
        assert!(is_another(&claude(Some("a"))) && !is_another(&claude(None)));
    }
}
