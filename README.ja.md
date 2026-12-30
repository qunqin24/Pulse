<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="Docs/images/pulse-dark.webp">
    <img src="Docs/images/pulse-light.webp" width="100%" alt="Pulse">
  </picture>
</h1>

<p align="center">
  <sub><a href="README.md">English</a> · <a href="README.zh-CN.md">简体中文</a> · <a href="README.zh-Hant.md">繁體中文</a> · <b>日本語</b> · <a href="README.ko.md">한국어</a> · <a href="README.ru.md">Русский</a></sub>
</p>

<p align="center">
  <b>AI コーディングツールの利用枠を画面の端で確認</b><br>
  リングにポインタを合わせると、Claude Code、Codex、Grok Build の残り枠とリセット時刻がわかります。
</p>

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/badge/macOS%20%E7%89%88-C6F135?style=for-the-badge&logo=apple&logoColor=171719" alt="macOS 版 Pulse をダウンロード"></a>
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="https://img.shields.io/badge/Windows%20%E3%83%97%E3%83%AC%E3%83%93%E3%83%A5%E3%83%BC%E7%89%88-25262A?style=for-the-badge" alt="Windows 版 Pulse のプレビューをダウンロード"></a>
</p>

<p align="center">
  <a href="https://qunqin24.github.io/Pulse/ja/">デモ</a> · <a href="#インストール">インストール</a> · <a href="#主な機能">機能</a> · <a href="#対応プロバイダとデータ経路">対応サービス一覧（87 件）</a> · <a href="#プライバシーとセキュリティ">プライバシー</a>
</p>

<p align="center">
  <img src="Docs/images/rings.png" width="800" alt="ダークなレールのリング：使用量が少ない場合と上限に近い場合、残り表示、ウィンドウ時計、2 つ目の上限、動作中のドット、ロボット">
</p>

<p align="center">
  Pulse は無料のオープンソースアプリです。選んだサービスに直接接続するため、Pulse のアカウントは不要です。
</p>

## インストール

### macOS 14 Sonoma 以降 · Apple シリコンと Intel に対応

