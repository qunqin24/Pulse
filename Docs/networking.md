# Networking

Owns the proxy boundary for traffic Pulse starts. Per-provider routes and authentication still belong in [providers/README.md](providers/README.md); updates belong in [releasing.md](releasing.md).

The standalone [Rust migration probe](rust-core/smoke.md) compiles this same
`NetworkProxy.swift` into a temporary host. It reads the saved policy for each
exchange, uses an ephemeral session, rejects redirects and keeps the helper
environment rules below. It does not run during a regular `--json` report.

## Setting

Settings → Network and refresh offers four modes (`NetworkProxyMode`), and the line under the picker says what the chosen one does:

- **No Proxy** (`direct`) connects directly, whatever macOS or a shell says. `URLSession` gets an empty `connectionProxyDictionary` — empty means no proxy, where nil means the system's — and helper processes get Pulse's environment with every proxy variable removed. A saved custom endpoint is kept for when the custom proxy is chosen again.
- **Follow System** (`system`) is the default and preserves the behaviour from before this setting existed. `URLSession` uses macOS's proxy configuration — so with no proxy switched on in macOS it connects directly — and helper processes inherit Pulse's environment unchanged.
- **System Proxy Only** (`systemRequired`; 「使用代理」) is Follow System that **never connects directly**. While macOS has none of its HTTP, HTTPS or SOCKS proxies or automatic configuration switched on (`SystemProxy.isOn`, read from `CFNetworkCopySystemProxySettings` at each request), every request Pulse would send is refused before it leaves — for someone whose accounts must not see this Mac's own address when the proxy app has been quit. It cannot be the default: everyone who uses no proxy would be cut off. See [Holding back](#holding-back).
- **Custom Proxy** (`manual`) accepts an HTTP CONNECT or SOCKS5 proxy without authentication. Mode, type, host and port are one draft. Return or leaving the pair of fields attempts to apply the draft. Moving between the fields keeps the active endpoint unchanged. Enter a host name or IP address without a scheme, credentials, path or port, and a port from 1 through 65535 in the separate field. An invalid draft leaves the previous policy active. With a saved valid endpoint, choosing Custom Proxy or changing its type applies at once.

The stored tokens are `direct`, `system`, `systemRequired` and `manual`; an older build that reads `direct` or `systemRequired` cannot decode it and falls back to Follow System.

`AppSettings.networkProxy` is one Codable value in `UserDefaults`. `NetworkPane` keeps the mode, type, host and port as a draft (`NetworkProxyDraft`); a non-manual mode commits directly, while a manual mode commits only once the host and port form a valid endpoint. An incomplete draft is neither written to `UserDefaults` nor sent through `AppSettings.onChange`, so it leaves the active policy and its refresh schedule untouched. With a saved valid endpoint, switching modes or types applies immediately. Every committed change goes through `AppSettings.onChange`, so all enabled accounts are asked again rather than waiting for the next timer tick. A saved custom endpoint is kept when another mode is chosen, ready for Custom Proxy again.

