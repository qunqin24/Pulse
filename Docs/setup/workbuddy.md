# Set up WorkBuddy in Pulse

Pulse shows your WorkBuddy credits: how much of the month's allowance is used, when it refills, and, as a row of its own, the platform reward credits (平台奖励积分) that are part of that allowance, with the soonest day some of them expire.

Pulse has been checked against sample replies only, not against a live WorkBuddy account or a running WorkBuddy app.

## What you need

A WorkBuddy account, signed in to the WorkBuddy desktop app, or to a browser at [www.workbuddy.cn](https://www.workbuddy.cn), or both.

## With the WorkBuddy app

1. Open the WorkBuddy app and sign in.
2. In Pulse: **Settings → WorkBuddy**. Turn on **Show in panel**.

While the app is open, Pulse asks it for your credits, and the app answers with its own sign-in. Nothing needs to be read from a browser, and nothing expires. When the app is closed, Pulse uses the browser session below if you have read one; otherwise it keeps showing the last reading, marked as out of date.

### Enterprise accounts

An enterprise (企业版) account's credits are the share your enterprise gives you for the cycle, and only the app can read them: Pulse reads them while the WorkBuddy app is open and signed in to that account. To tell an enterprise account apart, Pulse looks in WorkBuddy's login file for whether the account has an enterprise; it reads nothing else there, never the sign-in itself. A browser session shows no enterprise credits. If your enterprise set no limit, Pulse says no limits are reported.

## Choosing where Pulse reads from

**Settings → WorkBuddy → Read usage from** has three choices:

- **Automatic** (the default): the app while it is open, else the browser session.
- **Desktop app**: only the app. While it is closed, Pulse keeps the last reading and offers a button to open WorkBuddy.
- **Browser session**: only the session read from your browser. Pulse does not connect to the app.

## With a browser session

Use this when the WorkBuddy app is not on this Mac, or so Pulse can still check your credits while the app is closed. A browser session you don't use on the website expires within a day or two; read it again when Pulse says so.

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
| Open the service's app, or read a browser session in Settings. | The WorkBuddy app is closed and no browser session has been read. Open the app, or click **Read** under **Read from browser**. If Pulse had a reading before, it keeps showing it, marked as out of date. |
| Open the service's app to see usage. | **Read usage from** is set to **Desktop app**, and WorkBuddy is closed. Open it, or choose **Automatic**. |
| Sign in with this service's own app or command-line tool first. | The WorkBuddy app is open but signed out. Sign in to it, or read a browser session. |
| The browser session expired. Sign in on the website, then read it again in Settings. | Sign in again in the same browser, then click **Read** again. If you use a browser other than Chrome, Edge, Safari or Firefox, paste the session with its User-Agent as above. |
| The service didn't respond. / Checking too often — easing off. / The service returned an error. | A temporary network or server problem. Wait a moment and try again. |
| Couldn't read the reply. / No limits reported. | WorkBuddy sent something Pulse doesn't recognize, or reported no credits. |

## What Pulse reads

**From the WorkBuddy app:** the address of the channel the app opens for programs on this Mac, in `~/.workbuddy/wbipc/endpoint.json`. Pulse connects to it, checks that the app on the other end is WorkBuddy, and asks only for your credit summary and plan listings. The app makes those requests with its own sign-in. Pulse never reads the app's login, its token or its keys.

**From a browser:** every cookie the browser holds for workbuddy.cn except analytics cookies, because WorkBuddy's session cookie has no published name, together with the name of the browser they were read from. They are stored encrypted on this Mac. When Pulse checks your credits, it sends www.workbuddy.cn only the cookies your browser would send there, never those of another workbuddy.cn site.
