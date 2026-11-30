# Set up SiliconFlow (China) in Pulse

Pulse shows the balance of your SiliconFlow account on the China platform (硅基流动, siliconflow.cn), in yuan, as the console shows it. SiliconFlow reports a balance and no allowance, so the balance is the reading. Any ring is Pulse's own estimate, not a figure SiliconFlow reported: **Ring measures** on the account's pane picks what it measures — **Since top-up** (the default), **My budget**, or **Balance only** for no ring.

SiliconFlow stopped the API that reported the China balance on 14 August 2026, so Pulse reads it from your signed-in console session instead of a key. For an account on the international platform (siliconflow.com), use [SiliconFlow](siliconflow.md).

Pulse has been checked against sample replies only, not against a live SiliconFlow account.

## What you need

A SiliconFlow account on the China platform, signed in to a browser at [cloud.siliconflow.cn](https://cloud.siliconflow.cn).

## Steps

1. Sign in at [cloud.siliconflow.cn](https://cloud.siliconflow.cn) in your browser.
2. In Pulse: **Settings → SiliconFlow (China)**. Turn on **Show in panel**.
3. Under **Read from browser**, pick the browser you signed in with (or leave it on Default browser) and click **Read**.
   - Chrome and Edge: macOS asks once for keychain permission.
   - Safari: give Pulse Full Disk Access first, in System Settings → Privacy & Security.
   - Firefox: nothing extra.
4. Within a few seconds the account shows its balance.

To paste the session by hand instead: open the [billing page](https://cloud.siliconflow.cn/me/expensebill) and the browser's developer tools (Network tab), reload the page, choose a request to `cloud.siliconflow.cn`, copy its `Cookie` request header, paste it into **Settings → SiliconFlow (China)** and save.

## If it doesn't work

| Pulse says | What to do |
|---|---|
| No session found. Sign in at siliconflow.cn first. | The browser has no SiliconFlow session. Sign in at cloud.siliconflow.cn, then click **Read** again. |
| Read a browser session in Settings. | Click **Read** under **Read from browser**, or paste the Cookie header. |
| The browser session expired. Sign in on the website, then read it again in Settings. | Sign in again at cloud.siliconflow.cn in the same browser, then click **Read** again. |
| The service didn't respond. / Checking too often — easing off. / The service returned an error. | A temporary network or server problem. Wait a moment and try again. |
| Couldn't read the reply. | SiliconFlow sent something Pulse doesn't recognize. |

## What Pulse reads

One cookie, the console's session (`__SF_auth.session-token`), from the cookies the browser holds for siliconflow.cn. It is stored encrypted on this Mac and sent only to cloud.siliconflow.cn when Pulse checks your balance. Each check first opens the billing page to learn which account it shows, then asks the console's wallet for that account's balance. The account ID the billing page names is used for that one check and is not stored.
