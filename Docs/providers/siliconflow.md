# SiliconFlow

Profiled provider: [`Sources/Pulse/Providers/Profiled/SiliconFlowUsageService.swift`](../../Sources/Pulse/Providers/Profiled/SiliconFlowUsageService.swift). User setup: [../setup/siliconflow.md](../setup/siliconflow.md).

The prepaid balance of a SiliconFlow account on the **international** platform (siliconflow.com).

- **Credential:** an API key the user pastes, from `cloud.siliconflow.com`. Nothing is read from this Mac.
- **Route:** `GET https://api.siliconflow.com/v1/user/info`, bearer token — documented in SiliconFlow's API reference, [Retrieve user info](https://docs.siliconflow.com/en/api-reference/userinfo/get-user-info) (read 2026-11-30). 401/403 → `.apiKeyRefused`, 429 → `.rateLimited`, 5xx and anything else → `.serverError` (`ProfileHTTP`).
- **Reply:** `{ code, message, status, data: { balance, chargeBalance, totalBalance, status, … } }`, the money as strings (a number is read too). `code` must be an integer: `20000` with `status: true` is success; `30014` (an invalid token, which SiliconFlow also sends with HTTP 401) is `.apiKeyRefused`; any other code, or `status: false`, is `.serverError`. A missing or non-numeric `totalBalance` is unreadable, never zero.
- **Windows:** none. SiliconFlow states no allowance; the ring is `BalanceRing`'s ([README.md](README.md#subscriptions-and-api-accounts)).
- **Balance:** `totalBalance`, in US dollars — the reply names no currency, and the international platform prices in dollars. A negative figure is kept: an overdue account is shown as one. `creditRemaining`, `reportsSpendableBalance`, so **Warn me below** is offered.
- **Left out:** `chargeBalance` (topped up) and `balance` (granted) separately — the total is what can be spent; the account `status` (`normal` and others), which is not SiliconFlow saying the money is spent; name, email and image.

## The China platform is not read

SiliconFlow's China platform (siliconflow.cn, 硅基流动) **retired this route on 2026-08-14**: its [release notes](https://docs.siliconflow.cn/docs/release-notes/overview) of 2026-08-11 say `/user/info` stops on that date and that an account-level replacement API will be announced on the same page. As of 2026-11-30 none has been. CodexBar reports that `api.siliconflow.cn` now answers a valid key with HTTP 410 or body code `20092` (not checked here: it needs a key). So Pulse sends the key only to the international host. A China key should be refused there (`.apiKeyRefused`) — the two platforms keep separate accounts, but this has not been tried with a real key — and the setup page says why.

The China console still shows the balance to a signed-in browser. CodexBar reads it from `GET https://cloud.siliconflow.cn/walletd-server/api/v1/subject/profile/peek` with the session cookie (`__SF_auth.session-token`, set on `.siliconflow.cn`) and an `x-subject-id` header that `GET /me/expensebill` returns in its own response headers; amounts there are integer strings in 10⁻¹² CNY (CodexBar PR #5023, with a contributor's live check). That is a browser-session credential, which one profile cannot hold beside a key, so it would be a provider of its own. Not done.

- **Icon:** Lobe Icons `siliconcloud` (the name SiliconFlow's cloud platform went by when the set added it), monochrome. Brand colour `#6E29F5`, the fill of SiliconFlow's own logo (`siliconflow.cn/logo-new.svg`).
- **Evidence:** second-hand. The success fixture is the example in SiliconFlow's API reference; the refusal fixture is what `api.siliconflow.com` sent with HTTP 401 to a request with no valid token (curl, 2026-11-30). Cross-checked with CodexBar's SiliconFlow plugin (MIT, PRs #4925 and #5023). **No live account has been read.** Fixtures: `Tests/PulseTests/Fixtures/siliconflow-*.json`.
