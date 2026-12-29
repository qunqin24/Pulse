//! The settings window's pages, as on the Mac: which rows each one has, what
//! they say, and what a change does to the saved settings. Only what works on
//! Windows is listed.
use crate::{
    money::{self, RateEntry},
    placement::Dock,
    shortcuts,
    update_install::Failure,
    updates::{self, Release, Stage, UpdateView},
    utilities::{self, Tool},
    words::Words,
};
use pulse_engine::{
    money::{DisplayCurrency, Rates},
    usage_report::currency_symbol,
};
use pulse_native::{
    machine::Available,
    proxy::{ProxyKind, ProxyMode, ProxySettings},
    settings::Settings,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) const REPOSITORY: &str = "https://github.com/qunqin24/Pulse";
/// The one issue that everything about the Windows app is reported in.
const PROBLEMS: &str = "https://github.com/qunqin24/Pulse/issues/98";
/// The author's page there, the same one the README links to.
const AFDIAN: &str = "https://afdian.com/a/qunqin";

#[derive(Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Switch,
    Choice,
    /// The choices, where there are any, are what stands before the field,
    /// after it, and in it while it is empty.
    Text,
    /// Runs something. The choice is what the button says.
    Button,
    /// Opens the value, an address.
    Link,
    /// Moves an account up or down. The choices are what the buttons say.
    Order,
    /// Only said.
    Fact,
    /// The value is said where a control would be.
    Value,
    /// The value is a code to type elsewhere. The choices are what the buttons
    /// say: the first copies it, the second is sent.
    Code,
    /// The value is a key combination, or nothing. The choices are what the
    /// control says: see `Pages::shortcut`.
    Shortcut,
    /// The value is a colour, "#RRGGBB". The choices are colours to suggest.
    Colour,
    /// A switch that asks first. The choices are the question's title, its
    /// text and its two buttons; turning it on sends "confirmed".
    Confirm,
    /// Two hours of the day, "7-23". The choices are the hours.
    Span,
    /// Copies the value. The choices are what the button says, before and after.
    Copy,
    /// Asks for a folder and sends its path. The choice is what the button says.
    Folder,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceView {
    pub id: String,
    pub name: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionView {
    pub id: String,
    /// Whose setting it is, when it is not Pulse's own.
    pub account: Option<String>,
    pub kind: Kind,
    pub icon: String,
    pub name: String,
    pub note: Option<String>,
    /// "on" or "off" for a switch; "first", "last" or "only" for an order.
    pub value: String,
    pub choices: Vec<ChoiceView>,
    pub enabled: bool,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionView {
    pub title: Option<String>,
    pub rows: Vec<OptionView>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageView {
    pub id: &'static str,
    /// Where the sidebar lists it: "panel", "application" or "end".
    pub place: &'static str,
    pub icon: &'static str,
    pub title: String,
    pub sections: Vec<SectionView>,
}

/// An account in the order list.
pub struct Listed {
    pub id: String,
    pub name: String,
    pub icon: String,
}

const SIZES: [(&str, &str); 3] = [
    ("small", "Small"),
    ("standard", "Standard"),
    ("large", "Large"),
];
const SPACINGS: [(&str, &str); 3] = [
    ("compact", "Tight"),
    ("standard", "Standard"),
    ("roomy", "Loose"),
];
const BARS: [(&str, &str); 2] = [("continuous", "Continuous"), ("segmented", "Segmented")];
const COLOURS: [(&str, &str); 2] = [("black", "Black"), ("light", "Light")];
const DIRECTIONS: [(&str, &str); 2] = [("elapsed", "Elapsed"), ("remaining", "Remaining")];
/// `Dock`'s, in the Mac's order.
const PLACES: [(&str, &str); 6] = [
    ("left", "Left"),
    ("top", "Top"),
    ("bottom", "Bottom"),
    ("across", "Free across"),
    ("upright", "Free upright"),
    ("right", "Right"),
];
const WARNINGS: [u8; 6] = [60, 70, 75, 80, 85, 90];
const USUAL_WARNING: u8 = 75;
/// Zero is off. `AlertThreshold`'s steps.
const THRESHOLDS: [u8; 5] = [0, 75, 80, 90, 95];
const INTERVALS: [u64; 7] = [0, 30, 60, 120, 300, 600, 1800];
const MODES: [(ProxyMode, &str, &str); 4] = [
    (ProxyMode::Direct, "direct", "No Proxy"),
    (ProxyMode::System, "system", "Follow System"),
    (
        ProxyMode::SystemRequired,
        "systemRequired",
        "System Proxy Only",
    ),
    (ProxyMode::Manual, "manual", "Custom Proxy"),
];
const KINDS: [(ProxyKind, &str, &str); 2] = [
    (ProxyKind::Http, "http", "HTTP"),
    (ProxyKind::Socks5, "socks5", "SOCKS5"),
];
/// Keeps the rail out of screenshots. The switch's name, under which it is
/// also noted that Windows refused.
pub const HIDE_FROM_CAPTURE: &str = "hideFromScreenshots";

/// Each in its own language, so that it can be found again.
const LANGUAGES: [(&str, &str); 6] = [
    ("en", "English"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("ru", "Русский"),
];

/// The field behind a switch, and whether it is kept the other way round:
/// everything saved is false until somebody changes it.
fn flag<'a>(settings: &'a mut Settings, id: &str) -> Option<(&'a mut bool, bool)> {
    let (look, rail) = (&mut settings.look, &mut settings.rail);
    let tell = &mut settings.notifications;
    Some(match id {
        "showRail" => (&mut rail.hidden, true),
        "hideInFullScreen" => (&mut rail.stays_in_full_screen, true),
        HIDE_FROM_CAPTURE => (&mut rail.hides_from_capture, false),
        "collapse" => (&mut rail.collapses, false),
        "followPointer" => (&mut rail.follows_pointer, false),
        "roundEnds" => (&mut look.round_ends, false),
        "ringMotion" => (&mut look.still_rings, true),
        "figures" => (&mut look.hides_figures, true),
        "figuresAcross" => (&mut look.figures_across, false),
        "figuresBeside" => (&mut look.figures_beside, false),
        "snap" => (&mut rail.loose, true),
        "labelAbove" => (&mut look.label_above, false),
        "remaining" => (&mut look.shows_remaining, false),
        "secondRing" => (&mut look.second_ring, false),
        "windowClock" => (&mut look.window_clock, false),
        "dockAlert" => (&mut look.plain_sliver, true),
        "localUsage" => (&mut settings.hides_local_usage, true),
        "tokenSpend" => (&mut settings.token_spend.on, false),
        "updateCheck" => (&mut settings.skips_update_checks, true),
        "installUpdates" => (&mut settings.installs_updates, false),
        "tellReset" => (&mut tell.on_reset, false),
        "tellFailure" => (&mut tell.on_failure, false),
        "tellWeekly" => (&mut tell.before_weekly_reset, false),
        "tellCredits" => (&mut tell.before_credit_expiry, false),
        "tellOutage" => (&mut tell.on_outage, false),
        "tellRecap" => (&mut tell.on_recap, false),
        _ => return None,
    })
}

fn is_on(settings: &Settings, id: &str) -> bool {
    flag(&mut settings.clone(), id).is_some_and(|(field, inverted)| *field != inverted)
}

fn known<'a>(choices: &[(&'a str, &str)], value: Option<&str>, usual: &'a str) -> &'a str {
    choices
        .iter()
        .find(|(id, _)| Some(*id) == value)
        .map_or(usual, |(id, _)| id)
}

pub fn dock(settings: &Settings) -> Dock {
    let saved = settings.rail.dock.as_deref();
    saved.and_then(Dock::read).unwrap_or(Dock::Right)
}

/// The rings and the card against the Mac's standard size, which is `large`
/// here. The dots of a Windows screen at 100% are a fifth to a third larger
/// than the points of a Mac's, so the same numbers looked oversized (the user,
/// 2026-12-24). Each makes the rail, 64 across, a whole number of pixels.
pub fn scale(settings: &Settings) -> f64 {
    match known(&SIZES, settings.look.size.as_deref(), "standard") {
        "small" => 46. / 64.,
        "large" => 1.,
        _ => 52. / 64.,
    }
}

pub fn spacing(settings: &Settings) -> f64 {
    match known(&SPACINGS, settings.look.spacing.as_deref(), "standard") {
        "compact" => 0.6,
        "roomy" => 1.4,
        _ => 1.,
    }
}

fn warning_percent(settings: &Settings) -> u8 {
    settings
        .look
        .warning
        .filter(|percent| WARNINGS.contains(percent))
        .unwrap_or(USUAL_WARNING)
}

/// Where a ring turns red.
pub fn warning(settings: &Settings) -> f64 {
    f64::from(warning_percent(settings)) / 100.
}

/// The percentage used at which a limit is told about. Zero for never.
pub fn threshold(settings: &Settings) -> u8 {
    let saved = settings.notifications.threshold;
    if THRESHOLDS.contains(&saved) {
        saved
    } else {
        0
    }
}

/// What estimates are shown in.
pub fn currency(settings: &Settings) -> DisplayCurrency {
    settings
        .currency
        .as_deref()
        .and_then(DisplayCurrency::with_code)
        .unwrap_or_default()
}

/// None to follow Windows.
pub fn language(settings: &Settings) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(id, _)| Some(*id) == settings.language.as_deref())
        .map(|(id, _)| *id)
}

