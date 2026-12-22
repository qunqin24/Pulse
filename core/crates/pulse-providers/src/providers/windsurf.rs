use crate::Billing;
use crate::{Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use pulse_model::{
    AccountKey, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability, UsageSource,
    UsageWindow,
};
use pulse_platform::Request;
use serde_json::Value;
use std::time::Duration;

pub struct Windsurf;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Windsurf,
    display_name: "Windsurf",
    billing: Billing::Subscription,
    icon_resource: "windsurf",
    credential: Credential::BrowserStorage {
        origin: "https://windsurf.com",
        keys: STORAGE_KEYS,
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "windsurf",
    discovery_paths: &["/Applications/Windsurf.app"],
    reports_spendable_balance: false,
    spending_is_watched_locally: true,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const ENDPOINT: &str =
    "https://windsurf.com/_backend/exa.seat_management_pb.SeatManagementService/GetPlanStatus";
const STORAGE_KEYS: &[&str] = &[
    "devin_session_token",
    "devin_auth1_token",
    "devin_account_id",
    "devin_primary_org_id",
];

#[derive(Clone, PartialEq, Eq)]
struct Session {
    token: String,
    auth1: String,
    account_id: String,
    organization_id: String,
}

#[async_trait]
impl UsageProvider for Windsurf {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(session) = ctx.trimmed_credential().and_then(parse_session) else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let request = request(&session);
        let reply = match ctx.env.http.send(request).await {
            Ok(reply) => reply,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        let data = match profile_http::classify(reply, Unavailability::SessionExpired) {
            Ok(data) => data,
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
        };
        match reading(&data, &ctx.account, ctx.env.clock.now()) {
            Ok(usage) => usage,
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

fn parse_session(text: &str) -> Option<Session> {
    let value: Value = serde_json::from_str(text).ok()?;
    let object = value.as_object()?;
    let value = |key: &str| -> Option<String> {
        let raw = object.get(key)?.as_str()?;
        let trimmed = raw.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    };
    Some(Session {
        token: value("devin_session_token")?,
        auth1: value("devin_auth1_token")?,
        account_id: value("devin_account_id")?,
        organization_id: value("devin_primary_org_id")?,
    })
}

fn request(session: &Session) -> Request {
    let mut request = Request::get(ENDPOINT);
    request.method = "POST".into();
    request.timeout = Duration::from_secs(15);
    request
        .headers
        .insert("Content-Type".into(), "application/proto".into());
    request
        .headers
        .insert("Connect-Protocol-Version".into(), "1".into());
    request
        .headers
        .insert("Origin".into(), "https://windsurf.com".into());
    request
        .headers
        .insert("Referer".into(), "https://windsurf.com/profile".into());
    request
        .headers
        .insert("x-auth-token".into(), session.token.clone());
    request
        .headers
        .insert("x-devin-session-token".into(), session.token.clone());
    request
        .headers
        .insert("x-devin-auth1-token".into(), session.auth1.clone());
    request
        .headers
        .insert("x-devin-account-id".into(), session.account_id.clone());
    request.headers.insert(
        "x-devin-primary-org-id".into(),
        session.organization_id.clone(),
    );

    let mut body = vec![];
    append_key(1, 2, &mut body);
    append_varint(session.token.len() as u64, &mut body);
    body.extend_from_slice(session.token.as_bytes());
    append_key(2, 0, &mut body);
    append_varint(1, &mut body);
    request.body = Some(body);
    request
}

#[derive(Default)]
struct PlanStatus {
    plan_name: Option<String>,
    daily_remaining: Option<u64>,
    weekly_remaining: Option<u64>,
    daily_reset_at: Option<u64>,
    weekly_reset_at: Option<u64>,
}

enum FieldValue<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Skipped,
}

struct Reader<'a> {
    bytes: &'a [u8],
    index: usize,
    is_complete: bool,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            index: 0,
            is_complete: true,
        }
    }

    fn next(&mut self) -> Option<(u64, FieldValue<'a>)> {
        let bytes = self.bytes;
        if !self.is_complete || self.index >= bytes.len() {
            return None;
        }
        let Some(key) = self.varint() else {
            self.is_complete = false;
            return None;
        };
        if key >> 3 == 0 {
            self.is_complete = false;
            return None;
        }
        let number = key >> 3;
        let value = match key & 7 {
            0 => match self.varint() {
                Some(value) => FieldValue::Varint(value),
                None => {
                    self.is_complete = false;
                    return None;
                }
            },
            1 => {
                if !self.advance(8) {
                    self.is_complete = false;
                    return None;
                }
                FieldValue::Skipped
            }
            2 => {
                let Some(length) = self.varint() else {
                    self.is_complete = false;
                    return None;
                };
                let remaining = bytes.len().checked_sub(self.index)?;
                if length > remaining as u64 {
                    self.is_complete = false;
                    return None;
                }
                let start = self.index;
                let end = start.checked_add(length as usize)?;
                self.index = end;
                FieldValue::Bytes(bytes.get(start..end)?)
            }
            5 => {
                if !self.advance(4) {
                    self.is_complete = false;
                    return None;
                }
                FieldValue::Skipped
            }
            _ => {
                self.is_complete = false;
                return None;
            }
        };
        Some((number, value))
    }

    fn advance(&mut self, count: usize) -> bool {
        let Some(end) = self.index.checked_add(count) else {
            return false;
        };
        if end > self.bytes.len() {
            return false;
        }
        self.index = end;
        true
    }

    fn varint(&mut self) -> Option<u64> {
        let mut result: u64 = 0;
        let mut shift: u32 = 0;
        while self.index < self.bytes.len() && shift < 64 {
            let byte = *self.bytes.get(self.index)?;
            self.index = self.index.checked_add(1)?;
            result |= u64::from(byte & 0x7f).wrapping_shl(shift);
            if byte & 0x80 == 0 {
                return Some(result);
            }
            shift += 7;
        }
        None
    }
}

fn append_key(number: u64, wire: u64, data: &mut Vec<u8>) {
    append_varint(number << 3 | wire, data);
}

fn append_varint(mut value: u64, data: &mut Vec<u8>) {
    while value >= 0x80 {
        data.push(((value & 0x7f) as u8) | 0x80);
        value >>= 7;
    }
    data.push(value as u8);
}

fn plan_status(data: &[u8]) -> Option<PlanStatus> {
    let mut reply = Reader::new(data);
    let mut found: Option<&[u8]> = None;
    while let Some((number, value)) = reply.next() {
        if let (1, FieldValue::Bytes(bytes)) = (number, value) {
            found = Some(bytes);
        }
    }
    if !reply.is_complete {
        return None;
    }
    let found = found?;

    let mut status = PlanStatus::default();
    let mut reader = Reader::new(found);
    while let Some((number, value)) = reader.next() {
        match (number, value) {
            (1, FieldValue::Bytes(info)) => {
                let mut plan = Reader::new(info);
                while let Some((inner_number, inner_value)) = plan.next() {
                    if inner_number == 2 {
                        if let FieldValue::Bytes(name) = inner_value {
                            status.plan_name = String::from_utf8(name.to_vec()).ok();
                        }
                    }
                }
            }
            (14, FieldValue::Varint(value)) => status.daily_remaining = Some(value),
            (15, FieldValue::Varint(value)) => status.weekly_remaining = Some(value),
            (17, FieldValue::Varint(value)) => status.daily_reset_at = Some(value),
            (18, FieldValue::Varint(value)) => status.weekly_reset_at = Some(value),
            _ => {}
        }
    }
    reader.is_complete.then_some(status)
}

fn reading(
    data: &[u8],
    account: &AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let status = plan_status(data).ok_or(Unavailability::UnreadableReply)?;
    let mut windows = vec![];
    for (id, kind, seconds, remaining, reset) in [
        (
            "daily",
            Kind::Daily,
            86_400,
            status.daily_remaining,
            status.daily_reset_at,
        ),
        (
            "weekly",
            Kind::Weekly,
            7 * 86_400,
            status.weekly_remaining,
            status.weekly_reset_at,
        ),
    ] {
        let Some(remaining) = remaining.filter(|value| *value <= 100) else {
            continue;
        };
        let used = (100u64 - remaining) as f64 / 100.;
        let resets_at = reset
            .filter(|value| *value > 0)
            .and_then(|value| i64::try_from(value).ok())
            .and_then(|value| DateTime::<Utc>::from_timestamp(value, 0));
        let mut window = UsageWindow::new(format!("windsurf.{id}"), kind, used, seconds, resets_at);
        window.is_exhausted = remaining == 0;
        windows.push(window);
    }
    if windows.is_empty() {
        return Err(Unavailability::NoLimitsReported);
    }
    let plan = status
        .plan_name
        .map(|name| trim_whitespaces(&name).to_owned())
        .filter(|name| !name.is_empty());
    let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    Ok(usage)
}

fn trim_whitespaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace()
            && !matches!(
                c,
                '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
            )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    const SESSION: &str = r#"{"devin_session_token":"devin-session-token$abc","devin_auth1_token":"auth1_xyz","devin_account_id":"account-123","devin_primary_org_id":"org-456"}"#;

    fn key() -> AccountKey {
        AccountKey::primary(ProviderId::Windsurf)
    }

    fn fixture() -> Vec<u8> {
        let value: Value = serde_json::from_str(include_str!(
            "../../../../../Tests/PulseTests/Fixtures/windsurf-plan-status.json"
        ))
        .unwrap();
        STANDARD
            .decode(value.get("base64").and_then(Value::as_str).unwrap())
            .unwrap()
    }

    fn reply(fields: &[(u64, u64)]) -> Vec<u8> {
        let mut status = vec![];
        for (number, value) in fields {
            append_key(*number, 0, &mut status);
            append_varint(*value, &mut status);
        }
        let mut out = vec![];
        append_key(1, 2, &mut out);
        append_varint(status.len() as u64, &mut out);
        out.extend_from_slice(&status);
        out
    }

    // WindsurfTests.planStatus, WindsurfTests.skipsUnknown
    #[test]
    fn reads_fixture_and_skips_unknown_fields() {
        let data = fixture();
        let status = plan_status(&data).unwrap();
        assert_eq!(status.plan_name.as_deref(), Some("Pro"));
        assert_eq!(status.daily_remaining, Some(68));
        assert_eq!(status.weekly_remaining, Some(84));

        let usage = reading(
            &data,
            &key(),
            chrono::DateTime::from_timestamp(0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(usage.plan.as_deref(), Some("Pro"));
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.windows[0].kind, Kind::Daily);
        assert_eq!(usage.windows[1].kind, Kind::Weekly);
        assert_eq!(usage.windows[0].used_fraction, 0.32);
        assert_eq!(usage.windows[1].used_fraction, 0.16);
        assert_eq!(
            usage.windows[0].resets_at.unwrap().timestamp(),
            1_777_900_000
        );
        assert_eq!(
            usage.windows[1].resets_at.unwrap().timestamp(),
            1_778_000_000
        );
        assert!(usage.windows.iter().all(|window| window.reports_length));
    }

    // WindsurfTests.absentQuota, WindsurfTests.noFigures, WindsurfTests.unreadable
    #[test]
    fn absent_and_unreadable_replies() {
        let data = reply(&[(15, 40), (18, 1_778_000_000)]);
        let usage = reading(
            &data,
            &key(),
            chrono::DateTime::from_timestamp(0, 0).unwrap(),
        )
        .unwrap();
        assert_eq!(usage.windows.len(), 1);
        assert_eq!(usage.windows[0].kind, Kind::Weekly);
        assert_eq!(usage.windows[0].used_fraction, 0.6);

        let data = reply(&[(14, 250)]);
        assert!(matches!(
            reading(
                &data,
                &key(),
                chrono::DateTime::from_timestamp(0, 0).unwrap()
            ),
            Err(Unavailability::NoLimitsReported)
        ));
        for data in [
            Vec::new(),
            b"not protobuf at all".to_vec(),
            vec![0x0a, 0x05, 0x70],
            vec![0x08, 0x01],
        ] {
            assert!(matches!(
                reading(
                    &data,
                    &key(),
                    chrono::DateTime::from_timestamp(0, 0).unwrap()
                ),
                Err(Unavailability::UnreadableReply)
            ));
        }
    }

    // WindsurfTests.pastedSession, WindsurfTests.incompleteSession
    #[test]
    fn parses_pasted_sessions() {
        let parsed = parse_session(SESSION).unwrap();
        assert_eq!(parsed.token, "devin-session-token$abc");
        assert_eq!(parsed.auth1, "auth1_xyz");
        assert_eq!(parsed.account_id, "account-123");
        assert_eq!(parsed.organization_id, "org-456");
        for text in [
            r#"{"devin_session_token":"t","devin_auth1_token":"a","devin_account_id":"c"}"#,
            r#"{"devin_session_token":"t","devin_auth1_token":"a","devin_account_id":"c","devin_primary_org_id":" "}"#,
            "devin_session_token=t",
            "[]",
        ] {
            assert!(parse_session(text).is_none(), "{text}");
        }
    }

    // WindsurfTests.request
    #[test]
    fn builds_request() {
        let session = parse_session(SESSION).unwrap();
        let request = request(&session);
        assert_eq!(
            request.url,
            "https://windsurf.com/_backend/exa.seat_management_pb.SeatManagementService/GetPlanStatus"
        );
        assert_eq!(request.method, "POST");
        assert!(request.timeout <= Duration::from_secs(15));
        assert_eq!(request.header("Content-Type"), Some("application/proto"));
        assert_eq!(request.header("Connect-Protocol-Version"), Some("1"));
        assert_eq!(
            request.header("x-auth-token"),
            Some("devin-session-token$abc")
        );
        assert_eq!(request.header("x-devin-auth1-token"), Some("auth1_xyz"));
        assert_eq!(request.header("x-devin-account-id"), Some("account-123"));
        assert_eq!(request.header("x-devin-primary-org-id"), Some("org-456"));
        let body = request.body.unwrap();
        let mut reader = Reader::new(&body);
        assert!(matches!(
            reader.next(),
            Some((1, FieldValue::Bytes(value))) if value == b"devin-session-token$abc"
        ));
        assert!(matches!(reader.next(), Some((2, FieldValue::Varint(1)))));
        assert!(reader.next().is_none());
        assert!(reader.is_complete);
    }

    // WindsurfTests.fromBrowserStorage
    #[test]
    fn browser_storage_session_and_profile() {
        let unwrapped = r#"{"devin_account_id":"account-1","devin_auth1_token":"auth1-token-value","devin_primary_org_id":"org-1","devin_session_token":"session-token-value"}"#;
        let parsed = parse_session(unwrapped).unwrap();
        assert_eq!(parsed.token, "session-token-value");
        assert_eq!(parsed.account_id, "account-1");
        let Credential::BrowserStorage { origin, keys } = META.credential else {
            panic!("expected browser storage");
        };
        assert_eq!(origin, "https://windsurf.com");
        assert_eq!(keys, STORAGE_KEYS);
        assert_eq!(META.discovery_paths, &["/Applications/Windsurf.app"]);
    }
}
