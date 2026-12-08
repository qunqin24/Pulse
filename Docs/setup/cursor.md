# Set up Grok Build in Pulse

Grok Build is the app Cursor became on 30 November 2026. A copy not yet updated may still be called Cursor; Pulse reads both the same way.

Pulse shows Grok Build's two usage pools — "Grok Build Models" (Composer and the app's own models) and "Other Models" (everything else) — plus, if your plan has them, an extra-spend limit and a credit balance. On a plan with a weekly usage limit, such as Premium, Pulse shows that weekly limit in place of the two pools. Enterprise accounts that report one shared allowance instead show its dollar amount, such as `$0.80 / $800.00` used.

## What you need

A Grok Build (formerly Cursor) account, signed in to the Grok Build desktop app on this Mac. There is nothing to install beyond the app itself.

## Steps

1. Open Grok Build and sign in with your account, if you have not already.
2. In Pulse, go to Settings → Grok Build and turn on "Show in panel". There is nothing to paste — Pulse builds its request from the sign-in the app already stored locally.
3. Success looks like a ring for Grok Build on the Pulse panel, filled in with the "Grok Build Models" and "Other Models" pools, or with the weekly limit on a weekly plan.

Grok Build does not support adding a second account in Pulse: usage always comes from whichever account this Mac's Grok Build app is signed in to. Grok Bot is a separate Pulse provider — it is billed to the same account but has its own ring and its own sign-in. The Grok Build TUI (the terminal app, `grok`) belongs to the Grok ring instead: see [Grok setup](grok.md).

## If it doesn't work

| Message Pulse shows | What to do |
|---|---|
| Sign in to Grok Build to see usage. | Open Grok Build and sign in, then click Retry. |
| Grok Build's saved login was refused. Open Grok Build to renew it. | Open Grok Build and use it for a moment — it renews its own login automatically — then click Retry. |
| Pulse needs keychain access for Grok Build's saved login. Refresh to ask again. | Click Retry and approve the keychain prompt when macOS asks. Newer versions of the app encrypt that login; Pulse needs the same key the app keeps in the keychain, which is still named `Cursor Safe Storage`. |

## What Pulse reads

Pulse reads the app's own sign-in token from its local database on this Mac (the same one the app itself uses, still under `~/Library/Application Support/Cursor`) and sends it only to the app's own service, to build the request that asks for your usage summary. When the app has encrypted that token, Pulse also asks the login keychain for `Cursor Safe Storage` once, the same way it asks for a browser or Claude desktop session. Pulse does not store a credential of its own for it, and does not read your browser's cookies to get it.
