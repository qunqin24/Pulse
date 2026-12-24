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

## Token spend and currency

Two switches. `localUsage` (saved as `hidesLocalUsage`, on by default) lets the
card and the panel read local records; `tokenSpend` (off by default, and only
with the first) reads every agent's records for the settings page.

- `pulse-spend` reads and adds up: `scan.rs` one agent after the other,
  `summary.rs`, `span.rs`, `activity.rs` and `model_summary.rs` what the page
  shows. A ledger is kept in `spend-<agent>.json` while its store, the prices
  and the time zone are unchanged.
- `pulse-shell/src/service/spend.rs` runs the reads (20 s after the start, then
  every 10 minutes, after 2 while the page is open) and sends the page, built by
  `spend.rs`, as a message of its own that begins `{"spend":`, only while it is
  open. Switching `tokenSpend` off ends the read under way, which then writes
  nothing, and forgets what was in memory. No file is removed.
- Prices are models.dev's, with the user's own over them (`custom prices`, as
  on the Mac). `pulse-engine/src/money.rs` converts estimates to the chosen
  currency; `service/rates.rs` asks for the day's rates only when it is not the
  US dollar.

### Records the tools have deleted

The rules are the Mac's ([token-spend.md](../token-spend.md#history-the-tools-have-deleted)):
Claude Code and Codex file by file in the reader, every other agent but Devin
Desktop as high-water marks in `archive-agent-<agent>.json`
(`pulse-spend/src/archive.rs`), in the Mac's file format. `READINGS` there is
the Mac's `AgentCache.version`; a test holds them together.

- Only a stable read raises the marks. A file that does not parse, is of a later
  format, or is there and cannot be opened is neither used nor written over.
- The card reads through the same function as the page (`scan::agent`), under
  `localUsage`, so it shows and keeps the same history.
- Unlike the Mac, the history is written before the last read's ledger is
  replaced, and that ledger stays when the history cannot be read or written, so
  it can raise the marks later. Its days are ignored when it was cut in another
  time zone. Grok follows `GROK_HOME`.

Tested with made-up stores. The page's C# has not been compiled where it was
written, and none of this has read real records on Windows.

## Who is working

`pulse-shell/src/activity.rs` follows Claude Code and Codex for two things: when
one last wrote something, which paces the automatic refresh, and whether it is
answering, which its ring shows.

- The verdict is the Mac's (`agent_turn.rs` is a port of `AgentActivity.swift`),
  from the last 128 KB of the sessions written in the last five minutes. Only
  the verdict is kept, in memory.
- `win_folder.rs` waits on `ReadDirectoryChangesW`, in the place of FSEvents.
  Windows may report writes to a file that is kept open late, so a session that
  may be in flight is also asked about every two seconds.
- With ring activity off or the rail hidden no session is opened. With a fixed
  interval as well, nothing is looked at.

It has been type-checked for Windows but not run there.

## The robot on a ring

`pulse-robot` is a crate of its own: it is the only part that carries a
JavaScript engine (C code, compiled once), and it needs nothing else of Pulse,
so its rules and its frames are tested without a service.

- `script.rs` runs `Sources/Pulse/Resources/open-bot-avatar.js` and the
  gallery's JSON, both built into the library, in QuickJS (rquickjs 0.8.1,
  no optional features, prebuilt bindings, so no bindgen). The script is
  unchanged; the glue around it is the Mac's without the fur. The runtime has a
  96 MB limit and a ten-second interrupt for one call.
- `rules.rs` is `RobotMood`, `RobotCue`, `RobotFigures`, `RobotAutomatic` and
  `RobotColour`: mood, gesture, phase, figure, colour, size.
- `drawing.rs` and `geometry.rs` turn a frame into shapes (a path, a matrix, a
  fill, stroke or gradient) with path data WPF's `Geometry.Parse` takes. A path
  is sent once and named by number afterwards.
- `stage.rs` asks for frames on its own thread at 30 a second while working,
  thinking or done and 15 otherwise, only for the accounts the window says it
  is showing (`{"do":"robots","ids":[…],"still":…}`), and sends each as
  `{"robot":{…}}` through the callback of `pulse_open`, on that thread. After
  one error it sends `{"robot":{"gone":true}}` and stops.

`pulse-shell/src/service/robot.rs` supplies the facts: the reading, the ring's
tone, `activity.rs` (working, and a turn that ended in the last six seconds),
the store's refresh of one account, and `ResetWatch`. It also makes the rows of
an account's page. The choices are kept per account in `settings.json`
(`robot`, `robotColour`, `robotFigure`). On the C# side `Robot.cs` paints and
`Rail.cs` puts it in place of the icon.

