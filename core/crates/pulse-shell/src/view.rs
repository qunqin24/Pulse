//! One picture of everything the window shows, already in the user's language.
use crate::{
    card_parts::{ForecastView, ShareView},
    dates,
    detail::CardCurve,
    history::{History, HistoryView, Today},
    message::MessageView,
    metrics::MetricView,
    notices::NoticeView,
    options::{OptionView, PageView, SectionView},
    placement::Dock,
    shortcuts::ShortcutView,
    usage_pages,
    words::Words,
};
use chrono::Timelike;
use chrono_tz::Tz;
use pulse_engine::{
    money::Money,
    usage_report::{BalanceFormatting, balance_text, format_reported},
};
use pulse_model::{
    AccountKey, Estimate, Expiry, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UnitBalance, UsageWindow, WindowClockDirection,
};
use pulse_native::logins::signs_in_here;
use pulse_providers::{browser_sessions::session, registry};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const CAUTION: f64 = 0.5;

/// What the user chose about the figures and the rings.
#[derive(Clone, Copy)]
pub struct Choices {
    /// Counts down rather than up.
    pub remaining: bool,
    /// Where a ring turns red, 0 to 1.
    pub warning: f64,
    pub second_ring: bool,
    /// The arc for the time until the reset, when it is shown.
    pub clock: Option<WindowClockDirection>,
}

#[cfg(test)]
impl Choices {
    pub const USUAL: Self = Self {
        remaining: false,
        warning: 0.75,
        second_ring: false,
        clock: None,
    };
}

/// The fixed texts the window itself needs, by their English form.
pub const LABELS: [&str; 25] = [
    "API estimate",
    "API and pay-as-you-go",
    "Application",
    "Choose providers",
    "Connection",
    "Each day's tokens, today on the right",
    "Enabled",
    "Extensions",
    "No matches",
    "Open Pulse",
    "Overview",
    "Panel",
    "Paste a new one to replace what is saved.",
    "Pulse couldn't open its settings window. Install Pulse again.",
    "Quit Pulse",
    "Refresh",
    "Refreshing…",
    "Remove",
    "Save",
    "Search",
    "Server address",
    "Settings",
    "Subscriptions",
    "Switch on a provider to see its usage here.",
    "Tokens",
];

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    Good,
    Caution,
    Warning,
    Spent,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limit {
    pub name: String,
    pub reset: String,
    /// How much of the bar is filled, 0 to 1.
    pub fraction: f64,
    pub tone: Tone,
    pub used: String,
    /// The two halves of `used`, for a figure larger than its word.
    pub percent: String,
    pub word: String,
    /// What the limit is worth at published prices, in words that say it is
    /// an estimate. Only once this computer's records have been read.
    pub value: Option<String>,
    /// How it is going. Off until the user asks for it.
    pub forecast: Option<ForecastView>,
    /// The allowance in its own unit, "5,843 / 6,000".
    pub amount: Option<String>,
}

/// The arc of a ring. None is drawn for a reading without a percentage.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ring {
    pub fraction: f64,
    pub tone: Tone,
    /// The user's own, in place of the tone's.
    pub colour: Option<String>,
}

/// The rings at the edge of the screen.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RailView {
    pub shown: bool,
    pub dock: Dock,
    /// How far across and down the room it can move in it is, 0 to 1.
    pub across: f64,
    pub down: f64,
    /// Goes to an edge that it is brought near to.
    pub snaps: bool,
    pub screen: Option<String>,
    /// How much larger than usual it is, and how far apart the rings are.
    pub size: f64,
    pub spacing: f64,
    pub round: bool,
    pub light: bool,
    /// Something goes round a ring while it is refreshed or its tool works.
    pub moves: bool,
    pub segmented: bool,
    /// The figures of a rail that is upright, of one that lies across, and
    /// whether those are beside the rings when it is free.
    pub figures: bool,
    pub figures_across: bool,
    pub figures_beside: bool,
    pub label_above: bool,
    /// Room is kept for the arc outside each ring.
    pub clock: bool,
    pub hides_in_full_screen: bool,
    pub hides_from_capture: bool,
    pub collapses: bool,
    pub follows_pointer: bool,
    /// What the sliver is coloured with while the rings are in the edge.
    pub alert: Option<Tone>,
    /// How many utilities stand after the accounts. The window hands it back
    /// when it asks where everything goes.
    #[serde(default)]
    pub tools: usize,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Balance {
    pub title: String,
    pub text: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub id: String,
    /// The account a ring of one model group belongs to, whose `id` is then
    /// the account's and the group. None for a whole account.
    pub owner: Option<String>,
    pub name: String,
    /// An icon's name, or "file:" and an extension's own picture.
    pub icon: String,
    pub plan: Option<String>,
    /// The overview's figure: a percentage, else money, else a dash.
    pub figure: String,
    pub alert: bool,
    /// The overview's second line.
    pub detail: Option<String>,
    pub updated: Option<String>,
    /// Why there is no reading.
    pub message: Option<String>,
    pub limits: Vec<Limit>,
    /// Which of `limits` the figure and the ring are about.
    pub lead: Option<usize>,
    pub balance: Option<Balance>,
    /// "Codex usage", over the card.
    pub title: String,
    pub ring: Option<Ring>,
    /// The next-fullest limit, inside the ring.
    pub second: Option<Ring>,
    /// How far through its time the ring's limit is, or how much is left.
    pub clock: Option<f64>,
    /// This account alone is being read, because its ring was clicked.
    pub refreshing: bool,
    /// The provider's own tool is answering on this computer.
    pub working: bool,
    /// A robot is drawn in its ring, once its first frame has come.
    pub robot: bool,
    /// None where this computer keeps no records, or they are switched off.
    pub history: Option<HistoryView>,
    /// Only for the account whose card was opened last.
    pub curve: Option<CardCurve>,
    /// How the ring's limit got where it is, for the same account: the
    /// panel's small line. Empty until there are two readings.
    pub trace: Vec<Vec<[f64; 2]>>,
    pub share: Option<ShareView>,
    /// Codex's limit reset credits.
    pub credits: Vec<Balance>,
    /// An extension's figures that are not limits.
    pub metrics: Vec<MetricView>,
    /// "Open Codex usage page", where the provider has one.
    pub usage_page: Option<String>,
}

