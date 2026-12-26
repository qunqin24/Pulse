# Интеграции

Данные Pulse можно выводить в Raycast, tmux, sketchybar и приглашении оболочки, а по ссылке открыть конкретный аккаунт. Здесь описана настройка каждого варианта.

Все они вызывают [`Pulse --json`](command-line.md) и читают сохранённые данные: без соединения с сервисами и без доступа к учётным данным. Чтобы данные оставались свежими, Pulse должен быть запущен. Учитываются только аккаунты, показанные на панели.

## Экспорт файлов

1. Откройте «Настройки → **Интеграции для разработчиков**».
2. Нажмите **Экспортировать файлы интеграции…** и выберите папку.

Pulse создаст в ней папку `Pulse Integrations`. В примерах ниже она лежит в «Загрузках».

В скриптах отсутствие данных обозначается `—`, оценочный процент — `≈`, данные старше 30 минут — `(old)`.

## Raycast

Нужны Raycast и Node.js 22.18 или новее (или текущий LTS). Экспорт сам по себе расширение не устанавливает.

```bash
cd "$HOME/Downloads/Pulse Integrations/raycast"
npm ci
npm run dev
```

Затем найдите в Raycast команду **Show AI Usage**. Она перечисляет все лимиты и сбросы каждого аккаунта. Return открывает аккаунт в Pulse, Command-R перечитывает сохранённые данные.

Если Pulse не в `/Applications`, укажите в настройке расширения **Pulse Executable** полный путь, заканчивающийся на `Pulse.app/Contents/MacOS/Pulse`, без кавычек.

## Оболочка и tmux

Скриптам нужен `jq` (`brew install jq`).

```bash
/bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh"
```

| Переменная | По умолчанию | Значение |
| --- | --- | --- |
| `PULSE_BIN` | `/Applications/Pulse.app/Contents/MacOS/Pulse`, затем `~/Applications` | Где находится Pulse |
| `PULSE_ACCOUNT` | все аккаунты | Идентификатор одного аккаунта |
| `PULSE_MAX_AGE` | `1800` | Старше стольких секунд — `(old)` |

Список идентификаторов:

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json | jq -r '.accounts[] | [.id, .label] | @tsv'
```

Для tmux добавьте в `~/.tmux.conf` и выполните `tmux source-file ~/.tmux.conf`:

```tmux
set -g status-interval 60
set -g status-right '#(PULSE_ACCOUNT=claudeCode /bin/bash "$HOME/Downloads/Pulse Integrations/pulse-status.sh" --tmux)'
```

Для правого приглашения zsh добавьте в `~/.zshrc` (это заменит прежний `RPROMPT`):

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

Положите `pulse-sketchybar.sh` рядом с `pulse-status.sh` и добавьте в `sketchybarrc`:

```bash
sketchybar --add item pulse right \
  --set pulse update_freq=60 \
    script="PULSE_ACCOUNT=claudeCode /bin/bash \"$HOME/Downloads/Pulse Integrations/pulse-sketchybar.sh\"" \
    click_script="open 'pulse://account/claudeCode'"
```

Для другого аккаунта измените и `PULSE_ACCOUNT`, и ссылку.

## Ссылки на аккаунты

В разделе **Интеграции для разработчиков** выберите **Аккаунт** и нажмите **Скопировать ссылку** или **Скопировать команду**.

```bash
open 'pulse://settings'
open 'pulse://integrations'
open 'pulse://account/codex'
```

Знак `#` в идентификаторе добавленного аккаунта пишется как `%23`, поэтому копируйте ссылку. Ссылка только открывает настройки и ничего не меняет; ссылки с параметрами или фрагментом отклоняются. Схема `pulse` работает после установки приложения.
