# Meshy

Profiled provider: [`Sources/Pulse/Providers/Profiled/MeshyUsageService.swift`](../../Sources/Pulse/Providers/Profiled/MeshyUsageService.swift). User setup: [../setup/meshy.md](../setup/meshy.md).

The API credits of a Meshy account (3D generation, meshy.ai).

- **Credential:** an API key the user pastes, from the API Keys page on meshy.ai (`www.meshy.ai/developers/keys`). Nothing is read from this Mac.
- **Route:** `GET https://api.meshy.ai/openapi/v2/balance`, bearer token, free to call — documented in Meshy's API reference, [Balance API](https://docs.meshy.ai/en/api/v2/balance) (read 2026-12-11). The v1 path `/openapi/v1/balance` answers the same body but stops working on 15 March 2027 with the rest of API v1, so it is not used. 401 → `.apiKeyRefused`, 429 → `.rateLimited`, 5xx → `.serverError` (`ProfileHTTP`).
- **Reply:** `{ balance, monthly_credits, permanent_credits, monthly_resets_at }`, integers, `monthly_resets_at` in Unix milliseconds or null. A failure is `{ type, code, message, doc_url }`; the message is not shown. A missing, non-numeric or negative `balance` is unreadable.
- **Windows:** none. Meshy states no allowance; `monthly_resets_at` is when unspent monthly credits expire and a subscription refills them, not a quota window.
- **Balance:** `balance` is what the key can spend now — usually `monthly_credits` plus `permanent_credits`, lower when a member or workspace credit limit applies. On a team the other three fields describe the shared pool, so only `balance` is read. `unitBalance` keeps the amount in `credits`. Pulse formats `creditBalance` in the current language, e.g. "9,800 credits". Older text-only caches keep their wording until refreshed.
- **Credits, not money.** Pulse shows the API's unit and does not convert: no `creditRemaining`, `reportsSpendableBalance` off, so no `BalanceRing` and no low-balance alert — as for Tripo and Poe's points.
- **Left out:** `monthly_credits` / `permanent_credits` / `monthly_resets_at` (pool figures, see above), and `GET /openapi/v2/usage`, per-task consumption — spend with no limit behind it.
- **Icon:** Lobe Icons `meshy`, monochrome, arcs re-spaced for CoreSVG. Brand colour `#C5F955`, the lime of Meshy's colour mark (Lobe Icons `meshy-color`).
- **Evidence:** the route and shape are from Meshy's reference; a live key answered `200` with that shape (2026-12-11), and the refusal fixture is what `api.meshy.ai` sent with HTTP 401 to a request with no key (curl, same day). The success fixture is synthetic. Fixtures: `Tests/PulseTests/Fixtures/meshy-*.json`.
