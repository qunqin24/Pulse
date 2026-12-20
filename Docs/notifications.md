# Notifications

Owns: when Pulse posts a system notification, what it says, and what it refuses to say. Settings copy and layout: [ui/settings.md](ui/settings.md). Where readings come from: [refresh-and-data.md](refresh-and-data.md).

Source: [`Sources/Pulse/Usage/UsageAlerts.swift`](../Sources/Pulse/Usage/UsageAlerts.swift). Settings: `AppSettings.alertThreshold` / `alertsOnReset` / `alertsOnFailure` / `lowBalanceAlerts` / `alertsBeforeWeeklyReset` / `alertsBeforeCreditExpiry` / `alertsOnOutage` / `alertsOnRecap` and the per-provider window starter switch. Every fetch goes through `UsageStore.commit(_:raw:for:)`, which passes both the raw result and the reconciled display reading. An explicit notification-setting change also calls `reconsiderAlerts()` after authorization succeeds. Limit alerts use `ProviderUsage.current(at:)` to omit windows whose reset or whole-bucket expiry has passed; reconsidering such a reading also requests a refresh.

## What can be said

Ten things, and nothing else — each something you would want to know *while looking at something else*.

| Alert | Fires when | Gated by |
|---|---|---|
| `approaching(percent:)` | A window's used share reaches the chosen step | `alertThreshold` |
| `spent` | The provider reports the window exhausted, or the share rounds *down* to 100 where 100% may mean spent (`UsageWindow.fullMeansSpent`) | `alertThreshold` |
| `reset` | A window that was warned about has unambiguously turned over | `alertsOnReset` + `alertThreshold` |
| `unreadable(_:)` | Three eligible failures; cached figures remain protected for their first 30 minutes, while a failure with no usable figures counts immediately | `alertsOnFailure` |
| `lowBalance(remaining:)` | A prepaid balance falls under the figure set for that account | `lowBalanceAlerts[account]` |
| Before a weekly reset (`ResetReminderRule`) | 1 day and 1 hour before Codex's weekly limit resets, while some of it is left | `alertsBeforeWeeklyReset` |
| Before a credit expires (`ResetReminderRule`) | 1 day and 1 hour before each available limit reset credit of Codex expires | `alertsBeforeCreditExpiry` |
| Service outage (`OutageMemory`) | A provider's own status page (44 have one) reports a component its account runs on down, worse, or back | `alertsOnOutage`, and the provider switched on |
| Recap ready (`RecapNoticeRule`) | In the first three days of a month, last month had records in the scan Pulse already holds, and that month has not been announced | `alertsOnRecap`, and Token spend reading on |
| Window starter failure | A single attempt to send “hi” returns `toolMissing`, `failed`, or `timedOut` | The provider’s **Start a new window** switch |

**All off by default. All use the default sound; muting is macOS's own per-app "Play sound for notifications".** A notification with no `sound` is silent and the system switch cannot add one back (it only removes a sound the app asked for), so a silent notification leaves no working off switch and a banner on another display goes unseen. One rule for all, since macOS has one switch per app. `requestAuthorization` asks for `[.alert, .sound]`: without `.sound` in the grant, `soundSetting` is disabled and every `content.sound` is dropped.

### A `balance` window is not a limit, and neither is a `topUp` one

Guarded on the kind, pinned by `AlertMemoryTests`:

- **`Kind.balance` (prepaid credit) never resets.** `resetsAt` is nil, so `movedOn` is never true, and the forty-point fall is not evidence (on DeepSeek that fraction is a setting).
- **Only `isExhausted` may call a `balance` spent**, not the step rule clamping against a denominator Pulse observed or the reader typed.
- **`Kind.topUp` follows both rules.** V2EX's 加油包 is bought on top of the window's allowance, with no expiry or clock ([providers/v2ex.md](providers/v2ex.md)); a second pack drops the fraction over forty points with nothing turned over. Only V2EX's `remaining_tokens` may say the pack is gone.
- **`Kind.credits`, `Kind.sharedCredits`, Qoder's parts (`planCredits`, `dedicatedCredits`) and WorkBuddy's `rewardCredits` reset only when `nextResetAt` moves forward**, never on the forty-point fall: a bought pack raises the limit ([providers/qoder.md](providers/qoder.md)). A team pool states no reset and is never announced as reset. StepFun's Token Plan is the same kind ([providers/stepfun.md](providers/stepfun.md)): a monthly plan states no refill date, so its renewal is not announced.

