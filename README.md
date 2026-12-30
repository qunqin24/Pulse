<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="Docs/images/pulse-dark.webp">
    <img src="Docs/images/pulse-light.webp" width="100%" alt="Pulse">
  </picture>
</h1>

<p align="center">
  <sub><b>English</b> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-Hant.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.ru.md">Русский</a></sub>
</p>

<p align="center">
  <b>AI coding limits at a glance</b><br>
  Check Claude Code, Codex and Grok&nbsp;Build quotas and reset times at the edge of your screen.
</p>

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/badge/macOS-C6F135?style=for-the-badge&logo=apple&logoColor=171719" alt="Download Pulse for macOS"></a>
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="https://img.shields.io/badge/Windows%20preview-25262A?style=for-the-badge" alt="Download the Pulse preview for Windows"></a>
</p>

<p align="center">
  <a href="https://qunqin24.github.io/Pulse/">Demo</a> · <a href="#installation">Install</a> · <a href="#key-features">Features</a> · <a href="#supported-providers--data-routes">87 services</a> · <a href="#privacy--security">Privacy</a>
</p>

<p align="center">
  <img src="Docs/images/rings.png" width="800" alt="Rings on the dark rail: low and near-limit usage, remaining mode, window clock, second limit, working dot and robot figures">
</p>

<p align="center">
  Pulse is free and open source. It connects directly to your services without a Pulse account.
</p>

## Installation

### macOS 14 Sonoma or newer · Apple Silicon and Intel

