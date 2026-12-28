# 連携

Pulse の値は Raycast、tmux、sketchybar、シェルのプロンプトに表示でき、リンクから特定のアカウントを開くこともできます。このページでは各設定を説明します。

どの連携も [`Pulse --json`](command-line.md) を呼び出し、保存された値を読みます。プロバイダには接続せず、認証情報も開きません。値を新しく保つには Pulse を起動しておいてください。対象はパネルに表示されるアカウントだけです。

## ファイルを書き出す

1. 「設定 → **開発者向け連携**」を開きます。
2. **連携ファイルを書き出す…** をクリックし、フォルダを選びます。

その中に `Pulse Integrations` フォルダができます。以下の例は「ダウンロード」フォルダにあるものとします。

スクリプトでは、値がない場合は `—`、推定のパーセントは `≈`、30 分より古い値は `(old)` と表示します。

## Raycast

Raycast と Node.js 22.18 以降（または現行の LTS）が必要です。書き出しただけでは拡張機能は入りません。

```bash
cd "$HOME/Downloads/Pulse Integrations/raycast"
npm ci
npm run dev
```

その後、Raycast で **Show AI Usage** を検索します。各アカウントのすべての上限とリセット時刻が並びます。Return で Pulse のアカウントを開き、Command-R で保存された値を読み直します。

Pulse が `/Applications` にない場合は、拡張機能の **Pulse Executable** の設定に `Pulse.app/Contents/MacOS/Pulse` で終わるフルパスを引用符なしで入力します。

## シェルと tmux

スクリプトには `jq` が必要です（`brew install jq`）。

```bash
/bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
```

| 変数 | 初期値 | 意味 |
| --- | --- | --- |
| `PULSE_BIN` | `/Applications/Pulse.app/Contents/MacOS/Pulse`、次に `~/Applications` | Pulse の場所 |
| `PULSE_ACCOUNT` | すべてのアカウント | 1 つのアカウントの ID |
| `PULSE_MAX_AGE` | `1800` | この秒数を超えると `(old)` |

アカウント ID の一覧：

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json | jq -r '.accounts[] | [.id, .label] | @tsv'
```

tmux では次を `~/.tmux.conf` に追加し、`tmux source-file ~/.tmux.conf` を実行します。

```tmux
set -g status-interval 60
set -g status-right '#(PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh" --tmux)'
```

zsh の右プロンプトは、次を `~/.zshrc` に追加します。既存の `RPROMPT` は置き換わります。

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

`pulse-sketchybar.sh` を `pulse-status.sh` と同じ場所に置き、`sketchybarrc` に追加します。

```bash
sketchybar --add item pulse right \
  --set pulse update_freq=60 \
    script="PULSE_ACCOUNT=claudeCode /bin/bash \"$HOME/Downloads/Pulse Integrations/pulse-sketchybar.sh\"" \
    click_script="open 'pulse://account/claudeCode'"
```

別のアカウントにするには、`PULSE_ACCOUNT` とリンクの両方を変えます。

## アカウントのリンク

**開発者向け連携** で **アカウント** を選び、**リンクをコピー** か **コマンドをコピー** をクリックします。

```bash
open 'pulse://settings'
open 'pulse://integrations'
open 'pulse://account/codex'
```

追加アカウントの ID の `#` は `%23` と書くため、リンクはコピーして使ってください。リンクは設定を開くだけで、何も変更しません。クエリやフラグメントのあるリンクは拒否します。`pulse` のリンク形式は、App をインストールしたあとで使えます。
