//! Swift's `ServiceStatusTests` and `StatusFeedTests`, against the same
//! captured pages: the bars below were read off the pages themselves.
use super::*;
use crate::service_status::source;
use async_trait::async_trait;
use pulse_model::Unavailability;
use pulse_platform::{
    Http, Request, Response,
    replay::{FixedClock, offline},
};
use serde_json::json;
use std::sync::{Arc, Mutex};

/// Answers by the end of the address, without its query.
struct Pages {
    pages: Vec<(&'static str, u16, Vec<u8>)>,
    asked: Mutex<Vec<String>>,
}

#[async_trait]
impl Http for Pages {
    async fn send(&self, request: Request) -> Result<Response, Unavailability> {
        let address = request.url.split('?').next().unwrap().to_owned();
        self.asked.lock().unwrap().push(request.url);
        let (_, status, body) = self
            .pages
            .iter()
            .find(|(end, ..)| address.ends_with(end))
            .ok_or(Unavailability::Unreachable)?;
        Ok(Response {
            status: *status,
            headers: Default::default(),
            body: body.clone(),
        })
    }
}

fn env(now: &str, zone: chrono_tz::Tz, pages: Vec<(&'static str, u16, Vec<u8>)>) -> Env {
    let now = now.parse().unwrap();
    let mut env = offline("/home/user".into(), now);
    env.clock = Arc::new(FixedClock::in_zone(now, zone));
    env.http = Arc::new(Pages {
        pages,
        asked: Mutex::default(),
    });
    env
}

fn of(provider: ProviderId) -> Source {
    source(provider, None).unwrap()
}

async fn page(provider: ProviderId, now: &str, body: Value) -> Vec<Service> {
    let env = env(
        now,
        chrono_tz::UTC,
        vec![("", 200, serde_json::to_vec(&body).unwrap())],
    );
    read(&env, &of(provider)).await.unwrap()
}

/// One character a day, as in Swift's tests.
fn bars(service: &Service) -> String {
    service
        .days
        .iter()
        .map(|day| match day.state {
            None => '-',
            Some(ServiceState::Operational) => '0',
            Some(ServiceState::Degraded) => '1',
            Some(ServiceState::PartialOutage) => '2',
            Some(ServiceState::FullOutage) => '3',
            Some(ServiceState::Maintenance) => 'm',
            Some(ServiceState::Unrecognised) => '?',
        })
        .collect()
}

fn names(services: &[Service]) -> Vec<&str> {
    services.iter().map(|s| s.component.name.as_str()).collect()
}

macro_rules! fixture {
    ($name:literal) => {
        include_bytes!(concat!("../../../../Tests/PulseTests/Fixtures/", $name)).to_vec()
    };
}

#[tokio::test]
async fn openai_s_bars_are_the_page_s_every_one() {
    let env = env(
        "2026-10-04T04:00:00Z",
        chrono_tz::Asia::Shanghai,
        vec![
            (
                "/component_impacts",
                200,
                fixture!("openai-status-impacts.json"),
            ),
            (
                "/status.openai.com",
                200,
                fixture!("openai-status-operational.json"),
            ),
        ],
    );
    let services = read(&env, &of(ProviderId::Codex)).await.unwrap();
    let expected = [
        (
            "Codex Web",
            "0000000000000010011100000000000000000000000000000000000000011000000000000000000000300010000",
        ),
        (
            "Codex API",
            "0000000000000000011100000000000000000000000000100000000000011000000000000000000000300010000",
        ),
        (
            "CLI",
            "0000000000001010011100000000000000000000000000000000000000011000000000000000000000300010000",
        ),
        (
            "VS Code extension",
            "0000000000000010011100000000000000000000000000000000000000011000000000000000000000300010000",
        ),
    ];
    assert_eq!(services.len(), 4);
    for (service, (name, days)) in services.iter().zip(expected) {
        assert_eq!(service.component.name, name);
        assert_eq!(bars(service), days, "{name}");
        assert_eq!(service.uptime, Some(99.95));
        assert_eq!(covered(service), 90);
    }
    let first = services[0].days.first().unwrap().at;
    assert_eq!(first.to_string(), "2026-07-06 00:00:00");
}

#[tokio::test]
async fn claude_s_days_carry_the_page_s_colours_and_figures() {
    let env = env(
        "2026-10-04T12:00:00Z",
        chrono_tz::UTC,
        vec![
            ("/summary.json", 200, fixture!("claude-status-summary.json")),
            (
                "/uptime_showcase",
                200,
                fixture!("claude-status-uptime.json"),
            ),
        ],
    );
    let services = read(&env, &of(ProviderId::ClaudeCode)).await.unwrap();
    assert_eq!(
        names(&services),
        [
            "claude.ai",
            "Claude Console (platform.claude.com)",
            "Claude API (api.anthropic.com)",
            "Claude Code",
            "Claude Cowork",
            "Claude for Government"
        ]
    );
    let uptimes: Vec<f64> = services.iter().filter_map(|s| s.uptime).collect();
    assert_eq!(uptimes, [99.44, 99.95, 99.52, 99.44, 99.44, 100.]);
    for service in &services {
        assert_eq!(service.days.len(), 90);
        for day in &service.days {
            let green = day.rgb == Some(0x76AD2A);
            assert_eq!(green, day.state == Some(ServiceState::Operational));
        }
    }
    let first = services[3].days[0];
    assert_eq!(first.state, Some(ServiceState::PartialOutage));
    assert_eq!(first.rgb, Some(0xE75F36));
}

#[tokio::test]
async fn deepseek_s_bars_are_the_page_s_in_local_days() {
    let env = env(
        "2026-10-04T08:00:00Z",
        chrono_tz::Asia::Shanghai,
        vec![("", 200, fixture!("deepseek-status-page.html"))],
    );
    let services = read(&env, &of(ProviderId::DeepSeek)).await.unwrap();
    let days: Vec<String> = services.iter().map(bars).collect();
    assert_eq!(
        days,
        [
            "000000000000000001000101100120020000001000010000000000000300000000000010100000220000000100",
            "000000000000000001000100200020020010000000010120000000000000000000000020000100220000000100",
            "000000000000000200000000100000000000000000000000000000000000000000000020000100220000000100",
            "---------------000000000000000000000000000000000000000000000000000000000000000000000000000",
            "---------------000000020000000000000003000200000000000000000000000000000000000000000000000",
        ]
    );
    let uptimes: Vec<f64> = services.iter().filter_map(|s| s.uptime).collect();
    assert_eq!(uptimes, [99.92, 99.69, 99.68, 100., 99.91]);
}

#[test]
fn colours_are_used_only_with_one_for_every_day() {
    let bar = r##"<rect x="0" fill="#e75f36" class="uptime-day day-0" />"##;
    assert_eq!(bar_colours(bar), [0xE75F36]);
    assert!(bar_colours(r##"<rect fill="#000000" class="legend" />"##).is_empty());
    let past = json!({
        "timelines": {"x": {"component": {"startDate": "2026-10-02"}, "days": [
            {"date": "2026-10-01", "outages": {}},
            {"date": "2026-10-02", "outages": {"m": 60}},
            {"date": "2026-10-03", "outages": {"p": 60}}]}},
        "values": [],
        "components": {"x": bar}
    });
    let x = Component::new("x", "X", ServiceState::Operational);
    let services = statuspage(&serde_json::to_vec(&past).unwrap(), vec![x.clone()]);
    assert_eq!(bars(&services[0]), "-32");
    assert!(services[0].days.iter().all(|day| day.rgb.is_none()));
    assert_eq!(services[0].uptime, None);
    // A history that is not one leaves the state now.
    assert_eq!(
        statuspage(b"<html>", vec![x.clone()]),
        [Service::plain(x.clone())]
    );
    let env = env("2026-10-04T08:00:00Z", chrono_tz::UTC, Vec::new());
    let now = env.clock.now();
    let days = spans(&env, 3, now);
    assert_eq!(
        incident_io(b"<html>", vec![x.clone()], &days, now),
        [Service::plain(x)]
    );
}

#[tokio::test]
async fn better_stack_s_sections_come_in_order_with_their_days() {
    let services = page(
        ProviderId::Chutes,
        "2026-10-15T12:00:00Z",
        json!({"included": [
            {"id": "20", "type": "status_page_section", "attributes": {"name": "API", "position": 1}},
            {"id": "10", "type": "status_page_section", "attributes": {"name": "Website", "position": 0}},
            {"id": "8599285", "type": "status_page_resource", "attributes": {
                "status_page_section_id": 20, "public_name": "API Heartbeat", "position": 0,
                "availability": "0.9991", "status": "downtime", "status_history": [
                    {"day": "2026-10-13", "status": "not_monitored"},
                    {"day": "2026-10-14", "status": "downtime"},
                    {"day": "2026-10-15", "status": "operational"}]}},
            {"id": "77", "type": "status_page_resource", "attributes": {
                "status_page_section_id": 10, "public_name": "chutes.ai", "position": 0,
                "availability": 1.0, "status": "not_monitored", "status_history": []}}
        ]}),
    )
    .await;
    assert_eq!(names(&services), ["chutes.ai", "API Heartbeat"]);
    assert_eq!(bars(&services[1]), "-30");
    assert!((services[1].uptime.unwrap() - 99.91).abs() < 0.0001);
    assert_eq!(covered(&services[1]), 3);
    assert_eq!(worst(&services), Some(ServiceState::FullOutage));
}

#[tokio::test]
async fn uptime_robot_s_grey_days_are_no_record() {
    let services = page(
        ProviderId::Hyper,
        "2026-10-15T12:00:00Z",
        json!({"data": [{"monitorId": 803945156, "name": "Soft Serve", "statusClass": "danger",
            "dailyRatios": [
                {"date": "2026-10-13", "ratio": "0.000", "color": "grey"},
                {"date": "2026-10-14", "ratio": "99.500", "color": "blue"},
                {"date": "2026-10-15", "ratio": "100.000", "color": "green"}],
            "90dRatio": {"ratio": "99.950"}}]}),
    )
    .await;
    assert_eq!(bars(&services[0]), "-20");
    assert_eq!(services[0].uptime, Some(99.95));
}

#[tokio::test]
async fn open_code_s_week_is_in_three_hour_slots() {
    let start = 1_792_033_200_i64;
    // An hour into a slot is still that slot.
    let now = Instant::from_timestamp(start + 3_600, 0)
        .unwrap()
        .to_rfc3339();
    let services = page(
        ProviderId::OpenCodeGo,
        &now,
        json!({"components": [{"service": "go", "status": "degraded"}],
            "history": [
                {"start": start * 1_000, "services": {"go": "degraded"}},
                {"start": (start - 10_800) * 1_000, "services": {"go": "unknown"}},
                {"start": (start - 21_600) * 1_000, "services": {"go": "operational"}}]}),
    )
    .await;
    let bars = bars(&services[0]);
    assert_eq!(bars.len(), 56);
    assert!(bars.ends_with("--0-1"), "{bars}");
    assert_eq!(covered(&services[0]), 7);
}

#[tokio::test]
async fn google_cloud_s_incidents_are_drawn_as_days() {
    let product = [("id", "deUeOEPYanfJ9w8cpyBJ")];
    let product: BTreeMap<&str, &str> = product.into();
    let services = page(
        ProviderId::Gemini,
        "2026-10-15T12:00:00Z",
        json!([
            {"begin": "2026-10-14T10:00:00+00:00", "end": null,
             "status_impact": "SERVICE_DISRUPTION", "affected_products": [product]},
            {"begin": "2026-10-12T10:00:00+00:00", "end": "2026-10-12T11:00:00+00:00",
             "status_impact": "SERVICE_OUTAGE", "affected_products": [product]},
            {"begin": "2026-10-15T01:00:00+00:00", "end": null,
             "status_impact": "SERVICE_OUTAGE", "affected_products": [{"id": "other"}]}
        ]),
    )
    .await;
    assert!(bars(&services[0]).ends_with("0003022"));
    assert_eq!(services[0].uptime, None);
}

#[tokio::test]
async fn a_page_that_publishes_no_days_gets_none() {
    let services = page(
        ProviderId::DeepInfra,
        "2026-10-15T12:00:00Z",
        json!({"services": [{"publicId": "api", "displayName": "API", "status": "OUTAGE"}]}),
    )
    .await;
    assert!(services[0].days.is_empty());
    assert_eq!(services[0].component.state, ServiceState::FullOutage);
}

#[tokio::test]
async fn why_a_page_could_not_be_read_is_said() {
    let codex = of(ProviderId::Codex);
    let asked = |pages| {
        let codex = codex.clone();
        async move {
            let env = env("2026-10-15T12:00:00Z", chrono_tz::UTC, pages);
            read(&env, &codex).await.unwrap_err()
        }
    };
    assert_eq!(
        asked(vec![("", 503, b"{}".to_vec())]).await,
        Failure::Status(503)
    );
    assert_eq!(
        asked(vec![("", 200, b"<html>".to_vec())]).await,
        Failure::UnusableReply
    );
    assert!(matches!(asked(Vec::new()).await, Failure::Body(_)));
    // Moved, then answered with something else.
    let entry = |status| Entry {
        at: Instant::UNIX_EPOCH,
        method: "GET".into(),
        address: String::new(),
        status: Some(status),
        content_type: None,
        body: String::new(),
        byte_count: 0,
    };
    assert_eq!(cause(vec![entry(301), entry(200)]), Failure::UnusableReply);
    assert_eq!(cause(vec![entry(301)]), Failure::Status(301));
}

#[test]
fn every_page_can_be_opened() {
    for provider in ProviderId::ALL {
        let Some(source) = source(*provider, None) else {
            continue;
        };
        let address = page_address(source.feed);
        let url = url::Url::parse(&address).unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.path(), "/", "{address}");
        assert!(url.query().is_none());
    }
    assert_eq!(
        page_address(of(ProviderId::Hyper).feed),
        "https://status.charm.sh"
    );
    assert_eq!(
        page_address(of(ProviderId::CommandCode).feed),
        "https://status.commandcode.ai"
    );
}
