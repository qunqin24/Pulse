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

## Not there yet

- Antigravity's `agy` is withheld: nothing verified stops it from opening a
  browser sign-in on Windows. Its desktop route needs `ps` and `lsof`.
- Local files whose Windows place no source confirms, and none of the places
  has been checked on a Windows machine: see [windows-paths.md](windows-paths.md).
- Browser cookies, sign-in windows and the desktop readings Swift supplies.
- The reason shown when System Proxy Only holds a request back
  (`systemProxyOff`); it reads as unreachable for now.