`cargo test --release -p pulse-robot -- --ignored --nocapture` prints what a
frame costs. On an Apple M5: loading 75 ms, a figure's first frame 69 to 167 ms,
later frames 0.3 ms in the middle and 3.4 ms for 99 of 100. Nothing was
measured on Windows, and neither the C# nor the engine's MSVC build has been
compiled where this was written.

## Where the rail goes

`pulse-shell/src/placement.rs` is the Mac's `DockLayout` and `PanelPlacement`:
the measures of the rail, the six places it can have, what a drag lands on, and
where the card opens. It keeps nothing and reads nothing. The window asks it
through `pulse_place`, a call that answers before it returns, at every step of a
drag, and draws what it is told.

- Screens and windows are in pixels, with y downwards. What is on the rail is in
  units, so a rail carried to a screen of another scale stays under the pointer.
- The rail stands in the working area, so a taskbar on the same edge is never
  covered. With snapping off, a free rail may go anywhere on the screen.
- Two pixels are left free at an edge where a taskbar hides itself.

## Shortcuts

`pulse-shell/src/shortcuts.rs` says which key combinations are allowed, how they
are saved and how they are written. The picture carries those to register; the
main window registers them with `RegisterHotKey` and sends back the ids that
Windows refused, which the settings then say. While the settings window records
one, the picture carries none, so that pressing one in use records it.

## Sign-ins read from a browser or a window of Pulse's

Three ways a web session reaches the core; all keep only what
`pulse_providers::browser_sessions` names for that provider, and none of it is
sent back to a window.

- **Pasted** into the key field.
- **Read from an installed browser** (`pulse-host/src/browsers`): Firefox's
  cookies, the `v10`/`v11` cookies of Chromium browsers, and Chromium's
  `localStorage`. Cookies bound to the browser itself (`v20`) are not opened.
- **Sign in…**, a window of the settings program with WebView2
  (`windows/PulseSettings/SignInWindow.cs`, `pulse-shell/src/service/web_sign_in.rs`).
  - It opens only when pressed, on the page `sign_in_page` gives, and shows the
    address without its query. It follows `https` addresses only, and saves no
    passwords, downloads nothing and opens no other app.
  - Its profile is made under `%LOCALAPPDATA%\Pulse\WebSignIn` for that one
    window, cleared and deleted when it closes; one left behind is deleted the
    next time the settings window or a sign-in opens.
  - On **Save sign-in** the cookies of the provider's host, or the named
    `localStorage` values of its origin, go to the core with the `webSignIn`
    command and are saved as a pasted cookie is.
  - Offered for every provider whose session is saved from a browser, except T3
    Chat, whose sign-in has not been shown to offer anything but Google. Devin is
    read at every refresh and is not saved, so it has no window. Google
    [refuses sign-ins in embedded browsers](https://developers.googleblog.com/upcoming-security-changes-to-googles-oauth-20-authorization-endpoint-in-embedded-webviews/),
    so an account reached only that way has to be read from a browser or pasted.
    Pulse does not disguise the window as another browser.
  - No NuGet package was added: the Windows App SDK brings WebView2. The WebView2
    Runtime has to be on the PC; without it the window says so.
  - **Not tried on Windows, and the C# has not been compiled.** No provider has
    been signed in to through it, so which sign-ins work inside it is unknown.

## Logins borrowed from desktop apps

`pulse-host/src/app_logins.rs` reads two apps' own logins, at every refresh, for
the first account only, and saves neither:

- **The Cursor editor (Grok Build)**, for Cursor, and for Grok Bot when it has no
  login of its own.
- **The Claude desktop app**, for Claude Code's "Desktop App" source, and in
  Automatic when the command line's login is missing or has run out, whoever it
  belongs to.

Both apps seal values as Chromium browsers do, so the same code opens them, with
the same limit: nothing marked `v20`. The places and the forms are those
[Win-CodexBar](https://github.com/nesszer/Win-CodexBar) reads; no code was taken.
Tested with made-up data only, never on a Windows PC with either app.

## Not there yet

- The robot's fluffy material, which the Mac draws with a Metal renderer.
- Local files whose Windows place no source confirms, and none of the places
  has been checked on a Windows machine: see [windows-paths.md](windows-paths.md).
- The reason shown when System Proxy Only holds a request back
  (`systemProxyOff`); it reads as unreachable for now.
- Placement, the shortcuts and the working mark have not been tried on a Windows
  machine. What the core decides about them is tested; the C# has not been
  compiled where it was written.
