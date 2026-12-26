# Troubleshooting

When a ring shows nothing or old figures, the account's page in Settings says why. This page explains how to read that and what to do.

## When a service cannot be read

1. Open the account in Settings.
2. Look at **Connection diagnostics** and follow **Next step**.
3. Click **Retry**, or click the ring.

If it still fails, open **Setup help** for that service.

## Connection diagnostics

It shows the latest check and when it ran, the route used, the last successful reading and where the figures on screen came from. **Server replies** shows what the service answered, with credentials hidden. **Copy replies** copies them.

> A reply can contain your email address or balance. Check it before you share it.

**Copy diagnostics** copies only the source, status and times, without account details or secrets.

![Service status and connection diagnostics](../../images/status-diagnostics.png)

## Common messages

| Message | What to do |
| --- | --- |
| Add an API key in Settings. | Paste a key into **API key** and click **Save**. |
| That key was refused. Check it in Settings. | Get a new key, and check that it is for the right site. |
| Sign in to this account again in Settings. | Sign in again on the account's page. |
| Read a browser session in Settings. | Sign in on the website, then read the session. |
| The browser session expired. Sign in on the website, then read it again in Settings. | Do both steps again. |
| The service didn't respond. | Check your network and proxy, then retry. |
| Couldn't read the reply. | The service may have changed. Update Pulse. |
| Checking too often — easing off. | Wait. Choose a longer **Check every** if it recurs. |
| No proxy is switched on in macOS, so Pulse didn't connect. | Turn your proxy on, or change **Proxy**. |
| No limits reported. | The service answered without a limit for this account. |

## Older figures

When a check fails, Pulse keeps the last good reading and the card says **As of** with its time. A window whose reset time has passed is dropped, and nothing is kept for more than 24 hours. Some figures come from another app's saved state and change only when that app runs.

**Check every**, under **Network and refresh**, sets how often Pulse reads. **Automatic** varies between 2 and 30 minutes, more often while you are working.

## Service status

Many services publish a status page. Where Pulse can read one, the account's page shows **Service status** as the service reports it. It is read when the page opens, every five minutes while it stays open, and on **Refresh**.

## Network and proxy

Under **Network and refresh**, **Proxy** offers:

- **No Proxy**: connect directly.
- **Follow System**: use macOS's proxy settings. This is the default.
- **System Proxy Only**: never connect directly; wait while macOS has no proxy switched on. A VPN or TUN mode does not count as a proxy here.
- **Custom Proxy**: an HTTP or SOCKS5 proxy without a password.

These apply to Pulse's readings. Update checks always follow macOS's proxy settings.

## Updates

Under **About**, **Version** offers **Check now** and **Check automatically**. While **Check automatically** is on, two more rows appear:

- **Check for updates every**: 1, 2, 6 or 12 hours, or 1, 3 or 7 days. The default is 2 hours.
- **Install automatically**: off by default.

> **Check for updates every** and **Install automatically** need a version of Pulse later than 1.22.3.

With **Install automatically** off, a new version is offered and nothing is installed without your agreement. With it on, Pulse downloads the new version by itself, waits until its windows are closed and nothing is in progress, then restarts to finish. **Update to** followed by the version, in **About** or in the menu, installs a downloaded version at once. If GitHub cannot be reached, Pulse uses the developer's update mirror.

After any update, macOS may ask again for Keychain access or Full Disk Access. Until you answer, the services that need it cannot be read.

## Report a problem

Open an issue at [GitHub](https://github.com/qunqin24/Pulse/issues). Include your Pulse version, your macOS version, the service, the message and the copied diagnostics. Never include keys, cookies or Pulse's stored credential files.
