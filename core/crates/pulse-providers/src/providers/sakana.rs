use crate::{Billing, Credential, FetchContext, ProviderMeta, UsageProvider, profile_http};
use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use pulse_model::{
    AccountKey, CreditAmount, Instant, Kind, ProviderId, ProviderUsage, State, Unavailability,
    UsageSource, UsageWindow,
};
use pulse_platform::Request;
use regex::{Captures, Regex};
use std::collections::BTreeSet;

pub struct Sakana;
static META: ProviderMeta = ProviderMeta {
    id: ProviderId::Sakana,
    display_name: "Sakana AI",
    billing: Billing::Subscription,
    icon_resource: "sakana",
    credential: Credential::SessionCookie {
        host: "console.sakana.ai",
        cookies: COOKIES,
    },
    brand_colour: None,
    routes: &[UsageSource::Automatic],
    sites: &[],
    setup_slug: "sakana",
    discovery_paths: &[],
    reports_spendable_balance: true,
    spending_is_watched_locally: false,
    expires_whole_buckets: false,
    sends_browser_user_agent: false,
    asks_its_app: false,
    formats_unit_balance: false,
};

const COOKIES: &[&str] = &["__Secure-authjs.session-token"];
const BILLING: &str = "https://console.sakana.ai/billing";
const PAY_AS_YOU_GO: &str = "https://console.sakana.ai/billing?tab=payAsYouGo";

const PERCENT_PATTERN: &str = r"(?i)<p[^>]*>\s*([0-9]+(?:\.[0-9]+)?)% used\s*</p>";
const RESET_PATTERN: &str = r"(?i)<p[^>]*>\s*Resets on ([^<]+?)\s*</p>";
const PLAN_PATTERN: &str =
    r#"(?i)<div[^>]*data-slot="card-title"[^>]*>\s*<span>\s*([^<]+?)\s*</span>"#;
const BOUNDARY_PATTERN: &str =
    r#"(?i)<p[^>]*>\s*(?:5-hour|Weekly)\s*</p>|<div[^>]*data-slot=["']card(?:-title)?["'][^>]*>"#;
const CREDIT_PATTERN: &str = r#"(?i)<h2[^>]*>\s*Credit balance\s*</h2>[\s\S]{0,900}?<p[^>]*tabular-nums[^"]*"[^>]*>\s*\$([0-9][0-9,]*(?:\.[0-9]+)?)\s*</p>"#;

#[async_trait]
impl UsageProvider for Sakana {
    fn meta(&self) -> &'static ProviderMeta {
        &META
    }
    async fn fetch(&self, ctx: FetchContext<'_>) -> ProviderUsage {
        let Some(cookie) = ctx
            .trimmed_credential()
            .and_then(|header| keep_cookies(header, COOKIES))
        else {
            return ProviderUsage::unavailable(ctx.account, Unavailability::SessionMissing);
        };
        let page_request = request(BILLING, &cookie);
        let tab_request = request(PAY_AS_YOU_GO, &cookie);
        let page_result = ctx.env.http.send(page_request).await;
        let tab_result = ctx.env.http.send(tab_request).await;

        let data = match page_result {
            Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
            Ok(reply) => match profile_http::classify(reply, Unavailability::SessionExpired) {
                Ok(data) => data,
                Err(reason) => return ProviderUsage::unavailable(ctx.account, reason),
            },
        };
        let balance = match tab_result {
            Ok(reply) if (200..300).contains(&reply.status) => Some(reply.body),
            _ => None,
        };
        match reading(&data, balance.as_deref(), &ctx.account, ctx.env.clock.now()) {
            Ok(usage) => usage,
            Err(reason) => ProviderUsage::unavailable(ctx.account, reason),
        }
    }
}

fn request(url: &str, cookie: &str) -> Request {
    let mut request = Request::get(url);
    request.headers.insert("Cookie".into(), cookie.into());
    request
        .headers
        .insert("Accept".into(), "text/html,application/xhtml+xml".into());
    request
        .headers
        .insert("Accept-Language".into(), "en-US,en;q=0.9".into());
    request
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

fn keep_cookies(header: &str, names: &[&str]) -> Option<String> {
    let first = names.first()?;
    let required: Vec<&str> = first.split('|').collect();
    let patterns: Vec<&str> = names.iter().flat_map(|name| name.split('|')).collect();
    let matches = |name: &str, pattern: &str| {
        if let Some(prefix) = pattern.strip_suffix('*') {
            !prefix.is_empty()
                && name.starts_with(prefix)
                && name.chars().count() > prefix.chars().count()
        } else {
            name == pattern
        }
    };
    let pairs: Vec<(String, String)> = header
        .split(';')
        .filter(|part| !part.is_empty())
        .filter_map(|part| {
            let trimmed = trim_whitespaces(part);
            let (name, value) = trimmed.split_once('=')?;
            let allowed = patterns.iter().any(|pattern| matches(name, pattern));
            (allowed && !value.is_empty()).then(|| (name.to_owned(), value.to_owned()))
        })
        .collect();
    if !pairs
        .iter()
        .any(|(name, _)| required.iter().any(|pattern| matches(name, pattern)))
    {
        return None;
    }
    let mut seen = BTreeSet::new();
    let kept: Vec<String> = pairs
        .into_iter()
        .filter(|(name, _)| seen.insert(name.clone()))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    Some(kept.join("; "))
}

fn capture(pattern: &str, text: &str) -> Option<String> {
    let regex = Regex::new(pattern).ok()?;
    capture_re(&regex, text)
}

fn capture_re(regex: &Regex, text: &str) -> Option<String> {
    let captures: Captures<'_> = regex.captures(text)?;
    let value = captures.get(1)?.as_str().trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn section<'a>(label: &str, html: &'a str) -> Option<&'a str> {
    let pattern = format!("(?i)<p[^>]*>\\s*{}\\s*</p>", regex::escape(label));
    let start = Regex::new(&pattern).ok()?.find(html)?;
    let rest = html.get(start.end()..)?;
    let boundary = Regex::new(BOUNDARY_PATTERN).ok()?;
    let end = boundary
        .find(rest)
        .map(|found| found.start())
        .unwrap_or(rest.len());
    rest.get(..end)
}

