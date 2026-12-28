# 命令列：`Pulse --json`

`Pulse --json` 以 JSON 格式輸出最近一次讀數，供狀態列、提示字元和指令碼使用。本頁說明執行方法與所有輸出欄位。

## 執行

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json
```

它輸出執行中的 App 最後儲存的資料，不連接任何服務商、不打開憑證，也不修改任何內容，每隔幾秒執行一次也沒有問題。

- App 未執行時資料不再變動，請檢查 `ageSeconds`。
- 只列出面板上顯示的帳號，順序與面板一致。
- 從未執行過 Pulse 時，清單為空。
- 輸出內容不做翻譯，你取的名稱和擴充功能自帶的文字除外。

## 頂層欄位

| 欄位 | 意義 |
| --- | --- |
| `generatedAt` | 產生時間，ISO 8601 |
| `accounts` | 每個帳號一個物件 |

## 帳號

沒有值的欄位會省略。

| 欄位 | 意義 |
| --- | --- |
| `id` | `claudeCode`；新增的帳號為 `claudeCode#<slot>`；擴充功能為 `extension#<id>` |
| `provider` | 服務商識別碼；所有擴充功能皆為 `extension` |
| `name` | 產品名稱；擴充功能為 `Extension` |
| `label` | 應顯示的名稱：你取的名稱、擴充功能名稱或產品名稱 |
| `plan` | 方案名稱（如有回報） |
| `creditBalance` | 餘額的顯示文字（如有回報） |
| `unitBalance` | 非貨幣單位的餘額：`amount`、`unit`（credits、points 或 HC），保留中的部分為 `reserved` |
| `observedAt` | 讀數時間；沒有讀數時省略 |
| `ageSeconds` | `generatedAt` 減去 `observedAt` |
| `source` | 資料取得方式，見下文 |
| `settingsURL` | 打開該帳號設定的 `pulse://` 連結 |
| `headline` | 圓環顯示的額度 |
| `windows` | 所有額度 |
| `metrics` | 擴充功能的指標；沒有時省略 |

`source` 的值有 `endpoint`、`statusLine`、`desktopSession`、`appServer`、`kiroACP`、`languageServer`、`webSession`、`arkCLI`、`antigravityCLI`、`appCache` 和 `extension`。遇到未知值請照常處理。

## headline

| 欄位 | 意義 |
| --- | --- |
| `windowId` | 該額度的 `id` |
| `usedPercent` | 整數，與圓環顯示一致 |
| `exhausted` | 服務商是否回報已用盡 |
| `resetsAt` | 重設時間（如已知） |

## windows

| 欄位 | 意義 |
| --- | --- |
| `id` | 額度識別碼 |
| `kind` | `fiveHour`、`daily`、`weekly`、`monthly`、`spend`、`balance`、`messages`、`topUp`、`credits`、`sharedCredits`、`planCredits`、`dedicatedCredits`、`rewardCredits` 或 `other:<秒數>` |
| `scope` | 額度所屬的產品或模型群組（如有） |
| `label` | 擴充功能為該額度取的名稱 |
| `usedPercent` | 顯示用整數：只要用過就大於 0，未完全用滿則小於 100 |
| `usedFraction` | 未取整的讀數，1 表示用滿 |
| `exhausted` | 以服務商回報為準，不等於 `usedPercent >= 100` |
| `windowSeconds` | 週期長度 |
| `reportsLength` | 為 `false` 時，請勿把 `windowSeconds` 當作真實長度 |
| `estimated` | 額度總量由 Pulse 推算時為 `true` |
| `estimatedFrom` | `planPrice`、`sinceTopUp` 或 `yourBudget` |
| `resetsAt` | 重設時間（如已知） |
| `expiresAt` | 部分或全部額度作廢的時間（不是重設） |
| `expiringAmount` | 屆時作廢的數量 |

`kind` 為 `balance` 的項目是預付餘額，不是額度，不會重設。

## metrics

| 欄位 | 意義 |
| --- | --- |
| `id`、`label`、`unit` | 擴充功能原樣提供的內容；`unit` 可能沒有 |
| `value` | 未取整的數值 |
| `history` | 資料點 `{ "t", "v" }`，由早到晚；沒有時省略 |

## jq 範例

用 `brew install jq` 安裝 `jq`。下面的 `Pulse` 代表上文的完整路徑。

```bash
# 每個帳號一行
Pulse --json | jq -r '.accounts[] | "\(.label) \(.headline.usedPercent // "–")%"'

# 所有帳號中用量最高的額度
Pulse --json | jq -r '[.accounts[] | select(.headline) | {n: .label, p: .headline.usedPercent}]
  | max_by(.p) | "\(.n) \(.p)%"'

# 資料超過 30 分鐘的帳號
Pulse --json | jq -r '.accounts[] | select((.ageSeconds // 1e9) > 1800) | .label'
```

之後的版本可能增加欄位，請忽略用不到的欄位。現成的指令碼請參閱[整合](integrations.md)。