fn value(settings: &Settings, id: &str) -> String {
    let look = &settings.look;
    let proxy = &settings.proxy.choice;
    match id {
        "size" => known(&SIZES, look.size.as_deref(), "standard").into(),
        "spacing" => known(&SPACINGS, look.spacing.as_deref(), "standard").into(),
        "bars" => if look.continuous_bars {
            "continuous"
        } else {
            "segmented"
        }
        .into(),
        "colour" => if look.light { "light" } else { "black" }.into(),
        "clockDirection" => if look.clock_remaining {
            "remaining"
        } else {
            "elapsed"
        }
        .into(),
        "warning" => warning_percent(settings).to_string(),
        "threshold" => threshold(settings).to_string(),
        "position" => dock(settings).id().into(),
        "interval" => settings.fixed_interval().unwrap_or(0).to_string(),
        "updateInterval" => updates::hours(settings.update_hours).to_string(),
        "language" => language(settings).unwrap_or("system").into(),
        "currency" => currency(settings).code().into(),
        "exchangeRate" => settings
            .own_rates
            .get(currency(settings).code())
            .map_or_else(String::new, |rate| money::plain(*rate)),
        "font" => look.font.as_deref().unwrap_or("system").into(),
        "proxyMode" => MODES
            .iter()
            .find(|(mode, _, _)| *mode == proxy.mode)
            .map_or(String::new(), |(_, id, _)| (*id).into()),
        "proxyKind" => KINDS
            .iter()
            .find(|(kind, _, _)| *kind == proxy.kind)
            .map_or(String::new(), |(_, id, _)| (*id).into()),
        "openSettings" | "togglePanel" => {
            shortcuts::of(settings, id).map_or_else(String::new, shortcuts::Keys::display)
        }
        "proxyHost" => proxy.host.clone(),
        "proxyPort" => proxy.port.map_or_else(String::new, |port| port.to_string()),
        "toolInterval" => utilities::interval(settings).to_string(),
        _ if tool_of(id).is_some_and(|tool| utilities::is_chosen(settings, tool)) => "on".into(),
        _ => if is_on(settings, id) { "on" } else { "off" }.into(),
    }
}

/// A figure typed by hand, in either way of writing decimals. None for zero,
/// blank and anything that is not a figure.
pub fn money(typed: &str) -> Option<f64> {
    let text: String = typed
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
        .collect();
    let decimal_comma = match (text.rfind('.'), text.rfind(',')) {
        (_, None) => false,
        (Some(dot), Some(comma)) => comma > dot,
        // "1,500" groups thousands; "1,5" and "0,125" do not.
        (None, Some(_)) => text.split_once(',').is_some_and(|(before, after)| {
            !after.contains(',') && (after.len() != 3 || matches!(before, "" | "0"))
        }),
    };
    let text = if decimal_comma {
        text.replace('.', "").replace(',', ".")
    } else {
        text.replace(',', "")
    };
    let figure: f64 = text.parse().ok()?;
    (figure.is_finite() && figure > 0.).then_some(figure)
}

/// The utility a switch's id names.
fn tool_of(id: &str) -> Option<Tool> {
    id.strip_prefix("tool.").and_then(Tool::read)
}

/// Makes one change. False for a setting or a value that does not exist.
pub fn put(settings: &mut Settings, id: &str, value: &str) -> bool {
    if let Some((field, inverted)) = flag(settings, id) {
        let on = match value {
            "on" => true,
            "off" => false,
            _ => return false,
        };
        *field = on != inverted;
        return true;
    }
    if shortcuts::IDS.contains(&id) {
        return shortcuts::put(settings, id, value);
    }
    if let Some(tool) = tool_of(id) {
        if !matches!(value, "on" | "off") {
            return false;
        }
        utilities::choose(settings, tool, value == "on");
        return true;
    }
    if id == "toolInterval" {
        let listed = |s: &u64| utilities::INTERVALS.contains(s);
        let Some(seconds) = value.parse().ok().filter(listed) else {
            return false;
        };
        settings.system_tool_interval = seconds;
        return true;
    }
    let listed = |choices: &[(&str, &str)]| choices.iter().any(|(id, _)| *id == value);
    let look = &mut settings.look;
    let proxy = &mut settings.proxy.choice;
    match id {
        "size" if listed(&SIZES) => look.size = Some(value.into()),
        "spacing" if listed(&SPACINGS) => look.spacing = Some(value.into()),
        "bars" if listed(&BARS) => look.continuous_bars = value == "continuous",
        "colour" if listed(&COLOURS) => look.light = value == "light",
        "clockDirection" if listed(&DIRECTIONS) => look.clock_remaining = value == "remaining",
        "position" if listed(&PLACES) => settings.rail.dock = Some(value.into()),
        "warning" => match value.parse().ok().filter(|p| WARNINGS.contains(p)) {
            Some(percent) => look.warning = Some(percent),
            None => return false,
        },
        "threshold" => match value.parse().ok().filter(|p| THRESHOLDS.contains(p)) {
            Some(percent) => settings.notifications.threshold = percent,
            None => return false,
        },
        "interval" => match value.parse().ok().filter(|s| INTERVALS.contains(s)) {
            Some(seconds) => settings.refresh_interval = seconds,
            None => return false,
        },
        "updateInterval" => match value.parse().ok().filter(|h| updates::EVERY.contains(h)) {
            Some(hours) => settings.update_hours = Some(hours),
            None => return false,
        },
        "language" if value == "system" => settings.language = None,
        "language" if listed(&LANGUAGES) => settings.language = Some(value.into()),
        "currency" => match DisplayCurrency::with_code(value) {
            Some(DisplayCurrency::Usd) => settings.currency = None,
            Some(currency) => settings.currency = Some(currency.code().into()),
            None => return false,
        },
        "exchangeRate" => {
            let code = currency(settings).code();
            match money::rate_entry(value) {
                _ if code == "USD" => return false,
                RateEntry::Refused => return false,
                RateEntry::Blank => {
                    settings.own_rates.remove(code);
                }
                RateEntry::Rate(rate) => {
                    settings.own_rates.insert(code.into(), rate);
                }
            }
        }
        "proxyMode" => match MODES.iter().find(|(_, id, _)| *id == value) {
            Some((mode, _, _)) => proxy.mode = *mode,
            None => return false,
        },
        "proxyKind" => match KINDS.iter().find(|(_, id, _)| *id == value) {
            Some((kind, _, _)) => proxy.kind = *kind,
            None => return false,
        },
        "proxyHost" => proxy.host = value.trim().into(),
        "proxyPort" => proxy.port = ProxySettings::valid_port(value),
        _ => return false,
    }
    true
}

