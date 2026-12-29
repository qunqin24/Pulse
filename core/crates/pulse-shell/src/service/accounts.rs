//! Signing in to accounts from the settings window, adding more of them, and
//! getting rid of one. As on the Mac there is one sign-in at a time, and its
//! code and its error belong to the account it was started for.
use super::{Command, Core, lock};
use crate::{
    backend::Backend,
    options::{ChoiceView, Kind, OptionView, SectionView},
};
use async_trait::async_trait;
use pulse_model::{AccountKey, ProviderId, State, Unavailability};
use pulse_native::{
    logins::{self, Failure, Front, Granted, Pages, Prompt, Said},
    settings::Settings,
};
use pulse_providers::{ProviderMeta, registry};
use std::sync::{Arc, Mutex};
use tokio::{sync::Notify, task::AbortHandle};

/// The accounts of one provider: its first, then the added ones.
pub(super) fn of(settings: &Settings, provider: ProviderId) -> Vec<AccountKey> {
    let added = settings
        .accounts
        .iter()
        .filter_map(|saved| saved.key())
        .filter(|account| account.provider == provider && !account.is_primary());
    [AccountKey::primary(provider)]
        .into_iter()
        .chain(added)
        .collect()
}

/// Added accounts that are switched off, which the store must know as well.
pub(super) fn idle(settings: &Settings) -> Vec<AccountKey> {
    settings
        .accounts
        .iter()
        .filter(|saved| !saved.enabled)
        .filter_map(|saved| saved.key())
        .filter(|account| !account.is_primary() && account.provider != ProviderId::PulseExtension)
        .collect()
}

/// What a sign-in's own button sends while it runs.
const CANCEL: &str = "cancel";

enum News {
    Code(Prompt),
    // Never logged or shown: this holds the login itself.
    Ended(Result<Granted, Failure>),
}

type Told = Arc<Mutex<Vec<(u64, News)>>>;

/// Whose page a sign-in was started from, and whether it adds an account.
#[derive(Clone, PartialEq)]
struct Place {
    account: AccountKey,
    adds: bool,
}

struct Attempt {
    number: u64,
    place: Place,
    prompt: Option<Prompt>,
    task: AbortHandle,
}

impl Drop for Attempt {
    /// Closes its port and stops asking for the code's answer.
    fn drop(&mut self) {
        self.task.abort();
    }
}

enum Trouble {
    Failed(Failure),
    NotKept,
}

#[derive(Default)]
pub(super) struct Desk {
    count: u64,
    running: Option<Attempt>,
    trouble: Option<(Place, Trouble)>,
    told: Told,
}

/// Takes what a sign-in has to say to the loop.
struct Messenger {
    backend: Arc<dyn Backend>,
    number: u64,
    told: Told,
    done: Arc<Notify>,
}

impl Messenger {
    fn tell(&self, news: News) {
        lock(&self.told).push((self.number, news));
        self.done.notify_one();
    }
}

#[async_trait]
impl Front for Messenger {
    async fn open(&self, page: &str) -> bool {
        let (backend, page) = (self.backend.clone(), page.to_owned());
        tokio::task::spawn_blocking(move || backend.open_page(&page))
            .await
            .unwrap_or(false)
    }
    fn show(&self, prompt: Prompt) {
        self.tell(News::Code(prompt));
    }
}

/// Reports the end even of a sign-in that broke, or its Cancel button would
/// stay for ever.
struct Ending {
    messenger: Arc<Messenger>,
    outcome: Option<Result<Granted, Failure>>,
}

impl Drop for Ending {
    fn drop(&mut self) {
        let outcome = self.outcome.take();
        self.messenger.tell(News::Ended(
            outcome.unwrap_or(Err(Failure::UnreadableReply)),
        ));
    }
}

fn parsed(id: &str) -> Option<AccountKey> {
    id.parse().ok()
}

/// A row's button, as the command it stands for.
fn pressed(command: Command) -> Command {
    let Command::Set {
        id: row,
        account: Some(id),
        value,
    } = command
    else {
        return command;
    };
    match row.as_str() {
        "addAccount" | "signIn" if value == CANCEL => Command::CancelSignIn,
        "addAccount" => Command::AddAccount { id },
        "signIn" => Command::SignIn { id },
        "openSignInPage" => Command::OpenSignInPage,
        "signOut" => Command::SignOut { id },
        "removeAccount" => Command::RemoveAccount { id },
        _ => Command::Set {
            id: row,
            account: Some(id),
            value,
        },
    }
}

