# Integrations

Pulse can show its readings in Raycast, tmux, sketchybar and your shell prompt, and other apps can open an account with a link. This page covers setting each one up.

Every integration runs [`Pulse --json`](command-line.md), which reads saved readings. It does not contact services or open credentials. Keep Pulse running so the figures stay current. Only accounts shown in the panel are included.

## Export the files

1. Open Settings → **Developer integrations**.
2. Click **Export integration files…** and choose a folder.

Pulse creates a folder named `Pulse Integrations` there. The examples below assume it is in Downloads.

A missing figure shows as `—`, an inferred percentage is marked `≈`, and a reading at least 30 minutes old is marked `(old)` by the scripts.

## Raycast

Raycast and Node.js 22.18 or newer (or a current LTS) are required. Exporting does not install the extension by itself.

```bash
cd "$HOME/Downloads/Pulse Integrations/raycast"
npm ci
npm run dev
```

Then search Raycast for **Show AI Usage**. It lists accounts with every limit and reset time. Return opens the account in Pulse, and Command-R reads the saved figures again.

If Pulse is not in `/Applications`, set the extension's **Pulse Executable** preference to the full path ending in `Pulse.app/Contents/MacOS/Pulse`, without quotes.

## Shell and tmux

The scripts need `jq` (`brew install jq`).

```bash
/bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
```

| Variable | Default | Meaning |
| --- | --- | --- |
| `PULSE_BIN` | `/Applications/Pulse.app/Contents/MacOS/Pulse`, then `~/Applications` | Path to Pulse |
| `PULSE_ACCOUNT` | All accounts | One account id |
| `PULSE_MAX_AGE` | `1800` | Seconds before `(old)` is added |

To list account ids:

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json | jq -r '.accounts[] | [.id, .label] | @tsv'
```

For tmux, add this to `~/.tmux.conf`, then run `tmux source-file ~/.tmux.conf`:

```tmux
set -g status-interval 60
set -g status-right '#(PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh" --tmux)'
```

For the right-hand prompt in zsh, add this to `~/.zshrc`. It replaces any existing `RPROMPT`.

```zsh
function pulse_precmd() {
  local value
  value=$(PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh") || value='Pulse —'
  RPROMPT="${value//\%/%%}"
}
autoload -Uz add-zsh-hook
add-zsh-hook precmd pulse_precmd
```

## sketchybar

Keep `pulse-sketchybar.sh` beside `pulse-status.sh`, and add to `sketchybarrc`:

```bash
sketchybar --add item pulse right \
  --set pulse update_freq=60 \
    script="PULSE_ACCOUNT=claudeCode /bin/bash \"$HOME/Downloads/Pulse Integrations/pulse-sketchybar.sh\"" \
    click_script="open 'pulse://account/claudeCode'"
```

To show another account, change both `PULSE_ACCOUNT` and the link.

## Account links

Under **Developer integrations**, choose an **Account** and use **Copy link** or **Copy command**.

```bash
open 'pulse://settings'
open 'pulse://integrations'
open 'pulse://account/codex'
```

For an added account the `#` in its id is written `%23`, so use the copied link. Links only open Settings. They cannot change anything, and links with a query or fragment are rejected. The `pulse` scheme works once the app has been installed.
