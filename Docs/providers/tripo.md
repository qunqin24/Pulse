# Tripo

Profiled provider: [`Sources/Pulse/Providers/Profiled/TripoUsageService.swift`](../../Sources/Pulse/Providers/Profiled/TripoUsageService.swift). User setup: [../setup/tripo.md](../setup/tripo.md).

The API credits of a Tripo account (3D generation, tripo3d.ai).

- **Credential:** an API key the user pastes, from the API Keys page of the Tripo console (`developers.tripo3d.ai`). Nothing is read from this Mac.
- **Route:** `GET https://openapi.tripo3d.ai/v3/account/balance`, bearer token — documented in Tripo's API reference, [Account Management](https://developers.tripo3d.ai/en/docs/account) and [Billing](https://developers.tripo3d.ai/en/docs/billing) (read 2026-11-30). 401/403 → `.apiKeyRefused` (Tripo's 403 also covers "insufficient credits", which on this route cannot apply), 429 → `.rateLimited`, 5xx → `.serverError` (`ProfileHTTP`).
- **Reply:** `{ code: 0, data: { balance, frozen } }`, both numbers with up to two places. A failure is `{ code, status: "error", message, suggestion }` ([Error Handling](https://developers.tripo3d.ai/en/docs/error-handling)); a non-zero `code` in a 2xx is `.serverError`, and the message is not shown. A missing, non-numeric or negative `balance` is unreadable.
- **Windows:** none. Tripo states no allowance and no period.
- **Balance:** `balance` is the credits that can still be spent; `frozen` is held for tasks in progress, returned if a task fails, and is **not** taken off the balance again. `unitBalance` keeps the amount in `credits` and a positive `frozen` as `reserved`. Pulse formats `creditBalance` in the current language, e.g. "9,800 credits, 200 reserved". Older text-only caches keep their wording until refreshed.
- **Credits, not money.** From 1 December 2026 Tripo's console shows a dollar figure beside the credits (1 credit = $0.01), but the API keeps answering in credits. Pulse shows the API's unit and does not convert: no `creditRemaining`, `reportsSpendableBalance` off, so no `BalanceRing` and no low-balance alert — as for Poe's points.
- **Left out:** `GET /v3/account/usage`, per-task consumption — spend with no limit behind it.
- **Icon:** Lobe Icons `tripo`, monochrome, arcs re-spaced for CoreSVG. Brand colour `#F8CF00`, the fill of Tripo's own logo (`developers.tripo3d.ai/assets/icons/logo-light.svg`).
- **Evidence:** second-hand. The success fixture is the example in Tripo's reference; the refusal fixture is what `openapi.tripo3d.ai` sent with HTTP 401 to a request with no key (curl, 2026-11-30). Cross-checked with CodexBar's Tripo plugin (MIT, PR #4966). **No live account has been read.** Fixtures: `Tests/PulseTests/Fixtures/tripo-*.json`.
