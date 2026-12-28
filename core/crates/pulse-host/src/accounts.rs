//! The accounts Pulse is signed in to itself, and what is held for each.
use crate::{Host, app_logins, key_slot};
use pulse_model::{AccountKey, ProviderId, Unavailability, UsageSource};
use pulse_native::{
    logins::{self, Failure, Front, Granted, Pages},
    settings::Account,
};
use pulse_platform::StoredLogin;
use pulse_providers::Site;

impl Host {
    /// What an account is read with. A login of Pulse's own is renewed first
    /// when it is about to expire, outside the read's own time limit: a renewal
    /// cut short can lose the login it was replacing.
    pub(crate) async fn credential(
        &self,
        account: &AccountKey,
        site: Option<&'static Site>,
        saved: &mut Account,
    ) -> Result<Option<String>, Unavailability> {
        if *account == AccountKey::primary(ProviderId::Cursor) {
            return self.cursor_login().await;
        }
        if !logins::keeps_login(account) {
            return Ok(self
                .secrets
                .as_ref()
                .and_then(|secrets| secrets.key(account.provider, key_slot(account, site))));
        }
        // A login of Pulse's own comes first. One that is refused, or cannot be
        // read, never gives way to the editor's: that may be somebody else's.
        if account.is_primary() && matches!(self.env.secrets.login(account), StoredLogin::Absent) {
            let login = self.cursor_login().await?;
            saved
                .options
                .insert(app_logins::BORROWED.into(), true.into());
            return login.map(Some).ok_or(Unavailability::NotSignedIn);
        }
        let login = logins::current(&self.env, account).await?;
        if account.provider == ProviderId::Codex {
            saved.options.remove("accountID");
            if let Some(id) = login.account_id {
                saved.options.insert("accountID".into(), id.into());
            }
        }
        Ok(Some(login.access_token))
    }

    /// Grok Bot's first account, by the route chosen: the Grok Build app's
    /// login, or only the one signed in to in Pulse, or that and then the app's.
    pub(crate) async fn grok_bot(
        &self,
        account: &AccountKey,
        source: UsageSource,
        saved: &mut Account,
    ) -> Result<Option<String>, Unavailability> {
        match source {
            UsageSource::SavedLogin => {
                let login = self.cursor_login().await?;
                saved
                    .options
                    .insert(app_logins::BORROWED.into(), true.into());
                login.map(Some).ok_or(Unavailability::NotSignedIn)
            }
            UsageSource::PulseSignIn
                if matches!(self.env.secrets.login(account), StoredLogin::Absent) =>
            {
                Err(Unavailability::NotSignedIn)
            }
            _ => self.credential(account, None, saved).await,
        }
    }

    /// Whether Pulse is signed in to this account itself.
    pub fn is_signed_in(&self, account: &AccountKey) -> bool {
        if logins::may_keep_login(account) {
            matches!(self.env.secrets.login(account), StoredLogin::Login(_))
        } else {
            self.has_key(account)
        }
    }

    pub async fn sign_in(
        &self,
        provider: ProviderId,
        front: &dyn Front,
        pages: &Pages,
    ) -> Result<Granted, Failure> {
        logins::sign_in(&self.env, provider, front, pages).await
    }

    /// Keeps what a sign-in brought. False when it could not be sealed or
    /// written, and then nothing is held that was not held before.
    pub fn keep(&self, account: &AccountKey, granted: Granted) -> bool {
        match granted {
            Granted::Login(login) => self
                .secrets
                .as_ref()
                .is_some_and(|secrets| secrets.set_login(account, Some(login))),
            Granted::Token(token) => self.set_key(account, Some(&token)),
        }
    }