A provider may report a grant identity as `UsageWindow.cycleID` independently of its stable row `id`. Alert memory persists that identity; a change between two known identities clears the announced threshold without announcing a reset. DimAgent uses its reported bucket ID so a new subscription grant can warn once again while a pinned plan-credit row stays pinned. Missing identity (including old saved state) is not evidence of a new grant; the first known identity is adopted without clearing the prior threshold. Cache windows and alert memory decode older records without this optional field.

### Low balance is about money, not a share of anything

Prepaid providers (DeepSeek first) report **no allowance**, so `alertThreshold` has nothing to act on; the warning is about the money.

- **It asks for permission like the others.** Entering a figure calls `requestAuthorizationIfNeeded`, then reconsiders current readings, so a balance already under the line is announced once. (Without it, `observe` bailed on `.notDetermined` forever on a fresh install.)
- **Per account**, because providers price in different currencies. `Provider.reportsSpendableBalance` lists the providers that hand over `ProviderUsage.creditRemaining` (a number *and* a currency), unlike the display string `creditBalance`, which for Codex can be "Unlimited".
- **Live readings only**, as for limits: the account may have been topped up since the cache banked its figure.
- **Once.** The memory records the figure warned about, so **moving the line warns again**; climbing back over re-arms it.
- **Nothing is said when it comes back.** Only the reader refills it.

### Before a deadline

Two reminders about something that is lost if it is not used: what is left of a weekly limit when it resets, and a limit reset credit when it expires. Requested 2026-11-30, after CodexBar 0.83.0 added both. Two switches in the Notifications pane, **Before a weekly limit resets** and **Before a limit reset credit expires**, both off by default. Rules: `ResetReminderRule` and `ResetReminderMemory` (pure, `Usage/ResetReminders.swift`); clock and copy: `UsageAlerts.considerReminders`. Pinned by `ResetReminderTests`.