/// Moves an enabled account past its neighbour, over any that are off.
pub fn move_account(settings: &mut Settings, id: &str, up: bool) -> bool {
    let shown: Vec<usize> = settings
        .accounts
        .iter()
        .enumerate()
        .filter(|(_, account)| account.enabled && account.key().is_some())
        .map(|(index, _)| index)
        .collect();
    let Some(at) = shown
        .iter()
        .position(|index| settings.accounts.get(*index).is_some_and(|a| a.id == id))
    else {
        return false;
    };
    let other = if up {
        at.checked_sub(1)
    } else {
        at.checked_add(1)
    };
    match (shown.get(at), other.and_then(|other| shown.get(other))) {
        (Some(from), Some(to)) => {
            settings.accounts.swap(*from, *to);
            true
        }
        _ => false,
    }
}

pub struct Pages<'a> {
    pub words: &'a Words,
    pub settings: &'a Settings,
    /// Minutes between two readings at the moment.
    pub minutes: i64,
    pub accounts: Vec<Listed>,
    /// The order is not the one Pulse starts with.
    pub reordered: bool,
    pub version: &'static str,
    pub update: UpdateView,
    /// The fonts on this computer.
    pub fonts: &'a [ChoiceView],
    /// The shortcuts and the switch that Windows did not allow.
    pub refused: &'a BTreeSet<String>,
    /// The day's exchange rates and the day they are from, once known.
    pub day_rates: Option<(&'a Rates, String)>,
    pub integrations: &'a integrations::Integrations,
    /// The utilities this PC can supply.
    pub available: Available,
}