fn reading(
    page: &[u8],
    pay_as_you_go: Option<&[u8]>,
    account: &AccountKey,
    now: Instant,
) -> Result<ProviderUsage, Unavailability> {
    let html = std::str::from_utf8(page).map_err(|_| Unavailability::UnreadableReply)?;
    if html.is_empty() {
        return Err(Unavailability::UnreadableReply);
    }
    let known = [
        ("5-hour", "sakana.five_hour", Kind::FiveHour, 5 * 3_600),
        ("Weekly", "sakana.weekly", Kind::Weekly, 7 * 86_400),
    ];
    let mut windows = vec![];
    for (label, id, kind, seconds) in known {
        let Some(body) = section(label, html) else {
            continue;
        };
        let Some(text) = capture(PERCENT_PATTERN, body) else {
            continue;
        };
        let Ok(percent) = text.parse::<f64>() else {
            continue;
        };
        if !percent.is_finite() || percent < 0. {
            continue;
        }
        let resets_at = capture(RESET_PATTERN, body).and_then(|text| reset_date(&text));
        let mut window = UsageWindow::new(id, kind, percent / 100., seconds, resets_at);
        window.is_exhausted = percent >= 100.;
        windows.push(window);
    }
    let balance = pay_as_you_go
        .and_then(|data| std::str::from_utf8(data).ok())
        .and_then(credit_balance);
    if windows.is_empty() && balance.is_none() {
        return Err(Unavailability::UnreadableReply);
    }
    let plan = capture(PLAN_PATTERN, html);
    let mut usage = ProviderUsage::new(account.clone(), State::Live, Some(now));
    usage.windows = windows;
    usage.plan = plan;
    usage.has_balance = balance.is_some();
    usage.credit_remaining = balance.map(|amount| CreditAmount {
        amount,
        currency: "USD".into(),
    });
    Ok(usage)
}

fn credit_balance(html: &str) -> Option<f64> {
    let text = capture(CREDIT_PATTERN, html)?;
    let amount: f64 = text.replace(',', "").parse().ok()?;
    (amount.is_finite() && amount >= 0.).then_some(amount)
}

fn month_number(month: &str) -> Option<u32> {
    let lower = month.to_ascii_lowercase();
    let months = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    months
        .iter()
        .position(|name| *name == lower)
        .map(|index| index as u32 + 1)
}