/// What a provider needs from the user.
#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Needs {
    Login,
    Key,
    Cookie,
    KeyAndAddress,
    /// Pulse signs in itself, with the rows under `groups`.
    SignIn,
    /// An extension, whose program has its own sign-in. The sidebar lists
    /// these apart.
    Extension,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceView {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub enabled: bool,
    /// Paid by use rather than by subscription.
    pub api: bool,
    /// Its settings, above the connection.
    pub rows: Vec<OptionView>,
    /// Signing in, and the provider's other accounts, below the connection.
    pub groups: Vec<SectionView>,
    pub needs: Needs,
    /// Signing in on the provider's own page, where that can be offered.
    pub web: Option<crate::service::WebSignInView>,
    /// What the field for pasting asks for.
    pub key_name: String,
    /// What to enter, or whose login is used.
    pub note: String,
    /// "API key saved", when one is.
    pub saved: Option<String>,
    pub address: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Picture {
    pub language: &'static str,
    /// The family chosen in the settings, None for Windows' own.
    pub font: Option<String>,
    pub labels: BTreeMap<&'static str, String>,
    pub notice: Option<String>,
    /// Notifications to post now. Each is in one picture only.
    pub notices: Vec<NoticeView>,
    /// The settings page a link asks for. In one picture only.
    pub open: Option<String>,
    pub refreshing: bool,
    pub rail: RailView,
    /// The utilities on the rail, after the accounts' rings. Their figures
    /// come by themselves, as `{"tools":…}`.
    pub tools: Vec<crate::utilities::Tool>,
    /// To be registered with Windows. None while the settings window records
    /// one, when none of them may act.
    pub shortcuts: Option<Vec<ShortcutView>>,
    pub pages: Vec<PageView>,
    pub tooltip: String,
    /// The developer's message, while its window is to be open.
    pub message: Option<MessageView>,
    /// What every tool on this computer used today, over the overview.
    pub today: Option<Today>,
    /// The animated year in review, in the weeks it can be played.
    pub year: Option<YearOffer>,
    /// The request for a star on GitHub, once.
    pub star: Option<StarView>,
    /// A downloaded update waits for Pulse to be idle: the windows say when.
    pub install_waits: bool,
    pub accounts: Vec<AccountView>,
    /// The rings of the rail, where an account has one per model group. None
    /// while they are the accounts themselves.
    pub rings: Option<Vec<AccountView>>,
    pub services: Vec<ServiceView>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StarView {
    pub text: String,
    pub button: String,
    pub address: String,
}

/// In the picture while there is a year to play.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YearOffer {
    /// "2026 Year in Review", the menu item's words too.
    pub title: String,
    pub text: String,
    pub play: String,
    pub close: String,
    /// Its place on the settings pages was not closed.
    pub banner: bool,
}

/// What the words around a reading depend on.
pub struct Teller<'a> {
    pub words: &'a Words,
    pub now: Instant,
    pub zone: Tz,
    /// The Windows clock shows 15:00 rather than 3:00 PM.
    pub clock24: bool,
    pub choices: Choices,
    /// What estimates are shown in. Nothing a provider reports is converted.
    pub money: Money,
}

struct Units<'a>(&'a Words);

impl BalanceFormatting for Units<'_> {
    fn format_credit(&self, amount: f64, currency: &str) -> String {
        format_reported(amount, currency)
    }
    fn format_unit_balance(&self, provider: ProviderId, balance: &UnitBalance) -> Option<String> {
        let english = pulse_engine::usage_report::EnglishBalanceFormatting
            .format_unit_balance(provider, balance)?;
        if let Some((amount, reserved)) = english
            .strip_suffix(" reserved")
            .and_then(|text| text.split_once(" credits, "))
        {
            return Some(self.0.fill("%@ credits, %@ reserved", &[amount, reserved]));
        }
        for unit in ["credits", "points"] {
            if let Some(amount) = english.strip_suffix(unit) {
                return Some(self.0.fill(&format!("%@ {unit}"), &[amount.trim_end()]));
            }
        }
        Some(english)
    }
}

/// At most one decimal, with thousands grouped.
pub fn amount(value: f64) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    let rounded = format!("{:.1}", value.abs());
    let (whole, tenth) = rounded.split_once('.').unwrap_or((&rounded, "0"));
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    let sign = if value < 0. { "-" } else { "" };
    if tenth == "0" {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}.{tenth}")
    }
}

fn is_unavailable(usage: &ProviderUsage) -> Option<Unavailability> {
    match usage.state {
        State::Unavailable { reason } => Some(reason),
        _ => None,
    }
}

pub fn tone(window: &UsageWindow, warning: f64) -> Tone {
    if window.is_spent() {
        Tone::Spent
    } else if window.used_fraction < CAUTION {
        Tone::Good
    } else if window.used_fraction < warning {
        Tone::Caution
    } else {
        Tone::Warning
    }
}

/// The limit the overview and the tooltip may show as a percentage. One Pulse
/// worked out itself is left out: there is no room to say it is an estimate.
fn reported_window<'a>(usage: &'a ProviderUsage, pin: Option<&str>) -> Option<&'a UsageWindow> {
    if is_unavailable(usage).is_some() {
        return None;
    }
    usage
        .headline_window(pin)
        .filter(|window| window.estimate.is_none())
}

/// The limit the ring is about. Here one Pulse worked out is drawn too: the
/// figure beside the ring stays the balance itself, and the card names what it
/// is measured against.
fn ringed_window<'a>(usage: &'a ProviderUsage, pin: Option<&str>) -> Option<&'a UsageWindow> {
    usage
        .headline_window(pin)
        .filter(|_| is_unavailable(usage).is_none())
}

