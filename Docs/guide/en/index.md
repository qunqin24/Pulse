# Getting started

Pulse is a free, open-source macOS app that shows how much of your AI coding limits you have used. This page covers installing it, adding your first service and reading what appears.

## Requirements

- macOS 14 Sonoma or newer, on Apple silicon or Intel.
- An account with at least one of the services Pulse supports. Pulse has no account of its own.

## Install Pulse

1. Download the latest `Pulse-x.y.z.dmg` from [Releases](https://github.com/qunqin24/Pulse/releases/latest).
2. Open the disk image and drag **Pulse** into Applications.
3. Open Pulse. macOS may block it, because Pulse is not signed with an Apple Developer certificate. Dismiss the alert.
4. Go to System Settings → Privacy & Security and click **Open Anyway**.

Instead of step 4, you can run this command in Terminal:

```bash
xattr -cr /Applications/Pulse.app
```

## Choose your services

On first opening, Pulse shows **Choose services to monitor**. Every box starts unchecked. Each service states what Pulse will read for it, and services found on this Mac are marked **Detected on this Mac**.

1. Check the services you use, or click **Select services ready to use**, which checks those found on this Mac that need no key or sign-in from you.
2. Click **Done**. Pulse reads logins and usage only after this, and the window shows which edge of the screen the panel is on.

If you close the window instead, nothing is monitored. You can switch a service on later in Settings, or choose **Choose services to start monitoring…** from the menu bar menu. After an update that adds services Pulse finds on your Mac, it offers them once; your existing choices stay as they are.

Some services need a key or a sign-in before they can report anything. See [Services and accounts](accounts.md).

If you use Claude Code, Pulse asks once whether to connect Claude Code's status line, when you open Settings after the saved login has expired. This keeps usage current after the saved login expires, and edits `~/.claude/settings.json`. You can decline and connect it later in Settings. macOS may separately ask for Keychain access for the Claude desktop app's session.

## Read a ring and its card

Each account is a ring on the floating panel, which sits at the right edge of the screen at first. The ring shows how much of one limit is used; by default this is the limit used most.

- Green means there is room, amber means more than half is used, red means the warning level (75% by default) has been passed, and deep red means the limit is spent.
- Point at a ring to open its card, which lists every limit the service reports and when each one resets.
- Click a ring to read that account again.

![The floating panel with a card open](../../images/panel.png)

The panel folds into a thin line while docked to an edge and not in use. Point at the line to open it again.

## Open Settings

Click the Pulse icon in the menu bar and choose **Settings…**. If the menu bar is crowded, right-click the floating panel instead. Opening Pulse again from Applications also opens Settings.

## Where to go next

- [The floating panel](panel.md): position, size, colours and what the card shows.
- [Services and accounts](accounts.md): connecting services and adding accounts.
- [Menu bar](menu-bar.md): usage beside the menu bar icon.
- [Notifications](notifications.md): being told before a limit runs out.
- [Troubleshooting](troubleshooting.md): when a service cannot be read.
