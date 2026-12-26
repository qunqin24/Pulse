# 연동

Pulse의 값은 Raycast, tmux, sketchybar, 셸 프롬프트에 표시할 수 있고, 링크로 특정 계정을 열 수도 있습니다. 이 페이지에서 각각의 설정을 설명합니다.

모든 연동은 [`Pulse --json`](command-line.md)을 호출해 저장된 값을 읽습니다. 제공업체에 연결하지 않고 인증 정보도 열지 않습니다. 값을 최신으로 유지하려면 Pulse를 실행해 두세요. 패널에 표시되는 계정만 포함됩니다.

## 파일 내보내기

1. “설정 → **개발자 연동**”을 엽니다.
2. **연동 파일 내보내기…**를 클릭하고 폴더를 고릅니다.

그 안에 `Pulse Integrations` 폴더가 만들어집니다. 아래 예는 이 폴더가 “다운로드”에 있다고 가정합니다.

스크립트에서 값이 없으면 `—`, 추정 백분율은 `≈`, 30분보다 오래된 값은 `(old)`로 표시합니다.

## Raycast

Raycast와 Node.js 22.18 이상(또는 현재 LTS)이 필요합니다. 내보내기만으로는 확장이 설치되지 않습니다.

```bash
cd "$HOME/Downloads/Pulse Integrations/raycast"
npm ci
npm run dev
```

그런 다음 Raycast에서 **Show AI Usage**를 검색합니다. 계정의 모든 한도와 초기화 시각이 나옵니다. Return은 Pulse에서 계정을 열고, Command-R은 저장된 값을 다시 읽습니다.

Pulse가 `/Applications`에 없다면 확장의 **Pulse Executable** 설정에 `Pulse.app/Contents/MacOS/Pulse`로 끝나는 전체 경로를 따옴표 없이 입력하세요.

## 셸과 tmux

스크립트에는 `jq`가 필요합니다(`brew install jq`).

```bash
/bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
```

| 변수 | 기본값 | 의미 |
| --- | --- | --- |
| `PULSE_BIN` | `/Applications/Pulse.app/Contents/MacOS/Pulse`, 다음으로 `~/Applications` | Pulse 위치 |
| `PULSE_ACCOUNT` | 모든 계정 | 계정 하나의 ID |
| `PULSE_MAX_AGE` | `1800` | 이 초를 넘으면 `(old)` |

계정 ID 목록:

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json | jq -r '.accounts[] | [.id, .label] | @tsv'
```

tmux는 다음을 `~/.tmux.conf`에 추가하고 `tmux source-file ~/.tmux.conf`를 실행합니다.

```tmux
set -g status-interval 60
set -g status-right '#(PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh" --tmux)'
```

zsh 오른쪽 프롬프트는 다음을 `~/.zshrc`에 추가합니다. 기존 `RPROMPT`는 대체됩니다.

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

`pulse-sketchybar.sh`를 `pulse-status.sh` 옆에 두고 `sketchybarrc`에 추가합니다.

```bash
sketchybar --add item pulse right \
  --set pulse update_freq=60 \
    script="PULSE_ACCOUNT=claudeCode /bin/bash \"$HOME/Downloads/Pulse Integrations/pulse-sketchybar.sh\"" \
    click_script="open 'pulse://account/claudeCode'"
```

다른 계정을 표시하려면 `PULSE_ACCOUNT`와 링크를 모두 바꾸세요.

## 계정 링크

**개발자 연동**에서 **계정**을 고른 뒤 **링크 복사**나 **명령 복사**를 클릭합니다.

```bash
open 'pulse://settings'
open 'pulse://integrations'
open 'pulse://account/codex'
```

추가 계정 ID의 `#`는 `%23`으로 써야 하므로 링크를 복사해 사용하세요. 링크는 설정을 열기만 하며 아무것도 바꾸지 않습니다. 쿼리나 프래그먼트가 있는 링크는 거부합니다. `pulse` 링크 형식은 앱을 설치한 뒤에 사용할 수 있습니다.
