# Command line: `Pulse --json`

`Pulse --json` prints the last readings as JSON, for status bars, prompts and scripts. This page describes how to run it and every field it prints.

## Run it

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json
```

It prints what the running app last saved. It does not contact any service, open credentials or change anything, so it is safe to run every few seconds.

- With the app not running, the figures stop changing. Check `ageSeconds`.
- Only accounts shown in the panel are listed, in panel order.
- Where Pulse has never run, the list is empty.
- Nothing in the output is translated, except names you gave and words from your extensions.

## Top level

| Field | Meaning |
| --- | --- |
| `generatedAt` | When this report was made, ISO 8601 |
| `accounts` | One object for each account |

## Account

Fields without a value are omitted.

| Field | Meaning |
| --- | --- |
| `id` | `claudeCode`, `claudeCode#<slot>` for an added account, `extension#<id>` for an extension |
| `provider` | Service token; `extension` for every extension |
| `name` | The product's name; `Extension` for an extension |
| `label` | The name to display: yours, the extension's, or the product's |
| `plan` | Plan name, when reported |
| `creditBalance` | Balance as display text, when reported |
| `unitBalance` | Balance in a unit that is not money: `amount`, `unit` (credits, points or HC), `reserved` when held |
| `observedAt` | When the reading was taken; absent if there is none |
| `ageSeconds` | `generatedAt` minus `observedAt` |
| `source` | How the saved figures were obtained; see below |
| `settingsURL` | `pulse://` link to the account's settings |
| `headline` | The limit the ring shows |
| `windows` | All limits |
| `metrics` | An extension's metrics; absent when there are none |

`source` is one of `endpoint`, `statusLine`, `desktopSession`, `appServer`, `kiroACP`, `languageServer`, `webSession`, `arkCLI`, `antigravityCLI`, `appCache` or `extension`. Accept values you do not know.

## Headline

| Field | Meaning |
| --- | --- |
| `windowId` | The `id` of that limit |
| `usedPercent` | Whole number, as the ring shows it |
| `exhausted` | Whether the service says it is spent |
| `resetsAt` | Reset time, when known |

## Windows

| Field | Meaning |
| --- | --- |
| `id` | Identifier of the limit |
| `kind` | `fiveHour`, `daily`, `weekly`, `monthly`, `spend`, `balance`, `messages`, `topUp`, `credits`, `sharedCredits`, `planCredits`, `dedicatedCredits`, `rewardCredits` or `other:<seconds>` |
| `scope` | Product or model group, when the limit has one |
| `label` | An extension's own name for the limit |
| `usedPercent` | Whole number as displayed: any use is above 0, and not quite full is below 100 |
| `usedFraction` | The unrounded reading, 1 meaning full |
| `exhausted` | The service's own statement, not `usedPercent >= 100` |
| `windowSeconds` | Window length |
| `reportsLength` | When `false`, do not treat `windowSeconds` as a real length |
| `estimated` | `true` when Pulse had to infer the size of the allowance |
| `estimatedFrom` | `planPrice`, `sinceTopUp` or `yourBudget` |
| `resetsAt` | Reset time, when known |
| `expiresAt` | When some or all of an allowance lapses, which is not a reset |
| `expiringAmount` | How much lapses then |

A `balance` window is prepaid money, not a limit: it does not reset.

## Metrics

| Field | Meaning |
| --- | --- |
| `id`, `label`, `unit` | As the extension gave them; `unit` may be absent |
| `value` | Unrounded |
| `history` | Points `{ "t", "v" }`, oldest first; absent when none |

## Examples with jq

`jq` can be installed with `brew install jq`. Here `Pulse` stands for the full path above.

```bash
# One line per account
Pulse --json | jq -r '.accounts[] | "\(.label) \(.headline.usedPercent // "–")%"'

# The fullest limit across all accounts
Pulse --json | jq -r '[.accounts[] | select(.headline) | {n: .label, p: .headline.usedPercent}]
  | max_by(.p) | "\(.n) \(.p)%"'

# Accounts whose figures are over 30 minutes old
Pulse --json | jq -r '.accounts[] | select((.ageSeconds // 1e9) > 1800) | .label'
```

New fields may be added in later versions, so ignore fields you do not use. See [Integrations](integrations.md) for ready-made scripts.