/// The account whose reported limit is the fullest, for the tray icon's
/// tooltip; a tie goes to the one listed first.
pub fn fullest(readings: &[(ProviderUsage, Option<String>)]) -> Option<String> {
    let mut best: Option<(&ProviderUsage, &UsageWindow)> = None;
    for (usage, pin) in readings {
        if let Some(window) = reported_window(usage, pin.as_deref()) {
            if best.is_none_or(|(_, fullest)| window.used_fraction > fullest.used_fraction) {
                best = Some((usage, window));
            }
        }
    }
    best.map(|(usage, _)| usage.id())
}

impl Teller<'_> {
    pub fn say(&self, key: &str) -> String {
        self.words.say(key)
    }

    pub fn percent(&self, window: &UsageWindow) -> String {
        format!("{}%", window.percent_value(self.choices.remaining))
    }

    fn ring(&self, window: &UsageWindow) -> Ring {
        let used = if window.used_fraction.is_finite() {
            window.used_fraction.clamp(0., 1.)
        } else {
            0.
        };
        Ring {
            // Full when spent, whichever way it counts: nothing left would
            // otherwise be no arc at all.
            fraction: if window.is_spent() {
                1.
            } else if self.choices.remaining {
                1. - used
            } else {
                used
            },
            tone: tone(window, self.choices.warning),
            colour: None,
        }
    }

    pub fn time(&self, at: Instant) -> String {
        let local = at.with_timezone(&self.zone);
        let minute = local.minute();
        if self.clock24 {
            return format!("{}:{minute:02}", local.hour());
        }
        let (afternoon, hour) = local.hour12();
        let (before, after) = match (self.words.language, afternoon) {
            ("zh-Hans" | "zh-Hant", false) => ("上午", ""),
            ("zh-Hans" | "zh-Hant", true) => ("下午", ""),
            ("ja", false) => ("午前", ""),
            ("ja", true) => ("午後", ""),
            ("ko", false) => ("오전 ", ""),
            ("ko", true) => ("오후 ", ""),
            (_, false) => ("", " AM"),
            (_, true) => ("", " PM"),
        };
        format!("{before}{hour}:{minute:02}{after}")
    }

    fn is_today(&self, at: Instant) -> bool {
        at.with_timezone(&self.zone).date_naive() == self.now.with_timezone(&self.zone).date_naive()
    }

    pub fn day(&self, at: Instant) -> String {
        dates::day(
            self.words.language,
            at.with_timezone(&self.zone).date_naive(),
        )
    }

    /// "Dec 24, 2026".
    pub fn date(&self, at: Instant) -> String {
        dates::full(
            self.words.language,
            at.with_timezone(&self.zone).date_naive(),
        )
    }

    /// The time alone today; the day as well on any other day.
    pub fn moment(&self, at: Instant) -> String {
        if self.is_today(at) {
            self.time(at)
        } else {
            let between = if self.words.language == "en" {
                ", "
            } else {
                " "
            };
            format!("{}{between}{}", self.day(at), self.time(at))
        }
    }

    pub fn name(&self, window: &UsageWindow) -> String {
        if let Some(label) = &window.label {
            return label.clone();
        }
        let base = match window.kind {
            Kind::FiveHour => self.say("5-hour limit"),
            Kind::Weekly => self.say("Weekly limit"),
            Kind::Spend => self.say("Spend limit"),
            Kind::Balance => self.say("Balance"),
            Kind::Daily => self.say("Daily limit"),
            Kind::Messages => self.say("Message allowance"),
            Kind::Monthly => self.say("Monthly limit"),
            Kind::TopUp => self.say("Top-up pack"),
            Kind::Credits => self.say("Credit allowance"),
            Kind::SharedCredits => self.say("Team credits"),
            Kind::PlanCredits => self.say("Plan credits"),
            Kind::DedicatedCredits => self.say("Dedicated credits"),
            Kind::RewardCredits => self.say("Reward credits"),
            Kind::Other { seconds } if seconds >= 86_400 && seconds % 86_400 == 0 => self
                .words
                .fill("%@-day limit", &[&(seconds / 86_400).to_string()]),
            Kind::Other { seconds } => {
                let hours = ((seconds as f64 / 3_600.).round() as i64).max(1);
                self.words.fill("%@-hour limit", &[&hours.to_string()])
            }
        };
        let estimate = window.estimate.map(|estimate| {
            self.say(match estimate {
                Estimate::PlanPrice => "estimated",
                Estimate::SinceTopUp => "since top-up",
                Estimate::YourBudget => "of your budget",
            })
        });
        [Some(base), window.scope.clone(), estimate]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// Whichever comes first, credits lapsing or the reset. A length is stated
    /// only when the provider stated it.
    fn reset(&self, window: &UsageWindow) -> String {
        if let Some(expiry) = &window.next_expiry {
            if window.resets_at.is_none_or(|reset| expiry.at < reset) {
                return self.expiry(expiry);
            }
        }
        if let Some(reset) = window.resets_at {
            return self.words.fill("Resets %@", &[&self.moment(reset)]);
        }
        if !window.reports_length {
            return String::new();
        }
        let hours = window.window_seconds as f64 / 3_600.;
        if hours >= 24. {
            let days = (hours / 24.).round().to_string();
            self.words.fill("%@ days", &[&days])
        } else {
            self.words.fill("%@ hours", &[&hours.round().to_string()])
        }
    }

    fn expiry(&self, expiry: &Expiry) -> String {
        let date = if self.is_today(expiry.at) {
            self.time(expiry.at)
        } else {
            self.day(expiry.at)
        };
        if expiry.covers_remainder == Some(true) {
            return match expiry.lots {
                Some(lots) => self.words.fill(
                    "All expire from %@, in %@ lots",
                    &[&date, &lots.to_string()],
                ),
                None => self.words.fill("All expire %@", &[&date]),
            };
        }
        match expiry.total_amount {
            Some(total) => self.words.fill(
                "From %@: %@ credits expire in turn",
                &[&date, &amount(total)],
            ),
            None => self
                .words
                .fill("%@: %@ credits expire", &[&date, &amount(expiry.amount)]),
        }
    }

    fn updated(&self, at: Instant) -> String {
        let minutes = (self.now - at).num_minutes();
        if minutes < 1 {
            return self.say("Updated just now");
        }
        let ago = if minutes < 60 {
            self.words.fill("%@ min. ago", &[&minutes.to_string()])
        } else if minutes < 24 * 60 {
            self.words
                .fill("%@ hr. ago", &[&(minutes / 60).to_string()])
        } else {
            self.moment(at)
        };
        self.words.fill("Updated %@", &[&ago])
    }

    pub fn money(&self, amount: f64, currency: &str) -> String {
        Units(self.words).format_credit(amount, currency)
    }

    pub fn message(&self, account: &AccountKey, reason: Unavailability) -> String {
        self.say(match reason {
            // Not in the provider's own tool, which has another login.
            Unavailability::SignedOut
            | Unavailability::NotSignedIn
            | Unavailability::NotConnected
            | Unavailability::ClaudeLoginExpired
            | Unavailability::SignInRequired
            | Unavailability::GrokLoginExpired
                if signs_in_here(account) =>
            {
                if account.is_primary() {
                    "Sign in from Settings to see usage."
                } else {
                    "Sign in to this account again in Settings."
                }
            }
            // Nobody has named its cookies, so they can only be pasted.
            Unavailability::SessionMissing if session(account.provider, None).is_none() => {
                "Paste this service's cookie in Settings to see usage."
            }
            Unavailability::SessionExpired if session(account.provider, None).is_none() => {
                "The saved cookie has expired. Sign in on the website again, then paste the new cookie in Settings."
            }
            reason => message(reason),
        })
    }

    pub fn account(
        &self,
        usage: &ProviderUsage,
        name: String,
        icon: &str,
        pin: Option<&str>,
        history: Option<&History>,
    ) -> AccountView {
        let reason = is_unavailable(usage);
        let money = match reason {
            Some(_) => None,
            None => balance_text(usage, &Units(self.words)).or_else(|| {
                usage
                    .codex_credits
                    .map(|credits| self.words.fill("%@ credits", &[&amount(credits)]))
            }),
        };
        let window = reported_window(usage, pin);
        let detail = match window {
            Some(window) => Some(
                [self.name(window), self.reset(window)]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
            ),
            None if money.is_none() => Some(self.say("No reading")),
            None => None,
        };
        let counted = if self.choices.remaining {
            "%@ Left"
        } else {
            "%@ Used"
        };
        AccountView {
            id: usage.id(),
            owner: None,
            title: self.words.fill("%@ usage", &[&name]),
            name,
            icon: icon.to_owned(),
            plan: usage.plan.clone(),
            figure: window
                .map(|window| self.percent(window))
                .or_else(|| money.clone())
                .unwrap_or_else(|| "–".into()),
            refreshing: false,
            working: false,
            robot: false,
            usage_page: usage_pages::of(usage.account.provider).map(|_| {
                let provider = registry::lookup(usage.account.provider);
                let name = provider.map_or("", |provider| provider.meta().display_name);
                self.words.fill("Open %@ usage page", &[name])
            }),
            ring: ringed_window(usage, pin).map(|window| self.ring(window)),
            second: window
                .filter(|_| self.choices.second_ring)
                .and_then(|_| usage.second_window(pin))
                .filter(|window| window.estimate.is_none())
                .map(|window| self.ring(window)),
            clock: self.choices.clock.and_then(|direction| {
                window.and_then(|window| window.window_clock_fraction(direction, self.now))
            }),
            alert: window.is_some_and(|window| {
                matches!(
                    tone(window, self.choices.warning),
                    Tone::Warning | Tone::Spent
                )
            }),
            detail,
            updated: usage.observed_at.map(|at| self.updated(at)),
            message: reason.map(|reason| self.message(&usage.account, reason)),
            limits: usage
                .windows
                .iter()
                .map(|window| (window, self.ring(window)))
                .map(|(window, bar)| Limit {
                    name: self.name(window),
                    reset: self.reset(window),
                    fraction: bar.fraction,
                    tone: bar.tone,
                    used: self.words.fill(counted, &[&self.percent(window)]),
                    percent: self.percent(window),
                    word: self.words.fill(counted, &[""]).trim().to_owned(),
                    value: history.and_then(|history| self.value(usage, window, history)),
                    forecast: None,
                    amount: None,
                })
                .collect(),
            lead: window.and_then(|lead| {
                usage
                    .windows
                    .iter()
                    .position(|window| std::ptr::eq(window, lead))
            }),
            balance: money.map(|money| Balance {
                title: self.say(if usage.credit_remaining.is_some() {
                    "Balance"
                } else {
                    "Usage credits"
                }),
                text: self.words.fill("%@ remaining", &[&money]),
            }),
            history: history.map(|history| self.history(history)),
            curve: None,
            trace: Vec::new(),
            share: None,
            credits: Vec::new(),
            metrics: self.card_metrics(&usage.metrics),
        }
    }
}