/// What the consent page calls the client Pulse signs in with.
fn named_on_page(provider: ProviderId) -> &'static str {
    match provider {
        ProviderId::ClaudeCode => "Claude Code",
        ProviderId::Codex => "Codex",
        ProviderId::Grok => "Grok",
        ProviderId::GrokBot => "Cursor",
        ProviderId::JetBrainsAI => "Junie",
        _ => "Visual Studio Code",
    }
}

impl Core {
    /// Takes the commands that are about an account's login or about having it
    /// at all, and gives back the others.
    pub(super) fn obey_about_accounts(&mut self, command: Command) -> Option<Command> {
        let command = pressed(command);
        match &command {
            Command::AddAccount { id } => {
                let account = parsed(id).filter(AccountKey::is_primary)?;
                if logins::adds_by_address(account.provider) {
                    self.add_gateway(account.provider);
                } else if logins::adds_by_sign_in(account.provider) {
                    self.start(Place {
                        account,
                        adds: true,
                    });
                }
            }
            Command::SignIn { id } => {
                let account = parsed(id).filter(|account| self.knows(account))?;
                if logins::signs_in_here(&account) {
                    self.start(Place {
                        account,
                        adds: false,
                    });
                }
            }
            Command::OpenSignInPage => {
                let page = self.desk.running.as_ref()?.prompt.as_ref()?.page.clone();
                let backend = self.backend.clone();
                tokio::task::spawn_blocking(move || backend.open_page(&page));
            }
            // Nothing more is said: the user knows.
            Command::CancelSignIn => self.desk.running = None,
            Command::SignOut { id } => {
                let account = parsed(id).filter(AccountKey::is_primary)?;
                if logins::signs_in_here(&account) {
                    self.sign_out(&account);
                }
            }
            Command::RemoveAccount { id } => {
                let account = parsed(id).filter(|account| !account.is_primary())?;
                if self.knows(&account) {
                    self.remove(&account);
                }
            }
            // A change that comes late, such as a name still being typed, must
            // not bring a removed account back.
            Command::Enable { id, .. }
            | Command::Key { id, .. }
            | Command::Address { id, .. }
            | Command::Site { id, .. }
            | Command::RefreshAccount { id }
            | Command::Card { id }
            | Command::WebSignIn { id, .. }
            | Command::Set {
                account: Some(id), ..
            } => {
                let account = parsed(id);
                if account.as_ref().is_some_and(|account| !self.knows(account)) {
                    return None;
                }
                // Its rows go, and the button that would cancel with them.
                let off = match &command {
                    Command::Enable { on, .. } => !on,
                    Command::Set { id, value, .. } => id == "enabled" && value != "on",
                    _ => false,
                };
                if let Some(account) = account.filter(|_| off) {
                    self.clear_desk(&account);
                }
                return Some(command);
            }
            Command::Watch { id: Some(id), .. } => {
                // A provider that was never switched on has nothing to watch.
                let known = parsed(id).is_some_and(|account| self.knows(&account));
                return Some(if known {
                    command
                } else {
                    Command::Watch {
                        id: None,
                        replies: false,
                    }
                });
            }
            Command::Spend { .. }
            | Command::Recap { .. }
            | Command::YearRecap { .. }
            | Command::Setup { .. }
            | Command::Star { .. }
            | Command::Looked
            | Command::Refresh
            | Command::UsagePage { .. }
            | Command::Watch { id: None, .. }
            | Command::CheckStatus
            | Command::Copy { .. }
            | Command::Fonts { .. }
            | Command::Rail { .. }
            | Command::Shortcuts { .. }
            | Command::Recording { .. }
            | Command::Capture { .. }
            | Command::Idle
            | Command::MessageClosed
            | Command::MessageDismissed
            | Command::MessageLink { .. }
            | Command::Robots { .. }
            | Command::Tools { .. }
            | Command::Link { .. }
            | Command::Set { account: None, .. } => return Some(command),
        }
        None
    }

    fn knows(&self, account: &AccountKey) -> bool {
        // An extension is there when its folder is, saved or not.
        if account.provider == ProviderId::PulseExtension {
            return self.backend.extensions().of(account).is_some();
        }
        account.is_primary() || self.backend.settings().account(account).is_some()
    }

