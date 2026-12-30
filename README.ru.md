<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="Docs/images/pulse-dark.webp">
    <img src="Docs/images/pulse-light.webp" width="100%" alt="Pulse">
  </picture>
</h1>

<p align="center">
  <sub><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-Hant.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <b>Русский</b></sub>
</p>

<p align="center">
  <b>Лимиты ИИ-помощников для кода — у края экрана</b><br>
  Наведите указатель на кольцо Claude Code, Codex или Grok Build, чтобы узнать остаток лимита и время сброса.
</p>

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/badge/macOS-C6F135?style=for-the-badge&logo=apple&logoColor=171719" alt="Скачать Pulse для macOS"></a>
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="https://img.shields.io/badge/Windows%20%28preview%29-25262A?style=for-the-badge" alt="Скачать предварительную версию Pulse для Windows"></a>
</p>

<p align="center">
  <a href="https://qunqin24.github.io/Pulse/ru/">Демо</a> · <a href="#установка">Установка</a> · <a href="#основные-возможности">Возможности</a> · <a href="#поддерживаемые-сервисы-и-способы-чтения">87 сервисов</a> · <a href="#конфиденциальность-и-безопасность">Приватность</a>
</p>

<p align="center">
  <img src="Docs/images/rings.png" width="800" alt="Кольца на тёмной панели: малый расход и близость к лимиту, остаток, часы окна, второй лимит, точка работы и роботы">
</p>

<p align="center">
  Pulse — бесплатное приложение с открытым исходным кодом. Оно подключается напрямую к выбранным сервисам. Аккаунт Pulse не нужен.
</p>

## Установка

### macOS 14 Sonoma или новее · Apple Silicon и Intel

