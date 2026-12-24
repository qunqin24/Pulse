//! What the sample accounts have behind them: a week of readings, status
//! pages and the last check. All of it is made up.
use chrono::{NaiveTime, TimeDelta};
use pulse_engine::{
    outage_memory::{Component, ServiceState},
    quota_history::QuotaHistory,
    response_log::Failure,
    service_history::{Day, Service},
    service_status::{Feed, Source},
};
use pulse_model::{
    Attempt, Instant, ProductRow, ProductShare, ProviderId, ProviderUsage, ResponseEntry, State,
    Unavailability, UsageRoute,
};

/// The peaks of the runs before this one, the latest first.
const PEAKS: [f64; 6] = [0.72, 0.38, 0.95, 0.54, 0.81, 0.2];

/// A week that ends at the readings in hand, close together on its last day.
pub fn history(readings: &[ProviderUsage], now: Instant) -> Option<Vec<u8>> {
    let mut history = QuotaHistory::new();
    let hours = (24..=168).rev().map(|ago| ago * 60);
    for ago in hours.chain((0..72).rev().map(|step| step * 20)) {
        let at = now - TimeDelta::minutes(ago);
        for reading in readings {
            let mut then = reading.clone();
            then.observed_at = Some(at);
            for window in &mut then.windows {
                let (Some(reset), length) = (window.resets_at, window.window_seconds) else {
                    continue;
                };
                let back = ((reset - at).num_seconds() - 1).div_euclid(length.max(1));
                let ends = reset - TimeDelta::seconds(back * length);
                let start = ends - TimeDelta::seconds(length);
                let (peak, until) = if back == 0 {
                    (window.used_fraction, now)
                } else {
                    let peak = PEAKS.get(back as usize % PEAKS.len());
                    (peak.copied().unwrap_or(0.5), ends)
                };
                let run = (until - start).num_seconds().max(1) as f64;
                let along = (at - start).num_seconds() as f64 / run;
                // In steps, as work comes and goes.
                window.used_fraction = peak * (along * 7.).round().clamp(0., 7.) / 7.;
                window.resets_at = Some(ends);
            }
            history.observe(&then, &reading.account, at);
        }
    }
    history.encode_json()
}

pub fn status(source: &Source, now: Instant) -> Result<Vec<Service>, Failure> {
    let row = |id: &str, name: &str, state, bad: &[(usize, ServiceState)], uptime| Service {
        component: Component::new(id, name, state),
        days: (0..90)
            .rev()
            .map(|ago| Day {
                at: (now - TimeDelta::days(ago as i64))
                    .date_naive()
                    .and_time(NaiveTime::MIN),
                state: bad
                    .iter()
                    .find(|(day, _)| *day == ago)
                    .map(|(_, state)| *state)
                    .or((ago < 86).then_some(ServiceState::Operational)),
                rgb: None,
            })
            .collect(),
        uptime: Some(uptime),
        hours: None,
    };
    use ServiceState::*;
    match source.feed {
        Feed::Statuspage(_) => Ok(vec![
            row(
                "code",
                "Claude Code",
                Operational,
                &[(61, PartialOutage), (12, Degraded)],
                99.62,
            ),
            row(
                "api",
                "Claude API",
                Degraded,
                &[(33, FullOutage), (0, Degraded)],
                99.1,
            ),
        ]),
        Feed::IncidentIo(_) => Ok(vec![row(
            "cli",
            "CLI",
            PartialOutage,
            &[(40, Maintenance), (0, PartialOutage)],
            99.94,
        )]),
        _ => Err(Failure::Status(503)),
    }
}

/// How the sample reading was got, and what came back on the way.
pub fn check(usage: &mut ProviderUsage, now: Instant) {
    let reply = |status, body: &str| ResponseEntry {
        at: now,
        method: "GET".into(),
        address: "https://example.com/v1/usage".into(),
        status: Some(status),
        content_type: Some("application/json".into()),
        body: body.into(),
        byte_count: body.len() as i64,
    };
    let attempt = |route, state| Attempt {
        route,
        state,
        discarded_for_account_mismatch: false,
    };
    usage.origin = Some(UsageRoute::Endpoint);
    match (usage.provider(), usage.state) {
        (_, State::Unavailable { .. }) => usage.origin = None,
        (ProviderId::ClaudeCode, _) => {
            usage.origin = Some(UsageRoute::DesktopSession);
            let limited = State::Unavailable {
                reason: Unavailability::RateLimited,
            };
            usage.attempts = vec![
                attempt(UsageRoute::Endpoint, limited),
                attempt(UsageRoute::DesktopSession, State::Live),
            ];
            usage.responses = vec![
                reply(429, "{\"error\":\"rate_limited\",\"token\":\"••••\"}"),
                reply(
                    200,
                    "{\"five_hour\":{\"utilization\":12},\"seven_day\":{\"utilization\":63}}",
                ),
            ];
        }
        _ => usage.attempts = vec![attempt(UsageRoute::Endpoint, State::Live)],
    }
}

pub fn product_share(now: Instant) -> Option<ProductShare> {
    let rows = [
        ("Claude Code", 71.),
        ("Chat", 22.4),
        ("Cowork", 6.2),
        ("Other", 0.4),
    ];
    ProductShare::new(
        rows.map(|(name, percent)| ProductRow {
            name: name.into(),
            percent,
        })
        .to_vec(),
        Some(now),
    )
}
