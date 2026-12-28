//! What a provider's page in the settings window shows below its settings: the
//! usage curve, the service's status and the last check. Too much for the
//! picture, so it is a message of its own, sent only while a page is open.
use crate::{
    card_parts::Part,
    credits::CreditsView,
    documentation,
    history::length,
    metrics::MetricsView,
    options::{ChoiceView, OptionView},
    usage_now::UsageNow,
    view::{Teller, Tone, tone},
};
use chrono::{NaiveDateTime, TimeDelta};
use pulse_engine::{
    connection_diagnostic::{ConnectionDiagnostic, ConnectionRemedy},
    outage_memory::ServiceState,
    prompt_cache::PromptCache,
    quota_history::{Point, QuotaCurveSpan, Series},
    response_log::Failure,
    service_history::{self, Service},
    service_status::{Feed, Source},
};
use pulse_model::{
    AccountKey, Attempt, Instant, ProviderUsage, ResponseEntry, State, Unavailability, UsageRoute,
    UsageWindow,
};
use serde::Serialize;

/// Told apart from the picture by its first field.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    /// The account it is about.
    pub detail: String,
    pub card: Option<PartsView>,
    pub curve: Option<CurveView>,
    pub status: Option<StatusView>,
    pub diagnostics: Option<DiagnosticsView>,
    /// An extension's figures that are not limits.
    pub metrics: Option<MetricsView>,
    /// Claude Code's conversations that still hold a prompt cache.
    pub caches: Option<CachesView>,
    pub usage: Option<UsageNow>,
    /// Qoder's credit history.
    pub credits: Option<CreditsView>,
    /// Text the user has just asked to copy. Sent once.
    pub copy: Option<CopyView>,
}

/// Every conversation whose prompt cache is alive, soonest to lapse first. The
/// card names only the soonest.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CachesView {
    pub title: String,
    pub rows: Vec<CacheRow>,
    /// Instead of the rows: still reading, or none is alive.
    pub message: Option<String>,
    pub reason: Option<String>,
    pub note: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheRow {
    pub name: String,
    pub note: String,
    pub left: String,
    /// In its last five minutes: a message a little later writes it again.
    pub late: bool,
}

/// What its card shows, folded behind one row.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartsView {
    pub title: String,
    pub name: String,
    pub note: String,
    pub rows: Vec<OptionView>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyView {
    /// "report" or "replies".
    pub what: &'static str,
    pub text: String,
}

/// One reading on the curve. Both run 0 to 1, `y` upwards.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurvePoint {
    pub x: f64,
    pub y: f64,
    pub at: String,
    pub value: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CurveView {
    pub title: String,
    pub span: &'static str,
    pub spans: Vec<ChoiceView>,
    pub limit: String,
    pub window: String,
    /// Empty when there is only one.
    pub windows: Vec<ChoiceView>,
    pub summary: Option<String>,
    pub figure: String,
    pub tone: Tone,
    /// A line for each run of the limit, broken where it started again.
    pub lines: Vec<Vec<CurvePoint>>,
    pub levels: Vec<String>,
    pub ticks: Vec<String>,
    /// Instead of the chart, when there is nothing to draw yet.
    pub message: Option<String>,
    pub spoken: String,
}

