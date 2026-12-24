//! What a status page draws beside each component: its days, one bar each, and
//! its uptime figure. Mirrors the half of Swift's `ServiceStatus` that
//! `service_status` leaves out, and is read only for a page somebody looks at.
//!
//! Nothing here is Pulse's figure. The uptime is the page's own and is never
//! worked out; a page that publishes no days gets none, never a clear row. A
//! history that can't be read leaves the state now standing.
use crate::{
    outage_memory::{Component, ServiceState},
    recorded_http::RecordedHttp,
    response_log::{self, Entry, Failure},
    service_status::{Feed, Source, fetch, flashcat_data, is_true, list, text},
};
use chrono::{Days, NaiveDate, NaiveDateTime, NaiveTime, SecondsFormat, TimeDelta};
use pulse_model::{Instant, ProviderId};
use pulse_platform::{Clock, Env};
use regex::Regex;
use serde_json::{Map, Value};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
};

/// OpenCode's bars are three hours each, a week of them.
const SLOT_HOURS: i64 = 3;
const SLOTS: i64 = 56;

/// One bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    /// Where it starts: the page's own day, or this computer's time where
    /// Pulse lays the days out.
    pub at: NaiveDateTime,
    /// The worst the page recorded. None before it kept any record.
    pub state: Option<ServiceState>,
    /// The colour the page drew, 0xRRGGBB, where it says.
    pub rgb: Option<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub component: Component,
    /// Oldest first. Empty when the page publishes none.
    pub days: Vec<Day>,
    pub uptime: Option<f64>,
    /// How long a bar is when it is shorter than a day.
    pub hours: Option<i64>,
}

impl Service {
    fn plain(component: Component) -> Self {
        Self {
            component,
            days: Vec::new(),
            uptime: None,
            hours: None,
        }
    }
}

/// A day on this computer's calendar and the moments it runs between.
struct Span {
    date: NaiveDate,
    start: Instant,
    end: Instant,
}

/// A stretch of a component not being operational. No end while it lasts.
struct Impact {
    component: String,
    start: Instant,
    end: Option<Instant>,
    state: ServiceState,
}

/// The rows a provider's page shows, in the page's order and with their days.
/// Otherwise why there are none: a row renamed or removed is said as well.
pub async fn read(env: &Env, source: &Source) -> Result<Vec<Service>, Failure> {
    let http = RecordedHttp::over(env);
    let env = Env {
        http: http.clone(),
        ..env.clone()
    };
    let found = look(&env, source).await.unwrap_or_default();
    if found.is_empty() {
        return Err(cause(http.entries()));
    }
    Ok(found)
}

/// A page that moved and then answered is not one that answered HTTP 301.
fn cause(entries: Vec<Entry>) -> Failure {
    let last = entries.len().saturating_sub(1);
    let ends: Vec<Entry> = entries
        .into_iter()
        .enumerate()
        .filter(|(at, entry)| *at == last || !entry.status.is_some_and(|s| (300..400).contains(&s)))
        .map(|(_, entry)| entry)
        .collect();
    response_log::failure(&ends)
}

