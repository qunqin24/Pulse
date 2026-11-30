# Set up WorkBuddy in Pulse

Pulse shows your WorkBuddy credits: how much of the month's allowance is used, when it refills, and, as a row of its own, the platform reward credits (平台奖励积分) that are part of that allowance, with the soonest day some of them expire.

Pulse has been checked against sample replies only, not against a live WorkBuddy account.

## What you need

A WorkBuddy account, signed in to a browser at [www.workbuddy.cn](https://www.workbuddy.cn).

## Steps

1. Sign in at [www.workbuddy.cn](https://www.workbuddy.cn) in your browser.
2. In Pulse: **Settings → WorkBuddy**. Turn on **Show in panel**.
3. Under **Read from browser**, pick the browser you signed in with (or leave it on Default browser) and click **Read**.
   - Chrome and Edge: macOS asks once for keychain permission.
   - Safari: give Pulse Full Disk Access first, in System Settings → Privacy & Security.
   - Firefox: nothing extra.
4. Within a few seconds the ring appears, and the pane lists the credit allowance and the reward credits.

WorkBuddy accepts a session only from the browser it was signed in with. Pulse remembers which browser the session was read from and sends that browser's identification (its User-Agent) with each request, built from the version installed on this Mac, even if you later change your default browser. If you update the browser, restart it and sign in again if Pulse later says the session expired.

### Brave, Vivaldi, Arc or ego lite

Pulse can't tell which version these browsers identify as, so paste the session by hand:

1. Open [the Plans & usage page](https://www.workbuddy.cn/profile/plans-usage) and the browser's developer tools (Network tab), then reload the page.
2. Choose a request to `www.workbuddy.cn`, and copy its `Cookie` request header and its `User-Agent` request header.
3. In **Settings → WorkBuddy**, paste the Cookie header, then the User-Agent header after it (for example `Cookie: … User-Agent: Mozilla/5.0 …`), and save.

## If it doesn't work

| Pulse says | What to do |
|---|---|
| No session found. Sign in at workbuddy.cn first. | The browser has no WorkBuddy session. Sign in, then click **Read** again. |
| Read a browser session in Settings. | Click **Read** under **Read from browser**. |
| The browser session expired. Sign in on the website, then read it again in Settings. | Sign in again in the same browser, then click **Read** again. If you use a browser other than Chrome, Edge, Safari or Firefox, paste the session with its User-Agent as above. |
| The service didn't respond. / Checking too often — easing off. / The service returned an error. | A temporary network or server problem. Wait a moment and try again. |
| Couldn't read the reply. / No limits reported. | WorkBuddy sent something Pulse doesn't recognize, or reported no credits. |

## What Pulse reads

Every cookie the browser holds for workbuddy.cn except analytics cookies, because WorkBuddy's session cookie has no published name, together with the name of the browser they were read from. They are stored encrypted on this Mac. When Pulse checks your credits, it sends www.workbuddy.cn only the cookies your browser would send there, never those of another workbuddy.cn site. The WorkBuddy desktop app's own login in `~/.workbuddy` is never read.
