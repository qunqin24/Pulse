<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="Docs/images/pulse-dark.webp">
    <img src="Docs/images/pulse-light.webp" width="100%" alt="Pulse">
  </picture>
</h1>

<p align="center">
  <sub><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <b>繁體中文</b> · <a href="README.ja.md">日本語</a> · <a href="README.ko.md">한국어</a> · <a href="README.ru.md">Русский</a></sub>
</p>

<p align="center">
  <b>在螢幕邊緣查看 AI 程式設計工具的使用額度</b><br>
  將指標移到圓環上，即可查看 Claude Code、Codex 和 Grok Build 的剩餘額度與重置時間。
</p>

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/badge/%E4%B8%8B%E8%BC%89%20macOS%20%E7%89%88-C6F135?style=for-the-badge&logo=apple&logoColor=171719" alt="下載 macOS 版 Pulse"></a>
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="https://img.shields.io/badge/Windows%20%E9%A0%90%E8%A6%BD%E7%89%88-25262A?style=for-the-badge" alt="下載 Windows 預覽版 Pulse"></a>
</p>

<p align="center">
  <a href="https://qunqin24.github.io/Pulse/zh-hant/">線上示範</a> · <a href="#安裝">安裝</a> · <a href="#核心特色">功能</a> · <a href="#支援的服務商與資料通道">87 個服務商</a> · <a href="#隱私與安全">隱私</a>
</p>

<p align="center">
  <img src="Docs/images/rings.png" width="800" alt="深色膠囊上的各種圓環：低用量與接近上限、顯示剩餘、視窗時鐘、第二個額度、運作中的圓點和機器人造型">
</p>

<p align="center">
  Pulse 免費且開放原始碼，直接連線至你選擇的服務商，無須註冊 Pulse 帳號。
</p>

## 安裝

### macOS 14 Sonoma 或更新版本 · Apple 晶片與 Intel 通用