async fn look(env: &Env, source: &Source) -> Option<Vec<Service>> {
    let now = env.clock.now();
    let body = fetch(env, source.feed, &source.feed.address()).await?;
    let mut components = source.feed.read(&body, now)?;
    components.retain(|component| source.page.shows.matches(component));
    if components.is_empty() {
        return None;
    }
    if let Feed::Flashcat(_) = source.feed {
        let data = flashcat_data(&String::from_utf8_lossy(&body))?;
        return Some(flashcat(&data, components, &spans(env, 90, now), now));
    }
    let page: Value = serde_json::from_slice(&body).ok()?;
    Some(match source.feed {
        Feed::Statuspage(root) => {
            in_order(&mut components, &positions(&page));
            let ids: Vec<&str> = components.iter().map(|known| known.id.as_str()).collect();
            let mut address = url::Url::parse(&format!("{root}/uptime_showcase")).ok()?;
            address
                .query_pairs_mut()
                .append_pair("components", &ids.join(","));
            let past = fetch(env, source.feed, address.as_str()).await;
            statuspage(past.as_deref().unwrap_or_default(), components)
        }
        Feed::IncidentIo(_) => {
            // Its page draws one more than the others.
            let openai = matches!(
                source.page.provider,
                ProviderId::Codex | ProviderId::OpenAIPlatform
            );
            let days = spans(env, if openai { 91 } else { 90 }, now);
            let stamp = |at: Instant| at.to_rfc3339_opts(SecondsFormat::Millis, true);
            let address = format!("{}/component_impacts", source.feed.address());
            let mut address = url::Url::parse(&address).ok()?;
            address
                .query_pairs_mut()
                .append_pair("start_at", &stamp(days.first()?.start))
                .append_pair("end_at", &stamp(days.last()?.end));
            let past = fetch(env, source.feed, address.as_str()).await;
            let mut services =
                incident_io(past.as_deref().unwrap_or_default(), components, &days, now);
            // Its feed has a figure all the same; the page doesn't show it.
            if page
                .get("summary")
                .and_then(|s| text(s, "display_uptime_mode"))
                == Some("chart_only")
            {
                for service in &mut services {
                    service.uptime = None;
                }
            }
            services
        }
        Feed::BetterStack(_) => better_stack(&page, components),
        Feed::UptimeRobot(_) => uptime_robot(&page, components),
        Feed::OpenCode(_) => open_code(&page, components, env.clock.as_ref(), now),
        Feed::GoogleCloud { product, .. } => {
            google_cloud(&page, product, components, &spans(env, 90, now), now)
        }
        // The state only: these publish no days, or not which are unknown.
        Feed::Flashcat(_)
        | Feed::Instatus(_)
        | Feed::Datadog(_)
        | Feed::Upptime(_)
        | Feed::Gatus(_)
        | Feed::DeepInfra(_)
        | Feed::IbmBob(_) => components.into_iter().map(Service::plain).collect(),
    })
}

/// The page itself, for a person to open.
pub fn page_address(feed: Feed) -> String {
    match feed {
        Feed::Statuspage(root)
        | Feed::BetterStack(root)
        | Feed::Instatus(root)
        | Feed::Datadog(root) => root.into(),
        Feed::IncidentIo(host) => format!("https://{host}"),
        Feed::Upptime(_) => "https://status.commandcode.ai".into(),
        Feed::Flashcat(url)
        | Feed::Gatus(url)
        | Feed::UptimeRobot(url)
        | Feed::OpenCode(url)
        | Feed::DeepInfra(url)
        | Feed::IbmBob(url)
        | Feed::GoogleCloud { url, .. } => match url::Url::parse(url) {
            Ok(url) => url.origin().ascii_serialization(),
            Err(_) => url.into(),
        },
    }
}

fn spans(env: &Env, count: u64, now: Instant) -> Vec<Span> {
    let clock = env.clock.as_ref();
    let today = clock.local_day(now);
    (0..count)
        .rev()
        .filter_map(|back| {
            let date = today.checked_sub_days(Days::new(back))?;
            Some(Span {
                date,
                start: clock.start_of_day(date)?,
                end: clock.start_of_day(date.succ_opt()?)?,
            })
        })
        .collect()
}

/// "2026-10-13", or a longer time that starts with it.
fn day(text: &str) -> Option<NaiveDateTime> {
    let date = NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok()?;
    Some(date.and_time(NaiveTime::MIN))
}

fn moment(text: &str) -> Option<Instant> {
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|at| at.to_utc())
}

fn seconds(entry: &Value, field: &str) -> Option<Instant> {
    let at = entry.get(field)?.as_f64()?;
    Instant::from_timestamp_millis((at * 1_000.) as i64)
}

/// Some feeds write their figures as text.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::String(text) => text.trim().parse().ok(),
        value => value.as_f64(),
    }
    .filter(|number: &f64| number.is_finite())
}

/// By each component's place on the page. One without a place comes last.
fn in_order(components: &mut [Component], places: &HashMap<String, (i64, i64)>) {
    components.sort_by_key(|component| {
        places
            .get(&component.id)
            .copied()
            .unwrap_or((i64::MAX, i64::MAX))
    });
}

fn positions(page: &Value) -> HashMap<String, (i64, i64)> {
    list(page, "components")
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| {
            let place = entry.get("position")?.as_i64()?;
            Some((text(entry, "id")?.to_owned(), (place, 0)))
        })
        .collect()
}