1. [Releases](https://github.com/qunqin24/Pulse/releases/latest) から最新の **`Pulse-x.y.z.dmg`** をダウンロードします。
2. ディスクイメージを開き、**Pulse** を `Applications` フォルダへドラッグします。
3. 初回起動時に監視するサービスを選びます。最初はすべて未選択で、**「完了」** を押してから認証情報を読み取り、使用量を確認します。選択画面を閉じると監視は始まりません。設定からサービスをオンにすることもできます。アップデート後も選択は保たれ、新たに対応したサービスが Mac に見つかった場合だけ、一度追加を尋ねます。
4. Pulse はメニューバーに常駐します。メニューバーが混み合っている場合は、フローティングレール——または折りたたまれた細い帯——を右クリックし、**「設定…」** を選んでください。**設定 › 一般 › ショートカット** でグローバルショートカットを割り当てることもできます。

> [!NOTE]
> **macOS での初回起動（Gatekeeper）**：<br>
> Pulse は Apple Developer 証明書を持たないオープンソースプロジェクトです。初回起動時に macOS がアプリをブロックすることがあります：
> - **方法 1（GUI）**：Pulse を起動し、警告を閉じ、**システム設定 → プライバシーとセキュリティ** を開き、**このまま開く** をクリックします。
> - **方法 2（ターミナル）**：
>   ```bash
>   xattr -cr /Applications/Pulse.app
>   ```
>   *更新はアプリ内の Sparkle で提供されます。更新後、macOS がブラウザのキーチェーンへのアクセスを再び求めることがあります。*

### Windows プレビュー版

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue"><img src="Sources/Pulse/Resources/windows-poster-ja.webp" width="620" alt="Windows の Pulse：画面の端にある使用量リングと、開いたカード"></a>
</p>

同じ使用量リング、各サービスの上限、トークン消費、レポートを、64 ビット版の Windows 10（バージョン 1809 以降）と Windows 11 で使えます。

1. [プレビュー版のダウンロードページ](https://github.com/qunqin24/Pulse/releases?q=prerelease%3Atrue)から **`Pulse-Windows-…-x64-Setup.exe`** をダウンロードして実行します。管理者権限は不要です。インストール不要のポータブル版もあります。
2. インストーラにはコード署名がないため、「Windows によって PC が保護されました」と表示されます。**詳細情報**、**実行** の順にクリックしてください。Windows 11 でスマート アプリ コントロールがオンの場合、Pulse はブロックされます。
3. 問題は [#98](https://github.com/qunqin24/Pulse/issues/98) でお知らせください。

## 主な機能

フローティングパネルを使うか、メニューバーだけに表示するかを選べます。SwiftUI で作られたパネルは macOS 26 の Liquid Glass に対応しています。

### ひと目でわかるリング

- **使用量に合わせた色**——緑から琥珀、赤へ。アカウントごとに好きな色も選べます。
- **使用済みか残りか**——`75% 使用` か `25% 残り`。ウィンドウがどれだけ経ったかを示す時計の弧も付けられます。
- **動いていることがわかる**——エージェントの作業中はリング上で点が回ります。アカウントの状態に合わせて動くロボットも表示できます。姿は Dominik Scholz の Open Bot Avatar の 23 種類から選べ、フラットかふわふわの毛並みにできます。

<p align="center">
  <img src="Docs/images/panel.png" width="40%" alt="リングにポインタを乗せると、すべての上限とリセット時刻を並べたカードが開きます">
  <img src="Docs/images/glass.webp" width="40%" alt="Liquid Glass で表示した同じパネル">
</p>

### リングを指すと詳細

- **すべての上限とリセット時刻**を 1 枚のカードに。バーは連続か区切りかを選べます。
- **カードの内容**——アカウントごとにカードに出すものを選べます：プラン、読み取った時刻、使い切りの予測、使用量の推移、各上限の推定額、Claude Code の今週の製品別の割合、この Mac の記録から見た最近の使用量。
- **消費ペースの予測**——いまのペースではウィンドウのリセット前に使い切るときに知らせます。
- **メニューバー**——いちばん使っているリングを数字・小さなリング・上限の並びで。ダッシュボードも開けます。

<p align="center">
  <img src="Docs/images/detailed-card.png" width="620" alt="同じ Codex アカウントのコンパクトなカードと詳細カード">
</p>

<details>
<summary>メニューバーとダッシュボードを見る</summary>

<p align="center">
  <img src="Docs/images/menu-bar.png" width="620" alt="メニューバーの表示（数値、小さなリング、上限の分割表示）と、開いたメニューダッシュボード（バーは模型）">
</p>

</details>

### パネルの配置と通知

- **どこにでも**——左右、上、Dock の横、好きな場所に。使わないときは細い線にたたまれます。
- **選べる通知**——上限が線を越えたとき、使い切ったとき、リセット、週の上限が使い切らないままリセットされそうなとき、リセット券の期限が近いとき、チェックの失敗続き、残高不足、プロバイダの障害。
- **6 つの言語**——英語、簡体字中国語、繁体字中国語、日本語、韓国語、ロシア語。
- **任意の機能**——グローバルショートカット、アクティブなディスプレイへの追従、スクリーンショットから隠す。

<details>
<summary>配置と自動折りたたみを見る</summary>

<p align="center">
  <img src="Docs/images/placement.png" width="620" alt="画面上部に固定したレールと、使っていないときに折りたたまれた細い帯">
</p>

<p align="center">
  <img src="Docs/images/demo.gif" width="230" alt="画面の端に寄せた Pulse のフローティングレール">
</p>

</details>

### この Mac の状態

- **バッテリー、CPU、GPU、メモリ、通信速度**——**設定 › ユーティリティ** で選んだ項目が、フローティングパネルのサービスの後ろに並びます。
- **ポインタを合わせて詳細を表示**——バッテリーの残り時間、接続中の Bluetooth デバイスの残量、使用量の多いアプリ、直近 1 分間のダウンロードとアップロード。
- **更新間隔を選択可能**——1〜10 秒ごとに更新します。現在は macOS のみです。

<p align="center">
  <img src="Docs/images/utilities.png" width="620" alt="サービスの後ろに並ぶバッテリー、CPU、GPU、メモリ、通信速度と、CPU・メモリ・通信速度のカード">
</p>

### トークン使用量と振り返り

- **トークン使用量**——54 のローカルクライアントの使用量を公開 API 価格で推定し、日・モデル・エージェント別に、好きな期間で。モデルの価格は自分で設定することもできます。
- **推定額をあなたの通貨で**——米ドル、人民元、香港ドル、新台湾ドル、日本円、韓国ウォン、ロシア・ルーブル。
- **使用量のまとめ**——同じ記録から作る、1 日・1 週間・1 か月・1 年の共有できるカード。
- **1年の振り返り**——AI と過ごした 1 年を、アニメーションで。12 月 1 日から翌年 1 月 30 日まで。

<p align="center">
  <img src="Docs/images/recap.png" width="620" alt="1 週間・1 か月・1 年の振り返りカード">
</p>

<details>
<summary>トークン使用量の内訳を見る</summary>

<p align="center">
  <img src="Docs/images/spend.webp" width="47%" alt="トークン使用量：合計、種類別トークン、日ごとの傾向">
  &nbsp;&nbsp;
  <img src="Docs/images/spend-history.webp" width="47%" alt="トークン使用量：日別・月別・エージェント別">
</p>

</details>

### 稼働状況と外部連携

- **サービスの状態**——44 のプロバイダの公式ステータスページ。障害時には通知も。
- **接続診断**——数字の取得元と、サーバーの応答そのもの。
- **使い込む人に**——プロバイダごとの複数アカウント、自分のデータ源を足す拡張機能、スクリプト用の `Pulse --json`。

<details>
<summary>稼働状況と接続診断を見る</summary>

<p align="center">
  <img src="Docs/images/status-diagnostics.png" width="620" alt="プロバイダ自身のステータスページに基づくサービス状況と、接続診断">
</p>

</details>

**すべての機能の詳細**（英語）：[Docs/features.md](Docs/features.md)。

## 対応プロバイダとデータ経路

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

使用率は各サービスが返した値です。推定値にはその旨を表示し、データがない場合に数値を補うことはありません。

サービスに応じて、使用量 API、エディタのログイン情報、ローカルの言語サーバー、または入力したキーを使います。[全 87 サービスの接続方法](Docs/supported-services.md)（英語）。

## プライバシーとセキュリティ

- **Pulse のアカウントもサーバーもなし**——あなたの Mac が、あなた自身のログインで、使っているサービスにつなぎます。
- **接続先は六つだけ、すべてここに**——それらのサービス、その公開ステータスページ、モデル価格の [models.dev](https://models.dev)、米ドル以外の通貨を選んだときだけの [ExchangeRate-API](https://www.exchangerate-api.com)、更新と更新後の開発者からのメッセージに使う GitHub/Sparkle、GitHub に接続できないときだけ使う更新用ミラー [`update.qunqin.org`](Docs/update-mirror.md)（開発者が運用）。
- **キーは暗号化してこの Mac に**。Pulse が読むローカルの使用記録も Mac の外には出ません。

[詳細](Docs/features.md#privacy-and-security)（英語）。

## ソースからビルド

Pulse は **macOS 14 以降**で動作します。ソースからビルドするには、**macOS 26 SDK** を含む **Xcode** 本体と、[rustup](https://rustup.rs/) でインストールした安定版 Rust が必要です。

```bash
# リポジトリをクローン
git clone https://github.com/qunqin24/Pulse.git
cd Pulse
rustup target add aarch64-apple-darwin x86_64-apple-darwin

# アプリバンドルをビルド
./Scripts/bundle.sh

# 起動
open build.noindex/Pulse.app
```

バンドルせずに実行するには、`bash Scripts/build-rust.sh` に続けて `swift run Pulse` を実行します。通知とアプリ内更新はバンドルしたアプリでのみ動作します。ツールチェーンの設定は [Docs/build-from-source.md](Docs/build-from-source.md) を参照してください。リリースの手順：[Docs/releasing.md](Docs/releasing.md)。

## コントリビュート

リポジトリの文書化の仕方、退行させてはいけないもの、正しいページの更新方法：[CONTRIBUTING.md](CONTRIBUTING.md)。トピック別ドキュメントの地図：[Docs/README.md](Docs/README.md)。

## デザインの出典

Pulse は 2026 年 8 月に [**Vinz**（@hivinz_）](https://x.com/hivinz_/status/2092996055248126353) が X で共有した UI コンセプトに着想を得ています。Pulse は独立した実装で、インタラクション、機能、アニメーション、視覚的な細部はすべて独自のものです。Vinz は Pulse と提携しておらず、責任も負いません。

## コントリビューター

Pulse に貢献してくださったすべての方に感謝します。

<a href="https://github.com/qunqin24/Pulse/graphs/contributors">
  <img src="https://contrib.rocks/image?repo=qunqin24/Pulse" alt="Pulse のコントリビューター" />
</a>

## Pulse を応援する

<p align="center">
  <a href="https://github.com/qunqin24/Pulse/releases/latest"><img src="https://img.shields.io/github/v/release/qunqin24/Pulse?label=%E6%9C%80%E6%96%B0%E3%83%AA%E3%83%AA%E3%83%BC%E3%82%B9&color=black" alt="最新リリース"></a>
  <a href="https://github.com/qunqin24/Pulse/releases"><img src="https://img.shields.io/github/downloads/qunqin24/Pulse/total?label=%E3%83%80%E3%82%A6%E3%83%B3%E3%83%AD%E3%83%BC%E3%83%89%E6%95%B0&color=black" alt="ダウンロード数"></a>
  <a href="https://github.com/qunqin24/Pulse/stargazers"><img src="https://img.shields.io/github/stars/qunqin24/Pulse?label=%E3%82%B9%E3%82%BF%E3%83%BC&color=black" alt="GitHub スター"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/%E3%83%A9%E3%82%A4%E3%82%BB%E3%83%B3%E3%82%B9-Apache%202.0-blue" alt="Apache 2.0 ライセンス"></a>
</p>

<p align="center">
  <sub>Pulse は無料のオープンソースで、余暇の時間で開発・更新しています。<br>突然のレート制限から救われたら、作者にコーヒーを一杯どうぞ。</sub>
</p>

<p align="center">
  <a href="https://afdian.com/a/qunqin"><img src="https://img.shields.io/badge/Afdian-%E3%82%B3%E3%83%BC%E3%83%92%E3%83%BC%E3%82%92%E4%B8%80%E6%9D%AF-946CE6?style=for-the-badge" alt="Afdian で Pulse を応援"></a><br>
  <a href="Docs/images/pulse-social.jpg">Pulse のポスターを共有</a>
</p>

## ライセンス

[Apache 2.0](LICENSE) の下でライセンスされています。同梱のサードパーティ資産はそれぞれのライセンスを保持します。詳しくは [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) を参照してください。

## Star の推移

<a href="https://star-history.com/#qunqin24/Pulse&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date&theme=dark" />
    <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
    <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=qunqin24/Pulse&type=Date" />
  </picture>
</a>
