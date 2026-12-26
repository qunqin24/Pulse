# Notifications

Pulse can send a macOS notification when something needs your attention while you are doing something else. Every notification is off until you switch it on.

## Switch notifications on

Open Settings → **Notifications**. macOS asks for permission the first time you switch one on. **Send**, beside **Test notification**, sends one immediately.

## What Pulse can tell you

| Setting | When it is sent |
| --- | --- |
| **Warn at** (75%, 80%, 90% or 95%) | A limit passes that share, and again when the service says it is spent. |
| **When a limit comes back** | A limit you were warned about has reset. It needs **Warn at**. |
| **When a reading stops arriving** | Several checks in a row have failed, so the panel is showing older figures. |
| **Before a weekly limit resets** | 1 day and 1 hour before Codex's weekly limit resets, if some of it is left. |
| **Before a limit reset credit expires** | 1 day and 1 hour before each Codex limit reset credit expires. |
| **When a service is down** | The service's own status page reports a problem with what your account uses, or that it is over. |
| **When a recap is ready** | In the first three days of a month, for the month before. It needs local usage records. |

Two more are set elsewhere:

- **Warn below**, on an account that reports a prepaid balance: one notification when the balance falls under your figure.
- [Window starter](window-starter.md): one notification when starting a window fails.

## When nothing is sent

- Each event is announced once. A limit is announced again after it resets and fills again.
- A limit already past the line when you switch this on is announced straight away.
- Only current readings count. An old saved figure does not trigger a warning.
- A balance is never announced as reset.
- Claude Code's status line writes only while Claude Code runs, so its silence is not a failure.
- A setup step that is still to be done, such as a missing key or an app that is not open, is not a failure.
- Service status is checked every five minutes, only for services that are switched on and have a readable status page. Planned maintenance is not an outage.
- Pulse must be running.

## Silence notifications

All notifications use the default sound. To mute them, open System Settings → Notifications → Pulse and turn off the sound, or turn notifications off there entirely. macOS Focus modes also apply.

Clicking a notification opens Settings. Clicking a recap notification opens that month's recap.