/// A day takes the worst impact that overlaps it. One that ended before the
/// page had data for the component has no record.
fn with_impacts(
    components: Vec<Component>,
    impacts: &[Impact],
    since: &BTreeMap<String, Instant>,
    uptimes: &BTreeMap<String, f64>,
    days: &[Span],
    now: Instant,
) -> Vec<Service> {
    components
        .into_iter()
        .map(|component| {
            let own: Vec<(Instant, Instant, ServiceState)> = impacts
                .iter()
                .filter(|impact| impact.component == component.id)
                .map(|impact| (impact.start, impact.end.unwrap_or(now), impact.state))
                .filter(|(start, end, _)| end > start)
                .collect();
            let started = since.get(&component.id);
            let days = days
                .iter()
                .map(|day| Day {
                    at: day.date.and_time(NaiveTime::MIN),
                    state: (!started.is_some_and(|started| day.end <= *started)).then(|| {
                        own.iter()
                            .filter(|(start, end, _)| *start < day.end && *end > day.start)
                            .map(|(_, _, state)| *state)
                            .max_by_key(|state| state.severity())
                            .unwrap_or(ServiceState::Operational)
                    }),
                    rgb: None,
                })
                .collect();
            Service {
                days,
                uptime: uptimes.get(&component.id).copied(),
                hours: None,
                component,
            }
        })
        .collect()
}

/// Seconds of partial and of major outage a day, and the page's own colours.
fn statuspage(body: &[u8], components: Vec<Component>) -> Vec<Service> {
    let past: Value = serde_json::from_slice(body).unwrap_or_default();
    components
        .into_iter()
        .map(|component| {
            let mut service = Service::plain(component);
            let id = &service.component.id;
            let Some(timeline) = past.get("timelines").and_then(|lines| lines.get(id)) else {
                return service;
            };
            let started = timeline
                .get("component")
                .and_then(|component| text(component, "startDate"));
            for entry in list(timeline, "days").unwrap_or_default() {
                let Some((date, at)) =
                    text(entry, "date").and_then(|date| Some((date, day(date)?)))
                else {
                    continue;
                };
                let out = |field| {
                    entry
                        .get("outages")
                        .and_then(|outages| outages.get(field)?.as_i64())
                        .is_some_and(|seconds| seconds > 0)
                };
                let state = if started.is_some_and(|started| date < started) {
                    None
                } else if out("m") {
                    Some(ServiceState::FullOutage)
                } else if out("p") {
                    Some(ServiceState::PartialOutage)
                } else {
                    Some(ServiceState::Operational)
                };
                service.days.push(Day {
                    at,
                    state,
                    rgb: None,
                });
            }
            // Only with one for every day: a partial list can't be lined up.
            let colours = past
                .get("components")
                .and_then(|drawn| text(drawn, id))
                .map(bar_colours)
                .unwrap_or_default();
            if colours.len() == service.days.len() {
                for (day, colour) in service.days.iter_mut().zip(colours) {
                    day.rgb = Some(colour);
                }
            }
            service.uptime = list(&past, "values")
                .unwrap_or_default()
                .iter()
                .find(|value| text(value, "component") == Some(id))
                .and_then(|value| number(value.get("ninety")?));
            service
        })
        .collect()
}

/// The fill of each day's bar in the picture the page inserts, in order.
fn bar_colours(html: &str) -> Vec<u32> {
    let (Ok(bar), Ok(fill)) = (
        Regex::new(r"<rect\b[^>]*>"),
        Regex::new(r##"fill="#([0-9a-fA-F]{6})""##),
    ) else {
        return Vec::new();
    };
    bar.find_iter(html)
        .map(|found| found.as_str())
        .filter(|rect| rect.contains("uptime-day"))
        .filter_map(|rect| u32::from_str_radix(fill.captures(rect)?.get(1)?.as_str(), 16).ok())
        .collect()
}

fn incident_io(
    body: &[u8],
    components: Vec<Component>,
    days: &[Span],
    now: Instant,
) -> Vec<Service> {
    let Ok(past @ Value::Object(_)) = serde_json::from_slice::<Value>(body) else {
        return components.into_iter().map(Service::plain).collect();
    };
    let impacts: Vec<Impact> = list(&past, "component_impacts")
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| {
            Some(Impact {
                component: text(entry, "component_id")?.into(),
                start: moment(text(entry, "start_at")?)?,
                end: text(entry, "end_at").and_then(moment),
                state: ServiceState::from_feed_value(text(entry, "status")?),
            })
        })
        .collect();
    let (mut since, mut uptimes) = (BTreeMap::new(), BTreeMap::new());
    // A group's own figure is in this list too, without a component's id.
    for entry in list(&past, "component_uptimes").unwrap_or_default() {
        let Some(id) = text(entry, "component_id") else {
            continue;
        };
        if let Some(at) = text(entry, "data_available_since").and_then(moment) {
            since.insert(id.to_owned(), at);
        }
        if let Some(uptime) = entry.get("uptime").and_then(number) {
            uptimes.insert(id.to_owned(), uptime);
        }
    }
    with_impacts(components, &impacts, &since, &uptimes, days, now)
}