    /// Forgets an account's key or login. False when it is still there.
    pub fn forget(&self, account: &AccountKey) -> bool {
        if logins::may_keep_login(account) {
            self.secrets
                .as_ref()
                .is_some_and(|secrets| secrets.set_login(account, None))
        } else {
            self.set_key(account, None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::host;
    use pulse_model::State;
    use pulse_platform::{AccountCredentials, Env, Response, replay::ReplayHttp};
    use std::{collections::BTreeMap, sync::Arc};

    fn login(name: &str) -> AccountCredentials {
        AccountCredentials {
            access_token: format!("made-up-{name}"),
            refresh_token: "made-up-refresh".into(),
            id_token: None,
            expires_at: tomorrow(),
            account_id: Some(format!("account-{name}")),
            account_name: None,
            sign_in: name.into(),
        }
    }

    /// A day from now.
    fn tomorrow() -> pulse_model::Instant {
        let day = std::time::Duration::from_secs(86_400);
        (std::time::SystemTime::now() + day).into()
    }

    fn key(id: &str) -> AccountKey {
        id.parse().unwrap()
    }

    fn reason(usage: &pulse_model::ProviderUsage) -> Option<Unavailability> {
        match usage.state {
            State::Unavailable { reason } => Some(reason),
            _ => None,
        }
    }

    #[tokio::test]
    async fn each_account_is_read_with_its_own_login() {
        let folder = tempfile::tempdir().unwrap();
        let mut host = host(folder.path(), "{}");
        // Answers nothing, so nothing leaves this computer.
        host.env = Env {
            http: Arc::new(ReplayHttp::default()),
            ..host.env
        };
        let (work, home) = (key("codex#work"), key("codex#home"));
        assert!(!host.is_signed_in(&work));
        assert_eq!(
            reason(&host.read(work.clone(), None).await),
            Some(Unavailability::SignedOut)
        );
        assert!(host.keep(&work, Granted::Login(login("work"))));
        assert!(host.keep(&home, Granted::Login(login("home"))));
        for (account, name) in [(&work, "work"), (&home, "home")] {
            let mut saved = Account::new(account);
            let credential = host.credential(account, None, &mut saved).await;
            assert_eq!(credential, Ok(Some(format!("made-up-{name}"))));
            assert_eq!(saved.options["accountID"], format!("account-{name}"));
        }
        assert!(host.forget(&work));
        assert!(!host.is_signed_in(&work) && host.is_signed_in(&home));
        assert!(host.forget(&work));
    }

    #[tokio::test]
    async fn copilot_and_grok_bot_are_signed_in_to_from_settings() {
        let folder = tempfile::tempdir().unwrap();
        let mut host = host(folder.path(), "{}");
        let body = br#"{"copilot_plan":"free","quota_snapshots":{"chat":{"has_quota":true,
            "entitlement":200,"remaining":50,"percent_remaining":25}}}"#;
        let mut expected =
            pulse_platform::Request::get("https://api.github.com/copilot_internal/user");
        expected
            .headers
            .insert("Authorization".into(), "token made-up-token".into());
        host.env.http = Arc::new(ReplayHttp::new(vec![(
            expected,
            Ok(Response {
                status: 200,
                headers: BTreeMap::default(),
                body: body.to_vec(),
            }),
        )]));
        let copilot = key("copilot");
        assert_eq!(
            reason(&host.read(copilot.clone(), None).await),
            Some(Unavailability::SignedOut)
        );
        assert!(host.keep(&copilot, Granted::Token("made-up-token".into())));
        assert!(host.is_signed_in(&copilot));
        let usage = host.read(copilot.clone(), None).await;
        assert_eq!(usage.windows[0].used_fraction, 0.75);
        assert!(host.forget(&copilot) && !host.is_signed_in(&copilot));

        let bot = key("grokBot");
        assert_eq!(
            reason(&host.read(bot.clone(), None).await),
            Some(Unavailability::NotSignedIn)
        );
        assert!(host.keep(&bot, Granted::Login(login("bot"))));
        assert!(host.is_signed_in(&bot));
        let mut saved = Account::new(&bot);
        assert_eq!(
            host.credential(&bot, None, &mut saved).await,
            Ok(Some("made-up-bot".into()))
        );
        // The route chosen decides whose login answers: the app's is not
        // here, so asking for it alone finds none although Pulse has one.
        assert_eq!(
            host.grok_bot(&bot, UsageSource::SavedLogin, &mut saved)
                .await,
            Err(Unavailability::NotSignedIn)
        );
        for source in [UsageSource::Automatic, UsageSource::PulseSignIn] {
            assert_eq!(
                host.grok_bot(&bot, source, &mut saved).await,
                Ok(Some("made-up-bot".into()))
            );
        }
        assert!(host.forget(&bot));
        assert_eq!(
            host.grok_bot(&bot, UsageSource::PulseSignIn, &mut saved)
                .await,
            Err(Unavailability::NotSignedIn)
        );
    }

    /// The IDE's own quota is read without one, so nothing asks for it first.
    #[tokio::test]
    async fn jetbrains_ai_is_read_with_or_without_a_login() {
        let folder = tempfile::tempdir().unwrap();
        let mut host = host(folder.path(), "{}");
        host.env.http = Arc::new(ReplayHttp::default());
        let account = key("jetBrainsAI");
        assert!(!host.is_signed_in(&account));
        let without = reason(&host.read(account.clone(), None).await);
        assert_ne!(without, Some(Unavailability::SignedOut));
        assert_ne!(without, Some(Unavailability::NotSignedIn));
        assert!(host.keep(&account, Granted::Login(login("jetbrains"))));
        assert!(host.is_signed_in(&account) && !host.has_key(&account));
        // The login is used now, and nothing answers.
        let asked = reason(&host.read(account.clone(), None).await);
        assert_ne!(asked, without);
        assert!(host.forget(&account) && !host.is_signed_in(&account));
    }

    /// GatewayAccountsTests.keysAreKeptApart.
    #[test]
    fn a_gateway_s_accounts_keep_their_keys_apart() {
        let folder = tempfile::tempdir().unwrap();
        let host = host(folder.path(), "{}");
        let (first, second) = (key("newAPI"), key("newAPI#second"));
        assert!(host.set_key(&first, Some("made-up-first")));
        assert!(!host.is_signed_in(&second));
        assert!(host.set_key(&second, Some("made-up-second")));
        assert!(host.forget(&second));
        assert!(host.has_key(&first) && !host.has_key(&second));
    }
}