- **Two stages, 1 day and 1 hour before** (`ResetReminderRule.stages`). The stage said is the shortest one already reached: first seen 30 minutes before a reset, only the 1-hour reminder is said, and the 1-day one is counted as said so it cannot follow. The copy gives the time actually left and the clock time ("35% left. Resets in 1 hour, at 14:05."), so a reminder said late or read later is still true.
- **Each stage once per deadline, per account**, remembered across restarts. A deadline is one account's weekly limit (by window id) or one credit (by Codex's `id`). A reported time within an hour of the recorded one is the same deadline: reset times come back seconds apart. One that moves further — a new week, or a reset credit spent early — is a new deadline, and its stages are said again. What was said about a deadline that has passed is forgotten.
- **Weekly: only what Pulse saw.** Live, dated readings no older than the cache's 24-hour maximum (`ProviderUsage.current(at:)`), the account-wide `.weekly` window (`scope == nil`; a per-model weekly limit is not reminded about), with a reset time Codex stated and still ahead. Nothing when the window is spent (`UsageWindow.isSpent`: Codex's `isExhausted`, or 100%). The figure is what is left, whichever way the panel counts. **Only a sign-out or a no-plan answer drops the held reading** (`ResetReminderRule.heldWeekly`: `signInRequired`, `signedOut`, `notSignedIn`, `noLimitsReported`, `noPlan`); a failure and a request Pulse did not make keep it, within the age limit. Not `AlertMemory.standing(of:)`, which sorts reasons for the failure notification: with "System proxy only" on, quitting the proxy app skips a request (`systemProxyOff`, neutral there), and that once cleared a weekly reading that was still valid and cancelled its reminder.
- **Weekly: Codex only for now.** Another provider opts in through `ResetReminderRule.weeklyProviders`, if its weekly window is `.weekly`, account-wide and states its reset. Every Codex account, the added ones included.
- **Credits: only available, dated ones**, as `account/rateLimits/read` lists them (`CodexAccountUsageService.expiringCredits`); used, redeeming and undated credits say nothing. An answer older than 24 hours says nothing. Credits due at the same check share one notification per account: "One expires in 1 day, at Dec 1, 14:05." Identifiers are `reset-reminder|<account>|<window>` and `credit-expiry|<account>`, so the 1-hour reminder replaces the 1-day one. First Codex account only, as for the card ([providers/codex.md](providers/codex.md#limit-reset-credits)).
- **The credits are read for this reminder even with the card's row off** (`AppSettings.readsCodexResetCredits`): while the switch is on, every Codex refresh asks the app server, as the row does. The answer reaches the card and the menu only while the row is on.
- **Switched on, it waits for a fresh answer** (`HeldResetCredits`). An answer that came before the switch went on is not judged: switched off, nothing asks for the credits for the reminder, so the answer held can be up to 24 hours old, and a credit in it may have been used since (the card already shows none). Judged at once, that announced a credit that no longer exists. The switch asks at once (`UsageStore.refreshCodexResetCredits`), and that answer is judged when it arrives. Waiting was chosen over keeping the list current while the switch is off: with the card's row off too, nothing is read then at all.
- **Its own clock, close to the mark.** Refreshes come every 2 to 30 minutes, so a reminder that waited for one could be up to half an hour late for the 1-hour mark. After every reading, credit answer and switch change, `considerReminders` judges what is in hand and starts one task that sleeps until the next stage's mark (plus a second), then judges again. The sleep is on the continuous clock, so a mark passed during sleep is checked right after waking — and by then the reset may have passed, which says nothing. A scheduled `UNNotificationRequest` was not used: macOS delivers one missed during sleep after waking, past the reset it was written for and with figures read before the Mac slept. Pulse must be running; it starts at login.
- **Its own file**, `reset-reminders.json`, not a field on `AlertMemory`, for the reason `status-alerts.json` is one. Its decoder reads each field on its own, so a field added later cannot discard what was said.
- **Not a usage alert.** `wantsUsageAlerts` excludes both (no `alerts.json` entry); `wantsAlerts` includes them. Weekly readings are held in memory whatever is switched on, so switching that reminder on judges the reading in hand without refetching; the credits wait for a fresh answer (above). Nothing is judged while authorization is unknown or being asked for; launch judges once the grant has been read.

### A service outage is the provider's word about its service

Requested 2026-10-04, after the status rows on the Codex, Claude Code and DeepSeek panes; Cursor's joined on 2026-10-15, and the same day every provider with a page Pulse can read (44, [providers/README.md](providers/README.md#service-status)). One switch, **When a service is down**, off by default; its subtitle names no provider. Pinned by `OutageMemoryTests`.

- **Only for a provider switched on.** `UsageAlerts.checkServices` reads the pages of providers among `shownAccounts` only.
- **Only about what the tool runs on** (`StatusPage.notifiesAbout`: the rows the pane shows, narrowed by the page's `notifies`). Claude: of the six status.claude.com components the pane shows, only **Claude Code** and **Claude API**, by id. Codex: its Codex group, all four. DeepSeek: rows whose name contains "API" ([providers/deepseek.md](providers/deepseek.md#service-status)). Cursor: the IDE, the CLI and Cloud Agents, by id ([providers/cursor.md](providers/cursor.md#service-status)). Every other provider's: the table in [providers/README.md](providers/README.md#service-status).
- **Down means the page says so**: degraded performance, partial or full outage. Maintenance and unreadable values are not outages; an unreadable page changes nothing.
- **Once per outage.** Said when a component first goes down, again only when worse (degraded → full), and once when operational again — only if it was announced. Better-but-still-down is recorded silently. An outage already under way when the switch goes on is said at once: the switch calls `checkServices` itself (not `reconsiderAlerts`, which would refetch every provider), and so does launch, right after the grant is read.
- **Only what is still watched is remembered.** Memory is per page. A component no longer listed (a Statuspage row shown only while degraded) and a page no longer watched (switch or provider off) are forgotten silently; kept, they silenced the next outage and later said "back to normal" about one that ended unwatched.
- **One odd entry is skipped, not fatal.** Component lists decode entry by entry; a null name on an unrelated component once failed the whole page.
- **One notification per provider**, every component in one sentence ("OpenAI reports CLI (Partial outage) and Codex API (Degraded performance)."), identifier `service-status-<provider>`, so a newer one replaces the last.
- **Every five minutes, on its own clock** (`ServiceStatus.checkInterval`, a loop `UsageAlerts.start` begins), not the refresh pass, which stretches to 30 minutes when idle. Not more often: status pages are written by people minutes into an incident. A tick returns at once unless the switch is on and a provider with a page is in use. The sleep is on the continuous clock, so a tick due during sleep runs right after waking. Each check reads only the current state, one request per feed — a company's page shared by two providers (Cursor and Grok Bot) is read once; one check at a time, its feeds concurrently.
- **Its own file**, `status-alerts.json`, not a field on `AlertMemory`: that type decodes as a whole, and a key old files lack would discard every limit already warned about. This switch alone writes no `alerts.json`.

### Window starter failures

Confirming **Start a new window** in the Claude Code or Codex account pane calls `requestAuthorizationIfNeeded`. A send failure uses this switch independently of `alertsOnFailure`, which counts failed usage reads. Both a clock-triggered start and an idle start can produce this notification. [Window starter](window-starter.md)

Pulse records the attempt before requesting delivery. The title is the first account’s label. The notification explains what went wrong and when Pulse may try again. Each failed attempt requests one notification with the default sound and identifier `window-starter-<provider>`, so a later failure replaces the earlier one. A refresh or relaunch never replays a recorded failure. If permission is denied, the result remains in **Last started**. Authorization and delivery both use the `UsageAlerts.isSupported` guard.

### The monthly recap

"Your September recap is ready", about the month that just ended. Off by default; **When a recap is ready** in the Notifications pane, greyed out in an unbundled build and, to turn it on, while Token spend reading is off (a switch already on stays operable). Opens [the recap window](recap.md#the-window). Rule: `RecapNoticeRule` (pure, `Usage/RecapPeriods.swift`); clock: `RecapNotice` (`Usage/RecapNotice.swift`). Pinned by `RecapWindowTests`.

- **Only what Pulse witnessed.** It reads **only the scan `SpendWarmer` already keeps** (`AgentLedgers.keptSnapshot`), never a read of its own, and only while Token spend reading is on. Last month's tokens come from `SpendSummary.of`, off the main actor. No kept scan yet is "not known": nothing is said or remembered, and the next check asks again (`RecapNotice.launchDelay` 90 seconds after launch, then every 30 minutes, `checkInterval`).
- **Only when the month had records.** Zero tokens is never announced.
- **At most once per month.** `AppSettings.recapAnnouncedMonth` ("2026-09") is written **before** the notification is handed to the system, shown or not, so a relaunch, a second check, toggling the setting or a refused grant says nothing more.
- **The first three days only.** The 1st, or the 2nd and 3rd for a Mac shut or asleep on the 1st. Switching on inside those days announces at once (the limits' "already past the line" rule); outside them it waits for next month.
- **Default sound**, as [above](#what-can-be-said).
- **Clicking opens the recap window on that month**, not Settings: `NotificationTapHandler` reads the month from the identifier `recap-ready-<yyyy>-<mm>`.
- **Months only.** Day and week recaps ([recap.md](recap.md#the-window)) say nothing: a daily notice would come every morning about something the reader can open at any time, and a weekly one is the same at a lower rate.
- **Not a usage alert.** `wantsUsageAlerts` excludes it (no `alerts.json` entry); `wantsAlerts`, which decides whether permission is worth asking for, includes it. `AppSettings.onRecapAlertChange` asks for permission, not the view.

## Rules that are not obvious

**A first sighting starts at nothing announced**, so a limit already past the line is said once, immediately — including when the setting is switched on or the threshold lowered (`UsageStore.reconsiderAlerts()`). Otherwise someone who switches it on at 93% gets silence and then a wall; the cost is at most one notification per limit.

**Copy is a status, not an event** — "92% used", never "just passed 90%" — so it stays true whenever read.

**100% is the provider's word.** `spent` comes from `UsageWindow.isExhausted`, or a share reaching 100 rounding *down* (99.6% stays 99) on a window where `fullMeansSpent` allows it. Where the reader gives the provider's verdict both ways (`reportsExhaustion`: TrustedRouter's alert-only budget, Helmcode with a bought pack left, WorkBuddy's reward credits), and for money (`balance`, `topUp`), a full share stops at 99 and is said as the chosen step, not as spent. The ring reads the same rule ([refresh-and-data.md](refresh-and-data.md#spent-is-the-providers-word)). See [decisions/reported-figures.md](decisions/reported-figures.md).

**Limits are judged on `.live` readings only.** A `.stale` reading can carry a cached figure *lower* than the recorded one, and a falling figure is how a reset is detected; the cache once announced a reset on every network hiccup.

**A live snapshot is not live forever.** Limit rules need a dated reading no older than the cache's 24-hour maximum and skip windows whose reset time has passed. Reconsidering applies the same guards and requests a refresh when a displayed reading is stale, undated, too old or has an expired window; valid windows can still warn at once.

**A reset needs unambiguous evidence**: the reset time moved forward by more than a minute, or the share dropped 40 points or more (`UsageWindow.hasTurnedOver(since:resetsAt:)`, [refresh-and-data.md](refresh-and-data.md)). A 5-point drop says nothing; a rolling window (Kimi's week) slides a few points at a time.

**The announced step is cleared by that same evidence, not by any drop.** Clearing on a 5-point dip re-announced 95% → 89% → 93% (`oscillationDoesNotReAnnounce`). A reset is only announced for a window warned about on the way up, which is why the reset row is greyed out while the threshold is Off.

**A push route going quiet is never a failure.** Claude Code's status line writes only while a session runs, so its capture goes stale ten minutes after the last response; that means nobody used Claude Code. `UsageSource.reportsOnlyWhenUsed(for:)` is the flag; `AlertMemory` takes it as `staleMeansFailure`.

**A reading from an app's own saved state is spared too.** Devin's figures are written when its app launches, so stale means not relaunched. `UsageAlerts.staleMeansFailure(route:raw:for:)` spares `UsageRoute.appCache` (by the raw reading's recorded origin) as well as the push route. The *origin* is spared, not the provider: an `.endpoint` failure on Devin still counts.

**The push exemption belongs to the route, not the provider.** Of Claude Code's four routes only one is a push; `.endpoint` and `.desktopApp` ask a server every pass, and an **added** account has no status line. The exemption covers only the primary Claude Code account on `.automatic` or `.tooling` (conservatively, by configured route, since a capture remains eligible to answer). Neither exemption excuses an endpoint failure.

**`.stale` alone is not a failure** for the rest. `UsageCache.reconciled` returns a stale reading for a *successful* fetch too, when a newer banked reading beats a capture the status-line route still calls live.

**Classification uses the raw fetch, not the cached replacement.** A closed Antigravity's raw `.antigravityNotRunning` stays neutral however old its cached figures. A genuine failure behind the cache counts only after `stalenessBeforeSaying` (30 minutes). A raw live answer clears the streak even if reconciliation shows a newer cached reading. A service's own raw `.stale` is judged by age and the push-route exemption.

**Unavailable is not failed.** `AlertMemory.standing(of:)` exhaustively sorts results into:

- **Failure:** a credential that went bad, a request that did not get through.
- **Answered** (clears the failure streak and the reported-outage mark): complete answers without numbers — `grokBotNotIncluded`, `noLimitsReported`, `zaiNoCodingPlan` (a working key with no plan).
- **Neutral:** setup steps (`apiKeyMissing`, `notSignedIn`, `volcengineSignInRequired`), an app not running, `localQuotaUnsaved` (an app's file that holds no figures), and `systemProxyOff` (Pulse chose not to ask; [networking.md](networking.md#holding-back)). Ark CLI's generic sign-in response cannot tell never-configured from expired, so it is not evidence of an outage.

**Three failures, not one** — six minutes to an hour and a half at the 2–30 minute interval. These endpoints are undocumented; one dropped connection is not news. Reported once per outage: `reportedFailure` is cleared only by a working reading.

## Memory

`AlertMemory` is persisted to `alerts.json` in [`PulseStorage.directory`](../Sources/Pulse/Usage/ModelPrices.swift), keyed by account id, then window id — except `lowBalanceWarnedFor`, per account. It must be on disk, or every relaunch (Pulse starts at login) would re-announce everything over the line.

It is updated even when a grant was refused or the build is unbundled, so neither later announces a backlog. **An unresolved authorization is different:** readings are not consumed while authorization is unknown in a bundled app or a request is in flight; they stay eligible for the evaluation after a grant.

**An account that is removed, or whose identity changes, starts over.** `UsageAlerts.forget(_:)` drops that account's `AlertMemory` record (announced thresholds, failure streak and low-balance figure), its `ResetReminderMemory` records (weekly reset and reset credit), its held weekly reading and its last Codex reset-credit answer. It rewrites `alerts.json` / `reset-reminders.json` only when something was removed. With no readings left the clock stops; otherwise it checks the remaining accounts when it wakes. Removal leaves other accounts, settings and authorization untouched and posts or withdraws no notifications. A new login in the same slot can warn again. See `AlertAccountInvalidationTests`.

`AlertMemory.alerts(for:as:…)` is pure apart from `self`; the clock is passed in as `now`. Every rule here is covered by `AlertMemoryTests` ([testing.md](testing.md)); change one, change that.

`UsageAlerts.observe` returns at once when `AppSettings.wantsUsageAlerts` is false, after holding a Codex reading for the [reminders before a deadline](#before-a-deadline) (`wantsAlerts` also includes those, the outage, recap, and window starter switches for permission), so nothing is tracked or written for a feature nobody switched on.

## Test notification

**Test notification → Send**, at the foot of the Notifications pane, posts one notification now (`UsageAlerts.sendTest`) so the reader can see that notifications reach them. It is the one notification about nothing Pulse saw — the reader asked for exactly that, and its text says it is a test. It asks for permission whatever is switched on (pressing the button is the request), is remembered nowhere, and uses the default sound. The row then says what came of it: sent (with where to look if no banner appeared: Focus, System Settings › Notifications), turned off for Pulse in System Settings, or not yet allowed (the prompt closed without an answer; pressing again asks again). Greyed out in an unbundled build.

## Permission, and the unbundled build

`UNUserNotificationCenter.current()` raises without an app bundle and kills the process. `swift run` builds a bare executable, so every entry point is guarded by `UsageAlerts.isSupported` (`Bundle.main.bundleIdentifier != nil`) and the Settings row says why the switches are dead. **Test notifications from `./Scripts/bundle.sh`, never from `swift run`.**

Permission is asked when a switch goes on in Settings, never at launch (a prompt for a feature nobody switched on gets denied for good). The request is awaited before reconsidering readings; concurrent changes share one in-flight request. Refreshes finishing while the prompt is open update the display but cannot mark warnings announced. A refused request triggers no reconsideration; the completion re-checks that alerts are still wanted.

The delegate implements the completion-handler `willPresent` and requests banner, list and sound even while Settings is active; otherwise enabling a warning in Settings could consume it while macOS suppressed it. System notification and sound settings still apply. Tests verify authorization ordering and the delegate selector, not real banner delivery.

The subtitle reports `UNAuthorizationStatus`, not the switches, since a grant can be withdrawn later. **It is re-read every time the settings window opens** (`refreshAuthorization`); read once at launch, it showed alerts on while macOS discarded them.

## Clicking one

Opens the Settings window on the last-shown pane (except the recap notification, above). Not the account's own pane: the selection is `SettingsView`'s state, and threading it out is not worth it.

The delegate uses the **completion-handler** spelling of `userNotificationCenter(_:didReceive:withCompletionHandler:)`. These are optional protocol requirements, so a mismatched signature compiles and is never called.