fn flashcat(
    data: &Map<String, Value>,
    mut components: Vec<Component>,
    days: &[Span],
    now: Instant,
) -> Vec<Service> {
    let page = data.get("page").cloned().unwrap_or_default();
    let place = |entry: &Value| {
        entry
            .get("order_id")
            .and_then(Value::as_i64)
            .unwrap_or(i64::MAX)
    };
    // A section stands where its own place says, its members in theirs.
    let sections: HashMap<&str, i64> = list(&page, "sections")
        .unwrap_or_default()
        .iter()
        .filter(|entry| !is_true(entry, "hide_all"))
        .filter_map(|entry| Some((text(entry, "section_id")?, place(entry))))
        .collect();
    let places = list(&page, "components")
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| {
            let id = text(entry, "component_id")?.to_owned();
            let section = text(entry, "section_id").and_then(|section| sections.get(section));
            Some(match section {
                Some(section) => (id, (*section, place(entry))),
                None => (id, (place(entry), i64::MIN)),
            })
        })
        .collect();
    in_order(&mut components, &places);
    let entries = |field: &str| {
        data.get(field)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
    };
    let impacts: Vec<Impact> = entries("component_impacts")
        .iter()
        .filter_map(|entry| {
            Some(Impact {
                component: text(entry, "component_id")?.into(),
                start: seconds(entry, "start_at_seconds")?,
                end: seconds(entry, "end_at_seconds"),
                state: ServiceState::from_feed_value(text(entry, "status")?),
            })
        })
        .collect();
    let (mut since, mut uptimes) = (BTreeMap::new(), BTreeMap::new());
    for entry in entries("component_uptimes") {
        let Some(id) = text(entry, "component_id") else {
            continue;
        };
        if let Some(at) = seconds(entry, "available_since_seconds") {
            since.insert(id.to_owned(), at);
        }
        if let Some(uptime) = entry.get("uptime").and_then(number) {
            uptimes.insert(id.to_owned(), uptime);
        }
    }
    with_impacts(components, &impacts, &since, &uptimes, days, now)
}

fn better_stack(page: &Value, mut components: Vec<Component>) -> Vec<Service> {
    let included: HashMap<(&str, &str), &Value> = list(page, "included")
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| {
            let key = (text(entry, "type")?, text(entry, "id")?);
            Some((key, entry.get("attributes")?))
        })
        .collect();
    let place = |attributes: &Value| attributes.get("position").and_then(Value::as_i64);
    let places = components
        .iter()
        .filter_map(|component| {
            let own = included.get(&("status_page_resource", component.id.as_str()))?;
            let section = match own.get("status_page_section_id") {
                Some(Value::String(section)) => section.clone(),
                Some(Value::Number(section)) => section.to_string(),
                _ => String::new(),
            };
            let section = included
                .get(&("status_page_section", section.as_str()))
                .and_then(|section| place(section))
                .unwrap_or(-1);
            let place = place(own).unwrap_or(i64::MAX);
            Some((component.id.clone(), (section, place)))
        })
        .collect();
    in_order(&mut components, &places);
    components
        .into_iter()
        .map(|component| {
            let mut service = Service::plain(component);
            let id = service.component.id.as_str();
            let Some(own) = included.get(&("status_page_resource", id)) else {
                return service;
            };
            service.days = list(own, "status_history")
                .unwrap_or_default()
                .iter()
                .filter_map(|entry| {
                    let state = match text(entry, "status")? {
                        // No record that day, not a clear one.
                        "not_monitored" => None,
                        "operational" => Some(ServiceState::Operational),
                        "degraded" | "recovered_degraded" => Some(ServiceState::Degraded),
                        "downtime" => Some(ServiceState::FullOutage),
                        "maintenance" => Some(ServiceState::Maintenance),
                        _ => Some(ServiceState::Unrecognised),
                    };
                    Some(Day {
                        at: day(text(entry, "day")?)?,
                        state,
                        rgb: None,
                    })
                })
                .collect();
            // A share of one: "0.999898".
            service.uptime = own
                .get("availability")
                .and_then(number)
                .map(|share| share * 100.);
            service
        })
        .collect()
}

