# `Pulse --json`

What users read is [the guide on the website](https://qunqin24.github.io/Pulse/docs/command-line/), from [`guide/`](guide/en/command-line.md); this page is the contract behind it, and the two change together.

Owns: the JSON contract other people's status lines are built on. Where the figures come from and how often they move: [refresh-and-data.md](refresh-and-data.md).

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json
```

Source: [`Sources/Pulse/Usage/UsageReport.swift`](../Sources/Pulse/Usage/UsageReport.swift). Dispatched in `PulseMain` before `LegacyDefaults.migrateIfNeeded()`, alongside `--statusline`.

The separate [Rust CLI](../core/crates/pulse-cli/src/report.rs) implements a read-only `pulse-core --json` on macOS for migration checks. It reads the preferences plist on disk, so recent settings still held by `UserDefaults` may be missing. It preserves saved balance text and uses the offline formatter when only numbers are available. This command cannot check a live login or network route. It is separate from the app's own `--json`, which uses the core chosen in Settings, Rust by default ([rust-core/mac.md](rust-core/mac.md)).

`--recap` is a different command, for one day's, week's, month's or year's Token spend recap: [token-spend.md](token-spend.md#the-recap-and---recap).

## It prints the cache and never fetches

A status line polls every couple of seconds. Eighty-seven providers cannot be asked at that rate, and a command that opened network connections and touched the keychain every time a terminal redrew would be a worse citizen than no command at all.

So this reads what the **running app** last banked and says how old it is. Every account carries `observedAt` and `ageSeconds`; decide for yourself what counts as too old. With the app not running the figures simply stop moving — they are never presented as current. An installation where the app has never run prints an empty rail rather than a guess at what would be switched on.

It **reads and never writes**. `AppSettings.storedRail()` exists for this: `restored()` stamps `hasRun`, the offered list and the resolved enabled set on its way through, which is right once at launch and wrong for something running every two seconds.

## Nothing in it is translated

Window names are localized in the app and would change under a script's feet, so `UsageWindow.name` is **not a field**. What is there instead:

- `kind` — a flat token: `fiveHour`, `daily`, `weekly`, `monthly`, `spend`, `balance`, `messages`, `topUp`, `credits`, `sharedCredits`, `planCredits`, `dedicatedCredits`, `rewardCredits`, or `other:<seconds>`. `messages` is an allowance counted in messages rather than in time ([providers/devin.md](providers/devin.md)): no window, no reset, `reportsLength` false. `balance` is prepaid credit, which is **not a limit**: it never turns over, so `reportsLength` is false and `resetsAt` is null on those rows ([providers/deepseek.md](providers/deepseek.md)). `topUp` is an additional allowance with a size the provider states. V2EX's top-up has no expiry or reset ([providers/v2ex.md](providers/v2ex.md)); DimAgent's add-on buckets carry their reported expiry, with no reset ([providers/dimagent.md](providers/dimagent.md)). Only a provider's own exhaustion signal may call an allowance spent. `credits` is an allowance counted in the provider's own credits and `sharedCredits` a team's pool of them, reported beside it and never summed with it ([providers/qoder.md](providers/qoder.md)): each carries the provider's reset where it states one, and `reportsLength` false. `planCredits` is the subscription allowance, including DimAgent's independently reported bucket. Qoder exposes `planCredits`, `dedicatedCredits` and `topUp` when "Show each part of the credits" is on. `UsageWindow.Kind` is `Codable`, but its synthesised form is an object with an associated value in it; fine on disk, awkward in a `jq` filter.
- `scope` — a product or model-group name, the same in every language; absent when the limit is not scoped.
- `name` — the provider's product name, the same in every language. For an added account it is still the provider's product name (for example `Claude Code`), and for an extension it is `Extension`. Use `label`, not `name`, to display an account.
- `estimated` / `estimatedFrom` — true where the provider said how much of an allowance is **left** and never how large it is, so the denominator behind `usedFraction` was inferred; `estimatedFrom` is a stable token saying which inference — `planPrice` ([providers/command-code.md](providers/command-code.md)), `sinceTopUp` or `yourBudget` ([providers/deepseek.md](providers/deepseek.md)). The wording that marks it on screen is localized; neither of these is, which is why they are not folded into `scope`.
- `label` — on an account, always present: the user's own name for it (a first account's too, once given one; #125), an extension's name from its manifest, or the provider's product name (`name`) when no name was given. It is the row name shown in Pulse and the name accounts sort by, including accounts that a stored order does not mention. On a **window**, `label` is an extension's own name for that limit — optional, and absent for every built-in provider, whose limits are named by `kind`. See [extensions.md](extensions.md). An extension's `metrics[]` carry its own `label` and `unit` the same way.

## Shape

```
generatedAt            ISO 8601
accounts[]
  id                   "claudeCode", "claudeCode#<slot>" for an added account,
                       "extension#<id>" for an extension
  provider             the Provider case; "extension" for every extension
  name                 the product's name; "Extension" for every extension
  label                always present: the user's name when given, an
                       extension's manifest name, otherwise the provider's name
  plan                 when the provider names one
  creditBalance        display text when the provider reports a balance
  unitBalance{}        optional non-monetary balance, unrounded
    amount, unit       available amount; credits (Meshy, Tripo), points (Poe), HC (Hyper)
    reserved           Tripo credits held for tasks, when positive
  observedAt           when this reading was taken, absent when there is none
  ageSeconds           generatedAt − observedAt
  source               actual origin of the saved reading, absent for older caches
  settingsURL          pulse://account/<percent-encoded account id>
  headline{}           the window the ring shows: windowId, usedPercent, exhausted, resetsAt
  windows[]
    id, kind, scope
    label              an extension's name for this limit; absent otherwise
    usedPercent        the figure the ring shows — the display rule, so a
                       status line agrees with the panel
    usedFraction       the reading itself, unrounded
    exhausted          the provider's word, not usedPercent >= 100
    windowSeconds
    reportsLength      false when windowSeconds is only a sort key. Do not divide by it.
    estimated          true when the denominator was inferred, not reported
    estimatedFrom      which inference: planPrice | sinceTopUp | yourBudget
    resetsAt
    expiresAt          when some or all of the allowance lapses (not a reset); Qoder, StepFun, DimAgent
    expiringAmount     how much lapses then, in the allowance's own unit
  metrics[]            an extension's figures that are not limits; absent when there are none
    id, label, unit    the program's own, untranslated; unit absent when it gave none
    value              as stated, unrounded
    history[]          { t, v }, oldest first; absent when it gave none
```

`accounts[]` is in rail order, the same order the panel draws: the stored order when the user arranged the rail, otherwise sorted by each account's display `label` (with the account id breaking ties). Accounts missing from a stored order follow it in that same name order.

`headline` repeats a window from `windows` on purpose: the common case is one number in a status line, and making every consumer re-implement "which limit matters" — the fullest, unless one is pinned — is how they end up disagreeing with the ring.

`usedPercent` carries the display rule, so anything used never reads 0% and not quite full never reads 100%. `UsageWindow.percentValue` is the one copy of it; `percentText` is that plus a `%`.

Use `unitBalance` for arithmetic when present. The unit is stable across languages. `amount` is already spendable; do not subtract `reserved` again. Older caches contain only `creditBalance`, which Pulse displays verbatim until the next reading.

`source` is a stable token: `endpoint`, `statusLine`, `desktopSession`, `appServer`, `kiroACP`, `languageServer`, `webSession`, `arkCLI`, `antigravityCLI`, `appCache`, or `extension`. It describes where the saved figures came from, not the user's current route preference or the outcome of a later failed check. Old cache files carry no source; Pulse does not reconstruct one from today's settings. Consumers should tolerate future source tokens.

`settingsURL` exists even without a reading. Added-account `#` separators are encoded as `%23`, not URL fragments. The bundled app opens that account's settings. Ready-to-use consumers and installation: [integrations.md](integrations.md).

## Examples

```bash
# every account, one line each
Pulse --json | jq -r '.accounts[] | "\(.label) \(.headline.usedPercent // "–")%"'

# the limit closest to biting, across everything
Pulse --json | jq -r '[.accounts[] | select(.headline) | {n:.label, p:.headline.usedPercent}]
                      | max_by(.p) | "\(.n) \(.p)%"'

# anything whose figures have gone stale
Pulse --json | jq -r '.accounts[] | select((.ageSeconds // 1e9) > 1800) | .label'
```

## Adding a field

Additive changes are safe; renaming or removing one breaks somebody's status line. `UsageReportTests` pins the shape — add to it in the same patch.

## Windows

The installed app has a console program beside it, `pulse-json.exe`, because `Pulse.exe` has no console to print to:

```powershell
& "$env:LOCALAPPDATA\Programs\Pulse\pulse-json.exe" --json
```

The format is the one above. It reads `settings.json`, the cache and the names in the extensions' manifests in `%LOCALAPPDATA%\Pulse`, and nothing else: no provider, saved key or network, and it runs no extension. It takes no other argument. The portable zip has the same program in its folder.
