# コマンドライン：`Pulse --json`

`Pulse --json` は直近の値を JSON で出力します。ステータスバー、プロンプト、スクリプトで使えます。このページでは実行方法とすべてのフィールドを説明します。

## 実行する

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json
```

出力するのは、起動中の App が最後に保存した内容です。プロバイダに接続せず、認証情報を開かず、何も変更しないので、数秒ごとに実行しても問題ありません。

- App が起動していないと値は変わりません。`ageSeconds` を確認してください。
- パネルに表示されるアカウントだけを、パネルと同じ順で並べます。
- 一度も起動していない場合、一覧は空です。
- 出力は翻訳しません。あなたが付けた名前と拡張機能の文言は例外です。

## 最上位のフィールド

| フィールド | 意味 |
| --- | --- |
| `generatedAt` | 生成時刻（ISO 8601） |
| `accounts` | アカウントごとのオブジェクト |

## アカウント

値がないフィールドは省略します。

| フィールド | 意味 |
| --- | --- |
| `id` | `claudeCode`、追加アカウントは `claudeCode#<slot>`、拡張機能は `extension#<id>` |
| `provider` | プロバイダの識別子。拡張機能はすべて `extension` |
| `name` | 製品名。拡張機能は `Extension` |
| `label` | 表示に使う名前。あなたが付けた名前、拡張機能の名前、または製品名 |
| `plan` | プラン名（返される場合） |
| `creditBalance` | 残高の表示文字列（返される場合） |
| `unitBalance` | 通貨でない単位の残高：`amount`、`unit`（credits、points、HC）、確保済み分は `reserved` |
| `observedAt` | 読み取り時刻。読み取りがなければ省略 |
| `ageSeconds` | `generatedAt` と `observedAt` の差 |
| `source` | 取得方法（下記） |
| `settingsURL` | このアカウントの設定を開く `pulse://` リンク |
| `headline` | リングが表示する上限 |
| `windows` | すべての上限 |
| `metrics` | 拡張機能の指標。なければ省略 |

`source` の値は `endpoint`、`statusLine`、`desktopSession`、`appServer`、`kiroACP`、`languageServer`、`webSession`、`arkCLI`、`antigravityCLI`、`appCache`、`extension` です。未知の値があっても処理を続けてください。

## headline

| フィールド | 意味 |
| --- | --- |
| `windowId` | その上限の `id` |
| `usedPercent` | 整数。リングと同じ値 |
| `exhausted` | プロバイダが使い切りと報告したか |
| `resetsAt` | リセット時刻（わかる場合） |

## windows

| フィールド | 意味 |
| --- | --- |
| `id` | 上限の識別子 |
| `kind` | `fiveHour`、`daily`、`weekly`、`monthly`、`spend`、`balance`、`messages`、`topUp`、`credits`、`sharedCredits`、`planCredits`、`dedicatedCredits`、`rewardCredits`、または `other:<秒>` |
| `scope` | 対象の製品やモデルのグループ（あれば） |
| `label` | 拡張機能が付けた上限の名前 |
| `usedPercent` | 表示用の整数。少しでも使えば 0 より大きく、使い切るまでは 100 未満 |
| `usedFraction` | 丸めていない値。1 で使い切り |
| `exhausted` | プロバイダの報告に従う。`usedPercent >= 100` とは異なる |
| `windowSeconds` | 期間の長さ |
| `reportsLength` | `false` の場合、`windowSeconds` を実際の長さとして扱わないでください |
| `estimated` | 上限の量を Pulse が推定した場合 `true` |
| `estimatedFrom` | `planPrice`、`sinceTopUp`、`yourBudget` |
| `resetsAt` | リセット時刻（わかる場合） |
| `expiresAt` | 一部または全部が失効する時刻（リセットではない） |
| `expiringAmount` | そのとき失効する量 |

`kind` が `balance` の項目はプリペイド残高で、上限ではなく、リセットしません。

## metrics

| フィールド | 意味 |
| --- | --- |
| `id`、`label`、`unit` | 拡張機能が指定した内容。`unit` はない場合があります |
| `value` | 丸めていない値 |
| `history` | `{ "t", "v" }` の点を古い順に。なければ省略 |

## jq の例

`brew install jq` で `jq` を入れます。以下の `Pulse` は上のフルパスの意味です。

```bash
# アカウントごとに 1 行
Pulse --json | jq -r '.accounts[] | "\(.label) \(.headline.usedPercent // "–")%"'

# すべてのアカウントで最も使っている上限
Pulse --json | jq -r '[.accounts[] | select(.headline) | {n: .label, p: .headline.usedPercent}]
  | max_by(.p) | "\(.n) \(.p)%"'

# 30 分より古いアカウント
Pulse --json | jq -r '.accounts[] | select((.ageSeconds // 1e9) > 1800) | .label'
```

今後のバージョンでフィールドが増えることがあります。使わないものは無視してください。用意されたスクリプトは[連携](integrations.md)を参照してください。
