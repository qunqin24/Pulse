# omp pass

Profiled provider: [`Sources/Pulse/Providers/Profiled/OmpPassUsageService.swift`](../../Sources/Pulse/Providers/Profiled/OmpPassUsageService.swift). User setup: [../setup/omp-pass.md](../setup/omp-pass.md). Issue #147.

The subscription Oh My Pi (`omp`) sells for its models: Core, Pro or Max, served by Stencil Cloud. omp calls the provider `stencil`.

- **Credential:** a personal key the user pastes (`sk-omp-…`), from the Keys page on cloud.stencil.so. **omp's saved login is not read**: omp keeps it in `~/.omp/agent/agent.db`, sealed under a key in the login keychain where it can be, and renews it itself, so Pulse would have to ask for the keychain and could not renew it.
- **Route:** `GET https://cloud.stencil.so/v1/usage`, bearer token. 401 and 403 → `.apiKeyRefused` (a request with no key answers 401 and asks for "a Stencil access token or an inference API key"; checked 2026-12-29).
- **Reply:** `{ plan: { status, tier, name, interval, exempt }, windows: { rolling5h, weekly7d }, pollAfter, … }`, each window `{ usedFraction, resetsAt, state }`.
- **Windows:** `rolling5h` (5 h) and `weekly7d` (7 d), as reported. `resetsAt` is in seconds; milliseconds are taken too, as omp does. `state: "exhausted"` or a full window is spent.
- **No plan:** `plan.status` of `none` or `canceled`. An unmetered account (`plan.exempt`) without windows is the same: it has no limits, and the ones kept from before must go, which "No limits reported" would leave on the ring.
- **History:** the records in omp's own transcripts that name `stencil` as their provider ([card history](../ui/panel-geometry.md)), with Token spend on.
- **Left out:** `resets` (banked limit resets) and `pollAfter`, which Pulse's own interval is always longer than.
- **Evidence:** second-hand, from omp's own reader and tests ([can1357/oh-my-pi](https://github.com/can1357/oh-my-pi), `packages/ai/src/usage/stencil.ts`, MIT); no live account has been read. The fixture is `Tests/PulseTests/Fixtures/omp-pass-usage.json`.
- **Icon:** the mark of omp's favicon, in one colour.
