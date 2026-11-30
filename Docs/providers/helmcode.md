# Helmcode

Profiled provider: [`Sources/Pulse/Providers/Profiled/HelmcodeUsageService.swift`](../../Sources/Pulse/Providers/Profiled/HelmcodeUsageService.swift). User setup: [../setup/helmcode.md](../setup/helmcode.md).

Helmcode runs one dashboard for two tenants, each its own sign-in on its own host. The profile lists both as `sites`, chosen in Settings (**Site**); changing it clears the session, and a session is only ever sent to its own tenant.

| Site (`id`) | Dashboard | API | Session read from | Cookies kept |
|---|---|---|---|---|
| Helmcode Cloud (`cloud`, the default) | `cloud.helmcode.com` | `cloud-api.helmcode.com` | `cloud-api.helmcode.com` | `__Host-session` |
| NaN Builders (`nanBuilders`) | `cloud.nan.builders` | `cloud-api.nan.builders` | `nan.builders` | `ProviderProfile.wholeSession` |

- **Credential:** `.sessionCookie(host: "cloud-api.helmcode.com", cookies: ["__Host-session"])`, the first site's. Helmcode Cloud's session cookie is `__Host-session` on the API host, as a CodexBar user found it in Chrome and Safari (CodexBar #4492). NaN Builders' has no name anyone has written down, so its session is every cookie for `nan.builders` but the analytics ones. A pasted value may start with `Cookie:`; one that is not a single printable line is not sent. A redirect, 401 or 403 is `.sessionExpired`.
- **Route:** every request carries `Origin` `https://cloud.<domain>` and `Referer` `…/dashboard`.
  1. `GET https://cloud-api.<domain>/api/usage/credits`. With `enabled: true`, that reply is the whole reading. A 404 or `enabled: false` goes on to step 2; a reply without the boolean `enabled`, or any other failure, ends the reading — never a fallback to the frozen token caps.
  2. `GET /api/usage/quota`, then `GET /api/billing` (best-effort, five seconds; a failure hides the rolling tiers and nothing else).
- **Reply (credits):** `{ enabled, tier, periodStart, periodEnd, allowanceCredits, usedCredits, remainingCredits, packCredits, packExpiresAt, frozen, models[] }`. `allowanceCredits` and `usedCredits` must be non-negative numbers.
- **Window (credits):** `helmcode.credits`, `.credits` — `usedCredits / allowanceCredits`, reset at `periodEnd`. The billing period is not the calendar month (NaN's started on the 6th in CodexBar's sample), so the length is `periodEnd − periodStart` and `reportsLength` is true only when both are stated; otherwise 30 days is a sort key. Spent when `remainingCredits` is stated at zero or below and no bought pack holds credits. An allowance of zero is "No limits reported".
- **Reply (quota):** `{ periodStart, models: [{ model, cap, tokensUsed, remaining, periodEnd, windowHours? }] }`; **(billing)** `{ subscription: { premium } }`.
- **Windows (token caps):** one per model with a cap above zero, `helmcode.model.<model>`, scoped to the model's name: `tokensUsed / cap`, reset at the model's `periodEnd`. A monthly cap is `.monthly` with no stated length. A rolling tier (`windowHours`) is shown only when billing says `premium: true`, with its stated length (`.fiveHour` for five hours, else `.other(seconds:)`). Spent when the stated `remaining` is zero or below. An uncapped model draws nothing.
- **Left out:** each model's credits and credits per million tokens (no place on the card); a bought pack (`packCredits`), which expires on its own date and has no size to measure it against; Helmcode Cloud's prepaid euro balance (`/api/billing/credits`); a model cap's reset when its `periodEnd` is missing — CodexBar assumes the first of the next month, which Helmcode did not say. No usage page link: the menu's link is one address per provider, and the tenant's dashboard differs.
- **Evidence:** second-hand. The shapes come from CodexBar's Helmcode plugin and its fixtures (MIT); CodexBar's own live checks were on NaN Builders accounts with pasted cookies. No live account has been read here, and NaN Builders' cookie host is unverified. Fixtures: `Tests/PulseTests/Fixtures/helmcode-credits.json`, `helmcode-quota.json`, `helmcode-billing-premium.json`.
