# The Windows host

What a Windows Pulse runs on below its window. `core/crates/pulse-native` holds
the live platform (network and proxy, sealed keys and logins, Pulse's own files,
command-line tools) and `core/crates/pulse-host` puts it together with the
providers. `core/crates/pulse-shell` keeps the readings current and tells the
window what to show; the window itself is in
[windows-shell.md](../windows-shell.md) (Chinese). The Mac app uses none of them.

## Trying a provider

```powershell
cd core
cargo build
.\target\debug\pulse-core.exe key set deepSeek
.\target\debug\pulse-core.exe read deepSeek
.\target\debug\pulse-core.exe key remove deepSeek
```

`key set` asks for the key without showing it, or reads it from standard input;
never put it on the command line. `read` prints figures and states only, no text
from the provider, so its output is safe to share. It takes `--source <route>`
and, for a self-hosted gateway, `--address <url>`.

Pulse's data is in `%LOCALAPPDATA%\Pulse`; `PULSE_CORE_DATA` (an absolute path)
moves it for a test. On a Mac the same commands use `Pulse Core Preview`, never
the app's folder, and cannot save a key.

## Rules

- `keys.dat` and `accounts.dat` are sealed with DPAPI for the current user. There
  is no fallback that stores a value in the clear.
- A settings file that cannot be read counts as System Proxy Only, so nothing
  goes out directly by accident, and is copied aside before it is replaced.
- Only the fixed read-only commands in `processes.rs` can be launched, each in a
  job object that ends its whole process tree.
- `unsafe` is allowed only in the `win_*.rs` files of `pulse-native` and in
  `pulse-shell/src/ffi.rs`, the C interface.
- A key reaches the core as one command and is never sent back: the window is
  told only that one is saved.
- A path that is matched, split, sorted by, or kept in a key or an id goes
  through `pulse_platform::path_text`, which writes `C:/Users/me` on Windows and
  leaves Mac paths alone. A path read from a tool's log goes through `slashed`.
  `to_string_lossy` keeps `\`, and then nothing matches.

## Signing in

`pulse-native/src/logins` ports the Mac's sign-ins: the browser redirect for
Claude Code, the device codes of Codex, Grok and GitHub, and Cursor's page for
Grok Bot. The parameters are in
[authentication.md](../providers/authentication.md); change them in both places.

- A sign-in is one future over `Env.http` and the clock. Dropping it cancels it
  and closes its port. It keeps nothing: `pulse-host` stores what it returns.
- The redirect listens on 127.0.0.1 only, for one answer with the right state,
  for five minutes at most.
- The browser is opened by `ShellExecuteW` (`win_open.rs`), with an `https`
  address and nothing else, because the same call starts programs.
- `logins::current` renews a login a minute before it expires, through the
  store's compare-and-set. Only a refused renewal reads as signed out.
- An error shows the service's own words, except when they repeat something that
  was sent.

No real sign-in has been completed with this code, and `win_open.rs` has been
type-checked for Windows but not run there.

## Diagnostics, status pages and curves

- `Host::read_over` reads an account through another `Http`. `pulse-shell` gives
  it `pulse_engine::recorded_http`, which keeps the servers' replies through
  `response_log`, the one place that hides credentials. Never record a reply in
  any other way, and never write one to a file or a log. Renewing Pulse's own
  login goes around it.
- Replies leave the core only for the page that is open, after the user opened
  them (`service/insight.rs`). A test sends made-up keys, cookies and tokens to a
  server that echoes them, and looks for them in everything the shell says.
- `service_history` reads a status page with its days, only while somebody looks
  at it. `service_status` is the smaller read behind the outage notification.
  No figure in either is Pulse's.
- `quota_history` is written to `quota-history.json` after each new reading, in
  the Mac's format.

Tested on a Mac with made-up data and the Mac's fixtures. No real reply has been
through it on Windows.

## Not there yet

- Antigravity's `agy` is withheld: nothing verified stops it from opening a
  browser sign-in on Windows. Its desktop route needs `ps` and `lsof`.
- Local files whose Windows place no source confirms, and none of the places
  has been checked on a Windows machine: see [windows-paths.md](windows-paths.md).
- Browser cookies, JetBrains' sign-in and the desktop readings Swift supplies,
  among them the Grok Build app's login for Grok Bot.
- The reason shown when System Proxy Only holds a request back
  (`systemProxyOff`); it reads as unreachable for now.
