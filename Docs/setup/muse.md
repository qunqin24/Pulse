# Set up Muse in Pulse

Pulse shows your Muse weekly allowance as the share used, when it resets, and any additional tokens you have on top of it. This is the muse.ai subscription (Free, Power or Maximum), not Muse Code's.

## What you need

A Muse account, signed in to a browser at muse.ai.

## Steps

1. Sign in at [muse.ai](https://muse.ai) in your browser.
2. In Pulse: **Settings → Muse**. Turn on **Show in panel**.
3. Under **Read from browser**, pick the browser you signed in with (or leave it on Default browser) and click **Read**.
   - Chrome, Edge, Brave, Arc, Vivaldi and ego lite: macOS asks once for keychain permission.
   - Safari: give Pulse Full Disk Access first, in System Settings → Privacy & Security.
   - Firefox: nothing extra.
4. Within a few seconds the ring appears, and the pane lists the weekly limit and its reset.

## If it doesn't work

| Pulse says | What to do |
|---|---|
| No session found. Sign in at muse.ai first. | The browser has no Muse session. Sign in, then click **Read** again. |
| Read a browser session in Settings. | Click **Read** under **Read from browser**. |
| The browser session expired. Sign in on the website, then read it again in Settings. | Sign in to muse.ai again, then click **Read** again. |
| The service didn't respond. / Checking too often — easing off. / The service returned an error. | A temporary network or server problem. Wait a moment and try again. |
| Couldn't read the reply. / No limits reported. | Muse sent something Pulse doesn't recognize. The settings page changed, or the account reported no allowance. |

## What Pulse reads

Your muse.ai browser session, kept encrypted on this Mac and sent only to muse.ai when Pulse checks your allowance. The first check after Pulse starts also reads muse.ai's public script files, without your session, to find the settings request it makes; after that the check is the one request the settings page itself sends.