/// The same curve, small, on the card.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardCurve {
    pub title: String,
    pub tone: Tone,
    pub lines: Vec<Vec<[f64; 2]>>,
    pub from: String,
    pub until: String,
    pub message: Option<String>,
    pub spoken: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusView {
    pub title: String,
    pub name: String,
    pub value: Option<String>,
    pub colour: Option<String>,
    /// Instead of the rows: it is being read, or could not be.
    pub message: Option<String>,
    pub reason: Option<String>,
    pub reading: bool,
    pub rows: Vec<StatusRow>,
    /// A bar's width and the gap after it, in the same units.
    pub bar: f64,
    pub gap: f64,
    pub radius: f64,
    /// How strongly a bar with no record is drawn.
    pub faint: f64,
    pub page: String,
    pub host: String,
    pub address: String,
    pub refresh: String,
    pub open: String,
    pub note: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusRow {
    pub name: String,
    pub state: String,
    /// None for a state Pulse does not know, drawn in the quiet text colour.
    pub colour: Option<String>,
    /// Empty when the page publishes no days.
    pub days: Vec<DayView>,
    pub from: String,
    pub uptime: Option<String>,
    pub until: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DayView {
    pub colour: Option<String>,
    /// The page has no record of it.
    pub empty: bool,
    pub text: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsView {
    pub title: String,
    pub name: String,
    pub message: String,
    pub retry: String,
    pub can_retry: bool,
    pub facts: Vec<Fact>,
    pub routes: Option<RoutesView>,
    pub replies: Option<RepliesView>,
    pub share: Fact,
    pub copied: String,
    pub help: Fact,
    pub help_address: String,
    pub next: Option<NextStep>,
}

/// A line of the section; where there is a button, `value` is on it.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub name: String,
    pub note: Option<String>,
    pub value: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutesView {
    pub title: String,
    pub rows: Vec<Fact>,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepliesView {
    pub title: String,
    pub note: String,
    /// Empty until the user opens them.
    pub rows: Vec<ReplyView>,
    pub copy: String,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyView {
    pub status: String,
    pub tone: ReplyTone,
    pub address: String,
    pub detail: String,
    pub body: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReplyTone {
    Fine,
    Moved,
    Refused,
    Silent,
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextStep {
    pub title: String,
    pub text: String,
    /// Empty when there is nothing Pulse can do from here.
    pub button: String,
    pub action: &'static str,
    pub value: String,
    /// Said once the button has been pressed.
    pub after: Option<String>,
    /// The row whose question the button asks before anything is sent.
    pub confirm: Option<OptionView>,
}

pub const SPANS: [(QuotaCurveSpan, &str, &str); 3] = [
    (
        QuotaCurveSpan::CurrentWindow,
        "currentWindow",
        "Current window",
    ),
    (QuotaCurveSpan::Day, "day", "24 hours"),
    (QuotaCurveSpan::Week, "week", "7 days"),
];

pub fn span(saved: Option<&str>) -> (QuotaCurveSpan, &'static str) {
    SPANS
        .iter()
        .find(|(_, raw, _)| Some(*raw) == saved)
        .map_or((QuotaCurveSpan::CurrentWindow, "currentWindow"), |s| {
            (s.0, s.1)
        })
}

/// The end of a curve that runs up to now, held still for `minutes`, so that
/// it is not a new one at every turn.
pub fn settled(now: Instant, span: QuotaCurveSpan, minutes: i64) -> Instant {
    if span == QuotaCurveSpan::CurrentWindow {
        return now;
    }
    now - TimeDelta::seconds(now.timestamp().rem_euclid(minutes * 60))
}

struct Placed<'a> {
    x: f64,
    y: f64,
    point: &'a Point,
}

/// The readings where they are drawn, no finer than `steps` across.
fn place(series: &Series, remaining: bool, steps: f64) -> Vec<Vec<Placed<'_>>> {
    let Some((start, end)) = series.domain else {
        return Vec::new();
    };
    let length = (end - start).num_milliseconds() as f64;
    if length <= 0. {
        return Vec::new();
    }
    series
        .segments
        .iter()
        .map(|segment| {
            let mut line: Vec<Placed> = Vec::new();
            for point in segment {
                let along = (point.at - start).num_milliseconds() as f64 / length;
                let x = (along.clamp(0., 1.) * steps).round() / steps;
                let y = (point.display_fraction(remaining) * 1000.).round() / 1000.;
                let same = |known: &&mut Placed| known.x == x && known.y == y;
                match line.last_mut().filter(same) {
                    Some(last) => last.point = point,
                    None => line.push(Placed { x, y, point }),
                }
            }
            line
        })
        .collect()
}

impl Teller<'_> {
    /// Only the line, small. Empty when there is none to draw yet.
    pub fn trace(&self, series: &Series) -> Vec<Vec<[f64; 2]>> {
        if !series.is_drawable() {
            return Vec::new();
        }
        place(series, self.choices.remaining, 250.)
            .into_iter()
            .map(|line| line.into_iter().map(|at| [at.x, at.y]).collect())
            .collect()
    }

    fn point_percent(&self, point: &Point) -> String {
        let figure = UsageWindow::percent_for(point.used_fraction, self.choices.remaining);
        format!("{figure}%")
    }

    fn axis(&self, at: Instant, span: QuotaCurveSpan) -> String {
        if span == QuotaCurveSpan::Week {
            self.day(at)
        } else {
            self.moment(at)
        }
    }

    fn told(&self, left: &str, used: &str, values: &[&str]) -> String {
        self.words
            .fill(if self.choices.remaining { left } else { used }, values)
    }

    fn spoken(&self, series: &Series) -> String {
        let ends = series
            .segments
            .last()
            .and_then(|segment| segment.first().zip(segment.last()));
        let Some((first, last)) = ends else {
            return self.words.say("Waiting for another reading…");
        };
        let end = self.point_percent(last);
        if last.at <= first.at {
            return self.told("%@ Left", "%@ Used", &[&end]);
        }
        self.told(
            "From %@ left to %@ left.",
            "From %@ used to %@ used.",
            &[&self.point_percent(first), &end],
        )
    }

    pub fn curve(
        &self,
        usage: &ProviderUsage,
        window: &UsageWindow,
        chosen: (QuotaCurveSpan, &'static str),
        series: &Series,
    ) -> CurveView {
        let (span, raw) = chosen;
        let drawn = series.domain.filter(|_| series.is_drawable());
        let single = usage.windows.len() == 1;
        let started = series
            .first()
            .filter(|_| series.segments.len() == 1 && drawn.is_some());
        CurveView {
            title: self.words.say(Part::UsageCurve.title()),
            span: raw,
            spans: SPANS
                .iter()
                .map(|(_, raw, name)| ChoiceView {
                    id: (*raw).into(),
                    name: self.words.say(name),
                })
                .collect(),
            limit: self.words.say("Limit"),
            window: window.id.clone(),
            windows: usage
                .windows
                .iter()
                .filter(|_| !single)
                .map(|window| ChoiceView {
                    id: window.id.clone(),
                    name: self.name(window),
                })
                .collect(),
            summary: if single {
                Some(self.name(window))
            } else {
                started.map(|first| {
                    self.told(
                        "Started at %@ left",
                        "Started at %@ used",
                        &[&self.point_percent(first)],
                    )
                })
            },
            figure: self.told("%@ Left", "%@ Used", &[&self.percent(window)]),
            tone: tone(window, self.choices.warning),
            lines: if drawn.is_some() {
                place(series, self.choices.remaining, 1000.)
                    .into_iter()
                    .map(|line| {
                        line.into_iter()
                            .map(|placed| CurvePoint {
                                x: placed.x,
                                y: placed.y,
                                at: self.moment(placed.point.at),
                                value: self.told(
                                    "%@ Left",
                                    "%@ Used",
                                    &[&self.point_percent(placed.point)],
                                ),
                            })
                            .collect()
                    })
                    .collect()
            } else {
                Vec::new()
            },
            levels: ["100%", "75%", "50%", "25%", "0%"]
                .map(str::to_owned)
                .to_vec(),
            ticks: drawn.map_or_else(Vec::new, |(start, end)| {
                let total = end - start;
                let last = if span == QuotaCurveSpan::CurrentWindow && total < TimeDelta::hours(2) {
                    1
                } else {
                    3
                };
                (0..=last)
                    .map(|step| self.axis(start + total * step / last, span))
                    .collect()
            }),
            message: drawn.is_none().then(|| {
                self.words
                    .say("At least two readings are needed to draw a curve.")
            }),
            spoken: self.spoken(series),
        }
    }

    pub fn card_curve(
        &self,
        usage: &ProviderUsage,
        window: &UsageWindow,
        span: QuotaCurveSpan,
        series: &Series,
    ) -> CardCurve {
        let drawn = series.domain.filter(|_| series.is_drawable());
        let title = self.words.say(Part::UsageCurve.title());
        CardCurve {
            title: if usage.windows.len() > 1 {
                format!("{title} · {}", self.name(window))
            } else {
                title
            },
            tone: tone(window, self.choices.warning),
            lines: self.trace(series),
            from: drawn.map_or_else(String::new, |(start, _)| self.axis(start, span)),
            until: drawn.map_or_else(String::new, |(_, end)| self.axis(end, span)),
            message: drawn
                .is_none()
                .then(|| self.words.say("Waiting for another reading…")),
            spoken: self.spoken(series),
        }
    }
}

/// A page's own colours: operational, degraded, partial outage, full outage,
/// maintenance. Taken off the page, or else its platform's.
struct Palette {
    colours: [u32; 5],
    bar: f64,
    gap: f64,
    radius: f64,
    faint: f64,
}

impl Palette {
    fn of(feed: Feed, host: &str) -> Self {
        let colours = match (feed, host) {
            (Feed::OpenCode(_), _) => [0x3F7A55, 0xF2CF76, 0xF17471, 0xF17471, 0x3B82F6],
            (_, "status.claude.com") => [0x76AD2A, 0xFAA72A, 0xE86235, 0xE04343, 0x2C84DB],
            (_, "status.cursor.com") => [0x1E8542, 0xF1C40F, 0xB35E14, 0xDE2F1B, 0x207AB6],
            (Feed::Statuspage(_), _) => [0x2FCC66, 0xF1C40F, 0xE67E22, 0xE74C3C, 0x3498DB],
            (Feed::IncidentIo(_), _) => [0x24C19A, 0xFBBF24, 0xF5785C, 0xF87171, 0x60A5FA],
            _ => [0x22C55E, 0xEAB308, 0xF97316, 0xEF4444, 0x3B82F6],
        };
        let weekly = matches!(feed, Feed::OpenCode(_));
        Self {
            colours,
            bar: if weekly { 7. } else { 3. },
            gap: 2.,
            radius: if matches!(feed, Feed::Statuspage(_)) {
                0.
            } else {
                1.5
            },
            faint: if weekly { 0.1 } else { 0.2 },
        }
    }

    fn colour(&self, state: ServiceState) -> Option<String> {
        let [fine, degraded, partial, full, maintenance] = self.colours;
        Some(hex(match state {
            ServiceState::Operational => fine,
            ServiceState::Degraded => degraded,
            ServiceState::PartialOutage => partial,
            ServiceState::FullOutage => full,
            ServiceState::Maintenance => maintenance,
            ServiceState::Unrecognised => return None,
        }))
    }
}

fn hex(rgb: u32) -> String {
    format!("#{rgb:06X}")
}

fn state_title(state: ServiceState) -> &'static str {
    match state {
        ServiceState::Operational => "Operational",
        ServiceState::Degraded => "Degraded performance",
        ServiceState::PartialOutage => "Partial outage",
        ServiceState::FullOutage => "Full outage",
        ServiceState::Maintenance => "Under maintenance",
        ServiceState::Unrecognised => "Unrecognised status",
    }
}

/// Where a day falls on this computer's calendar, for the words that say it.
fn instant(teller: &Teller, at: NaiveDateTime) -> Option<Instant> {
    at.and_local_timezone(teller.zone)
        .earliest()
        .map(|at| at.with_timezone(&chrono::Utc))
}

impl Teller<'_> {
    /// None as the reading while the first one is under way.
    pub fn caches(&self, read: Option<&PromptCache>) -> CachesView {
        let mut view = CachesView {
            title: self.say("Prompt cache"),
            rows: Vec::new(),
            message: None,
            reason: None,
            note: self.say("From Claude Code's records: a cache lasts an hour or five minutes from the last request that used it. Switching model, changing tools or compacting starts a new one. Subagents are not included."),
        };
        let Some(read) = read else {
            view.message = Some(self.say("Reading local records…"));
            return view;
        };
        view.rows = read
            .alive(self.now)
            .into_iter()
            .map(|session| {
                let left = (session.lapse.expires_at() - self.now).num_seconds();
                let lifetime = length(self.words, session.lapse.lifetime);
                let used = self.moment(session.lapse.last_request);
                let parts = session.project.iter().cloned().chain([
                    self.words.fill("%@ cache", &[&lifetime]),
                    self.words.fill("Last used %@", &[&used]),
                ]);
                CacheRow {
                    name: session
                        .name
                        .clone()
                        .unwrap_or_else(|| self.say("Untitled conversation")),
                    note: parts.collect::<Vec<_>>().join(" · "),
                    left: self.words.fill("%@ left", &[&length(self.words, left)]),
                    late: left <= 300,
                }
            })
            .collect();
        if view.rows.is_empty() {
            view.message = Some(self.say("No conversation is holding a cache"));
            view.reason = read
                .lapsed()
                .filter(|lapse| lapse.is_worth_saying(self.now))
                .map(|lapse| {
                    self.words.fill(
                        "The latest one's cache lapsed at %@.",
                        &[&self.moment(lapse.expires_at())],
                    )
                });
        }
        view
    }

    pub fn status(
        &self,
        source: &Source,
        found: Option<&Result<Vec<Service>, Failure>>,
        reading: bool,
    ) -> StatusView {
        let address = service_history::page_address(source.feed);
        let host = address
            .strip_prefix("https://")
            .unwrap_or(&address)
            .trim_end_matches('/')
            .to_owned();
        let palette = Palette::of(source.feed, &host);
        let services = match found {
            Some(Ok(services)) => services.as_slice(),
            _ => &[],
        };
        let worst = service_history::worst(services);
        let failure = match found {
            Some(Err(failure)) => Some(failure),
            _ => None,
        };
        StatusView {
            title: self.words.say("Service status"),
            name: self.words.say("Current status"),
            value: worst.map(|state| self.words.say(state_title(state))),
            colour: worst.and_then(|state| palette.colour(state)),
            message: if found.is_none() {
                Some(self.words.say("Checking…"))
            } else {
                failure.map(|_| self.words.say("Couldn't read the status page."))
            },
            reason: failure.map(|failure| self.why(failure)),
            reading,
            rows: services
                .iter()
                .map(|service| self.status_row(service, &palette))
                .collect(),
            bar: palette.bar,
            gap: palette.gap,
            radius: palette.radius,
            faint: palette.faint,
            page: self.words.say("Status page"),
            host,
            address,
            refresh: self.words.say("Refresh"),
            open: self.words.say("Open"),
            note: self.words.fill(
                "As %@ reports it on its status page, read when this page opens and every five minutes while it stays open.",
                &[source.company],
            ),
        }
    }

    fn why(&self, failure: &Failure) -> String {
        match failure {
            Failure::NoRequest => self.words.say("No request was made."),
            Failure::UnusableReply => self
                .words
                .say("The page answered, but not with anything Pulse reads for this provider."),
            Failure::Status(status) => self
                .words
                .fill("The page answered HTTP %@.", &[&status.to_string()]),
            // What the connection said is not in the user's language.
            Failure::Body(_) => self.words.say("The service didn't respond."),
        }
    }

    fn status_row(&self, service: &Service, palette: &Palette) -> StatusRow {
        let state = service.component.state;
        StatusRow {
            name: service.component.name.clone(),
            state: self.words.say(state_title(state)),
            colour: palette.colour(state),
            days: service
                .days
                .iter()
                .map(|day| {
                    let state = self.words.say(day.state.map_or("No data", state_title));
                    DayView {
                        colour: match (day.rgb, day.state) {
                            (Some(rgb), _) => Some(hex(rgb)),
                            (None, state) => state.and_then(|state| palette.colour(state)),
                        },
                        empty: day.rgb.is_none() && day.state.is_none(),
                        text: match self.when(day.at, service.hours) {
                            Some(when) => format!("{when} · {state}"),
                            None => state,
                        },
                    }
                })
                .collect(),
            from: match service_history::covered(service) {
                90 => self.words.say("90 days ago"),
                days => self.words.fill("%@ days ago", &[&days.to_string()]),
            },
            uptime: service.uptime.map(|uptime| {
                let figure = format!("{uptime:.2}");
                let figure = figure.trim_end_matches('0').trim_end_matches('.');
                let figure = if self.words.language == "ru" {
                    format!("{}\u{a0}%", figure.replace('.', ","))
                } else {
                    format!("{figure}%")
                };
                self.words.fill("%@ uptime", &[&figure])
            }),
            until: self.words.say(if service.hours.is_some() {
                "Now"
            } else {
                "Today"
            }),
        }
    }

    fn when(&self, at: NaiveDateTime, hours: Option<i64>) -> Option<String> {
        let start = instant(self, at)?;
        let Some(hours) = hours else {
            return Some(self.date(start));
        };
        let end = instant(self, at + TimeDelta::hours(hours))?;
        let between = if self.words.language == "en" {
            ", "
        } else {
            " "
        };
        Some(format!(
            "{}{between}{}–{}",
            self.day(start),
            self.time(start),
            self.time(end)
        ))
    }
}

/// What this window can do about a connection besides signing in and editing.
#[derive(Default)]
pub struct Repairs {
    /// Claude Code's status line, on the account it can be connected for: the
    /// row with its question, and why the last try was refused.
    pub line: Option<(OptionView, Option<&'static str>)>,
    /// The sign-in can be looked for in the browser.
    pub browser: bool,
    /// What the last read of the browser came to.
    pub said: Option<String>,
}

/// What the diagnostics are made from.
pub struct Checked<'a> {
    pub account: &'a AccountKey,
    pub shown: &'a ProviderUsage,
    pub diagnostic: Option<&'a ConnectionDiagnostic>,
    pub can_retry: bool,
    /// The user has opened the replies.
    pub replies: bool,
    /// The page has a field for a key or a cookie.
    pub takes_key: bool,
    pub signs_in: bool,
    pub repairs: Repairs,
}

fn route_title(route: UsageRoute) -> &'static str {
    match route {
        UsageRoute::Endpoint => "Usage endpoint",
        UsageRoute::StatusLine => "Claude Code status line",
        UsageRoute::DesktopSession => "Desktop app session",
        UsageRoute::AppServer => "Codex app server",
        UsageRoute::KiroACP => "Kiro CLI ACP",
        UsageRoute::LanguageServer => "Local language server",
        UsageRoute::WebSession => "Signed-in web page",
        UsageRoute::ArkCLI => "arkcli",
        UsageRoute::AntigravityCLI => "agy",
        UsageRoute::AppCache => "The app's saved plan",
        UsageRoute::ExtensionProgram => "Extension program",
    }
}

/// The replies as plain text, for somebody who has read them first.
pub fn replies_text(entries: &[ResponseEntry]) -> String {
    let texts: Vec<String> = entries
        .iter()
        .map(|entry| {
            let stamp = entry.at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            let status = entry
                .status
                .map_or_else(|| "no reply".into(), |status| format!("HTTP {status}"));
            let kind = entry
                .content_type
                .as_ref()
                .map_or_else(String::new, |kind| format!(" · {kind}"));
            format!(
                "{stamp} {} {}\n{status}{kind}\n{}",
                entry.method, entry.address, entry.body
            )
        })
        .collect();
    texts.join("\n\n")
}

impl Teller<'_> {
    fn check_message(&self, account: &AccountKey, state: State) -> String {
        match state {
            State::Live => self.words.say("Reading received"),
            State::Stale => self.words.say("Older reading received"),
            State::Unavailable { reason } => self.message(account, reason),
        }
    }

    fn attempt(&self, account: &AccountKey, attempt: &Attempt) -> Fact {
        Fact {
            name: self.words.say(route_title(attempt.route)),
            note: Some(if attempt.discarded_for_account_mismatch {
                self.words
                    .say("Skipped: the desktop account does not match.")
            } else {
                self.check_message(account, attempt.state)
            }),
            value: String::new(),
        }
    }

    fn size(&self, bytes: i64) -> String {
        let units = if self.words.language == "ru" {
            ["Б", "КБ", "МБ"]
        } else {
            ["B", "KB", "MB"]
        };
        let [plain, thousand, million] = units;
        let (figure, unit) = match bytes {
            ..1_000 => return format!("{bytes} {plain}"),
            1_000..1_000_000 => (bytes as f64 / 1e3, thousand),
            _ => (bytes as f64 / 1e6, million),
        };
        let figure = format!("{figure:.1}");
        let figure = figure.trim_end_matches(".0");
        if self.words.language == "ru" {
            format!("{} {unit}", figure.replace('.', ","))
        } else {
            format!("{figure} {unit}")
        }
    }

    fn reply(&self, entry: &ResponseEntry) -> ReplyView {
        let detail = [
            Some(self.clock_with_seconds(entry.at)),
            entry.content_type.clone(),
            entry.status.map(|_| self.size(entry.byte_count)),
        ];
        ReplyView {
            status: entry.status.map_or_else(
                || self.words.say("No reply"),
                |status| format!("HTTP {status}"),
            ),
            tone: match entry.status {
                None => ReplyTone::Silent,
                Some(200..300) => ReplyTone::Fine,
                Some(300..400) => ReplyTone::Moved,
                Some(_) => ReplyTone::Refused,
            },
            address: format!("{} {}", entry.method, entry.address),
            detail: detail.into_iter().flatten().collect::<Vec<_>>().join(" · "),
            body: entry.body.clone(),
        }
    }

    pub fn diagnostics(&self, checked: &Checked) -> DiagnosticsView {
        let (account, shown, diagnostic) = (checked.account, checked.shown, checked.diagnostic);
        let say = |key| self.words.say(key);
        let stamp = |at: Option<Instant>| match at {
            Some(at) => self.stamp(at, true),
            None => say("Not recorded"),
        };
        let fact = |name, note: Option<&'static str>, value| Fact {
            name: say(name),
            note: note.map(say),
            value,
        };
        DiagnosticsView {
            title: say("Connection diagnostics"),
            name: say("Latest check"),
            message: match diagnostic {
                Some(diagnostic) => self.check_message(account, diagnostic.state),
                None => say("No completed check since launch."),
            },
            retry: say("Retry"),
            can_retry: checked.can_retry,
            facts: vec![
                fact("Checked at", None, stamp(diagnostic.map(|d| d.checked_at))),
                fact(
                    "Last successful reading",
                    None,
                    stamp(
                        diagnostic
                            .and_then(|d| d.last_successful_reading_at)
                            .or(shown.observed_at),
                    ),
                ),
                fact(
                    "Displayed figures",
                    shown
                        .is_cached
                        .then_some("Showing a saved reading; its original source is retained."),
                    say(shown.origin.map_or("Source not recorded", route_title)),
                ),
            ],
            routes: diagnostic
                .filter(|diagnostic| !diagnostic.attempts.is_empty())
                .map(|diagnostic| RoutesView {
                    title: say("Route checks"),
                    rows: diagnostic
                        .attempts
                        .iter()
                        .map(|attempt| self.attempt(account, attempt))
                        .collect(),
                }),
            replies: diagnostic
                .filter(|diagnostic| !diagnostic.responses.is_empty())
                .map(|diagnostic| RepliesView {
                    title: say("Server replies"),
                    note: say("Credentials are hidden. A reply can show an email or balance, so it stays out of shared diagnostics."),
                    rows: diagnostic
                        .responses
                        .iter()
                        .filter(|_| checked.replies)
                        .map(|entry| self.reply(entry))
                        .collect(),
                    copy: say("Copy replies"),
                }),
            share: fact(
                "Share diagnostics",
                Some("Only source, status and timestamps; no account details or secrets."),
                say("Copy diagnostics"),
            ),
            copied: say("Copied"),
            help: fact("Setup help", None, say("Open")),
            help_address: documentation::help(account, self.words.language),
            next: self.next_step(checked),
        }
    }

    /// What would put a failing check right, as far as Pulse can do it from
    /// this window. Nothing for one that only needs trying again.
    fn next_step(&self, checked: &Checked) -> Option<NextStep> {
        let account = checked.account;
        let failed = |state: State| match state {
            State::Unavailable { reason } => Some(reason),
            _ => None,
        };
        let now = checked
            .diagnostic
            .map_or(checked.shown.state, |diagnostic| diagnostic.state);
        let reason: Unavailability = failed(now).or_else(|| {
            let attempts = &checked.diagnostic?.attempts;
            attempts.iter().find_map(|attempt| failed(attempt.state))
        })?;
        let remedy = ConnectionRemedy::for_reason(reason, account)?;
        let step = |button: &str, action, value: String| NextStep {
            title: self.words.say("Next step"),
            text: self.message(account, reason),
            button: self.words.say(button),
            action,
            value,
            after: None,
            confirm: None,
        };
        let repairs = &checked.repairs;
        let help = || {
            let page = documentation::help(account, self.words.language);
            step("Setup help", "open", page)
        };
        let sign_in = |button: &str| step(button, "signIn", String::new());
        Some(match remedy {
            ConnectionRemedy::Retry => return None,
            ConnectionRemedy::SignIn if checked.signs_in => sign_in("Sign in again…"),
            ConnectionRemedy::FirstSignIn
            | ConnectionRemedy::ConnectStatusLine
            | ConnectionRemedy::CopyCommand(_)
                if checked.signs_in =>
            {
                sign_in("Sign in…")
            }
            ConnectionRemedy::ConnectStatusLine if repairs.line.is_some() => {
                let (row, refused) = repairs.line.as_ref()?;
                let connected = row.value == "on";
                let text = if connected {
                    Some("Connected. Use Claude Code to send a new reading.")
                } else {
                    *refused
                };
                NextStep {
                    text: text
                        .map_or_else(|| self.message(account, reason), |key| self.words.say(key)),
                    confirm: (!connected).then(|| row.clone()),
                    ..if connected {
                        step("", "", String::new())
                    } else {
                        step("Connect status line", "confirm", String::new())
                    }
                }
            }
            ConnectionRemedy::CopyCommand(command) => NextStep {
                after: Some(
                    self.words
                        .fill("Copied — run %@ in your terminal, then retry.", &[&command]),
                ),
                ..step("Copy login command", "copy", command)
            },
            ConnectionRemedy::ReadBrowser if repairs.browser => NextStep {
                text: repairs
                    .said
                    .clone()
                    .unwrap_or_else(|| self.message(account, reason)),
                ..step("Read from browser", "readBrowser", String::new())
            },
            // A browser that turned out unreadable says so above what is left.
            ConnectionRemedy::ReadBrowser if repairs.said.is_some() => {
                let left = if checked.takes_key {
                    step("Edit credential", "editKey", String::new())
                } else {
                    help()
                };
                NextStep {
                    text: repairs.said.clone().unwrap_or_default(),
                    ..left
                }
            }
            ConnectionRemedy::EditCredential | ConnectionRemedy::ReadBrowser
                if checked.takes_key =>
            {
                step("Edit credential", "editKey", String::new())
            }
            ConnectionRemedy::EditAddress => step("Edit address", "editAddress", String::new()),
            // Nothing here finds where an app's program is: the readers look for
            // its data folder or for it running, and neither says what to start.
            ConnectionRemedy::OpenApp(_) => step("", "", String::new()),
            _ => help(),
        })
    }
}
