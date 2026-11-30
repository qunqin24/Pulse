# Set up Helmcode in Pulse

Pulse shows your Helmcode usage from the dashboard: on a plan metered in credits, how many of the billing period's credits are used and when the period ends; on a plan metered in tokens, each model's monthly cap (and, on a premium subscription, the rolling limits).

Pulse has been checked against sample replies only, not against a live Helmcode account.

## What you need

An account on one of Helmcode's two dashboards, signed in to a browser:

- **Helmcode Cloud**: [cloud.helmcode.com](https://cloud.helmcode.com/dashboard)
- **NaN Builders**: [cloud.nan.builders](https://cloud.nan.builders/dashboard)

An inference API key does not work here: the dashboard's figures need the dashboard's sign-in.

## Steps

1. Sign in to your dashboard in your browser.
2. In Pulse: **Settings → Helmcode**. Turn on **Show in panel**.
3. Under **Site**, choose Helmcode Cloud or NaN Builders. Each site keeps its own session, so after changing it, read the session for the new site.
4. Under **Read from browser**, pick the browser you signed in with (or leave it on Default browser) and click **Read**.
   - Chrome, Edge, Brave, Arc, Vivaldi and ego lite: macOS asks once for keychain permission.
   - Safari: give Pulse Full Disk Access first, in System Settings → Privacy & Security.
   - Firefox: nothing extra.
5. Within a few seconds the ring appears.

To paste the session instead, copy the `Cookie` request header of a request from the dashboard to its API (`cloud-api.helmcode.com` or `cloud-api.nan.builders`) and save it in the same field. A copied cURL command does not work.

## If it doesn't work

| Pulse says | What to do |
|---|---|
| No session found. Sign in at cloud.helmcode.com first. (or cloud.nan.builders) | The browser has no session for the chosen site. Check **Site**, sign in, then click **Read** again. |
| Read a browser session in Settings. | Click **Read** under **Read from browser**. |
| The browser session expired. Sign in on the website, then read it again in Settings. | Sign in to the dashboard again, then click **Read** again. |
| The service didn't respond. / Checking too often — easing off. / The service returned an error. | A temporary network or server problem. Wait a moment and try again. |
| Couldn't read the reply. / No limits reported. | Helmcode sent something Pulse doesn't recognize, or reported no allowance. |

## What Pulse reads

For Helmcode Cloud, only the `__Host-session` cookie. For NaN Builders, whose session cookie has no published name, every cookie the browser holds for nan.builders except analytics cookies. Either is stored encrypted on this Mac and sent only to the chosen site's API when Pulse checks your usage; for NaN Builders, only the cookies your browser would send to that API.
