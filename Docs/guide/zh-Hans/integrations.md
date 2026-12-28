# 集成

Pulse 的读数可以显示在 Raycast、tmux、sketchybar 和 shell 提示符中，其他应用也可以通过链接打开某个账号。本页说明各项的配置方法。

所有集成都调用 [`Pulse --json`](command-line.md)，读取已保存的读数，不访问服务商，也不打开凭据。请保持 Pulse 运行，数据才会更新。只包含面板上显示的账号。

## 导出文件

1. 打开「设置 → **开发者集成**」。
2. 点击 **导出集成文件…**，选择一个文件夹。

Pulse 会在其中创建 `Pulse Integrations` 文件夹。下面的示例假定它位于「下载」文件夹。

脚本中，没有读数显示为 `—`，推算的百分比标有 `≈`，超过 30 分钟的读数标有 `(old)`。

## Raycast

需要 Raycast 和 Node.js 22.18 或更高版本（或当前的 LTS 版本）。导出文件并不会自动安装扩展。

```bash
cd "$HOME/Downloads/Pulse Integrations/raycast"
npm ci
npm run dev
```

然后在 Raycast 中搜索 **Show AI Usage**。它列出各账号的全部限额和重置时间。按回车在 Pulse 中打开账号，按 Command-R 重新读取已保存的数据。

Pulse 不在 `/Applications` 时，请在扩展的 **Pulse Executable** 偏好中填写以 `Pulse.app/Contents/MacOS/Pulse` 结尾的完整路径，不要加引号。

## Shell 与 tmux

脚本需要 `jq`（`brew install jq`）。

```bash
/bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
```

| 变量 | 默认值 | 含义 |
| --- | --- | --- |
| `PULSE_BIN` | `/Applications/Pulse.app/Contents/MacOS/Pulse`，其次 `~/Applications` | Pulse 的路径 |
| `PULSE_ACCOUNT` | 所有账号 | 某个账号的 ID |
| `PULSE_MAX_AGE` | `1800` | 超过多少秒后添加 `(old)` |

列出账号 ID：

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json | jq -r '.accounts[] | [.id, .label] | @tsv'
```

tmux：在 `~/.tmux.conf` 中加入以下内容，然后运行 `tmux source-file ~/.tmux.conf`。

```tmux
set -g status-interval 60
set -g status-right '#(PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh" --tmux)'
```

zsh 右侧提示符：在 `~/.zshrc` 中加入以下内容。它会覆盖原有的 `RPROMPT`。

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

把 `pulse-sketchybar.sh` 与 `pulse-status.sh` 放在一起，在 `sketchybarrc` 中加入：

```bash
sketchybar --add item pulse right \
  --set pulse update_freq=60 \
    script="PULSE_ACCOUNT=claudeCode /bin/bash \"$HOME/Downloads/Pulse Integrations/pulse-sketchybar.sh\"" \
    click_script="open 'pulse://account/claudeCode'"
```

要显示其他账号，请同时修改 `PULSE_ACCOUNT` 和链接。

## 账号链接

在 **开发者集成** 中选择 **账号**，然后点击 **复制链接** 或 **复制命令**。

```bash
open 'pulse://settings'
open 'pulse://integrations'
open 'pulse://account/codex'
```

添加的账号 ID 中的 `#` 需写作 `%23`，建议直接复制链接。链接只能打开设置，不能更改任何内容；带查询参数或片段的链接会被拒绝。安装应用后 `pulse` 链接方案才可用。
