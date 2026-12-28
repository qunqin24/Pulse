# Set up Xiaomi Coding Plan in Pulse

Pulse shows your Xiaomi Coding Plan's monthly token allowance (used out of your plan's limit) as a ring, plus your account balance alongside it. If your account has no Coding Plan — only pay-as-you-go inference — Pulse says so instead of drawing a ring.

## What you need

A Xiaomi MiMo open-platform account with a Coding Plan, signed in to a browser at https://mimo.mi.com (the console that used to be platform.xiaomimimo.com).

## Steps

1. Sign in at https://mimo.mi.com/platform/console/plan-manage in your browser.
2. In Pulse, go to Settings → Xiaomi Coding Plan and turn on "Show in panel". Under "Read from browser", pick the browser you signed in with (or leave it on Default browser) and click "Read".
   - Chrome, Edge, Brave, Arc, Vivaldi, and ego lite: macOS asks once for keychain permission.
   - Safari: give Pulse Full Disk Access first, in System Settings → Privacy & Security.
   - Firefox: nothing extra.
3. Success looks like a ring for Xiaomi Coding Plan on the Pulse panel, showing tokens used this month, plus your account balance.

## If it doesn't work

| Message Pulse shows | What to do |
|---|---|
| Sign in to Xiaomi's platform in a browser to see usage. | Sign in at https://mimo.mi.com, then click "Read" again. |
| Xiaomi's saved session expired. Sign in again in your browser. | Sign in again at https://mimo.mi.com, then click "Read" again. |
| No Coding Plan on this Xiaomi account. | This is expected if you only pay for inference by usage — there is no monthly plan to show a ring for. |

## What Pulse reads

Pulse reads your session for mimo.mi.com from the browser, together with the Xiaomi account ID cookie that mi.com shares with it, keeps only the cookies that site needs to answer, and sends them only to mimo.mi.com. Everything else your browser holds is left alone.