1. Скачайте последний **`Pulse-x.y.z.dmg`** со страницы [Releases](https://github.com/qunqin24/Pulse/releases/latest).
2. Откройте образ диска и перетащите **Pulse** в папку `Программы`.
3. При первом запуске выберите сервисы, которые нужно отслеживать. Сначала ни один не отмечен; Pulse читает их учётные данные и проверяет расход только после того, как вы нажмёте **Готово**. Если закрыть окно выбора, отслеживание останется выключенным; включить сервис можно и в настройках. При обновлении ваш выбор сохраняется, а о новых сервисах, найденных на вашем Mac, Pulse спросит один раз.
4. Pulse живёт в строке меню. Если в ней тесно, щёлкните правой кнопкой по плавающей ленте — или по свёрнутой полоске — и выберите **Настройки…**; можно также назначить глобальное сочетание клавиш в **Настройки › Основные › Сочетания клавиш**.

> [!NOTE]
> **Первый запуск и Gatekeeper**:<br>
> Pulse — проект с открытым исходным кодом без сертификата разработчика Apple. При первом запуске macOS может заблокировать приложение:
> - **Способ 1 (интерфейс)**: запустите Pulse, закройте предупреждение, откройте **Системные настройки → Конфиденциальность и безопасность** и нажмите **Всё равно открыть**.
> - **Способ 2 (Терминал)**:
>   ```bash
>   xattr -cr /Applications/Pulse.app
>   ```
>   *Обновления приходят внутри приложения через Sparkle. После обновления macOS может снова запросить доступ к связке ключей браузера.*

### Windows (предварительная версия)

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="Sources/Pulse/Resources/windows-poster-ru.webp" width="620" alt="Pulse в Windows: кольца расхода у края экрана и одна открытая карточка"></a>
</p>

Те же кольца расхода, лимиты всех сервисов, расход токенов и отчёты для 64-разрядных Windows 10 (версии 1809 и новее) и Windows 11.

1. Скачайте **`Pulse-Windows-…-x64-Setup.exe`** на [странице предварительных версий](https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue) и запустите; права администратора не нужны. Есть и портативная версия без установки.
2. У установщика нет цифровой подписи, поэтому Windows покажет окно «Система Windows защитила ваш компьютер»: нажмите **Подробнее**, затем **Выполнить в любом случае**. Если в Windows 11 включено интеллектуальное управление приложениями, Pulse будет заблокирован.
3. О проблемах сообщайте в [#98](https://github.com/qunqin24/Pulse/issues/98).

## Основные возможности

Можно пользоваться плавающей панелью или оставить только значок в строке меню. Панель написана на SwiftUI и поддерживает Liquid Glass в macOS 26.

### Кольца с первого взгляда

- **Цвет следует за расходом** — от зелёного через жёлтый к красному или свой цвет для каждого аккаунта.
- **Использовано или осталось** — `использовано 75%` или `осталось 25%`, с дополнительной дугой времени: какая часть окна уже прошла.
- **Активность в реальном времени** — вращающаяся точка, пока агент работает, и по желанию робот, который реагирует на каждый аккаунт; его облик — один из 23 из Open Bot Avatar от Dominik Scholz, гладкий или пушистый.

<p align="center">
  <img src="Docs/images/panel.png" width="40%" alt="При наведении на кольцо открывается карточка со всеми лимитами и временем их сброса">
  <img src="Docs/images/glass.webp" width="40%" alt="Та же панель на Liquid Glass">
</p>

### Подробности при наведении на кольцо

- **Все лимиты и время их сброса** на одной карточке, сплошными или сегментированными полосами.
- **Содержимое карточки** — для каждого аккаунта можно выбрать, что показывает карточка: тариф, время чтения, прогноз, график использования, оценочную стоимость каждого лимита, доли продуктов Claude Code за неделю и недавний расход по записям этого Mac.
- **Прогноз расхода** — предупреждает, если при текущем темпе лимит закончится раньше окна.
- **В строке меню** — самое заполненное кольцо в виде числа, маленького кольца или раздельных лимитов, с дополнительной панелью.

<p align="center">
  <img src="Docs/images/detailed-card.png" width="620" alt="Одна и та же карточка Codex, краткая и подробная">
</p>

<details>
<summary>Показать строку меню и панель обзора</summary>

<p align="center">
  <img src="Docs/images/menu-bar.png" width="620" alt="Показания в строке меню: число, малое кольцо и раздельные лимиты, под ними открытая панель меню (строка меню нарисована)">
</p>

</details>

### Не мешает работать

- **Любой край** — слева, справа, сверху, рядом с Dock или в любом месте; без дела лента сворачивается в узкую полоску.
- **Уведомления, которые вы выбираете** — лимит пересёк порог, израсходован, сброшен, скоро сбросится недельный лимит, а он ещё не израсходован, скоро истечёт кредит на сброс, проверки не проходят, баланс заканчивается, у сервиса сбой.
- **Шесть языков** — английский, упрощённый и традиционный китайский, японский, корейский и русский.
- **Дополнительно** — глобальные сочетания клавиш, переход на активный дисплей, скрытие на снимках экрана.

<details>
<summary>Показать закрепление и сворачивание панели</summary>

<p align="center">
  <img src="Docs/images/placement.png" width="620" alt="Панель у верхнего края экрана и узкая полоска, в которую она сворачивается без дела">
</p>

<p align="center">
  <img src="Docs/images/demo.gif" width="230" alt="Плавающая лента Pulse, прикреплённая к краю экрана">
</p>

</details>

### Состояние вашего Mac

- **Заряд, процессор, графика, память и скорость сети** — выберите нужное в **Настройки › Утилиты**; показатели идут на плавающей панели после сервисов.
- **Подробности при наведении** — оставшееся время работы от аккумулятора, заряд подключённых устройств Bluetooth, самые нагружающие приложения, загрузка и отправка за последнюю минуту.
- **Свой интервал** — обновление каждые 1–10 секунд. Пока только для macOS.

<p align="center">
  <img src="Docs/images/utilities.png" width="620" alt="Заряд, процессор, графика, память и скорость сети после сервисов и карточки процессора, памяти и скорости сети">
</p>

### Расход токенов и итоги

- **Расход токенов** — сколько израсходовали 54 локальных клиента, по ценам публичных API, по дням, моделям и агентам, за любой выбранный период; цену любой модели можно задать вручную.
- **Оценки в вашей валюте** — доллары, юани, гонконгские или новые тайваньские доллары, иены, воны или рубли.
- **Итоги использования** — карточки за день, неделю, месяц или год, которыми можно поделиться; они строятся по тем же записям.
- **Год в обзоре** — ваш год с ИИ в виде анимированной истории, с 1 декабря по 30 января.

<p align="center">
  <img src="Docs/images/recap.png" width="620" alt="Карточки итогов за неделю, месяц и год">
</p>

<details>
<summary>Показать расход токенов по категориям</summary>

<p align="center">
  <img src="Docs/images/spend.webp" width="47%" alt="Расход токенов: итог, токены по видам и распределение по дням">
  &nbsp;&nbsp;
  <img src="Docs/images/spend-history.webp" width="47%" alt="Расход токенов по дням, по месяцам и по агентам">
</p>

</details>

### Статус сервисов и интеграции

- **Статус сервисов** — собственные страницы статуса 44 сервисов и уведомление, когда одна из них сообщает о сбое.
- **Диагностика подключения** — откуда взялась каждая цифра и что ответили серверы.
- **Для опытных пользователей** — несколько аккаунтов у одного сервиса, расширения для собственных источников, `Pulse --json` для скриптов.

<details>
<summary>Показать статус сервисов и диагностику</summary>

<p align="center">
  <img src="Docs/images/status-diagnostics.png" width="620" alt="Статус сервиса со страницы самого провайдера и диагностика подключения">
</p>

</details>

**Все возможности подробно:** [Docs/features.md](Docs/features.md) (на английском).

## Поддерживаемые сервисы и способы чтения

<p align="center">
  <a href="Docs/supported-services.md">
    <img src="Docs/icons/claude.svg" width="32" alt="Claude Code">
    <img src="Docs/icons/openai.svg" width="32" alt="Codex">
    <img src="Docs/icons/cursor.svg" width="32" alt="Grok Build (Cursor)">
    <img src="Docs/icons/github.svg" width="32" alt="GitHub Copilot">
    <img src="Docs/icons/kiro.svg" width="32" alt="Kiro">
    <img src="Docs/icons/antigravity.svg" width="32" alt="Antigravity">
    <img src="Docs/icons/grok.svg" width="32" alt="Grok">
    <img src="Docs/icons/deepseek.svg" width="32" alt="DeepSeek">
    <img src="Docs/icons/kimi.svg" width="32" alt="Kimi Code">
    <img src="Docs/icons/opencode.svg" width="32" alt="OpenCode Go">
  </a>
</p>

Проценты поступают от самих сервисов. Pulse отдельно отмечает расчётные значения и не подставляет цифры, если данных нет.

В зависимости от сервиса Pulse использует API статистики, сеанс редактора, локальный языковой сервер или указанный вами ключ. [Способы подключения всех 87 сервисов](Docs/supported-services.md) (на английском).

## Конфиденциальность и безопасность

- **Без аккаунта и сервера Pulse** — ваш Mac обращается к сервисам, которыми вы пользуетесь, под вашими собственными входами.
- **Шесть видов подключений, все перечислены** — сами сервисы, их публичные страницы статуса, [models.dev](https://models.dev) для цен моделей, [ExchangeRate-API](https://www.exchangerate-api.com) только если вы выбрали валюту, отличную от доллара, GitHub/Sparkle для обновлений и сообщения разработчика после них, а также [`update.qunqin.org`](Docs/update-mirror.md) — зеркало обновлений, которое поддерживает разработчик, — только если GitHub недоступен.
- **Ваши ключи остаются на вашем Mac** в зашифрованном виде, а записи о расходе, которые читает Pulse, никогда его не покидают.

[Подробнее](Docs/features.md#privacy-and-security) (на английском).

## Сборка из исходного кода

Pulse работает на **macOS 14 и новее**. Для сборки из исходников нужны полный **Xcode** с **macOS 26 SDK** и стабильная версия Rust, установленная через [rustup](https://rustup.rs/).

```bash
# Клонировать репозиторий
git clone https://github.com/qunqin24/Pulse.git
cd Pulse
rustup target add aarch64-apple-darwin x86_64-apple-darwin

# Собрать пакет приложения
./Scripts/bundle.sh

# Запустить
open build.noindex/Pulse.app
```

Для запуска без пакета выполните `bash Scripts/build-rust.sh`, затем `swift run Pulse`. Уведомления и обновления внутри приложения работают только в собранном пакете. Настройка инструментов — в [Docs/build-from-source.md](Docs/build-from-source.md); выпуск новой версии — в [Docs/releasing.md](Docs/releasing.md) (на английском).

## Участие в разработке

Как устроена документация репозитория, что нельзя сломать и какую страницу обновлять: [CONTRIBUTING.md](CONTRIBUTING.md). Карта тематических документов: [Docs/README.md](Docs/README.md) (на английском).

## Источник дизайна

Pulse вдохновлён концепцией интерфейса, которую [**Vinz** (@hivinz_)](https://x.com/hivinz_/status/2092996055248126353) опубликовал в X в августе 2026 года. Pulse — самостоятельная реализация со своими взаимодействиями, функциями, анимациями и визуальными деталями. Vinz не связан с Pulse и не отвечает за него.

## Участники

Спасибо всем, кто внёс вклад в Pulse.

<a href="https://github.com/qunqin24/Pulse/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=qunqin24/Pulse" alt="Участники Pulse" />
</a>

## Поддержать Pulse

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/github/v/release/qunqin24/Pulse?color=black" alt="Последний выпуск"></a>
  <a href="https://github.com/qunqin24/Pulse/releases"><img src="https://img.shields.io/github/downloads/qunqin24/Pulse/total?color=black" alt="Загрузки"></a>
  <a href="https://github.com/qunqin24/Pulse/stargazers"><img src="https://img.shields.io/github/stars/qunqin24/Pulse?color=black" alt="Звёзды на GitHub"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache%202.0-blue" alt="Лицензия Apache 2.0"></a>
</p>

<p align="center">
  <sub>Pulse бесплатен и открыт, его делают в свободное время.<br>Если он уберёг вас от внезапного лимита, можно угостить автора кофе — каждая чашка помогает кольцам крутиться.</sub>
</p>

<p align="center">
  <a href="https://afdian.com/a/qunqin"><img src="https://img.shields.io/badge/Afdian-Buy_me_a_coffee-946CE6?style=for-the-badge" alt="Поддержать Pulse на Afdian"></a><br>
  <a href="Docs/images/pulse-social.jpg">Поделиться постером Pulse</a>
</p>

## Лицензия

Распространяется по лицензии [Apache 2.0](LICENSE). Сторонние ресурсы в составе приложения сохраняют свои лицензии; см. [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## История звёзд

<a href="https://star-history.com/#qunqin24/Pulse&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
    <img alt="График истории звёзд" src="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
  </picture>
</a>