/// The Mac's words, except where they name something Windows does not have:
/// the status line, macOS or a Mac.
fn message(reason: Unavailability) -> &'static str {
    use Unavailability::*;
    match reason {
        Loading => "Loading…",
        NotConnected | ClaudeSignInRequired => "Sign in to Claude Code to see usage.",
        AwaitingResponse => "Waiting for the next Claude Code response.",
        NoLimitsReported => "No limits reported.",
        SignInRequired => "Sign in to Codex to see usage.",
        ClaudeLoginExpired => {
            "Claude Code's saved login has expired. Use Claude Code once to renew it."
        }
        ClaudeDesktopNotSignedIn => "Sign in to the Claude desktop app to see usage.",
        ClaudeDesktopKeyRefused | CursorKeyRefused | LocalLoginExpired => {
            "The saved login has expired. Sign in again with the service's own app or tool."
        }
        ClaudeDesktopSessionExpired => {
            "The Claude desktop app's session was refused. Open it and sign in again."
        }
        CodexNotInstalled => "Codex isn't installed.",
        CodexServerFailed => "Couldn't start the Codex helper.",
        KiroNotInstalled => "Kiro CLI isn't installed.",
        KiroVersionUnsupported => "Update Kiro CLI to read subscription usage.",
        KiroSignInRequired => "Sign in to Kiro CLI to see usage.",
        AntigravityNotRunning => "Open Antigravity to see its usage.",
        AntigravityNotAnswering => {
            "Antigravity is open but didn't answer. Restarting it usually helps."
        }
        CursorSignInRequired => "Sign in to Grok Build to see usage.",
        CursorLoginExpired => "Grok Build's saved login was refused. Open Grok Build to renew it.",
        GrokSignInRequired => "Sign in to Grok to see usage.",
        GrokLoginExpired => "Grok's login expired. Use Grok to renew it.",
        GrokBotNotIncluded => "This Grok Build plan doesn't include Grok Bot.",
        SignedOut | NotSignedIn | LocalLoginMissing => {
            "Sign in with this service's own app or command-line tool first."
        }
        SessionMissing
        | XiaomiSessionMissing
        | QoderSessionMissing
        | StepFunSessionMissing
        | OllamaSessionMissing => "Read a browser session in Settings.",
        LocalAppClosed => "Open the service's app, or read a browser session in Settings.",
        SessionExpired
        | XiaomiSessionExpired
        | QoderSessionExpired
        | StepFunSessionExpired
        | OllamaSessionExpired => {
            "The browser session expired. Sign in on the website, then read it again in Settings."
        }
        OllamaPageChanged => "Ollama's page has changed and can no longer be read.",
        VolcengineCLIMissing => {
            "Install arkcli and run `arkcli auth login`, or add access keys in Settings."
        }
        AntigravityCLIMissing => {
            "The agy CLI isn't installed. Install it, or choose another source in Settings."
        }
        AntigravityCLIOutdated => {
            "This version of the agy CLI can't report usage. Update it to 1.1.11 or later."
        }
        AntigravityCLIOutdatedOnWindows => {
            "This version of the agy CLI can't report usage. Update it to 1.5.28 or later."
        }
        VolcengineSignInRequired => "arkcli isn't signed in. Run `arkcli auth login`.",
        ZaiNoCodingPlan => "That key works. The account has no Coding Plan running on it.",
        DevinAppMissing => "Devin isn't installed.",
        DevinPlanUnread => "Open Devin and sign in, so it can record your plan.",
        DevinOrganizationMissing => {
            "Add your Devin organization after the token, separated by a space."
        }
        XiaomiNoCodingPlan => "No Coding Plan on this Xiaomi account.",
        QoderNoCredits => "This Qoder account has no credits.",
        StepFunNoPlan => "No Step Plan on this StepFun account.",
        ServerAddressMissing => "Add the server address in Settings.",
        ServerAddressRefused => {
            "The address needs https://, unless the server is on your own network."
        }
        ApiKeyMissing => "Add an API key in Settings.",
        ApiKeyRefused => "That key was refused. Check it in Settings.",
        Unreachable => "The service didn't respond.",
        SystemProxyOff => "No system proxy is switched on in Windows, so Pulse didn't connect.",
        UnreadableReply => "Couldn't read the reply.",
        RateLimited => "Checking too often — easing off.",
        ServerError => "The service returned an error.",
        ExtensionMissing => "This extension's program can't be run. Check its folder.",
        ExtensionTimedOut => "The extension didn't answer in time.",
        ExtensionFailed => "The extension stopped with an error.",
        ExtensionSignedOut => "The extension says its login has expired.",
        LocalAppMissing => "Nothing saved on this PC yet. Open the service's app once, then retry.",
        LocalAppNotRunning => "Open the service's app to see usage.",
        LocalQuotaUnsaved => "The app didn't save a quota Pulse can read on this PC.",
        NoPlan => "This account has no plan with usage limits.",
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::options::Pages;
    use pulse_model::{AccountKey, CreditAmount};
    use pulse_native::settings::Settings;

    const ALL_REASONS: [&str; 67] = [
        "loading",
        "notConnected",
        "awaitingResponse",
        "noLimitsReported",
        "signInRequired",
        "claudeSignInRequired",
        "claudeLoginExpired",
        "claudeDesktopNotSignedIn",
        "claudeDesktopKeyRefused",
        "claudeDesktopSessionExpired",
        "codexNotInstalled",
        "codexServerFailed",
        "kiroNotInstalled",
        "kiroVersionUnsupported",
        "kiroSignInRequired",
        "antigravityNotRunning",
        "antigravityNotAnswering",
        "cursorSignInRequired",
        "cursorLoginExpired",
        "cursorKeyRefused",
        "grokSignInRequired",
        "grokLoginExpired",
        "grokBotNotIncluded",
        "signedOut",
        "notSignedIn",
        "ollamaSessionMissing",
        "ollamaSessionExpired",
        "ollamaPageChanged",
        "volcengineCLIMissing",
        "antigravityCLIMissing",
        "antigravityCLIOutdated",
        "volcengineSignInRequired",
        "zaiNoCodingPlan",
        "devinAppMissing",
        "devinPlanUnread",
        "devinOrganizationMissing",
        "xiaomiSessionMissing",
        "xiaomiSessionExpired",
        "xiaomiNoCodingPlan",
        "qoderSessionMissing",
        "qoderSessionExpired",
        "qoderNoCredits",
        "stepFunSessionMissing",
        "stepFunSessionExpired",
        "stepFunNoPlan",
        "serverAddressMissing",
        "serverAddressRefused",
        "apiKeyMissing",
        "apiKeyRefused",
        "unreachable",
        "systemProxyOff",
        "unreadableReply",
        "rateLimited",
        "serverError",
        "extensionMissing",
        "extensionTimedOut",
        "extensionFailed",
        "extensionSignedOut",
        "sessionMissing",
        "sessionExpired",
        "localLoginMissing",
        "localLoginExpired",
        "localAppMissing",
        "localAppClosed",
        "localAppNotRunning",
        "localQuotaUnsaved",
        "noPlan",
    ];

    fn at(text: &str) -> Instant {
        text.parse().unwrap()
    }

    fn teller<'a>(words: &'a Words, clock24: bool) -> Teller<'a> {
        Teller {
            words,
            now: at("2026-10-18T01:00:00Z"),
            zone: chrono_tz::Asia::Shanghai,
            clock24,
            choices: Choices::USUAL,
            money: Money::default(),
        }
    }

    fn window(used: f64, reset: &str) -> UsageWindow {
        UsageWindow::new("w", Kind::Weekly, used, 604_800, Some(at(reset)))
    }

    fn live(windows: Vec<UsageWindow>) -> ProviderUsage {
        let mut usage = ProviderUsage::new(
            AccountKey::primary(ProviderId::Codex),
            State::Live,
            Some(at("2026-10-18T00:57:00Z")),
        );
        usage.windows = windows;
        usage
    }

    fn fullest_of(readings: &[ProviderUsage]) -> Option<String> {
        let readings: Vec<_> = readings.iter().map(|usage| (usage.clone(), None)).collect();
        fullest(&readings)
    }

    /// Every sentence the window can show, in every language.
    #[test]
    fn nothing_is_left_in_english() {
        let mut keys: Vec<&str> = LABELS.to_vec();
        for reason in ALL_REASONS {
            let reason: Unavailability = serde_json::from_value(serde_json::json!(reason)).unwrap();
            keys.push(message(reason));
        }
        keys.extend([
            "5-hour limit",
            "Weekly limit",
            "Spend limit",
            "Balance",
            "Daily limit",
            "Message allowance",
            "Monthly limit",
            "Top-up pack",
            "Credit allowance",
            "Team credits",
            "Plan credits",
            "Dedicated credits",
            "Reward credits",
            "%@-day limit",
            "%@-hour limit",
            "estimated",
            "since top-up",
            "of your budget",
            "Resets %@",
            "%@ days",
            "%@ hours",
            "All expire %@",
            "All expire from %@, in %@ lots",
            "From %@: %@ credits expire in turn",
            "%@: %@ credits expire",
            "Updated just now",
            "Updated %@",
            "%@ min. ago",
            "%@ hr. ago",
            "%@ Used",
            "%@ remaining",
            "No reading",
            "Usage credits",
            "%@ credits",
            "%@ points",
            "%@ credits, %@ reserved",
        ]);
        for language in crate::words::LANGUAGES {
            let words = Words::new(language);
            for key in &keys {
                assert!(words.has(key), "{language}: {key}");
                let text = words.say(key);
                assert!(
                    !text.contains("macOS") && !text.contains("Mac"),
                    "{language}: {text}"
                );
            }
        }
    }

    const PANEL: &str = include_str!("../../../../windows/Pulse/Panel.cs");
    const SHELL: &str = include_str!("../../../../windows/Pulse/Shell.cs");
    const CARD: &str = include_str!("../../../../windows/Pulse/Card.cs");
    const RAIL: &str = include_str!("../../../../windows/Pulse/Rail.cs");
    const SETTINGS: &str = include_str!("../../../../windows/PulseSettings/SettingsWindow.cs");
    const SERVICE: &str = include_str!("../../../../windows/PulseSettings/ProviderPage.cs");
    pub const RECORDS: &str = concat!(
        include_str!("../../../../windows/Pulse/Picture.cs"),
        include_str!("../../../../windows/Pulse/Placement.cs")
    );

    /// A C# record names the same fields as the JSON it is read from.
    pub fn same_fields(records: &str, record: &str, sent: &serde_json::Value) {
        let start = format!("public sealed record {record}(");
        let fields = records.split(&start).nth(1).expect(record);
        // `Dictionary<string, string>` holds the only comma that is not
        // between two fields.
        let fields = fields
            .split(')')
            .next()
            .unwrap()
            .replace("string, string", "");
        let mut read: Vec<String> = fields
            .split(',')
            .map(|field| {
                let name = field.split_whitespace().last().unwrap();
                name[..1].to_lowercase() + &name[1..]
            })
            .collect();
        read.sort();
        let mut sent: Vec<&String> = sent.as_object().expect(record).keys().collect();
        sent.sort();
        assert_eq!(read.iter().collect::<Vec<_>>(), sent, "{record}");
    }

    const TOOLS: &str = include_str!("../../../../windows/Pulse/Tools.cs");

    #[test]
    fn the_window_reads_every_field_of_a_utility() {
        use crate::utilities::{Tool, rules, views};
        let state = views::State {
            battery: Some(views::BatteryNow::default()),
            devices: vec![rules::Device {
                name: "Mouse".into(),
                charge: 0.5,
            }],
            cpu_apps: Some(vec![rules::Load {
                name: "App".into(),
                amount: 0.5,
                path: None,
            }]),
            speeds: vec![(1., 1.), (2., 2.)],
            ..Default::default()
        };
        let message = serde_json::to_value(state.message(&Words::new("en"), &Tool::ALL)).unwrap();
        same_fields(TOOLS, "ToolMessage", &message);
        same_fields(TOOLS, "ToolReadings", &message["tools"]);
        let of = |index: usize| &message["tools"]["readings"][index];
        same_fields(TOOLS, "ToolReading", of(0));
        same_fields(TOOLS, "ToolCard", &of(0)["card"]);
        same_fields(TOOLS, "ToolRow", &of(0)["card"]["rows"][0]);
        same_fields(TOOLS, "ToolDevices", &of(0)["card"]["devices"]);
        same_fields(TOOLS, "ToolDevice", &of(0)["card"]["devices"]["rows"][0]);
        same_fields(TOOLS, "ToolApps", &of(1)["card"]["apps"]);
        same_fields(TOOLS, "ToolApp", &of(1)["card"]["apps"]["rows"][0]);
        same_fields(TOOLS, "ToolSpeeds", &of(4)["speeds"]);
        same_fields(TOOLS, "ToolCurve", &of(4)["card"]["curve"]);
    }

    /// The window asks for its fixed texts by name, and a name this side does
    /// not send would be shown in English.
    #[test]
    fn the_window_asks_only_for_texts_it_is_sent() {
        let mut asked = std::collections::BTreeSet::new();
        for call in [PANEL, SHELL, CARD, RAIL, SETTINGS, SERVICE]
            .iter()
            .flat_map(|s| s.split(".Label(").skip(1))
        {
            let arguments = call.split(')').next().unwrap();
            asked.extend(arguments.split('"').skip(1).step_by(2));
        }
        // Compared with, not shown.
        asked.remove("cookie");
        assert_eq!(asked, LABELS.into_iter().collect());
    }

    /// Both sides of the JSON name the same fields.
    #[test]
    fn the_window_reads_every_field() {
        let words = Words::new("en");
        let settings = Settings::default();
        let picture = Picture {
            install_waits: false,
            rings: None,
            open: Some("appearance".into()),
            language: "en",
            font: None,
            labels: BTreeMap::new(),
            notice: None,
            notices: vec![crate::notices::test(&words)],
            refreshing: false,
            rail: crate::service::rail(&settings),
            shortcuts: Some(vec![ShortcutView {
                id: "",
                key: 0,
                modifiers: 0,
            }]),
            tools: Vec::new(),
            pages: Pages {
                words: &words,
                settings: &settings,
                minutes: 2,
                accounts: Vec::new(),
                reordered: false,
                version: "1",
                update: Default::default(),
                fonts: &[],
                refused: &Default::default(),
                day_rates: None,
                integrations: &Default::default(),
                available: Default::default(),
            }
            .all(),
            tooltip: String::new(),
            message: Some(crate::message::MessageView {
                title: String::new(),
                heading: String::new(),
                dismiss: String::new(),
                close: String::new(),
                paragraphs: vec![vec![crate::message::Span::default()]],
            }),
            today: Some(Today {
                title: String::new(),
                tokens: String::new(),
                note: String::new(),
            }),
            year: Some(YearOffer::default()),
            star: Some(StarView::default()),
            accounts: vec![AccountView {
                balance: Some(Balance {
                    title: String::new(),
                    text: String::new(),
                }),
                curve: Some(CardCurve {
                    title: String::new(),
                    tone: Tone::Good,
                    lines: Vec::new(),
                    from: String::new(),
                    until: String::new(),
                    message: None,
                    spoken: String::new(),
                }),
                share: Some(ShareView {
                    title: String::new(),
                    rows: vec![crate::card_parts::ShareRow {
                        name: String::new(),
                        percent: String::new(),
                        fraction: 0.,
                    }],
                }),
                limits: vec![Limit {
                    name: String::new(),
                    reset: String::new(),
                    fraction: 0.,
                    tone: Tone::Good,
                    used: String::new(),
                    percent: String::new(),
                    word: String::new(),
                    value: None,
                    forecast: Some(ForecastView {
                        text: String::new(),
                        warns: false,
                    }),
                    amount: None,
                }],
                ..teller(&words, true).account(
                    &live(vec![window(1., "2026-10-21T07:05:00Z")]),
                    String::new(),
                    "",
                    None,
                    Some(&History {
                        ledger: Some(std::sync::Arc::new(crate::demo::ledger(
                            ProviderId::Codex,
                            chrono::Utc::now(),
                        ))),
                        ..History::default()
                    }),
                )
            }],
            services: vec![ServiceView {
                web: Some(crate::service::WebSignInView {
                    url: "https://example.com",
                    host: Some("example.com"),
                    shared: None,
                    origin: None,
                    keys: &[],
                    folder: String::new(),
                    button: String::new(),
                    note: String::new(),
                    title: String::new(),
                    instruction: String::new(),
                    save: String::new(),
                    cancel: String::new(),
                    missing: String::new(),
                    stopped: String::new(),
                    turn: 0,
                    saved: false,
                    said: None,
                }),
                id: String::new(),
                name: String::new(),
                icon: String::new(),
                enabled: true,
                api: false,
                rows: Vec::new(),
                groups: Vec::new(),
                needs: Needs::Key,
                key_name: String::new(),
                note: String::new(),
                saved: None,
                address: String::new(),
            }],
        };
        let json = serde_json::to_value(&picture).unwrap();
        let (laid, card) = crate::placement::samples();
        for (record, sent) in [
            ("Picture", &json),
            ("Notice", &json["notices"][0]),
            ("DeveloperMessage", &json["message"]),
            ("MessagePart", &json["message"]["paragraphs"][0][0]),
            ("Account", &json["accounts"][0]),
            ("Limit", &json["accounts"][0]["limits"][0]),
            ("Forecast", &json["accounts"][0]["limits"][0]["forecast"]),
            ("CardCurve", &json["accounts"][0]["curve"]),
            ("Share", &json["accounts"][0]["share"]),
            ("ShareRow", &json["accounts"][0]["share"]["rows"][0]),
            ("Balance", &json["accounts"][0]["balance"]),
            ("Ring", &json["accounts"][0]["ring"]),
            ("History", &json["accounts"][0]["history"]),
            ("Figure", &json["accounts"][0]["history"]["figures"][0]),
            ("Row", &json["accounts"][0]["history"]["rows"][0]),
            ("RailPlace", &json["rail"]),
            ("Shortcut", &json["shortcuts"][0]),
            ("Laid", &laid),
            ("Area", &laid["place"]),
            ("Spot", &laid["click"]),
            ("Box", &laid["figures"][0]),
            ("CardPlace", &card),
            ("Service", &json["services"][0]),
            ("WebSignIn", &json["services"][0]["web"]),
            ("SettingsPage", &json["pages"][0]),
            ("Section", &json["pages"][0]["sections"][0]),
            ("Option", &json["pages"][0]["sections"][0]["rows"][0]),
            (
                "Choice",
                &json["pages"][0]["sections"][0]["rows"][0]["choices"][0],
            ),
        ] {
            same_fields(RECORDS, record, sent);
        }
        // The tones and needs are compared as text there.
        for name in ["login", "keyAndAddress"] {
            assert!(SERVICE.contains(&format!("\"{name}\"")), "{name}");
        }
        assert!(PANEL.contains("\"spent\"") && CARD.contains("\"spent\""));
    }

    #[test]
    fn a_reading_reads_like_the_mac() {
        let words = Words::new("zh-CN");
        let account = teller(&words, true).account(
            &live(vec![
                window(0.41, "2026-10-21T07:05:00Z"),
                window(0.86, "2026-10-18T07:05:00Z"),
            ]),
            "Codex".into(),
            "openai",
            None,
            None,
        );
        assert_eq!(account.figure, "86%");
        assert!(account.alert);
        assert_eq!(account.detail.as_deref(), Some("每周限额 · 15:05 重置"));
        assert_eq!(account.updated.as_deref(), Some("3 分钟前 更新"));
        assert_eq!(account.limits[0].reset, "10月21日 15:05 重置");
        assert_eq!(account.limits[1].used, "已用 86%");

        let english = Words::new("en-US");
        let limit = teller(&english, false)
            .account(
                &live(vec![window(0.4, "2026-10-21T07:05:00Z")]),
                "".into(),
                "",
                None,
                None,
            )
            .limits
            .remove(0);
        assert_eq!(limit.reset, "Resets Oct 21, 3:05 PM");
    }

    #[test]
    fn a_reading_follows_what_was_chosen() {
        let words = Words::new("en");
        let mut week = window(0.41, "2026-10-19T13:00:00Z");
        week.id = "week".into();
        let mut day = window(0.86, "2026-10-18T07:05:00Z");
        day.id = "day".into();
        let usage = live(vec![week, day]);
        let mut teller = teller(&words, true);
        teller.choices = Choices {
            remaining: true,
            warning: 0.9,
            second_ring: true,
            clock: Some(WindowClockDirection::Remaining),
        };
        let account = teller.account(&usage, "".into(), "", Some("week"), None);
        assert_eq!(account.figure, "59%");
        assert!((account.ring.unwrap().fraction - 0.59).abs() < 1e-9);
        let second = account.second.unwrap();
        assert!((second.fraction - 0.14).abs() < 1e-9);
        assert!(second.tone == Tone::Caution, "red starts at 90%");
        // A day and a half of the week is left.
        assert!((account.clock.unwrap() - 1.5 / 7.).abs() < 1e-9);
        assert_eq!(account.limits[1].used, "14% Left");

        let spent = teller.account(
            &live(vec![window(1., "2026-10-19T13:00:00Z")]),
            "".into(),
            "",
            None,
            None,
        );
        assert_eq!(spent.ring.unwrap().fraction, 1.);
        assert_eq!(spent.figure, "0%");
        assert!(spent.second.is_none());
    }

    #[test]
    fn what_was_not_reported_is_not_made_up() {
        let words = Words::new("en");
        let teller = teller(&words, true);
        let mut unstated = window(0.2, "2026-10-21T07:05:00Z");
        unstated.resets_at = None;
        unstated.reports_length = false;
        let account = teller.account(&live(vec![unstated]), "".into(), "", None, None);
        assert_eq!(account.limits[0].reset, "");
        assert_eq!(account.detail.as_deref(), Some("Weekly limit"));

        let mut estimated = window(0.9, "2026-10-21T07:05:00Z");
        estimated.estimate = Some(Estimate::SinceTopUp);
        let mut usage = live(vec![estimated]);
        usage.credit_remaining = Some(CreditAmount {
            amount: 1234.5,
            currency: "USD".into(),
        });
        let account = teller.account(&usage, "".into(), "", None, None);
        assert_eq!(account.figure, "$1,234.50");
        assert!(!account.alert);
        assert!(account.limits[0].name.ends_with("since top-up"));
        assert!(fullest_of(&[usage]).is_none());

        let missing = ProviderUsage::unavailable(
            AccountKey::primary(ProviderId::Zai),
            Unavailability::ApiKeyMissing,
        );
        let account = teller.account(&missing, "".into(), "", None, None);
        assert_eq!(account.figure, "–");
        assert_eq!(account.detail.as_deref(), Some("No reading"));
        assert_eq!(
            account.message.as_deref(),
            Some("Add an API key in Settings.")
        );
    }

    #[test]
    fn the_tooltip_is_about_the_fullest() {
        let half = live(vec![window(0.5, "2026-10-21T07:05:00Z")]);
        let mut spent = live(vec![window(1., "2026-10-21T07:05:00Z")]);
        spent.account = AccountKey::primary(ProviderId::ClaudeCode);
        assert_eq!(fullest_of(&[half, spent]).as_deref(), Some("claudeCode"));
    }

    #[test]
    fn credits_that_lapse_before_the_reset_are_named_first() {
        let words = Words::new("en");
        let mut credits = window(0.5, "2026-10-30T07:05:00Z");
        credits.next_expiry = Some(Expiry {
            amount: 1086.5,
            at: at("2026-10-21T07:05:00Z"),
            covers_remainder: None,
            lots: None,
            total_amount: None,
        });
        assert_eq!(
            teller(&words, true).reset(&credits),
            "Oct 21: 1,086.5 credits expire"
        );
    }
}
