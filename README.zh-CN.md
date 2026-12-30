<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="Docs/images/pulse-dark.webp">
    <img src="Docs/images/pulse-light.webp" width="100%" alt="Pulse">
  </picture>
</h1>

<p align="center">
  <sub><a href="README.md">English</a> · <b>简体中文</b> · <a href="README.zh-Hant.md">繁體中文</a> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.ru.md">Русский</a></sub>
</p>

<p align="center">
  <b>在屏幕边缘查看 AI 编程额度</b><br>
  将指针移到圆环上，查看 Claude Code、Codex 和 Grok&nbsp;Build 的剩余额度与重置时间。
</p>

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/badge/%E4%B8%8B%E8%BD%BD%20macOS%20%E7%89%88-C6F135?style=for-the-badge&logo=apple&logoColor=171719" alt="下载 macOS 版 Pulse"></a>
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="https://img.shields.io/badge/Windows%20%E9%A2%84%E8%A7%88%E7%89%88-25262A?style=for-the-badge" alt="下载 Windows 预览版 Pulse"></a>
</p>

<p align="center">
  <a href="https://qunqin24.github.io/Pulse/zh/">在线演示</a> · <a href="#安装与快速上手">安装</a> · <a href="#核心特性">功能</a> · <a href="#支持的服务商与读取方式">87 个服务商</a> · <a href="#隐私与安全性">隐私</a>
</p>

<p align="center">
  <img src="Docs/images/rings.png" width="800" alt="深色胶囊上的各种圆环：低用量与接近上限、显示剩余、窗口时钟、第二个限额、工作中的圆点和机器人形象">
</p>

<p align="center">
  Pulse 免费开源，直接连接你选中的服务商，无需注册 Pulse 账号。
</p>

## 安装与快速上手

### macOS 14 Sonoma 或更高版本 · Apple 芯片与 Intel 通用

