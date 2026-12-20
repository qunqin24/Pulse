# Refresh, cache, activity, history

Pulse shows **figures the provider reported**. It never invents a usage percentage from local token counts; if a provider reports no figure, the UI says so. The only exceptions are labelled on screen as inferred, and each draws **nothing** (not a zero) when its inputs are missing:

- the money estimate ([below](#the-estimate-budgetestimate));
- Command Code's monthly plan grant: the remainder is reported, the size only published on a pricing page ([providers/command-code.md](providers/command-code.md));
- the `BalanceRing` of every API account or extension that reports money and no allowance — DeepSeek's rule first ([providers/deepseek.md](providers/deepseek.md)), then any extension reporting a balance ([extensions.md#a-balance](extensions.md#a-balance)). Its denominator is one Pulse watched, one the user typed, or none; only the provider's own flag marks it spent ([providers/README.md](providers/README.md#subscriptions-and-api-accounts)).

Why: [decisions/reported-figures.md](decisions/reported-figures.md). Per-provider HTTP, cookies and login: [providers/README.md](providers/README.md). Notifications: [notifications.md](notifications.md). Output outside the panel: [json-output.md](json-output.md).

**Every fetched reading is written through `UsageStore.commit(_:raw:for:)`**, which gives alert rules both the raw result and the reconciled display reading. Seeded placeholders and restored cache never enter the rules. An explicit notification-setting change reconsiders valid live snapshots after authorization, and requests a refresh if current readings are stale or expired.

## Refresh loop

`UsageStore` is `@Observable`. The interval is **adaptive by default** (`AdaptiveRefresh`): **2–30 minutes** (`floor` 120 s, `ceiling` 1800 s) — **not** a 60-second repeating timer. Because the wait changes each pass, `scheduleNext` sets a one-shot `Timer.scheduledTimer(..., repeats: false)` after every refresh. Why: [decisions/adaptive-refresh.md](decisions/adaptive-refresh.md).

- **Nothing before a provider choice.** Until the choice is non-empty, the store holds credential-free placeholders, and `start`, full refresh, per-account refresh and settings changes cannot read or fetch. Cache restoration reads only enabled accounts. See [architecture.md](architecture.md#provider-choice-before-monitoring).
- **Disabled providers are not fetched** — not by the loop, by opening their Settings pane, or by a per-account refresh. The pane shows **Not shown** instead of live rows and disables diagnostics Retry until the account is enabled. Automatic history loading is limited to enabled primary accounts; Codex's account-history method checks this before starting its helper.

### One timer, many cadences

- **`.automatic`:** each provider has its own interval; the timer is set for whichever is due soonest, and a pass asks only due accounts (`UsageStore.providersToAsk`). Pacing runs from `askedAt` — *asked*, not answered, or a provider that always refuses reads as permanently due and spins the loop. Accounts not asked keep their reading (the commit loop is gated on the same set).
- **Fixed interval** (Settings group **Refresh**, not Updates — the app has Sparkle) applies to everything equally.
- **Extensions** run side by side in a task group. Each program has its own time limit (1–60 s), so a slow program cannot hold up the others ([extensions.md](extensions.md)).
- **Added accounts and extensions** follow the shared timer, whichever primary woke it. Each full refresh and independent tick includes all enabled entries. A delayed tick skips entries covered while it waited; a settings edit can target just the affected entries. A separate cadence for each added account (#62) was declined.
- A rail with **no primary account** still times itself by the chosen fixed interval (`UsageStore.timerWait`, `RefreshTimerTests`); falling back to the adaptive wait once made "every minute" wait up to half an hour.
- `UsageStore.currentInterval` is **the cadence**, not the countdown: Settings shows it as "Now: X minutes" and `isOverdue` multiplies it (as the wait it once read "Now: 0 minutes").
- **`refresh(dueOnly:)` is true only for the timer.** Every other caller — a setting changed, a window reset, the display woke, the app server pushed, the pointer reached a rail with figures older than the cadence — is a reason to look now. Reversing it makes controls do nothing (switching DeepSeek's ring basis left the old ring on screen). `providersToAsk` is `nonisolated static` and pure, pinned by `RefreshPacingTests`.

### Signals

Every signal is a reason to wait **longer**, never shorter:

- CLI transcript metadata (`AgentActivity.lastWrite`), not a second scan. For ZCode, the newest turn/model/tool event's own stamp, not the file date: its idle heartbeats in the same log held every provider at the floor while ZCode was merely open.
- Whether reported `windows` moved (`observedAt` ignored, or every fetch looks like a change).
- Whether the rail was hovered (`noteLooked`); whether the panel is on screen.
- Low power, thermal, display asleep.

#### Providers this Mac cannot watch

A provider billed on its own servers moves no local signal, so it would always sit at the ceiling — and for prepaid credit draining toward zero (DeepSeek, Command Code), half an hour late costs something. `AdaptiveRefresh.interval(for:isWatched:)` caps those at `unwatchedCeiling` (300 s). The flag is `Provider.spendingIsWatchedLocally`: false when `reportsSpendableBalance`, and false for **V2EX**, which the money test cannot see (allowance in tokens, spent in a browser elsewhere, five-hour window started by a message there — [providers/v2ex.md](providers/v2ex.md)); a profiled provider also answers from its profile's own flag. The cap **only lowers** a wait the ladder chose, and loses to the two short-circuits above it — a constrained Mac and a hidden panel — which are about this machine, not the provider.

### Stalls

`scheduleNext` only runs when a pass **finishes**, so a pass that never returns takes the schedule with it. Guards:

- A pass in flight longer than `passCeiling` (180 s) is treated as gone (full and per-account paths).
- A full pass requested mid-pass is queued once (`queuedFullPass`), not dropped or run alongside.
- `noteLooked` refreshes when the newest reading is older than twice the cadence — but **never-read is not overdue** (no `observedAt`), and a cooldown stops a sweep across the rail firing one request per ring.
- Observe both `NSWorkspace.didWakeNotification` **and** `screensDidWake`; they differ.
- **Refresh when the network comes back** (`NetworkPath`, `NWPathMonitor`; #134). A route returning after none (`.unsatisfied` → anything else) posts `NetworkPath.returned` and asks every reading again. The wake refresh above usually runs before Wi-Fi has rejoined, and the timer's next pass can be half an hour off. Before the first report the network counts as there, so nothing is held back on a guess.

Releasing a stalled pass is not ending it: abandoned work still writes when it answers. Every pass is stamped (`generation` / `currentPass`) and must still be current before writing `usage` or clearing flags.

Sort-key lengths never feed the window clock or burn rate: [providers/README.md](providers/README.md#windowseconds-is-not-evidence-of-a-reported-length).

### One path from an account to its fetch

Both the full pass (`refresh(dueOnly:)`) and the per-account refresh (`refresh(_:)`) call `UsageStore.fetch(for:liveKey:)`, which resolves the credential and asks the store's `UsageServiceFactory` (`UsageServices.swift`) for a `UsageFetch` — a `@Sendable () async -> ProviderUsage` built on the main actor at the start of the pass, so settings and keys are read then. The factory is the **only** place that picks a service: an extension by its program (or `.extensionMissing`), an added account by the login Pulse holds (`fetchAdded`), a primary by its hand-written service or `ProviderProfile`. `LiveUsageServices` is production; tests inject a fake.

Shared: `settle` applies the balance ring, then `UsageCache.reconciled`, and hands raw and reconciled readings to `commit`. A full pass reads keys from `apiKeys` (enabled accounts, loaded at launch); a ring click (`liveKey: true`) falls back to the key store, since a pane is reachable while its provider is off.

The store checks the pass and account again when a request actually starts, before reconciling the reply and before publishing it. Turning an account off invalidates its outstanding work even if it is switched straight back on. Accepted history survives a temporary switch-off. Codex's separate reset-credit request has its own request number, advanced on switch-off and on a change of login.

Changing a site's selection, a login source or a gateway address has the same effect as replacing a saved credential. The affected slot loses its reading, diagnostics, quota samples, reset and reminder state, and evidence of spending elsewhere. The next request for that slot waits for its old disk entry to be cleared. A per-slot `loginRevision` lets history views react without opening the credential store in a view body. Automatic renewal of the same credential does not signal a replacement.

DeepSeek and OpenCode Go can use one credential for quota and another for console history. Replacing or removing a console session always advances `loginRevision` and retires pending requests. If the key is pinned or supplied the last confirmed live quota in Automatic mode, its observations survive the edit. If the replacement console later supplies quota during this run, Pulse clears the previous observations before applying that reply. A pinned console, a console-supplied reading or an unconfirmed automatic route requires a full reset. Older caches could label console replies as endpoints, so a cached endpoint alone cannot confirm the key.

Explicit account requests run first, followed by one batch of outstanding settings edits, then the timer. A queued full refresh covers all three. A delayed timer checks which primaries are due using `askedAt`, including ring clicks. It skips added accounts and extensions already covered while the timer waited. The next independent tick asks them again as usual.

Pinning a window uses the current reading. Visibility and interval changes update the activity monitor and timer without forcing a fetch. Changing the selection reads just newly enabled accounts and clears the in-memory console availability flags for disabled accounts. A changed site, source, address, balance setting, low-balance threshold or split refreshes only the affected enabled accounts. Saving a credential reloads just that slot. Proxy and language changes still refresh the whole rail.

Different on purpose:

- **Full pass:** primaries side by side in one task group, **then** added accounts one at a time, **then** extensions side by side. Writes wait until the pass is confirmed current; added accounts and extensions commit before primaries, all in `settings.shownAccounts` order (not completion order, which alert rules cannot tell apart). An extension whose program is gone is skipped and keeps its reading.
- **Ring click:** commits one account, holds its feedback for 650 ms, and reports `.extensionMissing` for a vanished extension.

The store also takes a `UsageCache` (scratch file in tests) and a `clock` (watchdog, pacing stamps, `noteLooked`). Pure rules live in `UsageStore+Pacing.swift` (`timerWait`, `providersToAsk`, `passCeiling`, `didAnythingMove`). `UsageStoreSchedulingTests` drives it all with fake services ([testing.md](testing.md)).

## Cache

`UsageCache` keeps the last good reading per account, so a refusal shows dated figures (`.stale`, the card's “as of” line) instead of an empty error.

- Repeated observations with identical contents and timestamps skip the disk write. A newer timestamp still updates the cache. A failed write is retried on the next observation.
- A window whose **reset has passed is dropped**, not aged; if every window has reset, report the error. A profile may opt into `expiresWholeBuckets` when a single expiry invalidates the whole window. Such a window is dropped when `nextExpiry.at` passes, `coversRemainder` is true and `lots` is absent. DimAgent enables this; the default is off because other providers' expiry summaries can group several lots or dates. Windows are still capped at 24 h (`UsageCache.maximumAge`).
- **These age rules apply to fresh fetches too**: `observedAt` is when the *provider* took its figures, so `reconciled` filters a fetched reading before banking or drawing it. Devin is why — its figures come from a row its app writes at launch ([providers/devin.md](providers/devin.md)).
- **A saved plan is banked even when stale.** Devin's comes from the app's own store, not a repeatable request, so `reconciled` keeps it, date-stamped; `--json` never fetches and reads only what is banked.
- A confirmed empty Qoder allowance (`.qoderNoCredits`) or StepFun's "no Step Plan" (`.stepFunNoPlan`) is a successful answer that deletes the banked reading from memory and disk, so old figures cannot stand in on the panel, next launch or `--json`. Failed requests still fall back ([providers/qoder.md](providers/qoder.md)).
- Missing credentials are **not** papered over: `.apiKeyMissing`, `.ollamaSessionMissing`, `.qoderSessionMissing`, `.stepFunSessionMissing`, `.signedOut`, `.notSignedIn` (Grok Bot's primary account with neither a Pulse web login nor a Cursor editor login), `.claudeDesktopNotSignedIn`, `.claudeDesktopKeyRefused`, the profiled `.sessionMissing`, `.localLoginMissing`, `.localAppMissing`, `.localQuotaUnsaved` (an IDE that stopped writing its quota would otherwise show its last one, stale, for good), and a gateway with no usable address (`.serverAddressMissing`, `.serverAddressRefused`). **`.localAppClosed` is not one of them**: a provider that asks its own running app (WorkBuddy) says it when the app is closed and no browser session was read, and a reader who only uses the app keeps the last reading, stale, until the app is open again.
- **No shared fallback across scopes.** `ProviderUsage.requiresScopeMatch` is computed from the provider (no hand-set flag to forget); every fallback, "newer wins" and save then agrees on a `UsageScope` of **route, organization and identity**, and a missing organization or identity is never a wildcard. Devin needs it (endpoint per organization, saved row per user id). sub2api and New API readings carry `GatewayAddress.scope(of:key:)` — deployment root as organization, the key's SHA-256 as identity — so another server or key never inherits old figures.
- `.live` is not "newest": `reconciled` prefers the later `observedAt`, even over a capture a route marked live.
- `UsageStore.start` paints the cache before the first request; cache never undoes a fetch that has landed.

### Connection diagnostics

`UsageStore.commit` also records a `ConnectionDiagnostic` per account, apart from the display reading: latest raw result, completed-check time, route checks, and the newest successful reading's own `observedAt` (re-reading a status-line capture never advances it to the Retry click). Restored cache and seeded placeholders are not completed checks; the UI says none has completed since launch.

`ProviderUsage.origin` records the producing route and is persisted in the cache (old entries: unknown); route attempts are not. `isCached` is set only by cache restoration, so a stale status-line capture shown directly is not called a cache replacement. Single-route providers are labelled at reconciliation and commit; the three multi-route services record their branches ([providers/README.md](providers/README.md#diagnostic-route-checks-and-repair)).

The copied report is a fixed allowlist — app version, provider, primary/added kind, route preference, typed outcomes, timestamps — and omits account ids and labels, plan names, amounts, paths, credentials, headers and bodies. Tests pass results through the real cache before checking diagnostics. UI: [ui/settings.md](ui/settings.md).

**Server replies** (`ResponseLog`, added 2026-10-15): every request a provider makes while its check runs goes through `URLSession.recordedData(for:)`, which keeps the method, the address without its query, the status, the content type and the body's first 4,000 characters, and for a redirect the site it pointed to (`Location:` and the target's scheme and host only — a path can carry a token the body's redaction never saw; added 2026-11-27, when a 302 alone could not say whether it went to a sign-in page); `UsageStore.fetch(for:liveKey:)` wraps each check in `ResponseLog.capture` (a task-local collector, last eight requests), and the entries ride on the raw reading into `ConnectionDiagnostic.responses` — never into the table the panel reads, never to disk, replaced by the next check. Asked for after OpenCode Go's "subscription required" (a 403 with `EntitlementError`) read as a refused key: the reason is Pulse's guess at what a reply meant, the reply settles it. **No request header is ever kept**, and what the request carried is masked by value wherever the reply repeats it: the Authorization value and the token after its scheme, API-key headers, each cookie's value, every query value (`ResponseLog.credentials(in:)`, used while the entry is built and never stored). Beyond that, a format guess: every string under a credential-sounding name (`token`, `secret`, `session`, `cookie`, `key`…), however deep — `"tokens": ["…"]` hides what it holds — and any run that looks like a key (40+ characters with a digit; 24+ mixing cases and digits; a known prefix such as `sk-`, `ghp_`, `AIza`, `eyJ`; or a piece of 16+ letters and digits mixed between separators, which catches `sk-` and 32 hex digits) becomes `••••`, while counts, model names and UUIDs stay. Both were tightened after a review (2026-10-16) found an all-lowercase hex key and short tokens in an array getting through. A reply can still name the account (email, plan, balance), so it is shown in Settings and copied only by its own button, never in the shared report. Status pages and sign-ins record nothing (no check is running). `ResponseLogTests`.

## Agent activity

A white arc inside the ring while that provider's agent is working (`AgentActivity`), polled every 2 s on its **own** clock: turns last seconds, usage moves in percent.

- **Scope.** Only providers of enabled accounts with a lifecycle source (`supportsLocalActivity`): Claude Code and Codex transcripts, Kiro Desktop/CLI/ACP sessions, Command Code's sessions (CLI and desktop app, `~/.commandcode/projects`, checkpoint files excluded), Antigravity's conversation databases (`agy`'s and Antigravity.app's, [providers/antigravity.md](providers/antigravity.md#activity-mark)), and ZCode telemetry when its configured endpoint identifies the enabled Zhipu or z.ai storefront. None selected: no timer, no scan. Independent of the Token Spend setting. Per provider even when only an added account is enabled (local records do not name the Pulse account). Without a source the mark is omitted, not shown idle; this is separate from `keepsLocalTranscripts`, since lifecycle records lack the token buckets an estimate needs.
- **Cancellation.** Changing the monitored providers cancels the scan and starts a new observation; walks and tail reads check cancellation between files, and a read that finishes late cannot restore activity or overwrite the new scan. Stopping clears `running`, `lastWrite` and `finishedAt` without treating deselection or a hidden panel as a finished turn.
- **Caching.** The reader actor keeps only parsed lifecycle facts keyed by provider, path, size and modification date; grace is still re-evaluated against the record timestamp **on every sample**. Empty, unreadable or cancelled reads are retried, not cached.
- **Discovery** walks the selected roots when the monitor starts; after that a sample reads only the paths FSEvents reported since the last one (`TranscriptEvents`, file-level events), through the same per-file rule the walk uses (`AgentActivity.activityFile`), so new and resumed sessions still show at once. The walk stays the source of truth: it runs again when FSEvents reports dropped or merged events, a moved root or a folder moved in whole, when the newest file is deleted or its date moves back, when a provider's roots change hands (ZCode's storefront), after a cancelled pass, and every five minutes (`Discovery.resyncAfter`), which repairs whatever the events missed. Only roots that exist are watched; one appearing starts a new stream and a walk. Reported paths are matched in the walk's spelling — the root's real path, since the enumerator returns `/private/var/…` for `/var/…` — and paths the walk does not reach are ignored by asking the enumerator's own resource values: hidden names and the hidden flag, package contents, and anything under a root that is itself a symbolic link (the enumerator lists nothing through one). If the stream cannot be created or started, every sample walks, as it did before, and creation is not retried until the roots change or the monitor stops. Only recent candidates are sorted, old history contributes its newest stamp. Entries that drop out of a provider's recent candidates are pruned — not those skipped after a busy session was found, and nothing after a cancelled pass. Why not walk every sample: [decisions/reported-figures.md](decisions/reported-figures.md#discovery-is-not-a-walk-per-sample).
- Activity reads at most 128 KiB per changed transcript (2 MiB for ZCode), even if the writer keeps appending. The Claude prompt-cache check reads at most 512 KiB from the end plus 64 KiB for a missing title or project, and reuses the newest result when no cache is live.
- ZCode gets its timestamp and verdict from one tail read; tails split with the shared `LogLines` byte scanner. `AgentActivityTests` covers expiry without writes and changed, new and deleted files, and, for discovery, one walk across quiet samples, reported paths read without a walk, the fallback walks, the newest file going back in time, a ZCode storefront switch, events the walk would skip, the `/private/var` spelling, the FSEvents flag classification, a stream that fails to start, and the reader's ordering of stops against reads.

"Working" is not "written to recently": the agents state it in the **tail** of their lifecycle records. ZCode Desktop, native TUI and `zcode-acp` share turn events (overlapping turn ids reconciled independently); Kiro's v1 Prompt/ToolResults/AssistantMessage records and v2 Desktop/ACP turn events distinguish model work, tool work, a user-interaction wait and a finished reply. Command Code appends each message as it completes: a `user` message (prompt or tool results) is the model's move, an `assistant` message with `tool_use` is a tool's, one without ends the turn; the grace is timed from the message's `meta.createdAt`, and from the file for tool results, whose `timestamp` is when the tool was called. Rules (measurements: [decisions/reported-figures.md](decisions/reported-figures.md#activity-is-not-mtime)):

- Skip bookkeeping records; an interrupt record ends the turn.
- Grace depends on what the turn waits for (model vs tool), timed from the **record timestamp**, not mtime.
- An unrecognised tail falls back to "written in the last 30 s".
- All live transcripts, not only the newest.
- The monitor stops when the panel is hidden or the display sleeps, and the FSEvents stream stops with it. A stop and the next start's first read are separate tasks, so the reader orders them by the monitor's generation: a read the monitor already stopped opens nothing, and a stop older than the read that began the next observation leaves it alone; the refresh loop reads `lastWrite` rather than scanning.

The arc rides the **empty ring** between icon and usage stroke, turned by a Core Animation layer (`SpinningArc`), not `TimelineView` or a SwiftUI `repeatForever`, and not drawn while the rail is collapsed. See [ui/rings-and-surface.md](ui/rings-and-surface.md). **`AppSettings.animatesRingActivity`** (on by default) gates it together with the refresh mark over the usage arc (`UsageRingView.isRefreshing`, in the provider's colour) — the same cue drawn two ways. Off, `isBusy` / `isRefreshing` are still tracked, but neither mark is drawn and the usage arc is not dimmed during a fetch.

## Countdown, rounding, colour

- `showsRemaining` (off by default) counts the same reading down. The **arc** follows the figure; **colour** still means closeness to the limit. No reading draws an empty track; spent fills the ring either way. Do not invert `usedFraction ?? 0`.
- The card's word ("left" / "used") and accessibility follow the figure.
- `UsageWindow.percentText`: nothing used → 0%; anything used → at least 1%. Both ends round, so used + left need not sum to 100.
- Colour is usage (`UsageTint`), not brand. Per-account `RingTint` is opt-in; spent colour wins; convert through sRGB; no opacity.

### Spent is the provider's word

One rule for the ring, the second ring, the card, the menu, the status item, the forecast, the notifications and the weekly reminder: `UsageWindow.isSpent`. Pinned by `ExhaustionVerdictTests`.

- **`isExhausted`** is the provider's marker (Claude Code's severity, Codex's `limit_reached`, an enforced TrustedRouter key at zero). True is always spent.
- **100% is spent only where `fullMeansSpent`**, which is false in two cases. A reader that sets **`reportsExhaustion`** gives the provider's verdict both ways, so its false means "still usable": TrustedRouter (every limit; an alert-only budget stops nothing), Helmcode's credits (once `remainingCredits` or a pack is stated; a pack left carries on past the plan) WorkBuddy (both windows; the reward credits used up is not the account out of credits), Copilot (each lane whose reply states `overage_permitted`; a lane that may run over is full, not spent) and ZoomMate (when `is_quota_available` or `allow_overage` is stated). And money, `balance` and `topUp`, whose denominator is Pulse's observation, the reader's figure or a pack that moves when one is bought.
- **Everyone else is unchanged**: most readers only ever set `isExhausted` true, so false means "said nothing", and 100% still reads as spent. A reader joins by setting `reportsExhaustion` only when the provider's reply says which way it is.
- **The figure is never changed.** A usable limit at 100% shows 100%, drawn in the warning red, not the spent colour, and notifies as the chosen step, not as spent. `UsageTint.color(for:isSpent:warningAt:)` and `UsageRingView` take the verdict and do not work it out again from the fraction. `BurnRate` says nothing about a full window that is not spent: there is nothing left to run out of.
- `--json`'s `exhausted` is `isExhausted` as before ([json-output.md](json-output.md)).

## Forecast (`BurnRate`)

Off by default; per account, **Forecast** under Card contents (`CardPart.forecast`; the old global `showsForecast` is its default until the account's list is changed). One line under a limit — lasts the window, or a coarse ETA — worded as a **projection**.

- Rate = spent share / elapsed share at the observation time of **one live reading** ([decisions/reported-figures.md](decisions/reported-figures.md#ledger-and-burn-rate)). The clock counts down to the projected time; it cannot change the pace. A cached, stale or undated reading, a reset or a projected exhaustion already past gives no forecast.
- Needs a reported percentage, a reset and `reportsLength`, so sort-key lengths fall out.
- A time only when it lands before reset **and** within two hours; otherwise the verdict without a time.
- A floor on elapsed share; a barely-open window is not divided into.
- The line is inside `DetailCardLayout`'s budget.

## Spending history and the estimate

`UsageLedger.Origin` names the source: **local transcripts** (Claude Code, Codex) carry input/output/cache counts and can be priced; **provider statistics** (Z.ai, Zhipu) cover every machine but give one token total per model, so the card shows tokens, no money, and says so ([providers/zai.md](providers/zai.md)); `importedRecords` and `providerLogs` serve the Token Spend pane and the OpenCode Go / DeepSeek consoles ([token-spend.md](token-spend.md)). Gates: `keepsLocalTranscripts` (Claude Code, Codex) for the estimate, `Provider.providesHistory` for history (`cardHistory != nil`, so the settings pane and the detailed card agree); everyone else **omits** rather than shows zeroes ([providers/README.md](providers/README.md#transcripts-ledger-forecast)).

The two CLIs report neither money nor per-day history; `UsageLedger` rebuilds both from transcripts at published API prices (`ModelPrices`, `models.dev`, cached a day). A model with no published price is left out, never given a plausible rate.

### Ledger

Re-verify after changing the counting (historical: an independent check agreed to the cent on one machine).

- Claude Code `input_tokens` **excludes** cache tokens; Codex's **includes** them. Normalise before pricing, or cache reads bill at the input rate.
- Codex reports a **running session total**: difference it. Summing per-turn `last_token_usage` double-counts (historical: 6% high on one long session).
- Quarter-hour buckets. Per-file cache key: size + mtime. `ledger-10-<provider>.bin` (`UsageLedgerReader.cacheVersion`) retains older entries with no `checkedCounts` flag until the next scan. Existing files are parsed once under the stricter count rules. A transcript deleted since the last scan leaves the cache only after its counted share is kept in `archive-ledger-<provider>.json`, unnumbered and never superseded ([token-spend.md](token-spend.md#history-the-tools-have-deleted)).
- Cost is computed after the cache, from tokens per model.

**This Mac's records on the detailed card carry no footnote saying the money is an API-price estimate** (removed 2026-10-23 at the user's request, to keep the card plain): the Token spend pane says so, with the `*` for unpriced models. Account-wide and charged figures keep their line saying whose they are.

### The estimate (`BudgetEstimate`)

Shown in its own Settings group with provenance, and as a dimmed "Estimated value …" line (said in words; no "≈" since 2026-10-15) under a limit on the detailed card ([ui/panel-geometry.md](ui/panel-geometry.md#detailed-card)); both format through `BudgetEstimator.approximate`.

- **Withheld** under **5%** used (`BudgetEstimator.minimumUsed`: whole-number percentages move the figure by up to 1/p in a sawtooth — at the old 2% a five-hour window read ≈$129 that could be ≈$200), under $0.20 spent (`minimumSpend`), when logs start after the window opened, for a window scoped to some models unless their models are known, for a reading taken outside the window, and for an unstated length (`reportsLength` false, e.g. Kimi's weekly allowance).
- **Spend runs from the window's opening to when the percentage was read** (`observedAt`), never to now, with edge quarter-hours counted for their share inside (`UsageLedger.cost(from:to:)`). Both earlier errors — counting to now, and `spend(since:)` dropping the opening quarter-hour with its cache writes — were found against a real Max 5x week.
- **A scoped window is priced from its own models' money** (2026-12-02). Each quarter-hour keeps its money per raw model (`UsageLedger.Slot.modelCosts`, agent cache version 15), and `UsageLedger.cost(from:to:models:)` adds up only the models the window draws on. Which models those are is known for Antigravity alone (`BudgetEstimator.modelFilter`, by bucket id): `gemini-…` is the Gemini group, `3p-…` Claude and GPT, `gemini-argon-…` Gemini 4 Argon, whose models leave the Gemini group only where the plan reports that allowance. The filters are worked out from the whole reading before a group's own ring cuts it down. A quarter-hour with priced work and no per-model detail withholds the figure. Any other scoped window (Claude Code's per-model weeks) is still withheld: dividing all the money by one model's percentage once priced a 2%-used Fable week at ten thousand dollars. `ScopedBudgetEstimateTests`.
- Nothing before the opening counts, and a window past its reset is dropped (`ProviderUsage.current(at:)`), so cycles never mix. `BudgetEstimateTests`.
- The pane rereads the ledger when the reading's `observedAt` moves (transcript providers only, via `AccountHistoryModel.key`), so an old ledger is never divided by a newer percentage.

**Work off this Mac** (another computer, the website) cannot be counted and makes the figure low. `ElsewhereWatch` (store-owned, app only; previews and tests pass none) compares consecutive live readings of one window in one cycle: a rise of **two points or more** (one can be a rounding tick) while **under $0.05 and under 1,000 tokens** were spent here (an unpriced model spends $0) from fifteen minutes before the first reading to the second marks the cycle in `used-elsewhere.json` until the reset. A marked window keeps its Settings row ("Not estimated", with the reason) and loses its card line. Both machines working at once is undetectable; the caption says so. `ElsewhereWatchTests`.

### Account usage card

`AccountUsageCard` is settings-only, off the panel loop. Its daily bars are drawn from the first day of records, as the panel's detailed card draws them; until 2026-11-05 a single day drew no chart, which read as a missing history. It reloads on `.task(id: history.key)`; `AccountHistoryModel.key` covers the pane, whether the account is on, the login and source revisions, the reading's `observedAt` for transcript providers, the Token spend switch for agent records, and DeepSeek's currency. Saving a changed key restarts the task; saving the same one can explicitly retry the read.

- A grid of money and tokens with the chart, the money note beneath.
- A **separate Models card** (about models, not days) with **one table**, not a section per measure (which named every model three times). A row per model with tokens this month, most first (`modelShares`, grouped by display name); columns **share** and **cache hit** over 31 days (`cacheHitRatesByModel`; a withheld model — a day without per-model splits, or unclassified tokens — shows a faint dash); for Claude Code and Codex **tokens/s**, and for Codex **first token**, over a **rolling 24 hours** (`outputSpeedsByModel(since:)`, `speedSpan`; timings per quarter-hour `Slot`). Empty columns are left out. An **All models** row carries the account's own cache rate (`UsageLedger.cacheHitRate`), weighted by what each model read. The columns are explained once, under the card (`tableNote`).
- **Speed:** output tokens over seconds from the line that sent the request (user message or tool result; for Claude Code never before the previous reply's last line) to the reply's last line, summed per model. Replies under 100 output tokens or over 10 minutes are not timed; a model needs five timed replies; a month-old speed never stands in for a recent one.
- **First token:** Codex's own `time_to_first_token_ms` (first request of each turn, averaged). Claude Code writes no such figure and its first line is written once a whole block is done, so its wait is worked out where that block says how long it streamed: a reply opening with thinking (`thinkingDurationMs`) or a tool call (`toolInputStreamMs`) began streaming that long before its first line, and the wait runs from the request to then (`ReplyClock`; 2026-11-27, `ledger-10`; one session: 271 of 300 replies dated, median 1.3 s). A reply opening with text has none; results outside 0–2 minutes are dropped. The card's note says which it is.
- Historical, one machine: Opus 5.5 ≈ 90 tokens/s; GPT-5.6 Sol ≈ 37 tokens/s with a 6.6 s first token.
- Tests: `CacheHitRateTests`, `ReplyTimingTests`; cache-rate withholding: [ui/panel-geometry.md](ui/panel-geometry.md#detailed-card). Codex may also show the account's lifetime total from its API, larger than this Mac's logs.

### Currency

Estimates are priced in US dollars, because the price lists are. **Settings → General → Currency** (`AppSettings.displayCurrency`, dollars by default) shows them in another: one per language Pulse speaks — US dollar, yuan, Hong Kong and New Taiwan dollars, yen, won, rouble (`DisplayCurrency`).

- **Only estimates are converted** (`Money.estimate`): Token spend, the estimated value, the cards' and the menu's usage history for transcript providers, the recap. **What a service reports is never converted** (`Money.reported`): a balance, credits, a charge — DeepSeek's yuan, OpenCode's console dollars (`UsageLedger.Origin.providerLogs`, `isCharged`) — or it would disagree with the service's own page.
- **The rate** is ExchangeRate-API's open access endpoint (`open.er-api.com/v6/latest/USD`, no key, updated daily; `ExchangeRates`). Asked only while a currency other than the dollar is chosen (`ExchangeRateKeeper`, a look every 20 minutes), only once the reply's own `time_next_update_unix` has passed and an hour after the last request — the terms promise no rate limit at that pace and answer 429 for twenty minutes past it. The reply is kept in `exchange-rates.json` and put into effect at launch before any request. The terms also ask for a "Rates By Exchange Rate API" link where the rates are used: the Currency group carries it.
- **A rate the reader types wins** (`manualExchangeRates`, per currency); clearing it goes back to the day's rate. The field is read whole (`CurrencySettingsGroup.rateEntry`): digits with one decimal point or comma, or comma-grouped thousands before a point; a sign, a letter, a second separator, zero or more than 100,000 is refused and the kept rate stays — stripping characters once read "-7.12" as 7.12 (review, 2026-10-16). **No rate at all — before the first fetch, offline with none kept — leaves the estimate in dollars**, written as dollars, never converted at a guess.
- **Symbols, not "US$"** (`Money.style`): the narrow symbol everywhere ("$", "¥", "₩", "₽"), except "HK$" and "NT$", which narrow would also write "$". Every amount in Pulse goes through `Money`, the providers' balances included, so a card never shows "US$" beside "$". Yen and won have no cents; a positive amount below the smallest unit shown is "< $0.01" (or "< ¥1"), never a zero.
- `Money` is a global (`Money.Conversion` behind a lock), set by the instance the app is drawn from (`drivesPanelMetrics`, as `PanelMetrics` is) — tests convert with their own `Conversion`. Money is formatted by plain functions SwiftUI cannot observe, so the panel and the recap window include `AppSettings.moneyIdentity` in their `.id`. Choosing a currency fetches nothing from any provider. The `--recap` report stays in dollars: it is for programs. `MoneyTests`, `ExchangeRatesTests`.

### History chart hover

Hovering anywhere in the plot height or the gaps selects the nearest bar and shows its date (with year) and a compact localized token count (`TokenCount.short`, e.g. `5.24亿 tokens` / `600万 tokens`). `ChartHoverOverlay` uses the real bar centres; guide and label stay inside the plot, do not resize the card, and take no pointer input (nor does the decorative border). Leaving the plot or changing its data clears the selection; VoiceOver keeps each bar's date and exact count. This uses continuous hover in the activating **Settings** window, not the non-key panel's input path.

## Resets, witnessed twice

`UsageWindow.hasTurnedOver(since:resetsAt:)` is the one test for "this limit turned over": a reset time that moved forward by more than a minute, or a fraction that dropped forty points. Never for `balance` or `topUp`; credit kinds count only a moved reset. Three consumers: the reset notification ([notifications.md](notifications.md)), `ResetWatch`, which drives the rail's celebration mark ([ui/rings-and-surface.md](ui/rings-and-surface.md)), and `QuotaHistory`, which splits the quota usage curve at cycle boundaries.

They keep **separate memories on purpose**: the alerts' bookkeeping sits behind "notifications are on", and the mark must work with every alert off; sharing the rule but not the record stops them drifting apart. `ResetWatch` takes **live readings only**, like the alert loop — a cached reading can be lower than what was banked, and a falling figure is how a reset is recognised.

## Quota usage curve

`QuotaHistory` (`quota-history.json`, #138) records time-series samples of each account's reported window percentages as fetched readings land in `UsageStore.commit`.

- **Observed readings only.** Seeded placeholders, restored launch cache and fallback cache replacements (`isCached`) are ignored; only live fetches (and timestamped `.appCache` snapshots) are recorded, and gaps between polls are never filled with interpolated figures. Three consecutive identical readings within 60 s fold their middle timestamp so rapid manual refreshes yield a flat two-point line right away without piling up duplicates. Dense series are compacted after 4,096 points, keeping the first, last, highest and lowest observed point of each 15-minute interval within each cycle. Samples are kept for eight days (`QuotaHistory.retention`, covering the 7-day chart).
- **Cycles and scope.** A new `cycle` begins when `UsageWindow.hasTurnedOver` fires, when the previous `resetsAt` has passed by more than a minute, or when `cycleID` changes; changing a balance percentage’s basis, numeric denominator or currency resets that window's series. Accounts with `requiresScopeMatch` discard old samples when `UsageScope` changes, and `resetReading`, site switches and `forgetRemoved` drop the account's stored samples. Replacing a credential also invalidates outstanding fetches for that slot; replies from the old login cannot repopulate its history.
- **Persistence.** Observations appear immediately. Results arriving within one second of the first pending change share one disk snapshot. A serial background queue encodes and atomically writes it. Orderly termination enqueues any pending batch, then allows the history, alert and balance writers one second in total to finish. A stalled writer may still lose its last change.
- **Two surfaces, one choice.** Settings (`AccountQuotaCurveGroup`) offers a window menu when an account reports more than one limit (`AppSettings.quotaCurveWindows`, defaulting to the ring's tracked headline limit), a **Current window / 24 hours / 7 days** segmented control (`AppSettings.quotaCurveSpans`), a fixed 0–100% scale following **Show what's left** (`showsRemaining`), and `ChartHoverOverlay` readouts formatted for the selected sample on hover; multi-cycle views break the line across resets rather than connecting old and new cycles. On the floating card, `CardPart.usageCurve` (off by default) draws a compact static curve following the same chosen limit and span (falling back to the ring's own headline limit when a split ring does not carry that window).