    fn start(&mut self, place: Place) {
        if self.desk.running.is_some() {
            return;
        }
        self.desk.trouble = None;
        self.desk.count += 1;
        let messenger = Arc::new(Messenger {
            backend: self.backend.clone(),
            number: self.desk.count,
            told: self.desk.told.clone(),
            done: self.done.clone(),
        });
        let pages = Pages {
            done: self
                .words
                .say("Signed in. You can close this page and go back to Pulse."),
            failed: self.words.say("Sign-in failed. You can close this page."),
            closed: self.words.say("This page can be closed."),
        };
        let backend = self.backend.clone();
        let provider = place.account.provider;
        let task = tokio::spawn(async move {
            let mut ending = Ending {
                messenger: messenger.clone(),
                outcome: None,
            };
            ending.outcome = Some(backend.sign_in(provider, pages, messenger).await);
        });
        self.desk.running = Some(Attempt {
            number: self.desk.count,
            place,
            prompt: None,
            task: task.abort_handle(),
        });
    }

    /// Asked at every turn of the loop. What a cancelled sign-in still had to
    /// say is dropped, a login included.
    pub(super) fn hear_sign_in(&mut self) {
        let told = std::mem::take(&mut *lock(&self.desk.told));
        for (number, news) in told {
            let Some(running) = self.desk.running.as_mut().filter(|r| r.number == number) else {
                continue;
            };
            match news {
                News::Code(prompt) => running.prompt = Some(prompt),
                News::Ended(outcome) => {
                    let place = running.place.clone();
                    self.desk.running = None;
                    let trouble = match outcome {
                        Ok(granted) => self.signed_in(&place, granted),
                        Err(failure) => Some(Trouble::Failed(failure)),
                    };
                    self.desk.trouble = trouble.map(|trouble| (place, trouble));
                }
            }
        }
    }

    fn signed_in(&mut self, place: &Place, granted: Granted) -> Option<Trouble> {
        if place.adds {
            return self.add_signed_in(place.account.provider, granted);
        }
        let account = &place.account;
        // Removed meanwhile. A login kept now would belong to nothing.
        if !self.knows(account) {
            return None;
        }
        if !self.backend.keep(account, granted) {
            return Some(Trouble::NotKept);
        }
        // It may be another account now, so nothing of the old one stays.
        self.forget_answer(account);
        self.store.reset_reading(account);
        None
    }