1. Download the latest **`Pulse-x.y.z.dmg`** from [Releases](https://github.com/qunqin24/Pulse/releases/latest).
2. Open the disk image and drag **Pulse** into `Applications`.
3. Select the services to monitor and click **Done**. All start unchecked. Pulse only reads credentials and checks usage after you confirm. Close the chooser to skip setup and choose services later in Settings.
4. Open **Settings…** from the menu bar or right-click the floating rail, even when collapsed. To assign a keyboard shortcut, go to **Settings › General › Shortcuts**.

Updates preserve your choices. If Pulse detects a newly supported service on your Mac, it asks once whether to add it.

> [!NOTE]
> **macOS Gatekeeper First Launch**:<br>
> Pulse is an open-source project without an Apple Developer certificate. On first launch, macOS may block the app:
> - **Option 1 (GUI)**: Launch Pulse, dismiss the alert, open **System Settings → Privacy & Security**, and click **Open Anyway**.
> - **Option 2 (Terminal)**:
>   ```bash
>   xattr -cr /Applications/Pulse.app
>   ```
>   *Updates are offered in-app through Sparkle. macOS may request browser keychain access again after an update.*

### Windows (preview)

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="Sources/Pulse/Resources/windows-poster-en.webp" width="620" alt="Pulse on Windows: the usage rings at the edge of the screen and one card open"></a>
</p>

The same rings, every service's limits, token spend and recaps, for 64-bit Windows 10 (version 1809 or later) and Windows 11.

1. Download **`Pulse-Windows-…-x64-Setup.exe`** from the [preview releases](https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue) and run it; it needs no administrator rights. There is a portable zip as well.
2. The installer has no code signature, so Windows shows "Windows protected your PC": select **More info**, then **Run anyway**. With Smart App Control on, Windows 11 blocks Pulse.
3. Please report problems in [#98](https://github.com/qunqin24/Pulse/issues/98).

## Key Features

Use the floating panel or just the menu bar. The native SwiftUI panel supports Liquid Glass on macOS 26.

### Rings at a glance

- **Colours that follow usage** — green through amber to red, or a colour of your own for each account.
- **Used or left** — `75% used` or `25% left`, with an optional clock arc for how much of the window has passed.
- **Live activity** — a turning dot while an agent is working, and an optional robot that reacts to each account, drawn as one of 23 figures from Dominik Scholz's Open Bot Avatar, in flat colour or fur.

<p align="center">
  <img src="Docs/images/panel.png" width="40%" alt="Hovering a ring opens a card with every limit and its reset">
  <img src="Docs/images/glass.webp" width="40%" alt="The same panel on Liquid Glass">
</p>

### Limits, resets and forecasts

- **Every limit and its reset** on one card, in continuous or segmented bars.
- **Card contents** — choose, per account, what its card shows: the plan, when it was read, the forecast, a usage curve, what each limit is worth, Claude Code's split of the week by product, and recent usage from this Mac's records.
- **Burn-rate forecast** — turn it on to see whether you’re likely to hit a limit before it resets and, if so, when.
- **In the menu bar** — the fullest ring as a figure, a small ring or split limits, with an optional dashboard.

<p align="center">
  <img src="Docs/images/detailed-card.png" width="620" alt="The same Codex card, compact and detailed">
</p>

<details>
<summary>See the menu bar and dashboard</summary>

<p align="center">
  <img src="Docs/images/menu-bar.png" width="620" alt="Menu bar readings as a figure, a small ring and split limits, with the menu dashboard open (a mock-up of the bar)">
</p>

</details>

### Panel placement and notifications

- **Any edge** — left, right, top, beside the Dock, or anywhere at all; it folds to a sliver when idle.
- **Notifications you choose** — a limit crossing a line, spent, reset, a weekly limit about to reset unused, a reset credit about to expire, failing checks, a low balance, a provider outage.
- **Six languages** — English, Simplified and Traditional Chinese, Japanese, Korean and Russian.
- **Optional extras** — global shortcuts, following the active display, hiding from screenshots.

<details>
<summary>See docking and auto-collapse</summary>

<p align="center">
  <img src="Docs/images/placement.png" width="620" alt="The rail docked across the top of a screen, and the sliver it folds to when idle">
</p>

<p align="center">
  <img src="Docs/images/demo.gif" width="230" alt="Pulse floating rail docked against the screen edge">
</p>

</details>

### Your Mac at a glance

- **Battery, CPU, GPU, memory and network speed** — switch on the ones you want in **Settings › Utilities**; they follow the services on the floating panel.
- **Details on hover** — time left on battery, the charge of connected Bluetooth devices, the apps using the most, and the last minute's download and upload.
- **Your own pace** — updated every 1 to 10 seconds. macOS only for now.

<p align="center">
  <img src="Docs/images/utilities.png" width="620" alt="Battery, CPU, GPU, memory and network speed after the services, and the cards for CPU, memory and network speed">
</p>

### Token spend and recaps

- **Token spend** — what 54 local clients have used, priced at public API rates, by day, model and agent, over any span you choose; any model's price can be set by hand.
- **Estimates in your currency** — dollars, yuan, Hong Kong or New Taiwan dollars, yen, won or roubles.
- **Usage recaps** — shareable cards for a day, a week, a month or a year, built from the same records.
- **Year in Review** — your year with AI as an animated story, from December 1 to January 30.

<p align="center">
  <img src="Docs/images/recap.png" width="620" alt="Recap cards for a week, a month and a year">
</p>

<details>
<summary>See the spend breakdown</summary>

<p align="center">
  <img src="Docs/images/spend.webp" width="47%" alt="Token spend: total, tokens by kind, and the daily pattern">
  &nbsp;&nbsp;
  <img src="Docs/images/spend-history.webp" width="47%" alt="Token spend day by day, by month and by agent">
</p>

</details>

### Service status and integrations

- **Service status** — 44 providers' own status pages, and a notification when one reports an outage.
- **Connection diagnostics** — where each figure came from, and the servers' own replies.
- **For power users** — several accounts per provider, extensions for your own sources, `Pulse --json` for scripts.

<details>
<summary>See service status and diagnostics</summary>

<p align="center">
  <img src="Docs/images/status-diagnostics.png" width="620" alt="Service status from a provider's own status page, and the connection diagnostics">
</p>

</details>

**Everything in detail:** [Docs/features.md](Docs/features.md).

## Supported Providers & Data Routes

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

Pulse shows the percentages each service reports. Estimates are labelled, and missing readings stay blank.

Pulse reads usage through a service’s own API, an editor session, a local language server or a key you provide. [Check how to connect each of the 87 services](Docs/supported-services.md).

## Privacy & Security

- **No Pulse account, no Pulse server** — your Mac talks to the services you use, under your own logins.
- **Six kinds of connection, all listed** — those services, their public status pages, [models.dev](https://models.dev) for model prices, [ExchangeRate-API](https://www.exchangerate-api.com) only when you pick a currency other than the dollar, GitHub/Sparkle for updates and the developer's note after one, and [`update.qunqin.org`](Docs/update-mirror.md), the developer's mirror for updates, only when GitHub cannot be reached.
- **Your keys stay on your Mac**, encrypted, and the usage records Pulse reads never leave it.

[In detail](Docs/features.md#privacy-and-security).

## Build from Source

Pulse runs on **macOS 14+**. Building from source requires full **Xcode** with the **macOS 26 SDK** and stable Rust via [rustup](https://rustup.rs/).

```bash
# Clone the repository
git clone https://github.com/qunqin24/Pulse.git
cd Pulse
rustup target add aarch64-apple-darwin x86_64-apple-darwin

# Build the app bundle
./Scripts/bundle.sh

# Launch it
open build.noindex/Pulse.app
```

For a quick local run, use `bash Scripts/build-rust.sh` followed by `swift run Pulse`. Notifications and in-app updates require the bundled app. See [Docs/build-from-source.md](Docs/build-from-source.md) for toolchain setup. Shipping a release: [Docs/releasing.md](Docs/releasing.md).

## Contributing

How the repo is documented, what must not regress, and how to update the right page: [CONTRIBUTING.md](CONTRIBUTING.md). Map of topic docs: [Docs/README.md](Docs/README.md).

## Design Attribution

Pulse was inspired by a UI concept shared by [**Vinz** (@hivinz_)](https://x.com/hivinz_/status/2092996055248126353) on X in August 2026. Pulse is an independent implementation with its own interactions, functionality, animations, and visual details. Vinz is not affiliated with or responsible for Pulse.

## Contributors

Thanks to everyone who has contributed to Pulse.

<a href="https://github.com/qunqin24/Pulse/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=qunqin24/Pulse" alt="Pulse contributors" />
</a>

## Support Pulse

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/github/v/release/qunqin24/Pulse?color=black" alt="Latest release"></a>
  <a href="https://github.com/qunqin24/Pulse/releases"><img src="https://img.shields.io/github/downloads/qunqin24/Pulse/total?color=black" alt="Downloads"></a>
  <a href="https://github.com/qunqin24/Pulse/stargazers"><img src="https://img.shields.io/github/stars/qunqin24/Pulse?color=black" alt="GitHub stars"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache%202.0-blue" alt="Apache 2.0 license"></a>
</p>

<p align="center">
  <sub>Pulse is free and open source, built in spare time.<br>If it saved you from a surprise rate limit, you can buy the author a coffee — every cup keeps the rings spinning.</sub>
</p>

<p align="center">
  <a href="https://afdian.com/a/qunqin"><img src="https://img.shields.io/badge/Afdian-Buy_me_a_coffee-946CE6?style=for-the-badge" alt="Support Pulse on Afdian"></a><br>
  <a href="Docs/images/pulse-social.jpg">Share the Pulse poster</a>
</p>

## License

Licensed under [Apache 2.0](LICENSE). Bundled third-party assets retain their respective licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## Star History

<a href="https://star-history.com/#qunqin24/Pulse&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
    <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
  </picture>
</a>