/// All up is operational, all down a full outage, and between them a partial
/// one. A grey day is before the monitor existed, or while it was paused.
fn uptime_robot(page: &Value, components: Vec<Component>) -> Vec<Service> {
    let monitors = list(page, "data").unwrap_or_default();
    components
        .into_iter()
        .map(|component| {
            let mut service = Service::plain(component);
            let own = monitors.iter().find(|monitor| {
                monitor
                    .get("monitorId")
                    .and_then(Value::as_i64)
                    .is_some_and(|id| id.to_string() == service.component.id)
            });
            let Some(own) = own else { return service };
            let ratio = |entry: &Value| entry.get("ratio").and_then(number);
            service.days = list(own, "dailyRatios")
                .unwrap_or_default()
                .iter()
                .filter_map(|entry| {
                    let kept = !matches!(text(entry, "color"), Some("grey" | "black"));
                    let state = ratio(entry).filter(|_| kept).map(|ratio| {
                        if ratio >= 100. {
                            ServiceState::Operational
                        } else if ratio <= 0. {
                            ServiceState::FullOutage
                        } else {
                            ServiceState::PartialOutage
                        }
                    });
                    Some(Day {
                        at: day(text(entry, "date")?)?,
                        state,
                        rgb: None,
                    })
                })
                .collect();
            service.uptime = own.get("90dRatio").and_then(ratio);
            service
        })
        .collect()
}

/// A week of three-hour slots in UTC, ending with the one under way. Those the
/// feed does not cover, or calls unknown, have no record.
fn open_code(
    page: &Value,
    components: Vec<Component>,
    clock: &dyn Clock,
    now: Instant,
) -> Vec<Service> {
    let length = SLOT_HOURS * 3_600;
    let current = now.timestamp().div_euclid(length) * length;
    let kept: HashMap<i64, &Value> = list(page, "history")
        .unwrap_or_default()
        .iter()
        .filter_map(|bucket| {
            let start = bucket.get("start")?.as_f64()?;
            Some(((start / 1_000.) as i64, bucket.get("services")?))
        })
        .collect();
    components
        .into_iter()
        .map(|component| {
            let days = (0..SLOTS)
                .rev()
                .filter_map(|back| {
                    let start = current - back * length;
                    let word = kept
                        .get(&start)
                        .and_then(|services| text(services, &component.id))
                        .filter(|word| *word != "unknown");
                    let at = Instant::from_timestamp(start, 0)?;
                    Some(Day {
                        at: at.with_timezone(&clock.zone()).naive_local(),
                        state: word.map(ServiceState::from_feed_value),
                        rgb: None,
                    })
                })
                .collect();
            Service {
                days,
                uptime: None,
                hours: Some(SLOT_HOURS),
                component,
            }
        })
        .collect()
}

fn google_cloud(
    page: &Value,
    product: &str,
    components: Vec<Component>,
    days: &[Span],
    now: Instant,
) -> Vec<Service> {
    let impacts: Vec<Impact> = page
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|incident| {
            list(incident, "affected_products")
                .unwrap_or_default()
                .iter()
                .any(|affected| text(affected, "id") == Some(product))
        })
        .filter_map(|incident| {
            Some(Impact {
                component: product.into(),
                start: moment(text(incident, "begin")?)?,
                end: text(incident, "end").and_then(moment),
                state: match text(incident, "status_impact") {
                    Some("SERVICE_OUTAGE") => ServiceState::FullOutage,
                    Some("SERVICE_DISRUPTION") => ServiceState::PartialOutage,
                    Some("SERVICE_INFORMATION") => ServiceState::Degraded,
                    _ => ServiceState::Unrecognised,
                },
            })
        })
        .collect();
    with_impacts(
        components,
        &impacts,
        &BTreeMap::new(),
        &BTreeMap::new(),
        days,
        now,
    )
}

/// The worst of the rows, which is what one line can say about them all. The
/// first of several as bad.
pub fn worst(services: &[Service]) -> Option<ServiceState> {
    services
        .iter()
        .map(|service| service.component.state)
        .min_by_key(|state| Reverse(state.severity()))
}

/// How much a run of bars covers, in days.
pub fn covered(service: &Service) -> i64 {
    let bars = i64::try_from(service.days.len()).unwrap_or(i64::MAX);
    match service.hours {
        Some(hours) => TimeDelta::hours(bars.saturating_mul(hours)).num_days(),
        // "90 days ago" whether a page draws ninety bars or ninety-one.
        None => bars.min(90),
    }
}

#[cfg(test)]
#[path = "service_history_tests.rs"]
mod tests;