    fn add_signed_in(&mut self, provider: ProviderId, granted: Granted) -> Option<Trouble> {
        let label = match &granted {
            // The whole address would take up the card's one line.
            Granted::Login(login) => login
                .account_name
                .as_deref()
                .and_then(|name| name.split('@').next())
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned),
            Granted::Token(_) => None,
        };
        let label = label.unwrap_or_else(|| self.numbered(provider));
        let Some(slot) = logins::new_slot() else {
            return Some(Trouble::NotKept);
        };
        let account = AccountKey { provider, slot };
        // The login first, so that no account is ever listed without one.
        if !self.backend.keep(&account, granted) {
            return Some(Trouble::NotKept);
        }
        if !self.list(&account, &label) {
            self.backend.forget(&account);
            return Some(Trouble::NotKept);
        }
        None
    }

    fn add_gateway(&mut self, provider: ProviderId) {
        let label = self.numbered(provider);
        let done = logins::new_slot()
            .is_some_and(|slot| self.list(&AccountKey { provider, slot }, &label));
        self.save_failed = !done;
    }

    /// Adds an account to the settings and to the rings, switched on and last.
    fn list(&mut self, account: &AccountKey, label: &str) -> bool {
        let done = self.backend.change(account, &|entry| {
            entry.enabled = true;
            entry.label = label.to_owned();
        });
        if done {
            self.store
                .add_extra_account(account.provider, &account.slot);
        }
        done
    }

    /// "Codex 2", or the next number that no other added account has.
    fn numbered(&self, provider: ProviderId) -> String {
        let settings = self.backend.settings();
        let name = registry::lookup(provider).map_or("Pulse", |found| found.meta().display_name);
        let taken: Vec<String> = of(&settings, provider)
            .iter()
            .filter_map(|account| settings.account(account))
            .map(|saved| saved.label.trim().to_owned())
            .collect();
        (2..)
            .map(|number| format!("{name} {number}"))
            .find(|label| !taken.contains(label))
            .unwrap_or_default()
    }

    /// Ends a sign-in for this account, and drops what was said about one.
    fn clear_desk(&mut self, account: &AccountKey) {
        if self
            .desk
            .running
            .as_ref()
            .is_some_and(|running| running.place.account == *account && !running.place.adds)
        {
            self.desk.running = None;
        }
        if self
            .desk
            .trouble
            .as_ref()
            .is_some_and(|(place, _)| place.account == *account)
        {
            self.desk.trouble = None;
        }
    }

    fn sign_out(&mut self, account: &AccountKey) {
        self.clear_desk(account);
        let done = self.backend.forget(account);
        self.save_failed = !done;
        if done {
            self.forget_answer(account);
            self.store.reset_reading(account);
        }
    }

    /// The login or key goes first. If it cannot be deleted the account stays,
    /// since nothing else would ever lead to it again.
    fn remove(&mut self, account: &AccountKey) {
        self.clear_desk(account);
        let id = account.id();
        let done = self.backend.forget(account)
            && self
                .backend
                .choose(&|settings| settings.accounts.retain(|saved| saved.id != id));
        self.save_failed = !done;
        if done {
            self.store.remove_extra_account(account);
            self.forget_answer(account);
        }
    }

    // What the settings window shows.

    pub(super) fn sign_in_groups(
        &self,
        meta: &ProviderMeta,
        account: &AccountKey,
        settings: &Settings,
    ) -> Vec<SectionView> {
        let mut groups = Vec::from_iter(self.browser_group(account, settings));
        let mut group = |title: &str, rows: Vec<OptionView>| {
            if !rows.is_empty() {
                groups.push(SectionView {
                    title: Some(self.words.say(title)),
                    rows,
                });
            }
        };
        if account.is_primary() && settings.is_enabled(account) && logins::signs_in_here(account) {
            group("Connection", self.own_login(account));
        }
        group("Accounts", self.more_accounts(meta, account));
        groups
    }

    pub(super) fn row(
        &self,
        account: &AccountKey,
        kind: Kind,
        id: &str,
        icon: &str,
        name: &str,
    ) -> OptionView {
        OptionView {
            id: id.into(),
            account: Some(account.id()),
            kind,
            icon: format!("line-{icon}"),
            name: self.words.say(name),
            note: None,
            value: String::new(),
            choices: Vec::new(),
            enabled: true,
        }
    }

    /// A row with one button.
    pub(super) fn button(
        &self,
        account: &AccountKey,
        id: &str,
        icon: &str,
        name: &str,
        says: &str,
        note: Option<String>,
    ) -> OptionView {
        OptionView {
            note,
            choices: vec![self.says(says)],
            ..self.row(account, Kind::Button, id, icon, name)
        }
    }

    pub(super) fn says(&self, text: &str) -> ChoiceView {
        ChoiceView {
            id: String::new(),
            name: self.words.say(text),
        }
    }

    /// Both are said before anyone starts: whose name is on the page, and that
    /// no service has agreed to this.
    fn warned(&self, first: &str, provider: ProviderId) -> Option<String> {
        let names = self.words.fill(
            "The page names %@, because Pulse signs in the way it does. Pulse is not an official integration.",
            &[named_on_page(provider)],
        );
        Some(format!("{}\n{names}", self.words.say(first)))
    }

    /// The button that starts a sign-in, or ends the one that is running.
    fn sign_in_row(&self, place: &Place, start: OptionView) -> Vec<OptionView> {
        let account = &place.account;
        let running = self.desk.running.as_ref();
        let Some(running) = running.filter(|running| running.place == *place) else {
            let mut rows = vec![OptionView {
                enabled: running.is_none(),
                ..start
            }];
            if let Some((_, trouble)) = self.desk.trouble.as_ref().filter(|(at, _)| at == place) {
                rows.push(OptionView {
                    note: Some(match trouble {
                        Trouble::NotKept => self.words.say("Couldn't save the login on this PC."),
                        Trouble::Failed(failure) => match failure.said() {
                            Said::Ours(text) => self.words.say(text),
                            Said::Theirs(text) => text.to_owned(),
                        },
                    }),
                    ..self.row(
                        account,
                        Kind::Fact,
                        "signInFailed",
                        "triangle-alert",
                        "Sign-in",
                    )
                });
            }
            return rows;
        };
        let mut rows = vec![OptionView {
            // The same row, so that the button in use is not replaced.
            note: Some(
                self.words
                    .say("Finish signing in on the page in your browser."),
            ),
            choices: vec![ChoiceView {
                id: CANCEL.into(),
                ..self.says("Cancel")
            }],
            ..start
        }];
        if let Some(prompt) = &running.prompt {
            rows.push(OptionView {
                note: Some(self.words.say(if prompt.prefilled {
                    "Already on the page. Sign in there first if asked, then approve it."
                } else {
                    "Copied. Sign in there first if asked, then paste it."
                })),
                value: prompt.code.clone(),
                choices: vec![self.says("Copy"), self.says("Open page")],
                ..self.row(account, Kind::Code, "openSignInPage", "hash", "Code")
            });
        }
        rows
    }

    /// Copilot, Grok Bot and JetBrains AI: the first account's own login.
    fn own_login(&self, account: &AccountKey) -> Vec<OptionView> {
        let copilot = account.provider == ProviderId::Copilot;
        let name = match account.provider {
            ProviderId::Copilot => "GitHub account",
            ProviderId::JetBrainsAI => "JetBrains account",
            _ => "Grok Build account",
        };
        let place = Place {
            account: account.clone(),
            adds: false,
        };
        let running = self
            .desk
            .running
            .as_ref()
            .is_some_and(|running| running.place == place);
        let start = |says: &str, note: Option<String>| {
            self.button(account, "signIn", "user-round", name, says, note)
        };
        let sign_out = |name: &str, note: Option<String>| {
            self.button(account, "signOut", "user-round", name, "Sign out", note)
        };
        if running || !self.backend.is_signed_in(account) {
            let first = match account.provider {
                ProviderId::Copilot => {
                    "Authorize on GitHub's page. Pulse asks only to read your profile."
                }
                ProviderId::JetBrainsAI => {
                    "Optional. Without it, Pulse reads only the quota the IDE saved."
                }
                _ => "Opens the provider's own sign-in page.",
            };
            let note = self.warned(first, account.provider);
            return self.sign_in_row(&place, start("Sign in…", note));
        }
        let lapsed = matches!(
            self.reading(account).state,
            State::Unavailable {
                reason: Unavailability::SignedOut
            }
        );
        if lapsed {
            let note = "The saved login has expired or was refused. Sign in again.";
            let start = start("Sign in again…", Some(self.words.say(note)));
            let mut rows = self.sign_in_row(&place, start);
            rows.push(sign_out("Sign out", None));
            return rows;
        }
        vec![sign_out(
            name,
            Some(self.words.say(if copilot {
                "Signed in. Pulse holds a read-only token on this PC."
            } else {
                "Signed in. Pulse holds the token on this PC."
            })),
        )]
    }

    fn more_accounts(&self, meta: &ProviderMeta, account: &AccountKey) -> Vec<OptionView> {
        let opens = "Opens the provider's own sign-in page.";
        if account.is_primary() {
            let add = |says: &str, note: Option<String>| {
                self.button(
                    account,
                    "addAccount",
                    "circle-plus",
                    "Add another account",
                    says,
                    note,
                )
            };
            if logins::adds_by_address(meta.id) {
                let note = "Another gateway with its own address, key and name.";
                return vec![add("Add", Some(self.words.say(note)))];
            }
            if logins::adds_by_sign_in(meta.id) {
                let place = Place {
                    account: account.clone(),
                    adds: true,
                };
                return self.sign_in_row(&place, add("Sign in…", self.warned(opens, meta.id)));
            }
            return Vec::new();
        }
        let mut rows = Vec::new();
        let signs_in = logins::keeps_login(account);
        if signs_in {
            let place = Place {
                account: account.clone(),
                adds: false,
            };
            let start = self.button(
                account,
                "signIn",
                "user-round",
                "Sign in again…",
                "Sign in…",
                self.warned(opens, meta.id),
            );
            rows = self.sign_in_row(&place, start);
        }
        let forgets = if signs_in {
            "Forgets its login and takes it off the rail."
        } else {
            "Forgets its address and key and takes it off the rail."
        };
        rows.push(self.button(
            account,
            "removeAccount",
            "trash",
            "Remove account",
            "Remove",
            Some(self.words.say(forgets)),
        ));
        rows
    }
}

#[cfg(test)]
#[path = "accounts_tests.rs"]
mod tests;