fn reset_date(text: &str) -> Option<Instant> {
    let trimmed = text.trim();
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() != 6 {
        return None;
    }
    let month = month_number(tokens.first()?)?;
    let day_text = tokens.get(1)?.strip_suffix(',')?;
    let day: u32 = day_text.parse().ok()?;
    let year: i32 = tokens.get(2)?.parse().ok()?;
    if !tokens.get(3)?.eq_ignore_ascii_case("at") {
        return None;
    }
    let time = tokens.get(4)?;
    let (hour_text, minute_text) = time.split_once(':')?;
    let hour: u32 = hour_text.parse().ok()?;
    let minute: u32 = minute_text.parse().ok()?;
    if !(1..=12).contains(&hour) || minute > 59 {
        return None;
    }
    let period = tokens.get(5)?.to_ascii_uppercase();
    let hour24 = match (period.as_str(), hour) {
        ("AM", 12) => 0,
        ("AM", hour) => hour,
        ("PM", 12) => 12,
        ("PM", hour) => hour + 12,
        _ => return None,
    };
    let date = NaiveDate::from_ymd_opt(year, month, day)?;
    let naive = date.and_hms_opt(hour24, minute, 0)?;
    Some(DateTime::from_naive_utc_and_offset(naive, Utc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    const BILLING_HTML: &str = r#"<main>
      <div data-slot="card-title"><span>Standard</span><span>$20/mo</span></div>
      <div data-slot="card-title">Usage limit</div>
      <p class="font-medium text-sm">5-hour</p>
      <p class="text-muted-foreground text-xs tabular-nums">Resets on June 23, 2026 at 2:53 PM</p>
      <button aria-label="The 5-hour window starts with your first request."></button>
      <p class="text-muted-foreground text-sm">92% used</p>
      <p class="font-medium text-sm">Weekly</p>
      <p class="text-muted-foreground text-xs tabular-nums">Resets on June 29, 2026 at 12:00 AM</p>
      <button aria-label="Weekly usage resets every Monday at 00:00 UTC."></button>
      <p class="text-muted-foreground text-sm">32% used</p>
    </main>"#;

    const PAY_HTML: &str = r##"<main>
      <h2 class="font-semibold text-base">Credit balance</h2>
      <button aria-label="Credit updates may be delayed."></button>
      <p class="font-semibold text-3xl tabular-nums">$1,212.34</p>
      <h2 class="font-semibold">Usage</h2>
      <span class="text-muted-foreground text-sm">Total<!-- -->: <!-- -->$5.67</span>
    </main>"##;

    fn key() -> AccountKey {
        AccountKey::primary(ProviderId::Sakana)
    }

    fn now() -> Instant {
        DateTime::from_timestamp(0, 0).unwrap()
    }

    // SakanaTests.page
    #[test]
    fn reads_limits_plan_and_balance() {
        let usage = reading(
            BILLING_HTML.as_bytes(),
            Some(PAY_HTML.as_bytes()),
            &key(),
            now(),
        )
        .unwrap();
        assert_eq!(usage.plan.as_deref(), Some("Standard"));
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.windows[0].kind, Kind::FiveHour);
        assert_eq!(usage.windows[1].kind, Kind::Weekly);
        assert_eq!(usage.windows[0].used_fraction, 0.92);
        assert_eq!(usage.windows[1].used_fraction, 0.32);
        assert_eq!(
            usage.windows[0].resets_at.unwrap().timestamp(),
            Utc.with_ymd_and_hms(2026, 6, 23, 14, 53, 0)
                .single()
                .unwrap()
                .timestamp()
        );
        assert_eq!(
            usage.windows[1].resets_at.unwrap().timestamp(),
            Utc.with_ymd_and_hms(2026, 6, 29, 0, 0, 0)
                .single()
                .unwrap()
                .timestamp()
        );
        let credit = usage.credit_remaining.as_ref().unwrap();
        assert_eq!(credit.amount, 1_212.34);
        assert_eq!(credit.currency, "USD");
        assert!(usage.has_balance);
    }

    // SakanaTests.unreadableReset, SakanaTests.missingFigure, SakanaTests.balanceWithoutCurrency
    #[test]
    fn partial_pages() {
        let html = BILLING_HTML.replace("June 23, 2026 at 2:53 PM", "soon-ish");
        let usage = reading(html.as_bytes(), None, &key(), now()).unwrap();
        assert_eq!(usage.windows.len(), 2);
        assert_eq!(usage.windows[0].used_fraction, 0.92);
        assert!(usage.windows[0].resets_at.is_none());

        let html = BILLING_HTML.replace("92% used", "");
        let usage = reading(html.as_bytes(), None, &key(), now()).unwrap();
        assert_eq!(usage.windows.len(), 1);
        assert_eq!(usage.windows[0].kind, Kind::Weekly);

        let tab = PAY_HTML.replace("$1,212.34", "1,212.34");
        assert_eq!(credit_balance(&tab), None);
        assert_eq!(credit_balance(BILLING_HTML), None);
        let usage = reading(BILLING_HTML.as_bytes(), Some(tab.as_bytes()), &key(), now()).unwrap();
        assert_eq!(usage.windows.len(), 2);
        assert!(!usage.has_balance);
        assert!(usage.credit_remaining.is_none());
    }

    // SakanaTests.unreadable
    #[test]
    fn unreadable_pages() {
        for html in ["<main>Billing</main>", ""] {
            assert!(matches!(
                reading(html.as_bytes(), None, &key(), now()),
                Err(Unavailability::UnreadableReply)
            ));
        }
    }

    // SakanaTests.missingSession, SakanaTests.expired
    #[test]
    fn cookies_and_profile() {
        assert_eq!(
            keep_cookies("theme=dark; __Secure-authjs.session-token=abc", COOKIES).as_deref(),
            Some("__Secure-authjs.session-token=abc")
        );
        assert_eq!(keep_cookies("theme=dark; other=1", COOKIES), None);
        assert_eq!(
            keep_cookies("__Secure-authjs.session-token.0=a", COOKIES),
            None
        );
        let Credential::SessionCookie { host, cookies } = META.credential else {
            panic!("expected browser session");
        };
        assert_eq!(host, "console.sakana.ai");
        assert_eq!(cookies, COOKIES);
        assert!(matches!(META.billing, Billing::Subscription));
        assert!(META.reports_spendable_balance);
    }
}
