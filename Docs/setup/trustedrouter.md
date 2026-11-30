# Set up TrustedRouter in Pulse

Pulse shows the spending limits set on one TrustedRouter API key: the overall limit and any daily, weekly or monthly limit, each with how much of it is used and how much is left in US dollars. Daily, weekly and monthly limits also show when they reset (UTC days, weeks from Monday, calendar months).

A key without any limit shows "No limits reported.": TrustedRouter then reports only what the key has spent, and Pulse has no limit to measure it against. Set a limit on the key in the TrustedRouter console to see a ring.

## What you need

A TrustedRouter account and an API key — the kind you use for model calls. A management key is not needed.

## Steps

1. Open [API keys](https://trustedrouter.com/console/api-keys) in the TrustedRouter console. Create a key, or use one you already have, and set a limit on it if it has none.
2. In Pulse: **Settings → TrustedRouter**. Turn on **Show in panel**. Under **Connection**, paste the key (without a `Bearer ` prefix) into **API key** and click **Save**.
3. Within a few seconds the ring appears, and the account's pane shows each limit.

## If it doesn't work

| Pulse says | What to do |
|---|---|
| Add an API key in Settings. | Paste a key from the TrustedRouter console. |
| That key was refused. Check it in Settings. | The key is wrong, disabled or expired. Create a fresh key and paste it again. |
| No limits reported. | The key has no spending limit. Set one in the console. |
| The service didn't respond. / Checking too often — easing off. / The service returned an error. | A temporary network or server problem. Wait a moment and try again. |
| Couldn't read the reply. | TrustedRouter sent something Pulse doesn't recognize. |

## What Pulse reads

Your key is stored encrypted on this Mac and sent only to TrustedRouter's API (`api.trustedrouter.com`) when Pulse checks the key's limits. Pulse never makes a model call with it.