An older build could save `manual` before an endpoint was complete. On read, assignment, storage and application such a value is recovered as System Proxy Only (keeping its type, host and port), so `URLSession` follows macOS's proxy when one is switched on and is refused otherwise instead of connecting directly. `NetworkSession.refuses`, `configured`, `apply` and `NetworkProxySettings.processEnvironment` also treat an incomplete manual value this way. Helper processes under the recovered mode inherit Pulse's environment unchanged, like System Proxy Only (they are not held back; see [Helper processes](#helper-processes)).

## The Windows update check

The Windows app, which has no Sparkle, asks
`https://api.github.com/repos/qunqin24/Pulse/releases` once a day, and when
"Check now" is pressed. The request names only the agent `Pulse`, follows no
redirect and goes over the proxy chosen in Settings
([windows-shell.md](windows-shell.md)).

## URLSession boundary

`NetworkSession` owns the default session and applies the setting to every external session Pulse creates. No Proxy sets `connectionProxyDictionary` to `[:]`. Custom HTTP uses `ProxyConfiguration(httpCONNECTProxy:)`; SOCKS5 uses `ProxyConfiguration(socksv5Proxy:)`. Replacing the setting cancels the previous shared session so requests queued by the settings change cannot continue to reuse its connections.

The boundary includes:

- provider usage requests, including the isolated ephemeral sessions used for borrowed browser cookies, and JetBrains AI's online quota once signed in (`oauth.account.jetbrains.com`, `api.jetbrains.cloud`, `api.jetbrains.ai`; [providers/jetbrains-ai.md](providers/jetbrains-ai.md#online-route));
- OAuth, device-code and browser-login token exchanges, JetBrains AI's included (its sign-in page itself, `junie.jetbrains.com`, opens in the user's browser);
- the models.dev price download;
- the status-page reads on every provider pane that has one (44 providers), and the outage notification's ([providers/README.md](providers/README.md#service-status));
- the day's exchange rate from ExchangeRate-API's open access endpoint, only while estimates are shown in a currency other than the dollar ([refresh-and-data.md](refresh-and-data.md#currency));
- the maintainer's note after an update, once per launch while one is due ([update-message.md](update-message.md)).

`NetworkSession.shared` never stores or supplies cookies automatically, including after a proxy change. Each client supplies the session header for its own account and refuses redirects on those requests, including every page of Qoder's credit history. For caller-owned sessions, `configured` preserves the caller's cookie, cache and redirect policies.

Antigravity is the exception: its session reaches the editor's language server at `https://127.0.0.1:<port>` and stays outside `NetworkSession`. Loopback traffic is never sent to the custom proxy. Its `agy` CLI route is a helper process (see below).

## Holding back

`ProxyGuard`, a `URLProtocol`, is the first protocol class of every session `NetworkSession.configured` makes — under every mode, because it reads the setting at each request and a session a caller kept from before a change is held to the new one. It answers only the requests `NetworkSession.refuses` names (System Proxy Only, nothing switched on in macOS, a host that is not this Mac's loopback) and fails them with `URLError(.notConnectedToInternet)`; every other request goes to URLSession untouched. A PAC file that sends a host `DIRECT` is the proxy app's own rule and is followed.

A service reports that failure as unreachable, so while the guard is refusing, `UsageStore` renames an `.unreachable` reading `.systemProxyOff` ("No proxy is switched on in macOS, so Pulse didn't connect."). The ring keeps its last reading, marked stale, by the ordinary cache rule. The alert rules class `.systemProxyOff` as neutral: quitting a proxy app would otherwise announce an outage on every account at once. The Network pane's line under the picker says "macOS has no proxy switched on, so Pulse isn't connecting.", read again every 3 seconds while the pane is open, because the switch changes in another app.

**Not held back:** helper processes and extensions (they inherit what Follow System gives them — a choice, not a gap; switching them over would mean writing macOS's proxy into their environment), sign-in pages drawn in a web view, Sparkle, and the billing reads WorkBuddy's desktop app makes for Pulse over its local channel, which go out through the app's own network settings ([providers/workbuddy.md](providers/workbuddy.md)). **A VPN or a proxy app's TUN mode is not a system proxy**: it switches nothing on in these settings, so under System Proxy Only nothing is sent. Choose Follow System or No Proxy with one.

## Helper processes

A custom HTTP proxy starts `codex app-server`, `arkcli` and Antigravity's `agy` with `HTTP_PROXY` and `HTTPS_PROXY`; SOCKS5 uses `ALL_PROXY`. Each also receives `NO_PROXY=localhost,127.0.0.1,::1`. Conflicting inherited upper- and lower-case proxy variables are removed first. Whether a helper supports SOCKS5 is the helper's decision.

Selecting Follow System or System Proxy Only sets no child environment. This is intentional: a helper launched from Finder or a login item inherits no shell proxy, while one launched from a terminal may. Follow System means preserving that existing behaviour, not manufacturing environment variables from macOS network settings. No Proxy is the opposite: it removes the upper- and lower-case `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY` a helper would otherwise inherit, so a proxy exported in the shell that launched Pulse does not reach it either. An incomplete Custom Proxy draft never reaches a helper; a recovered incomplete manual value follows System Proxy Only and inherits unchanged.

Every helper CLI Pulse starts — `codex app-server`, Kiro's ACP client, `arkcli`, Alibaba's `bl`, Antigravity's `agy` — gets the folder it was found in at the front of `PATH` (`BoundedProcess.environment(leading:over:)`), because an npm-installed CLI is a Node script and a GUI app's `PATH` has no `node` ([providers/codex.md](providers/codex.md#app-server--sigpipe--path)).

Extensions do **not** inherit Pulse's environment under either setting: they get a short list of basics plus whatever proxy variables are in effect, so a custom proxy reaches them, No Proxy leaves them none, and a token exported for another tool does not. [extensions.md](extensions.md)

`UsageStore.settingsChanged` shuts down an existing Codex app server before it queues the new full pass. The next request starts a child with the new environment. `arkcli` and `agy` are already one process per request.

## Updates

Sparkle owns its network session and exposes no public session-configuration or proxy hook. Update checks therefore always follow macOS system proxy settings, regardless of Pulse's Network setting — No Proxy included. Do not imply otherwise in the READMEs or settings copy.
