# 整合

Pulse 的讀數可以顯示在 Raycast、tmux、sketchybar 和 shell 提示字元中，其他 App 也能透過連結打開某個帳號。本頁說明各項的設定方法。

所有整合都呼叫 [`Pulse --json`](command-line.md)，讀取已儲存的讀數，不連接服務商，也不打開憑證。請保持 Pulse 執行，資料才會更新。只包含面板上顯示的帳號。

## 匯出檔案

1. 打開「設定 → **開發者整合**」。
2. 按一下 **匯出整合檔案…**，選擇一個資料夾。

Pulse 會在其中建立 `Pulse Integrations` 資料夾。下面的範例假設它位於「下載項目」資料夾。

指令碼中，沒有讀數顯示為 `—`，推算的百分比標示 `≈`，超過 30 分鐘的讀數標示 `(old)`。

## Raycast

需要 Raycast 和 Node.js 22.18 或以上版本（或目前的 LTS 版本）。匯出檔案並不會自動安裝擴充功能。

```bash
cd "$HOME/Downloads/Pulse Integrations/raycast"
npm ci
npm run dev
```

接著在 Raycast 中搜尋 **Show AI Usage**。它列出各帳號的所有額度與重設時間。按 Return 在 Pulse 中打開帳號，按 Command-R 重新讀取已儲存的資料。

Pulse 不在 `/Applications` 時，請在擴充功能的 **Pulse Executable** 偏好中填入以 `Pulse.app/Contents/MacOS/Pulse` 結尾的完整路徑，不要加引號。

## Shell 與 tmux

指令碼需要 `jq`（`brew install jq`）。

```bash
/bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
```

| 變數 | 預設值 | 意義 |
| --- | --- | --- |
| `PULSE_BIN` | `/Applications/Pulse.app/Contents/MacOS/Pulse`，其次 `~/Applications` | Pulse 的路徑 |
| `PULSE_ACCOUNT` | 所有帳號 | 某個帳號的 ID |
| `PULSE_MAX_AGE` | `1800` | 超過幾秒後加上 `(old)` |

列出帳號 ID：

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json | jq -r '.accounts[] | [.id, .label] | @tsv'
```

tmux：在 `~/.tmux.conf` 中加入下列內容，然後執行 `tmux source-file ~/.tmux.conf`。

```tmux
set -g status-interval 60
set -g status-right '#(PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh" --tmux)'
```

zsh 右側提示字元：在 `~/.zshrc` 中加入下列內容。它會覆蓋原有的 `RPROMPT`。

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

把 `pulse-sketchybar.sh` 和 `pulse-status.sh` 放在一起，在 `sketchybarrc` 中加入：

```bash
sketchybar --add item pulse right \
  --set pulse update_freq=60 \
    script="PULSE_ACCOUNT=claudeCode /bin/bash \"$HOME/Downloads/Pulse Integrations/pulse-sketchybar.sh\"" \
    click_script="open 'pulse://account/claudeCode'"
```

要顯示其他帳號，請同時修改 `PULSE_ACCOUNT` 和連結。

## 帳號連結

在 **開發者整合** 中選擇 **帳號**，然後按一下 **複製連結** 或 **複製指令**。

```bash
open 'pulse://settings'
open 'pulse://integrations'
open 'pulse://account/codex'
```

新增帳號 ID 中的 `#` 需寫作 `%23`，建議直接複製連結。連結只能打開設定，不能更改任何內容；帶查詢參數或片段的連結會被拒絕。安裝 App 後 `pulse` 連結格式才可使用。