impl Pages<'_> {
    fn say(&self, key: &str) -> String {
        self.words.say(key)
    }

    fn row(&self, kind: Kind, id: &str, icon: &str, name: &str, note: &str) -> OptionView {
        OptionView {
            id: id.into(),
            account: None,
            kind,
            icon: format!("line-{icon}"),
            name: self.say(name),
            note: (!note.is_empty()).then(|| self.say(note)),
            value: value(self.settings, id),
            choices: Vec::new(),
            enabled: true,
        }
    }

    fn switch(&self, id: &str, icon: &str, name: &str, note: &str) -> OptionView {
        self.row(Kind::Switch, id, icon, name, note)
    }

    fn choice(
        &self,
        id: &str,
        icon: &str,
        name: &str,
        note: &str,
        choices: &[(&str, &str)],
    ) -> OptionView {
        OptionView {
            choices: choices
                .iter()
                .map(|(id, name)| ChoiceView {
                    id: (*id).into(),
                    name: self.say(name),
                })
                .collect(),
            ..self.row(Kind::Choice, id, icon, name, note)
        }
    }

    fn link(&self, icon: &str, name: &str, note: &str, address: &str) -> OptionView {
        OptionView {
            value: address.into(),
            choices: vec![ChoiceView {
                id: "open".into(),
                name: self.say("Open"),
            }],
            ..self.row(Kind::Link, "", icon, name, note)
        }
    }

    /// The settings window sends the keys as `shortcuts::Keys` reads them.
    fn shortcut(&self, id: &str, name: &str, note: &str) -> OptionView {
        let note = if self.refused.contains(id) {
            "Another app is already using this combination."
        } else {
            note
        };
        OptionView {
            choices: [
                ("record", "Record a shortcut"),
                ("clear", "Clear this shortcut"),
                ("none", "Not set"),
                ("press", "Press keys…"),
                ("modifier", "Add Ctrl, Alt or Win"),
            ]
            .map(|(id, text)| ChoiceView {
                id: id.into(),
                name: self.say(text),
            })
            .into(),
            ..self.row(Kind::Shortcut, id, "keyboard", name, note)
        }
    }

    /// What concerns the rings, greyed out while they are not shown.
    fn with_rail(&self, mut rows: Vec<OptionView>) -> Vec<OptionView> {
        for row in &mut rows {
            row.enabled &= !self.settings.rail.hidden;
        }
        rows
    }

    fn section(&self, title: &str, rows: Vec<OptionView>) -> SectionView {
        SectionView {
            title: (!title.is_empty()).then(|| self.say(title)),
            rows,
        }
    }

    fn page(
        &self,
        id: &'static str,
        place: &'static str,
        icon: &'static str,
        title: &str,
        sections: Vec<SectionView>,
    ) -> PageView {
        PageView {
            id,
            place,
            icon,
            title: self.say(title),
            sections,
        }
    }

    fn font(&self) -> OptionView {
        let mut row = self.choice(
            "font",
            "type",
            "Font",
            "Everything Pulse shows. This window follows the next time it is opened.",
            &[("system", "System")],
        );
        row.choices.extend_from_slice(self.fonts);
        if !row.choices.iter().any(|choice| choice.id == row.value) {
            // It was removed since, or the list has not come yet.
            row.choices.push(ChoiceView {
                id: row.value.clone(),
                name: row.value.clone(),
            });
        }
        row
    }

    fn appearance(&self) -> Vec<SectionView> {
        vec![self.section("", vec![self.font()]), self.section(
            "",
            self.with_rail(vec![
                self.choice(
                    "size",
                    "text-size",
                    "Size",
                    "Size of the rail on screen.",
                    &SIZES,
                ),
                self.choice(
                    "spacing",
                    "arrow-left-right",
                    "Spacing",
                    "How much air there is between the rings.",
                    &SPACINGS,
                ),
                self.switch(
                    "roundEnds",
                    "pill",
                    "Round ends",
                    "The rail's ends follow the ring's own curve.",
                ),
                self.choice(
                    "bars",
                    "chart-bar",
                    "Progress bars",
                    "How the limit bars on the card are drawn.",
                    &BARS,
                ),
                self.choice(
                    "colour",
                    "palette",
                    "Panel colour",
                    "Light suits a bright screen.",
                    &COLOURS,
                ),
                self.switch(
                    "ringMotion",
                    "loader",
                    "Ring activity animation",
                    "The turning mark for a working CLI or a reading being fetched. Off leaves the ring still.",
                ),
            ]),
        )]
    }

    fn rings(&self) -> Vec<SectionView> {
        let mut above = self.switch(
            "labelAbove",
            "arrow-up-down",
            "Figure above the ring",
            "Swaps the two, wherever the panel is.",
        );
        above.enabled = is_on(self.settings, "figures") || is_on(self.settings, "figuresAcross");
        let mut beside = self.switch(
            "figuresBeside",
            "binary",
            "Figures beside the rings",
            "Only when the panel lies free across. A thinner, longer panel.",
        );
        beside.enabled = is_on(self.settings, "figuresAcross");
        let mut direction = self.choice(
            "clockDirection",
            "arrow-left-right",
            "Time ring direction",
            "The outer arc fills with time elapsed or empties with time left.",
            &DIRECTIONS,
        );
        direction.enabled = is_on(self.settings, "windowClock");
        let mut warning = self.choice(
            "warning",
            "triangle-alert",
            "Turn red at",
            "Where a ring turns from amber to red. A spent limit is always red.",
            &[],
        );
        warning.choices = WARNINGS
            .iter()
            .map(|percent| ChoiceView {
                id: percent.to_string(),
                name: format!("{percent}%"),
            })
            .collect();
        vec![
            self.section(
                "Figures",
                self.with_rail(vec![
                    self.switch(
                        "figures",
                        "sidebar",
                        "Percentages at the side",
                        "The figure under each ring, docked left or right.",
                    ),
                    self.switch(
                        "figuresAcross",
                        "columns",
                        "Percentages across",
                        "When the panel lies across: docked to the top or bottom, or free.",
                    ),
                    beside,
                    above,
                    self.switch(
                        "remaining",
                        "hourglass",
                        "Show what's left",
                        "Counts down instead of up, figure and ring together.",
                    ),
                ]),
            ),
            self.section(
                "Rings",
                self.with_rail(vec![
                    self.switch(
                        "secondRing",
                        "chart-donut",
                        "Second limit inside the ring",
                        "An inner ring for the next-fullest limit.",
                    ),
                    self.switch(
                        "windowClock",
                        "clock",
                        "Time until reset",
                        "A second arc outside each ring, showing progress through the current window.",
                    ),
                    direction,
                    warning,
                    self.switch(
                        "dockAlert",
                        "palette",
                        "Alert colour when docked",
                        "When off, the collapsed rail shows no alert colour.",
                    ),
                ]),
            ),
        ]
    }

    fn placement(&self) -> Vec<SectionView> {
        let mut first = vec![self.switch(
            "showRail",
            "eye",
            "Show floating panel",
            "The usage rail at the edge of the screen.",
        )];
        first.extend(self.with_rail(vec![
            self.switch(
                "hideInFullScreen",
                "expand",
                "Hide in full screen",
                "Keep the floating panel out of full-screen apps.",
            ),
            self.switch(
                HIDE_FROM_CAPTURE,
                "camera",
                "Hide from screenshots",
                if self.refused.contains(HIDE_FROM_CAPTURE) {
                    "Windows didn't allow this here, so screenshots still show the rail and its card."
                } else {
                    "Leaves the rail and its card out of screenshots, recordings and screen sharing."
                },
            ),
            self.switch(
                "collapse",
                "mouse-pointer-click",
                "Hide until pointed at",
                "Against a screen edge, the rail shrinks to a sliver until you point at it.",
            ),
            self.choice(
                "position",
                "move",
                "Position",
                "Drag it anywhere; near an edge it snaps on.",
                &PLACES,
            ),
            self.switch(
                "snap",
                "log-in",
                "Snap to screen edges",
                "Near an edge, the rail docks and runs along it.",
            ),
            self.switch(
                "followPointer",
                "monitor",
                "Follow the active display",
                "With more than one display, the rail moves to the one the pointer is on.",
            ),
        ]));
        let mut sections = vec![self.section("", first)];
        if self.accounts.len() > 1 {
            let last = self.accounts.len() - 1;
            let mut rows: Vec<OptionView> = self
                .accounts
                .iter()
                .enumerate()
                .map(|(index, account)| OptionView {
                    id: "move".into(),
                    account: Some(account.id.clone()),
                    kind: Kind::Order,
                    icon: account.icon.clone(),
                    name: account.name.clone(),
                    note: None,
                    value: match index {
                        0 => "first",
                        index if index == last => "last",
                        _ => "",
                    }
                    .into(),
                    choices: [("up", "Move %@ up"), ("down", "Move %@ down")]
                        .into_iter()
                        .map(|(id, key)| ChoiceView {
                            id: id.into(),
                            name: self.words.fill(key, &[&account.name]),
                        })
                        .collect(),
                    enabled: true,
                })
                .collect();
            rows.push(OptionView {
                choices: vec![ChoiceView {
                    id: "reset".into(),
                    name: self.say("Reset"),
                }],
                enabled: self.reordered,
                ..self.row(
                    Kind::Button,
                    "resetOrder",
                    "rotate-ccw",
                    "Reset order",
                    "Back to the order Pulse ships with.",
                )
            });
            sections.push(self.section("Order", rows));
        }
        sections
    }

    fn general(&self) -> Vec<SectionView> {
        let mut language = self.choice(
            "language",
            "globe",
            "Interface language",
            "Takes effect right away.",
            &[("system", "System")],
        );
        language
            .choices
            .extend(LANGUAGES.iter().map(|(id, name)| ChoiceView {
                id: (*id).into(),
                name: (*name).into(),
            }));
        vec![
            self.section(
                "Application",
                // Windows keeps this one, so the window reads and changes it.
                vec![self.switch(
                    "openAtLogin",
                    "power",
                    "Open at login",
                    "Starts Pulse when you sign in to Windows.",
                )],
            ),
            self.section(
                "Shortcuts",
                vec![
                    self.shortcut(
                        "openSettings",
                        "Open settings",
                        "Opens this window from any program.",
                    ),
                    self.shortcut(
                        "togglePanel",
                        "Show or hide the panel",
                        "Draws the usage rail, or takes it away.",
                    ),
                ],
            ),
            self.section("Language", vec![language]),
            self.section("Currency", self.currency()),
        ]
    }

    /// Swift's `CurrencySettingsGroup`.
    fn currency(&self) -> Vec<OptionView> {
        let chosen = currency(self.settings);
        let mut shown = self.choice(
            "currency",
            "currency-dollar",
            "Show estimates in",
            "For amounts estimated from API prices. Balances a provider reports keep its currency.",
            &[],
        );
        shown.choices = DisplayCurrency::ALL
            .iter()
            .map(|currency| ChoiceView {
                id: currency.code().into(),
                name: format!(
                    "{} ({})",
                    self.say(currency.name()),
                    currency_symbol(currency.code()).unwrap_or(currency.code())
                ),
            })
            .collect();
        if chosen == DisplayCurrency::Usd {
            return vec![shown];
        }
        let code = chosen.code();
        let fetched = self
            .day_rates
            .as_ref()
            .and_then(|(rates, day)| Some((*rates.get(code)?, day)));
        let beside = |id: &str, name: String| ChoiceView {
            id: id.into(),
            name,
        };
        let rate = OptionView {
            note: Some(if self.settings.own_rates.contains_key(code) {
                self.say("Your rate is used. Clear the field to use the day's rate.")
            } else if let Some((_, day)) = fetched {
                self.words.fill(
                    "The day's rate, updated %@. Type a rate to use your own.",
                    &[day],
                )
            } else {
                self.say("No rate yet, so estimates stay in US dollars. Type a rate, or wait for the day's.")
            }),
            choices: vec![
                beside("before", "1 USD =".into()),
                beside("after", code.into()),
                beside(
                    "empty",
                    fetched.map_or_else(String::new, |(rate, _)| money::plain(rate)),
                ),
            ],
            ..self.row(Kind::Text, "exchangeRate", "banknote", "Exchange rate", "")
        };
        let mut source = self.link(
            "link",
            "Rate source",
            "",
            "https://www.exchangerate-api.com",
        );
        // The words the source asks for, in every language.
        source.choices = vec![beside("open", "Rates By Exchange Rate API".into())];
        vec![shown, rate, source]
    }

    fn notifications(&self) -> Vec<SectionView> {
        let mut threshold = self.choice(
            "threshold",
            "triangle-alert",
            "Warn at",
            "Notify when a limit passes this, and again when it is spent.",
            &[],
        );
        threshold.choices = THRESHOLDS
            .iter()
            .map(|percent| ChoiceView {
                id: percent.to_string(),
                name: match percent {
                    0 => self.say("Off"),
                    percent => format!("{percent}%"),
                },
            })
            .collect();
        let mut reset = self.switch(
            "tellReset",
            "circle-check",
            "When a limit comes back",
            "Only for one you were warned about.",
        );
        // Nothing to tell: a reset is only told for a limit warned about.
        reset.enabled = self::threshold(self.settings) > 0;
        vec![
            self.section(
                "",
                vec![
                    threshold,
                    reset,
                    self.switch(
                        "tellFailure",
                        "wifi-off",
                        "When a reading stops arriving",
                        "After several failed checks in a row, once per outage.",
                    ),
                    self.switch(
                        "tellWeekly",
                        "hourglass",
                        "Before a weekly limit resets",
                        "1 day and 1 hour before, if some of it is left. Codex only for now.",
                    ),
                    self.switch(
                        "tellCredits",
                        "history",
                        "Before a limit reset credit expires",
                        "Codex: 1 day and 1 hour before each one expires. While this is on, Pulse reads them on every Codex refresh.",
                    ),
                    self.switch(
                        "tellOutage",
                        "server-crash",
                        "When a service is down",
                        "From each provider's own status page, for the providers you have switched on and only about what their accounts run on.",
                    ),
                    self.recap_switch(),
                ],
            ),
            self.section(
                "",
                vec![OptionView {
                    choices: vec![ChoiceView {
                        id: "send".into(),
                        name: self.say("Send"),
                    }],
                    ..self.row(
                        Kind::Button,
                        "tellTest",
                        "bell",
                        "Test notification",
                        "Sends one now. If nothing appears, check notifications and Do not disturb in Windows settings.",
                    )
                }],
            ),
        ]
    }

    /// It can always be switched off again, though not on without the records
    /// it needs.
    fn recap_switch(&self) -> OptionView {
        OptionView {
            enabled: self.reads_records() || self.settings.notifications.on_recap,
            ..self.switch(
                "tellRecap",
                "calendar",
                "When a recap is ready",
                "Last month's recap, at the start of the month. Needs Token spend reading.",
            )
        }
    }

    fn reads_records(&self) -> bool {
        self.settings.token_spend.on && !self.settings.hides_local_usage
    }

    /// The page itself is told separately (`spend.rs`), below these.
    fn spend(&self) -> Vec<SectionView> {
        let mut every_agent = self.switch(
            "tokenSpend",
            "layout-dashboard",
            "Token spend of every agent",
            "Adds up all agents on this PC below, reading their records and exports in the background.",
        );
        every_agent.enabled = !self.settings.hides_local_usage;
        let mut rows = vec![
            self.switch(
                "localUsage",
                "chart-bar",
                "Read local usage records",
                "Reads the records your tools keep on this PC and looks up public prices. Costs are estimates.",
            ),
            every_agent,
        ];
        if self.reads_records() {
            // The window is the settings program's own, which takes this press.
            rows.push(OptionView {
                choices: vec![ChoiceView {
                    id: "open".into(),
                    name: self.say("Open"),
                }],
                ..self.row(
                    Kind::Button,
                    "openRecap",
                    "calendar",
                    "Usage recaps",
                    "Shareable cards for a day, a week, a month or a year, from this PC's records.",
                )
            });
        }
        vec![self.section("", rows)]
    }

    fn network(&self) -> Vec<SectionView> {
        let proxy = &self.settings.proxy.choice;
        let mut interval = self.choice(
            "interval",
            "rotate-cw",
            "Check every",
            "How often to fetch new figures.",
            &[],
        );
        if self.settings.fixed_interval().is_none() {
            interval.note = Some(self.words.fill(
                "2 to 30 minutes as needed. Now: %@ minutes.",
                &[&self.minutes.to_string()],
            ));
        }
        interval.choices = INTERVALS
            .iter()
            .map(|seconds| ChoiceView {
                id: seconds.to_string(),
                name: match seconds {
                    0 => self.say("Automatic"),
                    60 => self.say("1 minute"),
                    s if *s < 60 => self.words.fill("%@ seconds", &[&s.to_string()]),
                    s => self.words.fill("%@ minutes", &[&(s / 60).to_string()]),
                },
            })
            .collect();
        let explanation = match proxy.mode {
            ProxyMode::Direct => {
                "Pulse connects directly and ignores the proxy in Windows settings."
            }
            ProxyMode::System => {
                "Uses the proxy in Windows settings, or connects directly when there is none."
            }
            ProxyMode::SystemRequired => {
                "Uses the proxy in Windows settings, and doesn't connect when there is none."
            }
            ProxyMode::Manual => "A proxy for Pulse only.",
        };
        let mut rows = vec![self.choice(
            "proxyMode",
            "network",
            "Proxy",
            explanation,
            &MODES.map(|(_, id, name)| (id, name)),
        )];
        if proxy.mode == ProxyMode::Manual {
            rows.push(self.choice(
                "proxyKind",
                "tag",
                "Type",
                "",
                &KINDS.map(|(_, id, name)| (id, name)),
            ));
            rows.push(self.row(
                Kind::Text,
                "proxyHost",
                "server-rack",
                "Host",
                if ProxySettings::valid_host(&proxy.host).is_some() {
                    "The proxy server's name or address."
                } else {
                    "Enter a host."
                },
            ));
            rows.push(self.row(
                Kind::Text,
                "proxyPort",
                "hash",
                "Port",
                if proxy.port.is_some_and(|port| port > 0) {
                    "A number from 1 to 65535."
                } else {
                    "Enter a whole number from 1 to 65535."
                },
            ));
        }
        vec![
            self.section("Refresh", vec![interval]),
            self.section("Network", rows),
        ]
    }

    /// The version and what is known about a newer one: a link to its page
    /// when there is one, else the button that asks.
    fn version_row(&self) -> OptionView {
        let update = &self.update;
        if let Some(newer) = &update.newer {
            if update.installs {
                return self.update_row(newer);
            }
            return OptionView {
                note: Some(self.words.fill(
                    "%@ installed · %@ available",
                    &[self.version, &newer.version],
                )),
                value: newer.page.clone(),
                choices: vec![ChoiceView {
                    id: "open".into(),
                    name: self.words.fill("Update to %@", &[&newer.version]),
                }],
                ..self.row(Kind::Link, "version", "info", "Version", "")
            };
        }
        // Four states, so that a check that failed is not read as "no update".
        let note = if update.checking {
            self.say("Checking…")
        } else if update.failed {
            self.say("Couldn't reach the update feed.")
        } else if update.answered {
            self.words.fill("%@ · up to date", &[self.version])
        } else {
            self.version.into()
        };
        OptionView {
            note: Some(note),
            choices: vec![ChoiceView {
                id: "check".into(),
                name: self.say("Check now"),
            }],
            enabled: !update.checking,
            ..self.row(Kind::Button, "version", "info", "Version", "")
        }
    }

    /// The newer version, and the one thing that can be done about it now.
    fn update_row(&self, newer: &Release) -> OptionView {
        let version = newer.version.as_str();
        let download = || self.words.fill("Update to %@", &[version]);
        let (note, action, button) = match self.update.stage {
            Stage::Offered => (
                self.words
                    .fill("%@ installed · %@ available", &[self.version, version]),
                "download",
                download(),
            ),
            Stage::Downloading(percent) => (
                self.words
                    .fill("Downloading %@ · %@", &[version, &format!("{percent}%")]),
                "cancel",
                self.say("Cancel"),
            ),
            Stage::Ready => (
                self.words.fill(
                    if self.update.waits {
                        "%@ is downloaded and will be installed once Pulse's windows are closed."
                    } else {
                        "%@ is ready to install."
                    },
                    &[version],
                ),
                "install",
                self.say("Install and restart"),
            ),
            Stage::Installing => (
                self.words.fill("Installing %@…", &[version]),
                "install",
                self.say("Install and restart"),
            ),
            Stage::Failed(failure) => (
                self.say(match failure {
                    Failure::Network => {
                        "Couldn't download the update. Check the network connection and try again."
                    }
                    Failure::Check => "The downloaded update failed Pulse's check and was deleted.",
                    Failure::Disk => "Couldn't save the update in Pulse's data folder.",
                    Failure::Start => "Couldn't start the installer.",
                }),
                "download",
                self.say("Retry"),
            ),
        };
        OptionView {
            note: Some(note),
            choices: vec![ChoiceView {
                id: action.into(),
                name: button,
            }],
            enabled: self.update.stage != Stage::Installing,
            ..self.row(Kind::Button, "version", "info", "Version", "")
        }
    }

    /// What a newer version brought, and its page where the button above
    /// does not already lead there.
    fn news(&self) -> Vec<OptionView> {
        let Some(newer) = &self.update.newer else {
            return Vec::new();
        };
        let notes = if self.words.language.starts_with("zh") {
            &newer.notes.chinese
        } else {
            &newer.notes.english
        };
        let mut rows = Vec::new();
        if !notes.is_empty() {
            rows.push(OptionView {
                name: self.words.fill("What's new in %@", &[&newer.version]),
                note: Some(notes.clone()),
                ..self.row(Kind::Fact, "releaseNotes", "info", "", "")
            });
        }
        if self.update.installs {
            rows.push(OptionView {
                id: "releasePage".into(),
                ..self.link("code", "Release page", "", &newer.page)
            });
        }
        rows
    }

    /// "Check automatically" and, while it is on, what goes with it.
    fn checking(&self) -> Vec<OptionView> {
        let mut rows = vec![self.switch("updateCheck", "sync", "Check automatically", "")];
        if self.settings.skips_update_checks {
            return rows;
        }
        let mut interval = self.choice(
            "updateInterval",
            "rotate-cw",
            "Check for updates every",
            "",
            &[],
        );
        interval.choices = updates::EVERY
            .into_iter()
            .map(|hours| ChoiceView {
                id: hours.to_string(),
                name: match hours {
                    1 => self.say("1 hour"),
                    24 => self.say("1 day"),
                    h if h > 24 => self.words.fill("%@ days", &[&(h / 24).to_string()]),
                    h => self.words.fill("%@ hours", &[&h.to_string()]),
                },
            })
            .collect();
        rows.push(interval);
        // Not offered where Pulse can't update itself.
        if self.update.offers_automatic {
            rows.push(self.switch(
                "installUpdates",
                "power",
                "Install automatically",
                "Pulse restarts to finish, once its windows are closed.",
            ));
        }
        rows
    }

    fn about(&self) -> Vec<SectionView> {
        let credit = |icon, name: &str, note, address| OptionView {
            name: name.into(),
            ..self.link(icon, "", note, address)
        };
        vec![
            self.section(
                "",
                std::iter::once(self.version_row())
                    .chain(self.news())
                    .chain(self.checking())
                    .chain([
                    self.row(
                        Kind::Fact,
                        "data",
                        "gauge",
                        "Usage data",
                        "Read from each provider's own account. Pulse shows the figures they report; where it has to infer one, the figure itself says so.",
                    ),
                    OptionView {
                        note: Some(REPOSITORY.trim_start_matches("https://").into()),
                        ..self.link("code", "Source code", "", REPOSITORY)
                    },
                    self.link(
                        "triangle-alert",
                        "Report a problem",
                        "Problems with Pulse for Windows are collected in one GitHub issue.",
                        PROBLEMS,
                    ),
                    self.link(
                        "star",
                        "Star on GitHub",
                        "Stars help other people find Pulse.",
                        REPOSITORY,
                    ),
                    OptionView {
                        note: Some(AFDIAN.trim_start_matches("https://").into()),
                        ..self.link("heart", "Support Pulse on Afdian", "", AFDIAN)
                    },
                    ])
                    .collect(),
            ),
            self.section(
                "Credits",
                vec![
                    credit(
                        "paintbrush",
                        "Vinz (@hivinz_)",
                        "Panel design inspired by Vinz's work shared on X.",
                        "https://x.com/hivinz_/status/2092996055248126353",
                    ),
                    credit(
                        "pen-tool",
                        "Kubai Icons",
                        "Line icons by Kubai, available under the MIT License.",
                        "https://icons.kubai.design/",
                    ),
                    credit(
                        "layout-dashboard",
                        "Lobe Icons",
                        "Provider marks from github.com/lobehub/lobe-icons.",
                        "https://github.com/lobehub/lobe-icons",
                    ),
                    credit(
                        "bot",
                        "Open Bot Avatar",
                        "The robot figures in the rings and their motion are Open Bot Avatar by Dominik Scholz, under the MIT License. Its code runs as it is.",
                        "https://github.com/DominikScholz/open-bot-avatar",
                    ),
                ],
            ),
        ]
    }

    fn utilities(&self) -> Vec<SectionView> {
        let switches: Vec<OptionView> = Tool::ALL
            .into_iter()
            .filter(|tool| tool.is_available(self.available))
            .map(|tool| {
                let icon = tool.icon().trim_start_matches("line-");
                self.switch(
                    &format!("tool.{}", tool.id()),
                    icon,
                    tool.title(),
                    tool.subtitle(),
                )
            })
            .collect();
        let mut rows = self.with_rail(switches);
        rows.push(OptionView {
            name: self.say("Shown at the end of the floating panel; point at one for details."),
            ..self.row(Kind::Fact, "toolsNote", "info", "", "")
        });
        let mut every = self.choice(
            "toolInterval",
            "rotate-cw",
            "Update every",
            "A shorter time follows changes sooner and uses a little more power.",
            &[],
        );
        every.choices = utilities::INTERVALS
            .iter()
            .map(|seconds| ChoiceView {
                id: seconds.to_string(),
                name: if *seconds == 1 {
                    self.say("1 second")
                } else {
                    self.words.fill("%@ seconds", &[&seconds.to_string()])
                },
            })
            .collect();
        // Nothing is read with no tool shown.
        every.enabled = !utilities::shown(self.settings, self.available).is_empty();
        vec![
            self.section("", rows),
            self.section("", self.with_rail(vec![every])),
        ]
    }

    pub fn all(&self) -> Vec<PageView> {
        vec![
            self.page(
                "appearance",
                "panel",
                "line-palette",
                "Appearance",
                self.appearance(),
            ),
            self.page(
                "rings",
                "panel",
                "line-circle-dashed",
                "Rings and figures",
                self.rings(),
            ),
            self.page(
                "placement",
                "panel",
                "line-split-view",
                "Position and behavior",
                self.placement(),
            ),
            self.page(
                "utilities",
                "panel",
                "line-gauge",
                "Utilities",
                self.utilities(),
            ),
            self.page(
                "spend",
                "panel",
                "line-chart-bar",
                "Token spend",
                self.spend(),
            ),
            self.page(
                "general",
                "application",
                "line-sliders",
                "General",
                self.general(),
            ),
            self.page(
                "notifications",
                "application",
                "line-bell",
                "Notifications",
                self.notifications(),
            ),
            self.page(
                "network",
                "application",
                "line-network",
                "Network and refresh",
                self.network(),
            ),
            self.integrations(),
            self.page("about", "end", "line-info", "About", self.about()),
        ]
    }
}

