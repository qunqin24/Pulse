//! What a provider's own status page says about its service now. Mirrors the
//! current-state half of Swift's `ServiceStatus`: the days and the uptime
//! figure its panes draw are read in `service_history`.
//!
//! Lists are read entry by entry, so one shaped differently is skipped rather
//! than taking the page with it. A page that can't be read is no reading,
//! never "all clear".
use crate::outage_memory::{Component, ComponentRule, ServiceState, StatusPage};
use pulse_model::{Instant, ProviderId};
use pulse_platform::{Env, Request};
use regex::Regex;
use serde_json::{Map, Value};
use std::{collections::BTreeMap, time::Duration};
use url::Url;

/// Seconds between two looks. The pages are written by people minutes into an
/// incident, so asking more often learns nothing sooner.
pub const CHECK_INTERVAL: i64 = 300;

const MOST_REDIRECTS: usize = 5;

/// Where a page's data is read from, and in which shape. Two providers on one
/// company's page share a feed, which is then read once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Feed {
    /// The page's address.
    Statuspage(&'static str),
    /// The page's host.
    IncidentIo(&'static str),
    /// The page itself, its data in the Next.js payload.
    Flashcat(&'static str),
    BetterStack(&'static str),
    Instatus(&'static str),
    Datadog(&'static str),
    // The rest are the whole address.
    Upptime(&'static str),
    Gatus(&'static str),
    UptimeRobot(&'static str),
    OpenCode(&'static str),
    DeepInfra(&'static str),
    IbmBob(&'static str),
    GoogleCloud {
        url: &'static str,
        product: &'static str,
        name: &'static str,
    },
}

/// Whose page it is, and where it is read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub page: StatusPage,
    pub company: &'static str,
    pub feed: Feed,
}

/// The provider's page, on the site its account is on. None where it has none
/// Pulse can read.
pub fn source(provider: ProviderId, site: Option<&str>) -> Option<Source> {
    use Feed as F;
    use ProviderId as P;
    let mut page = StatusPage::of(provider)?;
    let (company, feed) = match provider {
        P::ClaudeCode => ("Anthropic", F::Statuspage("https://status.claude.com")),
        P::Cursor | P::GrokBot => ("Cursor", F::Statuspage("https://status.cursor.com")),
        P::Copilot => ("GitHub", F::Statuspage("https://www.githubstatus.com")),
        P::Devin => ("Cognition", F::Statuspage("https://www.devinstatus.com")),
        P::Windsurf => ("Windsurf", F::Statuspage("https://status.windsurf.com")),
        P::Augment => ("Harness", F::Statuspage("https://status.harness.io")),
        P::Factory => ("Factory", F::Statuspage("https://status.factory.ai")),
        P::KiloCode => ("Kilo", F::Statuspage("https://status.kilo.ai")),
        P::Minimax if site == Some("china") => {
            page.notifies = ComponentRule::Ids(["vwp8mgy34fck".to_owned()].into());
            ("MiniMax", F::Statuspage("https://status.minimaxi.com"))
        }
        P::Minimax => ("MiniMax", F::Flashcat("https://status.minimax.io/")),
        P::KimiCode | P::Moonshot => ("Moonshot AI", F::Statuspage("https://status.moonshot.cn")),
        P::Warp => ("Warp", F::Statuspage("https://status.warp.dev")),
        P::Manus => ("Manus", F::Statuspage("https://status.manus.im")),
        P::Venice => ("Venice", F::Statuspage("https://veniceai-status.com")),
        P::ZoomMate => ("Zoom", F::Statuspage("https://www.zoomstatus.com")),
        P::Replicate => (
            "Cloudflare",
            F::Statuspage("https://www.cloudflarestatus.com"),
        ),
        P::Codex | P::OpenAIPlatform => ("OpenAI", F::IncidentIo("status.openai.com")),
        P::JetBrainsAI => ("JetBrains", F::IncidentIo("status.jetbrains.cloud")),
        P::Amp => ("Amp", F::IncidentIo("ampcodestatus.com")),
        P::Aixy => ("AIXY", F::Datadog("https://status.aixy-gateway.com")),
        P::ElevenLabs => ("ElevenLabs", F::IncidentIo("status.elevenlabs.io")),
        P::NotionAI => ("Notion", F::IncidentIo("www.notion-status.com")),
        P::Perplexity => ("Perplexity", F::IncidentIo("status.perplexity.com")),
        P::Poe => ("Poe", F::IncidentIo("status.poe.com")),
        P::V0 => ("Vercel", F::IncidentIo("v0-status.com")),
        P::DeepSeek => ("DeepSeek", F::Flashcat("https://status.deepseek.com/")),
        P::HuggingFace => (
            "Hugging Face",
            F::BetterStack("https://status.huggingface.co"),
        ),
        P::Chutes => ("Chutes", F::BetterStack("https://status.chutes.ai")),
        P::Synthetic => ("Synthetic", F::BetterStack("https://status.synthetic.new")),
        P::DevPass => (
            "LLM Gateway",
            F::BetterStack("https://status.llmgateway.io"),
        ),
        P::RaycastAI => ("Raycast", F::BetterStack("https://status.raycast.com")),
        P::TypeSafe => ("TypeSafe", F::BetterStack("https://status.typesafe.ai")),
        P::Zed => ("Zed", F::Instatus("https://status.zed.dev")),
        P::GitKraken => (
            "GitKraken",
            F::Instatus("https://cloud.gitkrakenstatus.com"),
        ),
        P::AtlasCloud => (
            "Atlas Cloud",
            F::Instatus("https://atlascloud.instatus.com"),
        ),
        P::CommandCode => (
            "Command Code",
            F::Upptime(
                "https://raw.githubusercontent.com/CommandCodeAI/commandcode-status/master/history/summary.json",
            ),
        ),
        P::ClinePass => (
            "Cline",
            F::Gatus("https://status.cline.bot/api/v1/endpoints/statuses"),
        ),
        P::Hyper => (
            "Charm",
            F::UptimeRobot("https://status.charm.sh/api/getMonitorList/JrppyTBzE3?page=1"),
        ),
        P::OpenCodeGo => (
            "OpenCode",
            F::OpenCode("https://status.opencode.ai/api/status"),
        ),
        P::DeepInfra => (
            "DeepInfra",
            F::DeepInfra("https://status.deepinfra.com/api/v1/status"),
        ),
        P::IbmBob => ("IBM", F::IbmBob("https://status.bob.ibm.com/api/v1/status")),
        P::Gemini => (
            "Google Cloud",
            F::GoogleCloud {
                url: "https://status.cloud.google.com/incidents.json",
                product: "deUeOEPYanfJ9w8cpyBJ",
                name: "Gemini Code Assist",
            },
        ),
        _ => return None,
    };
    Some(Source {
        page,
        company,
        feed,
    })
}

impl Feed {
    pub(crate) fn address(self) -> String {
        match self {
            Self::Statuspage(root) => format!("{root}/api/v2/summary.json"),
            Self::IncidentIo(host) => format!("https://{host}/proxy/{host}"),
            Self::BetterStack(root) => format!("{root}/index.json"),
            Self::Instatus(root) => format!("{root}/v2/components.json"),
            Self::Datadog(root) => format!("{root}/config.json"),
            Self::Flashcat(url)
            | Self::Upptime(url)
            | Self::Gatus(url)
            | Self::UptimeRobot(url)
            | Self::OpenCode(url)
            | Self::DeepInfra(url)
            | Self::IbmBob(url)
            | Self::GoogleCloud { url, .. } => url.into(),
        }
    }

    /// Every component on the page with its state now. None when the answer
    /// is not one, or lists nothing.
    pub fn read(self, body: &[u8], now: Instant) -> Option<Vec<Component>> {
        if let Self::Flashcat(_) = self {
            return some(flashcat(&String::from_utf8_lossy(body), now)?);
        }
        let page: Value = serde_json::from_slice(body).ok()?;
        some(match self {
            Self::Statuspage(_) => statuspage(&page)?,
            Self::IncidentIo(_) => incident_io(&page)?,
            Self::Flashcat(_) => return None,
            Self::BetterStack(_) => better_stack(&page)?,
            Self::Instatus(_) => instatus(&page)?,
            Self::Datadog(_) => datadog(&page)?,
            Self::Upptime(_) => upptime(&page)?,
            Self::Gatus(_) => gatus(&page)?,
            Self::UptimeRobot(_) => uptime_robot(&page)?,
            Self::OpenCode(_) => open_code(&page)?,
            Self::DeepInfra(_) => deep_infra(&page)?,
            Self::IbmBob(_) => ibm_bob(&page)?,
            Self::GoogleCloud { product, name, .. } => google_cloud(&page, product, name, now)?,
        })
    }
}

/// Reads one feed.
pub async fn current(env: &Env, feed: Feed) -> Option<Vec<Component>> {
    feed.read(&fetch(env, feed, &feed.address()).await?, env.clock.now())
}

/// One of a page's addresses. No sign-in goes with the request, so a page that
/// moved is followed to where it went, over https only.
pub(crate) async fn fetch(env: &Env, feed: Feed, address: &str) -> Option<Vec<u8>> {
    let mut address = Url::parse(address).ok()?;
    for _ in 0..=MOST_REDIRECTS {
        let mut request = Request::get(address.as_str());
        request.timeout = Duration::from_secs(15);
        let accept = match feed {
            Feed::Flashcat(_) => "text/html",
            _ => "application/json",
        };
        request.headers.insert("Accept".into(), accept.into());
        let response = env.http.send(request).await.ok()?;
        match response.status {
            200 => return Some(response.body),
            301 | 302 | 303 | 307 | 308 => {
                let (_, next) = response
                    .headers
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case("location"))?;
                address = address.join(next).ok()?;
                if address.scheme() != "https" {
                    return None;
                }
            }
            _ => return None,
        }
    }
    None
}

fn some(components: Vec<Component>) -> Option<Vec<Component>> {
    (!components.is_empty()).then_some(components)
}

pub(crate) fn text<'a>(entry: &'a Value, field: &str) -> Option<&'a str> {
    entry.get(field)?.as_str()
}

/// A missing list is empty; anything else in its place is not the page.
pub(crate) fn list<'a>(page: &'a Value, field: &str) -> Option<&'a [Value]> {
    match page.as_object()?.get(field) {
        None | Some(Value::Null) => Some(&[]),
        Some(value) => value.as_array().map(Vec::as_slice),
    }
}

pub(crate) fn is_true(entry: &Value, field: &str) -> bool {
    entry.get(field).and_then(Value::as_bool) == Some(true)
}

fn component(id: &str, name: &str, state: ServiceState, group: Option<&str>) -> Component {
    let component = Component::new(id, name, state);
    match group {
        Some(group) => component.with_group(group),
        None => component,
    }
}

/// Groups' own rows are left out, and so is one shown only while degraded
/// when it isn't.
fn statuspage(page: &Value) -> Option<Vec<Component>> {
    Some(
        list(page, "components")?
            .iter()
            .filter(|entry| !is_true(entry, "group"))
            .filter_map(|entry| {
                let status = text(entry, "status")?;
                if is_true(entry, "only_show_if_degraded") && status == "operational" {
                    return None;
                }
                Some(component(
                    text(entry, "id")?,
                    text(entry, "name")?,
                    ServiceState::from_feed_value(status),
                    text(entry, "group_id"),
                ))
            })
            .collect(),
    )
}

/// A component is operational unless it is listed as affected, which is how
/// this feed says it.
fn incident_io(page: &Value) -> Option<Vec<Component>> {
    let summary = page.get("summary")?;
    let mut affected: BTreeMap<&str, ServiceState> = BTreeMap::new();
    for entry in list(summary, "affected_components")? {
        // One that can't be read could be the one that is down.
        let id = text(entry, "component_id")?;
        let state = ServiceState::from_feed_value(text(entry, "status")?);
        affected.entry(id).or_insert(state);
    }
    let row = |entry: &Value, group: Option<&str>| {
        let id = text(entry, "component_id")?;
        let name = text(entry, "name")?;
        let state = affected.get(id).copied();
        (!is_true(entry, "hidden"))
            .then(|| component(id, name, state.unwrap_or(ServiceState::Operational), group))
    };
    let mut components = Vec::new();
    for item in list(summary.get("structure")?, "items")? {
        if let Some(group) = item.get("group").filter(|group| group.is_object()) {
            if is_true(group, "hidden") {
                continue;
            }
            let Some(name) = text(group, "name") else {
                continue;
            };
            let members = list(group, "components").unwrap_or_default();
            components.extend(members.iter().filter_map(|entry| row(entry, Some(name))));
        } else if let Some(entry) = item.get("component") {
            components.extend(row(entry, None));
        }
    }
    Some(components)
}

fn better_stack(page: &Value) -> Option<Vec<Component>> {
    let included = list(page, "included")?;
    let of_type = |wanted: &'static str| {
        included
            .iter()
            .filter(move |entry| text(entry, "type") == Some(wanted))
            .filter_map(|entry| Some((text(entry, "id")?, entry.get("attributes")?)))
    };
    let sections: BTreeMap<&str, &str> = of_type("status_page_section")
        .filter_map(|(id, attributes)| Some((id, text(attributes, "name")?)))
        .collect();
    Some(
        of_type("status_page_resource")
            .filter_map(|(id, attributes)| {
                // A number in the feed; the section's own id is text.
                let section = match attributes.get("status_page_section_id") {
                    Some(Value::String(section)) => section.clone(),
                    Some(Value::Number(section)) => section.to_string(),
                    _ => String::new(),
                };
                // Red is the monitor failing, which is what an outage is. Not
                // monitored is no reading of the service at all.
                let state = match text(attributes, "status") {
                    Some("operational") => ServiceState::Operational,
                    Some("degraded" | "recovered_degraded") => ServiceState::Degraded,
                    Some("downtime") => ServiceState::FullOutage,
                    Some("maintenance") => ServiceState::Maintenance,
                    _ => ServiceState::Unrecognised,
                };
                Some(component(
                    id,
                    text(attributes, "public_name")?,
                    state,
                    sections.get(section.as_str()).copied(),
                ))
            })
            .collect(),
    )
}

/// A group's own row is left out, as Statuspage's is.
fn instatus(page: &Value) -> Option<Vec<Component>> {
    let entries = list(page, "components")?;
    let group = |entry: &'_ Value, field: &str| -> Option<String> {
        text(entry.get("group")?, field).map(str::to_owned)
    };
    let headers: Vec<String> = entries
        .iter()
        .filter_map(|entry| group(entry, "id"))
        .collect();
    Some(
        entries
            .iter()
            .filter_map(|entry| {
                let id = text(entry, "id")?;
                if headers.iter().any(|header| header == id) {
                    return None;
                }
                Some(component(
                    id,
                    text(entry, "name")?,
                    ServiceState::from_feed_value(text(entry, "status")?),
                    group(entry, "name").as_deref(),
                ))
            })
            .collect(),
    )
}

/// A group lists its members inside itself, and has no state of its own.
fn datadog(page: &Value) -> Option<Vec<Component>> {
    let row = |entry: &Value, group: Option<&str>| {
        Some(component(
            text(entry, "id")?,
            text(entry, "name")?,
            ServiceState::from_feed_value(text(entry, "status")?),
            group,
        ))
    };
    Some(
        list(page, "components")?
            .iter()
            .flat_map(|entry| match entry.get("components") {
                Some(Value::Array(members)) => members
                    .iter()
                    .filter_map(|member| row(member, Some(text(entry, "name")?)))
                    .collect(),
                _ => Vec::from_iter(row(entry, None)),
            })
            .collect(),
    )
}

fn upptime(page: &Value) -> Option<Vec<Component>> {
    Some(
        page.as_array()?
            .iter()
            .filter_map(|site| {
                let state = match text(site, "status")? {
                    "up" => ServiceState::Operational,
                    "degraded" => ServiceState::Degraded,
                    "down" => ServiceState::FullOutage,
                    _ => ServiceState::Unrecognised,
                };
                Some(component(
                    text(site, "slug")?,
                    text(site, "name")?,
                    state,
                    None,
                ))
            })
            .collect(),
    )
}

/// The newest check decides. One that was answered and still failed a
/// condition, such as the time it took, is degraded.
fn gatus(page: &Value) -> Option<Vec<Component>> {
    Some(
        page.as_array()?
            .iter()
            .filter_map(|endpoint| {
                let newest = list(endpoint, "results")?
                    .iter()
                    .rev()
                    .find_map(|check| Some((check, check.get("success")?.as_bool()?)));
                let state = match newest {
                    None => ServiceState::Unrecognised,
                    Some((_, true)) => ServiceState::Operational,
                    Some((check, false)) => match check.get("status").and_then(Value::as_i64) {
                        Some(200..=299) => ServiceState::Degraded,
                        _ => ServiceState::FullOutage,
                    },
                };
                Some(component(
                    text(endpoint, "key")?,
                    text(endpoint, "name")?,
                    state,
                    text(endpoint, "group"),
                ))
            })
            .collect(),
    )
}

fn uptime_robot(page: &Value) -> Option<Vec<Component>> {
    Some(
        list(page, "data")?
            .iter()
            .filter_map(|monitor| {
                let state = match text(monitor, "statusClass")? {
                    "success" => ServiceState::Operational,
                    "warning" => ServiceState::Degraded,
                    "danger" => ServiceState::FullOutage,
                    _ => ServiceState::Unrecognised,
                };
                Some(component(
                    &monitor.get("monitorId")?.as_i64()?.to_string(),
                    &html_unescaped(text(monitor, "name")?),
                    state,
                    None,
                ))
            })
            .collect(),
    )
}

fn html_unescaped(text: &str) -> String {
    let Ok(entity) = Regex::new("&(?:#([0-9]+)|([a-z]+));") else {
        return text.to_owned();
    };
    entity
        .replace_all(text, |found: &regex::Captures<'_>| {
            let number = found.get(1).and_then(|digits| digits.as_str().parse().ok());
            let named = match found.get(2).map(|name| name.as_str()) {
                Some("amp") => Some('&'),
                Some("quot") => Some('"'),
                Some("lt") => Some('<'),
                Some("gt") => Some('>'),
                Some("apos") => Some('\''),
                _ => None,
            };
            match named.or_else(|| number.and_then(char::from_u32)) {
                Some(character) => character.to_string(),
                None => found
                    .get(0)
                    .map(|whole| whole.as_str().to_owned())
                    .unwrap_or_default(),
            }
        })
        .into_owned()
}

/// An id Pulse has no name for is shown as itself.
fn open_code(page: &Value) -> Option<Vec<Component>> {
    Some(
        list(page, "components")?
            .iter()
            .filter_map(|entry| {
                let id = text(entry, "service")?;
                let name = match id {
                    "console" => "Console API",
                    "logs" => "Request logs",
                    "inference" => "Inference API",
                    "go" => "Go",
                    "payg" => "Pay-as-you-go",
                    "free" => "Free inference",
                    other => other,
                };
                let state = ServiceState::from_feed_value(text(entry, "status")?);
                Some(component(id, name, state, None))
            })
            .collect(),
    )
}

/// Its services, not the hundreds of models beside them.
fn deep_infra(page: &Value) -> Option<Vec<Component>> {
    Some(
        list(page, "services")?
            .iter()
            .filter_map(|entry| {
                Some(component(
                    text(entry, "publicId")?,
                    text(entry, "displayName")?,
                    ServiceState::from_feed_value(text(entry, "status")?),
                    None,
                ))
            })
            .collect(),
    )
}

/// A service comes once for each of its checks: the worst of them stands.
fn ibm_bob(page: &Value) -> Option<Vec<Component>> {
    let mut components: Vec<Component> = Vec::new();
    for region in list(page, "regions")? {
        for service in list(region, "services").unwrap_or_default() {
            let (Some(name), Some(status)) = (text(service, "name"), text(service, "status"))
            else {
                continue;
            };
            let state = ServiceState::from_feed_value(status);
            match components.iter_mut().find(|known| known.id == name) {
                Some(known) if state.severity() > known.state.severity() => known.state = state,
                Some(_) => {}
                None => components.push(Component::new(name, name, state)),
            }
        }
    }
    Some(components)
}

/// One row, the product's: down while an incident that touches it is open. A
/// product with no incident is operational, as the dashboard says.
fn google_cloud(page: &Value, product: &str, name: &str, now: Instant) -> Option<Vec<Component>> {
    let worst = page
        .as_array()?
        .iter()
        .filter(|incident| {
            list(incident, "affected_products")
                .unwrap_or_default()
                .iter()
                .any(|affected| text(affected, "id") == Some(product))
        })
        .filter(|incident| {
            let time = |field| {
                chrono::DateTime::parse_from_rfc3339(text(incident, field)?)
                    .ok()
                    .map(|at| at.to_utc())
            };
            time("begin").is_some_and(|begin| begin <= now)
                && time("end").is_none_or(|end| end > now)
        })
        .map(|incident| match text(incident, "status_impact") {
            Some("SERVICE_OUTAGE") => ServiceState::FullOutage,
            Some("SERVICE_DISRUPTION") => ServiceState::PartialOutage,
            // A lesser incident, still the service not working as it should.
            Some("SERVICE_INFORMATION") => ServiceState::Degraded,
            _ => ServiceState::Unrecognised,
        })
        .max_by_key(|state| state.severity());
    let state = worst.unwrap_or(ServiceState::Operational);
    Some(vec![Component::new(product, name, state)])
}

/// Out of the page, because Flashcat's API needs an account key. A redesign
/// that moves the data is no reading.
fn flashcat(html: &str, now: Instant) -> Option<Vec<Component>> {
    let data = flashcat_data(html)?;
    let page = data.get("page")?;
    let now = now.timestamp_millis() as f64 / 1_000.;
    let mut open: BTreeMap<&str, ServiceState> = BTreeMap::new();
    let impacts = match data.get("component_impacts") {
        None | Some(Value::Null) => &[][..],
        Some(impacts) => impacts.as_array()?.as_slice(),
    };
    for impact in impacts {
        let (Some(id), Some(status), Some(start)) = (
            text(impact, "component_id"),
            text(impact, "status"),
            impact.get("start_at_seconds").and_then(Value::as_f64),
        ) else {
            continue;
        };
        let end = impact.get("end_at_seconds").and_then(Value::as_f64);
        if start <= now && end.is_none_or(|end| end > now) {
            let state = ServiceState::from_feed_value(status);
            let worst = open.entry(id).or_insert(state);
            if state.severity() > worst.severity() {
                *worst = state;
            }
        }
    }
    // The language the page is in, when it is in one only. MiniMax's is in
    // English, over components named in Chinese.
    let locale = match page
        .get("enabled_locales")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
    {
        Some([only]) => only.as_str(),
        _ => None,
    };
    let section = |entry: &Value| {
        text(entry, "section_id")
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    };
    let sections: Vec<String> = list(page, "sections")?
        .iter()
        .filter(|entry| !is_true(entry, "hide_all"))
        .filter_map(section)
        .collect();
    Some(
        list(page, "components")?
            .iter()
            .filter(|entry| !is_true(entry, "hide_all"))
            .filter_map(|entry| {
                let id = text(entry, "component_id")?;
                let section = section(entry);
                if section.as_ref().is_some_and(|id| !sections.contains(id)) {
                    return None;
                }
                let state = text(entry, "status")
                    .filter(|status| !status.is_empty())
                    .map(ServiceState::from_feed_value)
                    .or_else(|| open.get(id).copied())
                    .unwrap_or(ServiceState::Operational);
                let written = locale
                    .and_then(|locale| text(entry.get("i18n")?.get(locale)?, "name"))
                    .filter(|name| !name.is_empty());
                Some(component(
                    id,
                    written.or_else(|| text(entry, "name"))?,
                    state,
                    section.as_deref(),
                ))
            })
            .collect(),
    )
}

/// The page carries its data in `self.__next_f.push([1,"…"])` pieces which,
/// joined, are lines of `id:JSON`. Only the `initialData` objects are read.
pub(crate) fn flashcat_data(html: &str) -> Option<Map<String, Value>> {
    let push = Regex::new(r#"self\.__next_f\.push\(\[1,("(?:[^"\\]|\\.)*")\]\)"#).ok()?;
    let mut flight = String::new();
    for piece in push.captures_iter(html) {
        if let Some(piece) = piece.get(1) {
            flight.push_str(&serde_json::from_str::<String>(piece.as_str()).unwrap_or_default());
        }
    }
    let mut found = Map::new();
    for line in flight
        .lines()
        .filter(|line| line.contains("\"initialData\""))
    {
        if let Some((_, record)) = line.split_once(':') {
            if let Ok(record) = serde_json::from_str(record) {
                collect(&record, &mut found);
            }
        }
    }
    found.contains_key("page").then_some(found)
}

fn collect(node: &Value, found: &mut Map<String, Value>) {
    match node {
        Value::Object(fields) => {
            if let Some(Value::Object(data)) = fields.get("initialData") {
                for (name, value) in data {
                    found.entry(name).or_insert_with(|| value.clone());
                }
            }
            for value in fields.values() {
                collect(value, found);
            }
        }
        Value::Array(entries) => {
            for value in entries {
                collect(value, found);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ServiceState::*;
    use async_trait::async_trait;
    use pulse_model::Unavailability;
    use pulse_platform::{Http, Response, replay::offline};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    fn at(text: &str) -> Instant {
        text.parse().unwrap()
    }

    fn read(feed: Feed, page: Value) -> Vec<Component> {
        feed.read(
            &serde_json::to_vec(&page).unwrap(),
            at("2026-10-15T12:00:00Z"),
        )
        .unwrap()
    }

    fn of(provider: ProviderId) -> Source {
        source(provider, None).unwrap()
    }

    fn states(components: &[Component]) -> Vec<ServiceState> {
        components.iter().map(|c| c.state).collect()
    }

    fn names(components: &[Component]) -> Vec<&str> {
        components.iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn every_page_has_a_feed_on_https() {
        let mut count = 0;
        for provider in ProviderId::ALL {
            assert_eq!(
                StatusPage::of(*provider).is_some(),
                source(*provider, None).is_some(),
                "{provider:?}"
            );
            if let Some(source) = source(*provider, None) {
                count += 1;
                assert!(source.feed.address().starts_with("https://"));
                assert!(!source.company.is_empty());
            }
        }
        assert_eq!(count, 44);
        assert_eq!(of(ProviderId::Cursor).feed, of(ProviderId::GrokBot).feed);
        assert_eq!(of(ProviderId::KimiCode).feed, of(ProviderId::Moonshot).feed);
        let china = source(ProviderId::Minimax, Some("china")).unwrap();
        assert!(china.feed.address().contains("status.minimaxi.com"));
        assert_ne!(china.page, of(ProviderId::Minimax).page);
    }

    #[test]
    fn statuspage_leaves_out_group_rows_and_skips_an_odd_entry() {
        let components = read(
            of(ProviderId::Factory).feed,
            json!({"components": [
                {"id": "kfqc4mfdkrqx", "name": "api.factory.ai", "status": "operational", "group": false},
                {"id": "8j6062wq4cl6", "name": "Anthropic", "status": "major_outage", "group_id": "c9sjq8nsz2kq"},
                {"id": "c9sjq8nsz2kq", "name": "Models", "status": "major_outage", "group": true},
                {"id": "x", "name": null, "status": "operational"},
                {"id": "y", "name": "Quiet", "status": "operational", "only_show_if_degraded": true}
            ]}),
        );
        assert_eq!(names(&components), ["api.factory.ai", "Anthropic"]);
        let page = of(ProviderId::Factory).page;
        assert!(!page.shows.matches(&components[1]));
    }

    #[test]
    fn incident_io_reads_groups_and_loose_rows() {
        let components = read(
            of(ProviderId::Codex).feed,
            json!({"summary": {
            "affected_components": [{"component_id": "b", "status": "degraded_performance"}],
            "structure": {"items": [
                {"component": {"component_id": "a", "name": "JetBrains AI", "hidden": false}},
                {"group": {"name": "Codex", "hidden": false, "components": [
                    {"component_id": "b", "name": "CLI"}]}},
                {"component": {"component_id": "c", "name": "Hidden", "hidden": true}}
            ]}}}),
        );
        assert_eq!(names(&components), ["JetBrains AI", "CLI"]);
        assert_eq!(states(&components), [Operational, Degraded]);
        let page = of(ProviderId::Codex).page;
        assert!(!page.notifies_about(&components[0]));
        assert!(page.notifies_about(&components[1]));
    }

    #[test]
    fn better_stack_not_monitored_is_no_reading() {
        let feed = of(ProviderId::Chutes).feed;
        let components = read(
            feed,
            json!({"included": [
                {"id": "20", "type": "status_page_section", "attributes": {"name": "API"}},
                {"id": "8599285", "type": "status_page_resource", "attributes": {
                    "status_page_section_id": 20, "public_name": "API Heartbeat", "status": "downtime"}},
                {"id": "77", "type": "status_page_resource", "attributes": {
                    "status_page_section_id": 10, "public_name": "chutes.ai", "status": "not_monitored"}},
                {"id": "5", "type": "status_report", "attributes": {"title": "Maintenance"}}
            ]}),
        );
        assert_eq!(states(&components), [FullOutage, Unrecognised]);
        assert_eq!(components[0].group.as_deref(), Some("API"));
        assert!(feed.read(b"{}", at("2026-10-15T12:00:00Z")).is_none());
    }

    #[test]
    fn instatus_leaves_out_a_groups_own_row() {
        let components = read(
            of(ProviderId::Zed).feed,
            json!({"components": [
                {"id": "agent", "name": "Agent", "status": "OPERATIONAL", "group": null},
                {"id": "zed", "name": "Zed", "status": "OPERATIONAL", "group": null},
                {"id": "edit", "name": "Edit Prediction", "status": "PARTIALOUTAGE", "group": {"id": "zed", "name": "Zed"}},
                {"id": "delta", "name": "Delta", "status": "OPERATIONAL"},
                {"id": "cloud", "name": "Delta Cloud", "status": "MAJOROUTAGE", "group": {"id": "delta", "name": "Delta"}}
            ]}),
        );
        assert_eq!(
            names(&components),
            ["Agent", "Edit Prediction", "Delta Cloud"]
        );
        assert_eq!(
            states(&components),
            [Operational, PartialOutage, FullOutage]
        );
        assert!(!of(ProviderId::Zed).page.shows.matches(&components[2]));
    }

    #[test]
    fn datadog_groups_list_their_members() {
        let source = of(ProviderId::Aixy);
        let components = read(
            source.feed,
            json!({"name": "Aixy", "incidents": [], "components": [
                {"id": "0ef6e20b-16d2-49cd-aebc-9b0c7502d56e", "name": "Inference API", "status": "major_outage"},
                {"id": "b", "name": "MCPs gateway", "status": "degraded"},
                {"id": "odd", "name": null, "status": "operational"},
                {"id": "g", "name": "Platform management", "components": [
                    {"id": "c", "name": "Billing", "status": "maintenance"}]}
            ]}),
        );
        assert_eq!(
            names(&components),
            ["Inference API", "MCPs gateway", "Billing"]
        );
        assert_eq!(states(&components), [FullOutage, Degraded, Maintenance]);
        assert_eq!(components[2].group.as_deref(), Some("Platform management"));
        assert!(source.page.notifies_about(&components[0]));
        assert!(!source.page.notifies_about(&components[1]));
    }

    #[test]
    fn augment_is_one_group_of_harness_s_page() {
        let source = of(ProviderId::Augment);
        let components = read(
            source.feed,
            json!({"components": [
                {"id": "p1", "name": "Continuous Delivery", "status": "major_outage", "group": false, "group_id": "27qq03xf2msg"},
                {"id": "ggls38hvvftj", "name": "Cosmos", "status": "operational", "group": true},
                {"id": "0k1ny95lllxk", "name": "AI Model Providers", "status": "partial_outage", "group": false, "group_id": "ggls38hvvftj"},
                {"id": "dbqzygsqp7pk", "name": "API", "status": "partial_outage", "group": false, "group_id": "ggls38hvvftj"}
            ]}),
        );
        let told: Vec<&str> = components
            .iter()
            .filter(|component| source.page.notifies_about(component))
            .map(|component| component.name.as_str())
            .collect();
        assert_eq!(told, ["API"]);
    }

    #[test]
    fn a_page_in_one_language_names_its_rows_in_it() {
        let source = of(ProviderId::Minimax);
        for (locales, name) in [
            (json!(["en"]), "Text Models"),
            (json!(["en", "zh"]), "文本模型"),
        ] {
            let layout = json!({"initialData": {"page": {
            "enabled_locales": locales, "sections": [],
            "components": [
                {"component_id": "01M88QVHPTV6AG92S22V16WPHZ", "name": "文本模型",
                 "i18n": {"en": {"name": "Text Models"}, "zh": {"name": "文本模型"}}},
                {"component_id": "x", "name": "新服务", "i18n": {"zh": {"name": "新服务"}}}
            ]}}});
            let flight = serde_json::to_string(&format!("1:{layout}\n")).unwrap();
            let html = format!("<script>self.__next_f.push([1,{flight}])</script>");
            let components = source
                .feed
                .read(html.as_bytes(), at("2026-12-24T12:00:00Z"))
                .unwrap();
            assert_eq!(names(&components), [name, "新服务"]);
            assert!(source.page.notifies_about(&components[0]));
            assert!(!source.page.notifies_about(&components[1]));
        }
    }

    #[test]
    fn monitors_are_read_in_their_own_words() {
        let sites = read(
            of(ProviderId::CommandCode).feed,
            json!([{"name": "Command Code", "slug": "command-code", "status": "down"}]),
        );
        assert_eq!(states(&sites), [FullOutage]);
        let checks = read(
            of(ProviderId::ClinePass).feed,
            json!([
                {"name": "API", "key": "api", "results": [
                    {"status": 500, "success": false}, {"status": 200, "success": true}]},
                {"name": "Slow", "group": null, "key": "slow", "results": [{"status": 200, "success": false}]},
                {"name": "Down", "key": "down", "results": [{"status": 0, "success": false}]},
                {"name": "New", "key": "new", "results": []}
            ]),
        );
        assert_eq!(
            states(&checks),
            [Operational, Degraded, FullOutage, Unrecognised]
        );
        let monitors = read(
            of(ProviderId::Hyper).feed,
            json!({"data": [{"monitorId": 803945156, "name": "Soft Serve &#40;git.charm.sh&#41;", "statusClass": "danger"}]}),
        );
        assert_eq!(monitors[0].name, "Soft Serve (git.charm.sh)");
        assert_eq!(states(&monitors), [FullOutage]);
        assert!(of(ProviderId::Hyper).page.notifies_about(&monitors[0]));
    }

    #[test]
    fn pages_companies_built_themselves() {
        let open_code = read(
            of(ProviderId::OpenCodeGo).feed,
            json!({"components": [{"service": "go", "status": "degraded"}, {"service": "new", "status": "unknown"}]}),
        );
        assert_eq!(names(&open_code), ["Go", "new"]);
        assert_eq!(states(&open_code), [Degraded, Unrecognised]);
        let deep_infra = read(
            of(ProviderId::DeepInfra).feed,
            json!({"services": [{"publicId": "api", "displayName": "API", "status": "OUTAGE"}],
                "models": [{"publicId": "m", "displayName": "Model", "status": "OPERATIONAL"}]}),
        );
        assert_eq!(states(&deep_infra), [FullOutage]);
        let bob = read(
            of(ProviderId::IbmBob).feed,
            json!({"regions": [{"services": [
                {"name": "Chat/Code Completion", "status": "operational"},
                {"name": "Admin", "status": "operational"},
                {"name": "Chat/Code Completion", "status": "partial_outage"}]}]}),
        );
        assert_eq!(names(&bob), ["Chat/Code Completion", "Admin"]);
        assert_eq!(states(&bob), [PartialOutage, Operational]);
    }

    #[test]
    fn google_cloud_counts_open_incidents_of_the_product_only() {
        let feed = Feed::GoogleCloud {
            url: "https://example.invalid",
            product: "gca",
            name: "Gemini Code Assist",
        };
        let incident = |id: &str, begin: &str, end: Value, impact: &str| {
            json!({"begin": begin, "end": end, "status_impact": impact,
                "affected_products": [{"id": id}]})
        };
        let components = read(
            feed,
            json!([
                incident(
                    "gca",
                    "2026-10-14T10:00:00+00:00",
                    Value::Null,
                    "SERVICE_DISRUPTION"
                ),
                incident(
                    "gca",
                    "2026-10-12T10:00:00+00:00",
                    json!("2026-10-12T11:00:00+00:00"),
                    "SERVICE_OUTAGE"
                ),
                incident(
                    "gcs",
                    "2026-10-15T01:00:00+00:00",
                    Value::Null,
                    "SERVICE_OUTAGE"
                )
            ]),
        );
        assert_eq!(states(&components), [PartialOutage]);
        assert_eq!(states(&read(feed, json!([]))), [Operational]);
        assert!(feed.read(b"{}", at("2026-10-15T12:00:00Z")).is_none());
    }

    #[test]
    fn flashcat_is_read_out_of_the_page() {
        let now = at("2026-10-15T12:00:00Z").timestamp();
        let layout = json!(["$", "div", null, {"initialData": {"page": {
        "sections": [{"section_id": "s", "hide_all": false}],
        "components": [
            {"component_id": "a", "name": "API服务", "section_id": "s", "status": null},
            {"component_id": "b", "name": "网页", "section_id": "", "status": ""},
            {"component_id": "c", "name": "Hidden", "hide_all": true}
        ]}}}]);
        let impacts = json!({"initialData": {"component_impacts": [
            {"component_id": "a", "status": "partial_outage", "start_at_seconds": now - 60, "end_at_seconds": null},
            {"component_id": "b", "status": "full_outage", "start_at_seconds": now - 900, "end_at_seconds": now - 600}
        ]}});
        let flight = format!("1:{layout}\n2:{impacts}\n");
        // Cut anywhere, as the page does.
        let (first, second) = flight.split_at(40);
        let html = format!(
            "<script>self.__next_f.push([1,{}])</script><script>self.__next_f.push([1,{}])</script>",
            serde_json::to_string(first).unwrap(),
            serde_json::to_string(second).unwrap()
        );
        let source = of(ProviderId::DeepSeek);
        let components = source
            .feed
            .read(html.as_bytes(), at("2026-10-15T12:00:00Z"))
            .unwrap();
        assert_eq!(states(&components), [PartialOutage, Operational]);
        assert!(source.page.notifies_about(&components[0]));
        assert!(!source.page.notifies_about(&components[1]));
        assert!(
            source
                .feed
                .read(b"<html></html>", at("2026-10-15T12:00:00Z"))
                .is_none()
        );
    }

    /// Sends every request elsewhere until it reaches `last`.
    struct Moved {
        to: &'static str,
        asked: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl Http for Moved {
        async fn send(&self, request: Request) -> Result<Response, Unavailability> {
            let arrived = request.url == self.to;
            self.asked.lock().unwrap().push(request.url);
            Ok(Response {
                status: if arrived { 200 } else { 301 },
                headers: [("Location".to_owned(), self.to.to_owned())].into(),
                body: br#"{"components":[{"id":"a","name":"A","status":"operational"}]}"#.to_vec(),
            })
        }
    }

    #[tokio::test]
    async fn a_page_that_moved_is_followed_over_https_only() {
        for (to, found) in [
            ("https://status.example.invalid/summary", true),
            ("http://status.example.invalid/summary", false),
        ] {
            let mut env = offline("/home/user".into(), Instant::UNIX_EPOCH);
            let http = Arc::new(Moved {
                to,
                asked: Mutex::default(),
            });
            env.http = http.clone();
            let read = current(&env, of(ProviderId::ClaudeCode).feed).await;
            assert_eq!(read.is_some(), found);
            assert_eq!(http.asked.lock().unwrap().len(), if found { 2 } else { 1 });
        }
    }
}