1. 前往 [Releases](https://github.com/qunqin24/Pulse/releases/latest) 下载最新的 **`Pulse-x.y.z.dmg`**。
2. 打开镜像，将 **Pulse** 拖到「应用程序」文件夹。
3. 勾选要监控的服务商，点击 **「完成」**。所有服务商默认关闭，确认后 Pulse 才会读取所选服务商的凭据并查询用量。直接关闭向导即可跳过，之后可在设置中开启。
4. 从菜单栏打开 **「设置…」**，也可以右键点按悬浮面板或收起后的细线。要设置全局快捷键，请前往 **设置 › 通用 › 快捷键**。

升级时会保留原有选择。如果在这台 Mac 上检测到新支持的服务商，Pulse 只会询问一次是否添加。

> [!NOTE]
> **macOS 首次启动拦截处理**：<br>
> Pulse 是未使用 Apple 开发者证书签名的开源项目，首次启动时 macOS 可能阻止应用：
> - **图形界面方式**：启动 Pulse，关闭拦截弹窗，打开 **系统设置 → 隐私与安全性**，点击 **“仍要打开”**。
> - **终端方式**：
>   ```bash
>   xattr -cr /Applications/Pulse.app
>   ```
>   *应用内通过 Sparkle 提供更新。更新后，macOS 可能再次请求浏览器钥匙串访问权限。*

### Windows 预览版

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="Sources/Pulse/Resources/windows-poster-zh-Hans.webp" width="620" alt="Windows 上的 Pulse：屏幕边缘的用量圆环和一张打开的卡片"></a>
</p>

同样的用量圆环、各服务商的额度、Token 消耗和用量报告，支持 64 位的 Windows 10（1809 或更高版本）和 Windows 11。

1. 在[预览版下载页面](https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue)下载 **`Pulse-Windows-…-x64-Setup.exe`** 并运行，不需要管理员权限；也提供免安装的便携版。
2. 安装包没有代码签名，Windows 会显示「Windows 已保护你的电脑」：点击 **更多信息**，再点击 **仍要运行**。如果 Windows 11 开启了「智能应用控制」，Pulse 会被阻止。
3. 遇到问题请在 [#98](https://github.com/qunqin24/Pulse/issues/98) 中反馈。

## 核心特性

你可以使用悬浮面板，也可以只在菜单栏显示用量。面板使用 SwiftUI 构建，在 macOS 26 上支持液态玻璃效果。

### 用圆环查看用量

- **颜色随用量变化**——从绿到琥珀再到红，也可以给每个账号设一种自己的颜色。
- **已用或剩余**——显示 `75% 已用` 或 `25% 剩余`，可加一圈时钟弧，表示当前窗口已经过去多少。
- **实时动态**——agent 工作时圆环上有转动的小点；还可以在圆环中显示随账号状态变化的小机器人，有 23 种形象可选，来自 Dominik Scholz 的 Open Bot Avatar，可选纯色或毛绒。

<p align="center">
  <img src="Docs/images/panel.png" width="40%" alt="指针移到圆环上，会打开一张卡片，列出每项额度和重置时间">
  <img src="Docs/images/glass.webp" width="40%" alt="液态玻璃效果下的同一个面板">
</p>

### 查看额度详情与用尽预测

- **各项额度与重置时间**集中显示在一张卡片上，进度条可选连续或分段。
- **卡片内容**——每个账号自己选卡片上显示什么：套餐、读取时间、用尽预测、额度使用曲线、每条限额值多少钱、Claude Code 本周各产品的用量占比，以及本机记录里最近的用量。
- **消耗速度预测**——开启后，如果按当前速度会在重置前用完额度，卡片会显示预计用尽时间。
- **菜单栏**——把用得最多的圆环显示成数字、小圆环或并排的限额，可选打开用量面板。

<p align="center">
  <img src="Docs/images/detailed-card.png" width="620" alt="同一个 Codex 账号的简洁额度卡与详细额度卡">
</p>

<details>
<summary>查看菜单栏和用量面板</summary>

<p align="center">
  <img src="Docs/images/menu-bar.png" width="620" alt="菜单栏的三种读数：数字、小圆环和分开显示的限额，下方展开菜单面板（菜单栏为示意图）">
</p>

</details>

### 面板位置与通知

- **停在哪都行**——左、右、顶部、程序坞旁边，或任意位置；闲置时收成一条细线。
- **自己选的通知**——限额越线、用尽、重置、周限额快重置时还没用完、重置券快到期、连续读取失败、余额不足、服务商故障。
- **六种界面语言**——英语、简体中文、繁体中文、日语、韩语和俄语。
- **可选功能**——全局快捷键、跟随当前显示器、截图时隐藏。

<details>
<summary>查看停靠和自动收起效果</summary>

<p align="center">
  <img src="Docs/images/placement.png" width="620" alt="胶囊停靠在屏幕顶部，以及空闲时收起成的细条">
</p>

<p align="center">
  <img src="Docs/images/demo.gif" width="230" alt="贴在屏幕边缘的 Pulse 悬浮胶囊">
</p>

</details>

### 查看 Mac 运行状态

- **电量、CPU、GPU、内存和网速**——在 **设置 › 实用工具** 中选择要显示的项目，排在悬浮面板的服务商之后。
- **悬停查看详情**——电池剩余使用时间、已连接的蓝牙设备的电量、占用最多的应用，以及最近一分钟的下载和上传速度。
- **刷新间隔可选**——每 1 到 10 秒更新一次。目前仅支持 macOS。

<p align="center">
  <img src="Docs/images/utilities.png" width="620" alt="服务商之后显示的电量、CPU、GPU、内存和网速，以及 CPU、内存和网速的卡片">
</p>

### Token 消耗与用量报告

- **Token 消耗**——54 种本机客户端用了多少，按公开 API 价格估算，可按天、模型和 agent 查看，统计区间可以自己选；每个模型的价格都可以自己设置。
- **用你的货币显示估算**——美元、人民币、港元、新台币、日元、韩元或卢布。
- **用量报告**——用同一份记录生成、适合分享的日报、周报、月报和年报卡片。
- **年度回顾**——把你和 AI 的这一年做成动画故事，12 月 1 日至次年 1 月 30 日开放。

<p align="center">
  <img src="Docs/images/recap.png" width="620" alt="一周、一个月和一年的回顾卡片">
</p>

<details>
<summary>查看 Token 消耗明细</summary>

<p align="center">
  <img src="Docs/images/spend.webp" width="47%" alt="Token 消费：合计、按类型的用量与每日规律">
  &nbsp;&nbsp;
  <img src="Docs/images/spend-history.webp" width="47%" alt="按天、按月、按 agent 的 Token 消费">
</p>

</details>

### 服务状态与扩展

- **服务状态**——44 个服务商的官方状态页，出故障时可以通知你。
- **连接诊断**——每个数字从哪来，以及服务器的原始回应。
- **进阶**——同一服务商多个账号、接入自己数据源的扩展、供脚本使用的 `Pulse --json`。

<details>
<summary>查看服务状态和连接诊断</summary>

<p align="center">
  <img src="Docs/images/status-diagnostics.png" width="620" alt="某个服务商自己状态页上的服务状态，以及连接诊断">
</p>

</details>

**完整说明**（英文）：[Docs/features.md](Docs/features.md)。

## 支持的服务商与读取方式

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

用量百分比由服务商提供。Pulse 会标明估算值，缺少数据时不会自行填入数字。

根据服务商的不同，Pulse 通过用量接口、编辑器的登录信息、本地语言服务器或你提供的密钥读取数据。[查看 87 个服务商的接入方式](Docs/supported-services.md)（英文）。

## 隐私与安全性

- **没有 Pulse 账号，也没有 Pulse 服务器**——你的 Mac 用你自己的登录态连接你在用的服务。
- **只有六类连接，全列在这里**——这些服务、它们的公开状态页、取模型价格的 [models.dev](https://models.dev)、仅在你选了美元以外的货币时才用的 [ExchangeRate-API](https://www.exchangerate-api.com)、用于更新和获取开发者留言的 GitHub/Sparkle，以及仅在无法连接 GitHub 时才用的更新镜像 [`update.qunqin.org`](Docs/update-mirror.md)（由开发者维护）。
- **你的 key 加密保存在本机**，Pulse 读取的本机用量记录也不会离开你的 Mac。

[详细说明](Docs/features.md#privacy-and-security)（英文）。

## 从源码构建

Pulse 支持 **macOS 14 及以上版本**。从源码构建需要包含 **macOS 26 SDK** 的完整版 **Xcode**，以及通过 [rustup](https://rustup.rs/) 安装的稳定版 Rust。

```bash
# 克隆仓库
git clone https://github.com/qunqin24/Pulse.git
cd Pulse
rustup target add aarch64-apple-darwin x86_64-apple-darwin

# 打包为 macOS App Bundle
./Scripts/bundle.sh

# 启动
open build.noindex/Pulse.app
```

本地快速运行可先执行 `bash Scripts/build-rust.sh`，再执行 `swift run Pulse`。通知和应用内更新仅在打包后可用。开发环境配置见 [Docs/build-from-source.md](Docs/build-from-source.md)；发版说明见 [Docs/releasing.md](Docs/releasing.md)。

## 参与贡献

文档放在哪、哪些行为不能回退、如何改对那一页：见 [CONTRIBUTING.md](CONTRIBUTING.md)。主题文档索引：[Docs/README.md](Docs/README.md)。

## 设计来源

Pulse 的灵感来自 [**Vinz**(@hivinz_)](https://x.com/hivinz_/status/2092996055248126353) 2026 年 8 月在 X 上分享的一个 UI 概念。Pulse 是独立的实现，交互、功能、动画和视觉细节均为自有。Vinz 与 Pulse 没有关联，也不为其负责。

## 贡献者

感谢每一位为 Pulse 做出贡献的人。

<a href="https://github.com/qunqin24/Pulse/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=qunqin24/Pulse" alt="Pulse 贡献者" />
</a>

## 支持 Pulse

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/github/v/release/qunqin24/Pulse?label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC&color=black" alt="最新版本"></a>
  <a href="https://github.com/qunqin24/Pulse/releases"><img src="https://img.shields.io/github/downloads/qunqin24/Pulse/total?label=%E4%B8%8B%E8%BD%BD%E9%87%8F&color=black" alt="下载量"></a>
  <a href="https://github.com/qunqin24/Pulse/stargazers"><img src="https://img.shields.io/github/stars/qunqin24/Pulse?label=%E6%98%9F%E6%A0%87&color=black" alt="GitHub 星标"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/%E8%AE%B8%E5%8F%AF-Apache%202.0-blue" alt="Apache 2.0 许可"></a>
</p>

<p align="center">
  <sub>Pulse 是免费开源的，用爱发电、抽空更新。<br>如果它帮你躲过了一次突如其来的限流，欢迎请作者喝杯咖啡。</sub>
</p>

<p align="center">
  <a href="https://afdian.com/a/qunqin"><img src="https://img.shields.io/badge/%E7%88%B1%E5%8F%91%E7%94%B5-%E8%AF%B7%E4%BD%9C%E8%80%85%E5%96%9D%E6%9D%AF%E5%92%96%E5%95%A1-946CE6?style=for-the-badge" alt="在爱发电支持 Pulse"></a><br>
  <a href="Docs/images/pulse-social.jpg">分享 Pulse 海报</a>
</p>

## 开源许可

本项目遵循 [Apache 2.0 开源许可协议](LICENSE)。附带的第三方资源遵循其各自的许可协议，详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

## Star 增长曲线

<a href="https://star-history.com/#qunqin24/Pulse&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
    <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
  </picture>
</a>