1. 從 [Releases](https://github.com/qunqin24/Pulse/releases/latest) 下載最新的 **`Pulse-x.y.z.dmg`**。
2. 開啟磁碟映像，將 **Pulse** 拖進你的 `Applications` 資料夾。
3. 首次啟動時，先選擇要監控的服務商，預設全部不勾選。按 **「完成」** 後，Pulse 才會讀取所選服務商的憑證並查詢用量。關閉選擇視窗會保持未啟用監控；也可以在設定中開啟任一服務商。升級會保留原有選擇，對新支援且在這部 Mac 上找到的服務商只詢問一次。
4. Pulse 常駐選單列。若選單列過於擁擠，右鍵點按浮動膠囊——或收合後的細條——並選擇 **「設定…」**；也可在 **設定 › 一般 › 快速鍵** 中為它指派全域快速鍵。

> [!NOTE]
> **macOS 首次啟動的 Gatekeeper 攔截**：<br>
> Pulse 是開放原始碼專案，沒有 Apple 開發者憑證。首次啟動時，macOS 可能會阻擋應用程式：
> - **方式 1（圖形介面）**：啟動 Pulse，關閉警示，打開 **系統設定 → 隱私權與安全性**，然後點按 **仍要打開**。
> - **方式 2（終端機）**：
>   ```bash
>   xattr -cr /Applications/Pulse.app
>   ```
>   *更新透過應用程式內的 Sparkle 提供。更新後，macOS 可能再次要求瀏覽器鑰匙圈存取權。*

### Windows 預覽版

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="Sources/Pulse/Resources/windows-poster-zh-Hant.webp" width="620" alt="Windows 上的 Pulse：螢幕邊緣的用量圓環和一張開啟的卡片"></a>
</p>

同樣的用量圓環、各服務商的額度、Token 消耗和用量報告，支援 64 位元的 Windows 10（1809 或更新版本）與 Windows 11。

1. 在[預覽版下載頁面](https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue)下載 **`Pulse-Windows-…-x64-Setup.exe`** 並執行，不需要系統管理員權限；也提供免安裝的可攜版。
2. 安裝程式沒有程式碼簽章，Windows 會顯示「Windows 已保護您的電腦」：按一下 **其他資訊**，再按一下 **仍要執行**。如果 Windows 11 開啟了「智慧型應用程式控制」，Pulse 會被封鎖。
3. 遇到問題請在 [#98](https://github.com/qunqin24/Pulse/issues/98) 中回報。

## 核心特色

你可以使用浮動面板，也可以只在選單列顯示用量。面板以 SwiftUI 建置，在 macOS 26 上支援 Liquid Glass 效果。

### 一眼看清的圓環

- **顏色隨用量變化**——從綠到琥珀再到紅，也可以為每個帳號設一種自己的顏色。
- **已用或剩餘**——顯示 `75% 已用` 或 `25% 剩餘`，可加一圈時鐘弧，表示目前視窗已經過去多少。
- **即時動態**——agent 工作時圓環上有轉動的小點；還可以在圓環中顯示隨帳號狀態變化的小機器人，有 23 種形象可選，來自 Dominik Scholz 的 Open Bot Avatar，可選純色或毛絨。

<p align="center">
  <img src="Docs/images/panel.png" width="40%" alt="指標移到圓環上，會打開一張卡片，列出每項額度與重置時間">
  <img src="Docs/images/glass.webp" width="40%" alt="Liquid Glass 效果下的同一個面板">
</p>

### 指向圓環就能看細節

- **每條額度與它的重設時間**，都在一張卡片上，進度條可選連續或分段。
- **卡片內容**——每個帳號自己選卡片上顯示什麼：方案、讀取時間、用盡預測、額度使用曲線、每條額度值多少錢、Claude Code 本週各產品的用量占比，以及本機紀錄裡最近的用量。
- **消耗速度預測**——照目前的速度會在視窗重設前用完時提醒你。
- **選單列**——把用得最多的圓環顯示成數字、小圓環或並排的額度，可選開啟用量面板。

<p align="center">
  <img src="Docs/images/detailed-card.png" width="620" alt="同一個 Codex 帳號的精簡卡片與詳細卡片">
</p>

<details>
<summary>查看選單列與用量面板</summary>

<p align="center">
  <img src="Docs/images/menu-bar.png" width="620" alt="選單列的三種讀數：數字、小圓環和分開顯示的額度，下方展開選單面板（選單列為示意圖）">
</p>

</details>

### 不打擾你

- **停在哪都行**——左、右、頂部、Dock 旁邊，或任意位置；閒置時收成一條細線。
- **自己選的通知**——額度越線、用盡、重設、週額度快重設時還沒用完、重設券快到期、連續讀取失敗、餘額不足、服務商故障。
- **六種介面語言**——英文、簡體中文、繁體中文、日文、韓文與俄文。
- **可選功能**——全域快速鍵、跟隨目前的顯示器、截圖時隱藏。

<details>
<summary>查看停靠與自動收合效果</summary>

<p align="center">
  <img src="Docs/images/placement.png" width="620" alt="膠囊停靠在螢幕頂端，以及閒置時收起成的細條">
</p>

<p align="center">
  <img src="Docs/images/demo.gif" width="230" alt="貼在螢幕邊緣的 Pulse 懸浮膠囊">
</p>

</details>

### 這部 Mac 的狀態

- **電量、CPU、GPU、記憶體和網路速度**——在 **設定 › 實用工具** 中選擇要顯示的項目，排在浮動面板的服務商之後。
- **停留查看詳細資訊**——電池剩餘使用時間、已連接的藍牙裝置的電量、使用最多的 App，以及最近一分鐘的下載與上傳速度。
- **更新間隔可選**——每 1 到 10 秒更新一次。目前僅支援 macOS。

<p align="center">
  <img src="Docs/images/utilities.png" width="620" alt="服務商之後顯示的電量、CPU、GPU、記憶體和網路速度，以及 CPU、記憶體和網路速度的卡片">
</p>

### Token 用量與使用報告

- **Token 消耗**——54 種本機用戶端用了多少，依公開 API 價格估算，可依天、模型與 agent 查看，統計區間可以自己選；每個模型的價格都可以自己設定。
- **用你的貨幣顯示估算**——美元、人民幣、港幣、新臺幣、日圓、韓元或盧布。
- **用量報告**——用同一份紀錄產生、適合分享的日報、週報、月報與年報卡片。
- **年度回顧**——把你和 AI 的這一年做成動畫故事，12 月 1 日至隔年 1 月 30 日開放。

<p align="center">
  <img src="Docs/images/recap.png" width="620" alt="一週、一個月和一年的回顧卡片">
</p>

<details>
<summary>查看 Token 用量明細</summary>

<p align="center">
  <img src="Docs/images/spend.webp" width="47%" alt="Token 消耗：總計、依類型的 token 與每日規律">
  &nbsp;&nbsp;
  <img src="Docs/images/spend-history.webp" width="47%" alt="Token 消耗：逐日、逐月、依 agent">
</p>

</details>

### 服務狀態與擴充功能

- **服務狀態**——44 個服務商的官方狀態頁，發生故障時可以通知你。
- **連線診斷**——每個數字從哪來，以及伺服器的原始回應。
- **進階**——同一服務商多個帳號、接入自己資料來源的擴充功能、供腳本使用的 `Pulse --json`。

<details>
<summary>查看服務狀態與連線診斷</summary>

<p align="center">
  <img src="Docs/images/status-diagnostics.png" width="620" alt="某個服務商自家狀態頁上的服務狀態，以及連線診斷">
</p>

</details>

**完整說明**（英文）：[Docs/features.md](Docs/features.md)。

## 支援的服務商與資料通道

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

用量百分比由服務商提供。Pulse 會標示估算值，缺少資料時不會自行填入數字。

依服務商而定，Pulse 會透過用量 API、編輯器的登入資訊、本機語言伺服器或你提供的金鑰讀取資料。[查看 87 個服務商的連線方式](Docs/supported-services.md)（英文）。

## 隱私與安全

- **沒有 Pulse 帳號，也沒有 Pulse 伺服器**——你的 Mac 用你自己的登入狀態連線至你在用的服務。
- **只有六類連線，全列在這裡**——這些服務、它們的公開狀態頁、取得模型價格的 [models.dev](https://models.dev)、只在你選了美元以外的貨幣時才用的 [ExchangeRate-API](https://www.exchangerate-api.com)、用於更新和取得開發者留言的 GitHub/Sparkle，以及只在無法連線到 GitHub 時才用的更新鏡像 [`update.qunqin.org`](Docs/update-mirror.md)（由開發者維護）。
- **你的金鑰加密存放在本機**，Pulse 讀取的本機用量紀錄也不會離開你的 Mac。

[詳細說明](Docs/features.md#privacy-and-security)（英文）。

## 從原始碼建置

Pulse 支援 **macOS 14 以上版本**。從原始碼建置需要包含 **macOS 26 SDK** 的完整版 **Xcode**，以及透過 [rustup](https://rustup.rs/) 安裝的穩定版 Rust。

```bash
# 複製儲存庫
git clone https://github.com/qunqin24/Pulse.git
cd Pulse
rustup target add aarch64-apple-darwin x86_64-apple-darwin

# 建置應用程式套件
./Scripts/bundle.sh

# 啟動
open build.noindex/Pulse.app
```

若要在本機快速執行，請先執行 `bash Scripts/build-rust.sh`，再執行 `swift run Pulse`。通知與應用程式內更新僅在打包後可用。工具鏈設定請見 [Docs/build-from-source.md](Docs/build-from-source.md)。發佈版本：[Docs/releasing.md](Docs/releasing.md)。

## 參與貢獻

文件如何組織、哪些行為不能回退、如何更新正確的頁面：[CONTRIBUTING.md](CONTRIBUTING.md)。主題文件索引：[Docs/README.md](Docs/README.md)。

## 設計來源

Pulse 的靈感來自 [**Vinz**（@hivinz_）](https://x.com/hivinz_/status/2092996055248126353) 於 2026 年 8 月在 X 上分享的 UI 概念。Pulse 是獨立實作，互動、功能、動畫與視覺細節均為自有。Vinz 與 Pulse 沒有關聯，也不為其負責。

## 貢獻者

感謝每一位為 Pulse 做出貢獻的人。

<a href="https://github.com/qunqin24/Pulse/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=qunqin24/Pulse" alt="Pulse 貢獻者" />
</a>

## 支持 Pulse

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/github/v/release/qunqin24/Pulse?label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC&color=black" alt="最新版本"></a>
  <a href="https://github.com/qunqin24/Pulse/releases"><img src="https://img.shields.io/github/downloads/qunqin24/Pulse/total?label=%E4%B8%8B%E8%BC%89%E6%AC%A1%E6%95%B8&color=black" alt="下載次數"></a>
  <a href="https://github.com/qunqin24/Pulse/stargazers"><img src="https://img.shields.io/github/stars/qunqin24/Pulse?label=%E6%98%9F%E8%99%9F&color=black" alt="GitHub 星號"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/%E6%8E%88%E6%AC%8A-Apache%202.0-blue" alt="Apache 2.0 授權"></a>
</p>

<p align="center">
  <sub>Pulse 是免費開源的，用愛發電、抽空更新。<br>如果它幫你躲過了一次突如其來的限流，歡迎請作者喝杯咖啡。</sub>
</p>

<p align="center">
  <a href="https://afdian.com/a/qunqin"><img src="https://img.shields.io/badge/%E6%84%9B%E7%99%BC%E9%9B%BB-%E8%AB%8B%E4%BD%9C%E8%80%85%E5%96%9D%E6%9D%AF%E5%92%96%E5%95%A1-946CE6?style=for-the-badge" alt="在愛發電支持 Pulse"></a><br>
  <a href="Docs/images/pulse-social.jpg">分享 Pulse 海報</a>
</p>

## 授權

本專案依 [Apache 2.0](LICENSE) 授權。內含的第三方資源保留其各自的授權條款；詳見 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

## Star 成長曲線

<a href="https://star-history.com/#qunqin24/Pulse&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
    <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
  </picture>
</a>