pub mod integrations;

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_model::{AccountKey, ProviderId};

    fn pages(settings: &Settings) -> Vec<PageView> {
        pages_when(settings, &BTreeSet::new())
    }

    fn pages_when(settings: &Settings, refused: &BTreeSet<String>) -> Vec<PageView> {
        let listed = |id: &str| Listed {
            id: id.into(),
            name: id.into(),
            icon: String::new(),
        };
        Pages {
            words: &Words::keys(),
            settings,
            minutes: 2,
            accounts: vec![listed("a"), listed("b"), listed("c")],
            reordered: true,
            version: "1",
            update: UpdateView::default(),
            fonts: &[],
            refused,
            day_rates: None,
            integrations: &Default::default(),
            available: Available {
                battery: true,
                gpu: true,
            },
        }
        .all()
    }

    fn rows(settings: &Settings) -> Vec<OptionView> {
        pages(settings)
            .into_iter()
            .flat_map(|page| page.sections)
            .flat_map(|section| section.rows)
            .collect()
    }

    fn manual() -> Settings {
        let mut settings = Settings::default();
        assert!(put(&mut settings, "proxyMode", "manual"));
        assert!(put(&mut settings, "currency", "CNY"));
        settings
    }

    /// Whatever a row offers can be chosen, and is then what the row shows.
    #[test]
    fn every_row_does_what_it_says() {
        // Windows keeps the first, and the core does the others by itself.
        const ELSEWHERE: [&str; 4] = ["openAtLogin", "resetOrder", "font", "integrationAccount"];
        for row in rows(&manual()) {
            let values: Vec<String> = match row.kind {
                Kind::Switch => vec!["on".into(), "off".into()],
                Kind::Choice => row.choices.iter().map(|choice| choice.id.clone()).collect(),
                Kind::Text => vec!["8080".into()],
                _ => continue,
            };
            if ELSEWHERE.contains(&row.id.as_str()) {
                continue;
            }
            assert!(
                values.contains(&row.value) || row.kind == Kind::Text,
                "{}: {}",
                row.id,
                row.value
            );
            for wanted in values {
                let mut settings = manual();
                assert!(put(&mut settings, &row.id, &wanted), "{} {wanted}", row.id);
                assert_eq!(value(&settings, &row.id), wanted, "{}", row.id);
                let saved = serde_json::to_string(&settings).unwrap();
                let settings: Settings = serde_json::from_str(&saved).unwrap();
                assert_eq!(value(&settings, &row.id), wanted, "{}", row.id);
            }
            if row.kind != Kind::Text {
                assert!(!put(&mut manual(), &row.id, "nonsense"), "{}", row.id);
            }
        }
    }

    #[test]
    fn hiding_from_screenshots_says_when_windows_refused_it() {
        let mut settings = Settings::default();
        let row = |settings: &Settings, refused: &BTreeSet<String>| {
            pages_when(settings, refused)
                .into_iter()
                .flat_map(|page| page.sections)
                .flat_map(|section| section.rows)
                .find(|row| row.id == HIDE_FROM_CAPTURE)
                .unwrap()
        };
        let usual = row(&settings, &BTreeSet::new());
        assert_eq!(usual.value, "off");
        assert!(put(&mut settings, HIDE_FROM_CAPTURE, "on"));
        assert!(settings.rail.hides_from_capture);
        let refused = row(&settings, &BTreeSet::from([HIDE_FROM_CAPTURE.to_owned()]));
        assert_eq!(refused.value, "on");
        assert_ne!(refused.note, usual.note);
    }

    #[test]
    fn the_utilities_page_offers_what_the_pc_has() {
        let mut settings = Settings::default();
        let page = |settings: &Settings| {
            pages(settings)
                .into_iter()
                .find(|page| page.id == "utilities")
                .unwrap()
        };
        let every = |page: &PageView| page.sections[1].rows[0].clone();
        let off = page(&settings);
        assert_eq!(off.sections[0].rows.len(), 6);
        assert!(
            off.sections[0].rows[..5]
                .iter()
                .all(|row| row.value == "off")
        );
        assert_eq!(every(&off).value, "3");
        assert!(!every(&off).enabled);
        assert!(put(&mut settings, "tool.gpu", "on"));
        assert!(put(&mut settings, "toolInterval", "10"));
        assert!(!put(&mut settings, "toolInterval", "4"));
        assert!(!put(&mut settings, "tool.gpu", "yes"));
        assert!(!put(&mut settings, "tool.fan", "on"));
        let on = page(&settings);
        assert_eq!(on.sections[0].rows[2].value, "on");
        assert_eq!(every(&on).value, "10");
        assert!(every(&on).enabled);
        // With the rail hidden there is nothing to switch.
        assert!(put(&mut settings, "showRail", "off"));
        let hidden = page(&settings);
        assert!(hidden.sections[0].rows[..5].iter().all(|row| !row.enabled));
        assert!(!every(&hidden).enabled);
    }

    #[test]
    fn a_shortcut_that_was_refused_says_so() {
        let mut settings = Settings::default();
        assert!(put(&mut settings, "togglePanel", "80:3"));
        let refused = BTreeSet::from(["togglePanel".to_owned()]);
        let general = pages_when(&settings, &refused)
            .into_iter()
            .find(|page| page.id == "general")
            .unwrap();
        let [open, toggle] = general.sections[1].rows.as_slice() else {
            panic!("two shortcuts");
        };
        assert_eq!(
            (open.value.as_str(), toggle.value.as_str()),
            ("", "Ctrl+Alt+P")
        );
        assert_eq!(
            open.note.as_deref(),
            Some("Opens this window from any program.")
        );
        let taken = "Another app is already using this combination.";
        assert_eq!(toggle.note.as_deref(), Some(taken));
        for language in crate::words::LANGUAGES {
            let words = Words::new(language);
            assert!(words.has(taken));
            for choice in &toggle.choices {
                assert!(words.has(&choice.name), "{language}: {}", choice.name);
            }
        }
    }

    #[test]
    fn every_page_is_written_in_every_language() {
        for mode in ["direct", "system", "systemRequired", "manual"] {
            let mut settings = Settings::default();
            assert!(put(&mut settings, "proxyMode", mode));
            assert!(put(&mut settings, "currency", "JPY"));
            let asked = serde_json::to_value(pages(&settings)).unwrap();
            for language in crate::words::LANGUAGES {
                let words = Words::new(language);
                for page in asked.as_array().unwrap() {
                    let mut texts = vec![&page["title"]];
                    for section in page["sections"].as_array().unwrap() {
                        texts.push(&section["title"]);
                        for row in section["rows"].as_array().unwrap() {
                            // Names of people, languages, addresses and accounts stay as they are.
                            if row["kind"] != "link" && row["kind"] != "order" {
                                texts.push(&row["name"]);
                            }
                            if row["id"] != "version" && row["id"] != "interval" {
                                texts.push(&row["note"]);
                            }
                        }
                    }
                    for text in texts.into_iter().filter_map(|text| text.as_str()) {
                        assert!(
                            words.has(text)
                                || text.starts_with("github.com")
                                || text.starts_with("afdian.com"),
                            "{language}: {text}"
                        );
                        let said = words.say(text);
                        assert!(!said.contains("Mac") && !said.contains("macOS"), "{said}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_window_has_every_icon() {
        const LINES: &str = include_str!("../../../../windows/PulseSettings/lines.txt");
        let drawn = |icon: &str| LINES.contains(&format!("{icon}|"));
        for page in pages(&manual()) {
            assert!(drawn(page.icon), "{}", page.icon);
            for row in page.sections.iter().flat_map(|section| &section.rows) {
                assert!(row.kind == Kind::Order || drawn(&row.icon), "{}", row.icon);
            }
        }
        for icon in [
            "line-eye",
            "line-tag",
            "line-loader",
            "line-globe",
            "line-palette",
            "line-pipette",
            "line-circle-x",
        ] {
            assert!(drawn(icon), "{icon}");
        }
    }

    /// Files from before these were kept have neither.
    #[test]
    fn automatic_updating_is_off_and_every_two_hours_until_chosen() {
        let old: Settings = serde_json::from_str(r#"{"skipsUpdateChecks":false}"#).unwrap();
        assert!(!old.installs_updates);
        assert_eq!(value(&old, "installUpdates"), "off");
        assert_eq!(value(&old, "updateInterval"), "2");
        let row = |settings: &Settings, offers_automatic, id: &str| {
            let said = Words::keys();
            let mut pages = Pages {
                words: &said,
                settings,
                minutes: 2,
                accounts: Vec::new(),
                reordered: false,
                version: "1.0.0",
                update: UpdateView::default(),
                fonts: &[],
                refused: &BTreeSet::new(),
                day_rates: None,
                integrations: &Default::default(),
                available: Default::default(),
            };
            pages.update.offers_automatic = offers_automatic;
            pages.checking().into_iter().any(|row| row.id == id)
        };
        assert!(row(&old, true, "installUpdates"));
        assert!(!row(&old, false, "installUpdates"));
        assert!(row(&old, false, "updateInterval"));
        let off: Settings = serde_json::from_str(r#"{"skipsUpdateChecks":true}"#).unwrap();
        assert!(!row(&off, true, "installUpdates"));
        assert!(!row(&off, true, "updateInterval"));
    }

    #[test]
    fn a_typed_figure_is_read_or_refused() {
        for (typed, figure) in [
            ("20", Some(20.)),
            (" ¥4.5 ", Some(4.5)),
            ("4,5", Some(4.5)),
            ("1,500", Some(1500.)),
            ("0,125", Some(0.125)),
            ("1,234.5", Some(1234.5)),
            ("1.234,5", Some(1234.5)),
            ("1,234,567", Some(1_234_567.)),
            ("", None),
            ("0", None),
            ("-5", None),
            ("inf", None),
            ("1.2.3", None),
        ] {
            assert_eq!(money(typed), figure, "{typed}");
        }
        assert_eq!(money(&"9".repeat(400)), None);
    }

    #[test]
    fn a_rate_is_kept_for_its_own_currency() {
        let mut settings = Settings::default();
        assert!(!put(&mut settings, "exchangeRate", "7"));
        assert!(put(&mut settings, "currency", "CNY"));
        assert!(put(&mut settings, "exchangeRate", " 7,2 "));
        assert_eq!(value(&settings, "exchangeRate"), "7.2");
        assert!(!put(&mut settings, "exchangeRate", "-7"));
        assert_eq!(value(&settings, "exchangeRate"), "7.2");
        assert!(put(&mut settings, "currency", "JPY"));
        assert_eq!(value(&settings, "exchangeRate"), "");
        assert!(put(&mut settings, "currency", "CNY"));
        assert!(put(&mut settings, "exchangeRate", ""));
        assert!(settings.own_rates.is_empty());
        assert!(put(&mut settings, "currency", "USD"));
        assert!(settings.currency.is_none());
    }

    #[test]
    fn the_rate_row_says_which_rate_is_used() {
        let words = Words::new("en");
        let rates = Rates::from([("CNY".to_owned(), 6.706494)]);
        let note = |settings: &Settings, day_rates| {
            let pages = Pages {
                words: &words,
                settings,
                minutes: 2,
                accounts: Vec::new(),
                reordered: false,
                version: "1",
                update: UpdateView::default(),
                fonts: &[],
                refused: &Default::default(),
                day_rates,
                integrations: &Default::default(),
                available: Default::default(),
            };
            let rows = pages.currency();
            let rate = rows.into_iter().find(|row| row.id == "exchangeRate")?;
            Some((rate.note?, rate.choices.last()?.name.clone()))
        };
        let day = || Some((&rates, "Dec 24, 2026".to_owned()));
        let mut settings = Settings::default();
        assert!(note(&settings, day()).is_none());
        assert!(put(&mut settings, "currency", "CNY"));
        let (said, empty) = note(&settings, None).unwrap();
        assert!(said.starts_with("No rate yet") && empty.is_empty());
        let (said, empty) = note(&settings, day()).unwrap();
        assert!(said.contains("updated Dec 24, 2026"), "{said}");
        assert_eq!(empty, "6.7065");
        assert!(put(&mut settings, "exchangeRate", "7"));
        assert!(note(&settings, day()).unwrap().0.starts_with("Your rate"));
    }

    #[test]
    fn half_a_custom_proxy_is_kept_but_not_used() {
        let mut settings = manual();
        assert!(put(&mut settings, "proxyHost", " proxy.example "));
        assert!(put(&mut settings, "proxyPort", "70000"));
        assert_eq!(value(&settings, "proxyHost"), "proxy.example");
        assert_eq!(value(&settings, "proxyPort"), "");
        assert!(settings.proxy.choice.recovered() != settings.proxy.choice);
        assert!(put(&mut settings, "proxyPort", "8080"));
        assert!(settings.proxy.choice.recovered() == settings.proxy.choice);
    }

    #[test]
    fn moving_skips_the_accounts_that_are_off() {
        let mut settings = Settings::default();
        let key = AccountKey::primary;
        for (provider, on) in [
            (ProviderId::Codex, true),
            (ProviderId::Zai, false),
            (ProviderId::DeepSeek, true),
        ] {
            settings.entry(&key(provider)).enabled = on;
        }
        assert!(!move_account(&mut settings, "codex", true));
        assert!(!move_account(&mut settings, "zai", true));
        assert!(move_account(&mut settings, "codex", false));
        let order: Vec<String> = settings
            .enabled_accounts()
            .iter()
            .map(AccountKey::id)
            .collect();
        assert_eq!(order, ["deepSeek", "codex"]);
    }
}
