# 撰寫擴充功能

擴充功能是你自己的程式，用來回報一個帳號的用量，Pulse 會以自己的圓環和卡片顯示。本頁是擴充功能格式第 1 版的完整說明。

Pulse 不支援的服務可以用擴充功能接入，例如 API 中繼站、公司內部的配額介面或個人指令碼。一個擴充功能對應一個帳號。

## 資料夾

```text
~/Library/Application Support/Pulse/Extensions/
  acme-quota/
    pulse-extension.json
    run
```

每個擴充功能各有一個資料夾，直接放在 `Extensions` 下，裡面是名為 `pulse-extension.json` 的資訊清單和一個程式。程式可以是任何可執行檔，請用 `chmod +x run` 賦予執行權限。

設定中的 **管理擴充功能** 頁面顯示此資料夾（**在 Finder 中顯示** 會建立它），在 **已找到** 下列出辨識到的擴充功能，在 **無法使用** 下列出有問題的資料夾與原因。

Pulse 在啟動時和打開該頁面時讀取資料夾。新增或修改擴充功能後，請按一下 **重新尋找**。

## 資訊清單

```json
{
  "schemaVersion": 1,
  "id": "acme-quota",
  "name": "Acme Quota",
  "executable": "run",
  "timeoutSeconds": 20,
  "icon": "icon.png"
}
```

| 欄位 | 必填 | 規則 |
| --- | --- | --- |
| `schemaVersion` | 是 | 數字 `1`。 |
| `id` | 是 | 1–64 個字元：小寫字母、數字、`.`、`-`、`_`，以字母或數字開頭。Pulse 以它儲存帳號設定，改動後視為新帳號。兩個資料夾用同一個 ID 時，保留資料夾名稱排序在前的那一個。 |
| `name` | 是 | 顯示在卡片、設定與通知中。去除前後空白，最長 60 個字元，不做翻譯。 |
| `executable` | 是 | 相對於擴充功能資料夾的路徑。解析連結與 `..` 後必須是資料夾內的可執行檔。 |
| `timeoutSeconds` | 否 | 預設 20，限制在 1 到 60 之間。 |
| `icon` | 否 | 資料夾內 PNG 圖片的相對路徑。 |

讀取資訊清單不會執行任何程式。

### 圖示

圖示會以原本的顏色取代預設的拼圖標記。必須是資料夾內的單張 PNG，不超過 256 KiB，長寬各在 1–1024 像素之間。不支援網址和絕對路徑。圖示無法使用時沿用拼圖標記，擴充功能照常運作。更換圖示後請按一下 **重新尋找**。

## 執行方式

- 只有為該擴充功能開啟 **在面板中顯示** 後才執行，新擴充功能預設關閉。
- 每次更新時執行，按一下它的圓環時也會執行。多個擴充功能平行執行。
- 不帶參數，標準輸入為空，工作目錄是擴充功能資料夾。

程式取得的是一組精簡的環境變數，而不是 Pulse 的完整環境：

| 變數 | 值 |
| --- | --- |
| `HOME`、`USER`、`LOGNAME`、`TMPDIR`、`LANG`、`LC_ALL`、`LC_CTYPE`、`SHELL` | 原樣傳遞（如已設定） |
| 代理變數 | 目前生效的代理，含自訂代理；選擇 **不使用代理** 時沒有 |
| `PATH` | `/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin` |
| `PULSE_EXTENSION_ID` | 資訊清單中的 `id` |
| `PULSE_EXTENSION_SCHEMA` | `1` |

在終端機裡匯出的權杖不會傳給程式。

## 輸出

向標準輸出印出一個 JSON 物件，並以狀態 0 結束。

```json
{
  "schemaVersion": 1,
  "plan": "Team",
  "limits": [
    {
      "id": "monthly",
      "label": "每月請求數",
      "usedPercent": 42.5,
      "resetsAt": "2027-01-01T00:00:00Z",
      "windowSeconds": 2592000
    },
    { "id": "tokens", "label": "Token", "used": 30000, "limit": 120000 }
  ],
  "balance": { "amount": 16.33, "currency": "USD" },
  "metrics": [
    {
      "id": "ttft",
      "label": "首字時間",
      "value": 320,
      "unit": "ms",
      "history": [
        { "t": "2026-12-01T14:00:00+08:00", "v": 410 },
        { "t": "2026-12-01T15:00:00+08:00", "v": 320 }
      ]
    }
  ]
}
```

### 欄位說明

| 欄位 | 必填 | 規則 |
| --- | --- | --- |
| `schemaVersion` | 是 | `1`。 |
| `status` | 否 | 預設 `"ok"`，請參閱[沒有讀數時](#沒有讀數時)。 |
| `plan` | 否 | 卡片上顯示的方案名稱，最長 60 個字元。 |
| `limits` | 否 | 陣列或 `null`。每個可用項目是卡片上的一列。 |
| `limits[].label` | 是 | 列名稱，最長 60 個字元。 |
| `limits[].id` | 否 | 建議提供且不重複。圓環固定到某條額度時依它記錄；省略時使用項目位置。重複的 ID 只顯示一次。 |
| `limits[].usedPercent` | 兩種寫法擇一 | 已用百分比，0 以上；達到 100 視為用盡。 |
| `limits[].used`、`limits[].limit` | 兩種寫法擇一 | 數字，`used` 不小於 0，`limit` 大於 0。提供 `usedPercent` 時忽略。 |
| `limits[].resetsAt` | 否 | ISO 8601 時間，可含小數秒。 |
| `limits[].windowSeconds` | 否 | 週期長度，整數秒。與 `resetsAt` 一起用於時間弧線；不確定時請省略。 |
| `balance` | 否 | 預付餘額。 |
| `balance.amount` | 有 `balance` 時必填 | JSON 數字，可為負值。 |
| `balance.currency` | 有 `balance` 時必填 | 三個字母的 ISO 4217 代碼，例如 `USD`、`TWD`。 |
| `metrics` | 否 | 不屬於額度的指標陣列。 |
| `metrics[].label` | 是 | 列名稱，最長 60 個字元。 |
| `metrics[].value` | 是 | 有限的 JSON 數字。 |
| `metrics[].id` | 否 | 省略時使用位置；重複的 ID 只顯示一次。 |
| `metrics[].unit` | 否 | 顯示在數值後方，不做換算，最長 16 個字元。 |
| `metrics[].history` | 否 | `{"t": 時間, "v": 數字}` 組成的陣列，順序不限。同一時間只保留一點，最多保留最新的 120 點。 |

### 額度與餘額

除非用 **圓環顯示** 固定了某一條，圓環顯示用量最高的額度。Pulse 不編造數字：缺少可用數值或型別錯誤的項目會略去，其餘照常讀取。餘額缺少金額或幣別時也會略去。額度和餘額都沒有時，卡片顯示「沒有回報任何額度。」

只有餘額、沒有額度時，餘額就是讀數，擴充功能頁面提供 **圓環計算方式**：**自上次儲值**、**只看餘額** 或 **我的預算**。餘額為零或負數不會把帳號標為用盡。回報過餘額後，頁面提供 **餘額提醒線**。

### 指標

最多依序讀取四個指標。它們顯示在卡片上額度與餘額下方，保留兩位小數（極小的數值保留兩位有效數字）。前兩個含有至少兩個不同時間資料點的指標會畫出趨勢線。擴充功能頁面的 **指標** 部分列出所有指標，指標移到曲線上可查看每一點。指標不驅動圓環，單獨也不算讀數。

### 沒有讀數時

把 `status` 設為下列值之一。Pulse 顯示自己的文字，程式提供的自由文字不會顯示。

| `status` | 顯示內容 |
| --- | --- |
| `signedOut` | 擴充功能回報其登入資訊已過期。 |
| `unreachable` | 服務沒有回應。 |
| `rateLimited` | 查詢太頻繁，正在降低檢查頻率。 |
| `serverError` | 服務回傳了錯誤。 |
| `noLimits` | 沒有回報任何額度。 |

其他狀態值，或輸出不是上述格式的物件，顯示「無法解析回傳的資料。」

## 完整範例

把下面內容存為 `run`，和資訊清單放在一起並賦予執行權限。它從自己的檔案讀取金鑰，回報中繼站 `GET /v1/usage` 回傳的餘額。

```sh
#!/bin/sh
key=$(cat "$HOME/.config/my-relay/key") || { echo '{"schemaVersion":1,"status":"signedOut"}'; exit 0; }
reply=$(curl -fsS -H "Authorization: Bearer $key" https://relay.example.com/v1/usage) \
  || { echo '{"schemaVersion":1,"status":"unreachable"}'; exit 0; }
echo "$reply" | /usr/bin/python3 -c '
import json, sys
r = json.load(sys.stdin)
left = r.get("remaining", r.get("balance"))
print(json.dumps({"schemaVersion": 1,
  "balance": {"amount": float(left), "currency": r.get("unit", "USD")}}))'
```

請依你的服務修改位址和欄位名稱。以點數計費的服務，請用含 `used` 與 `limit` 的額度回報，不要當作餘額。`/usr/bin/python3` 需要安裝 Apple 的命令列開發者工具。

## 測試與開啟

1. 在擴充功能資料夾中手動執行程式，應印出 JSON 物件並以 0 結束。
2. 在設定中打開 **管理擴充功能**，按一下 **重新尋找**。
3. 打開該擴充功能的頁面，開啟 **在面板中顯示**。

頁面中的 **擴充功能** 部分顯示 **程式**、**時間限制** 與 **ID**。

## 限制與錯誤

- 超過時間限制仍在執行的程式會被終止，卡片提示擴充功能沒有及時回應。
- 超過 256 KiB 的輸出會被丟棄，因此無法解析。
- 結束狀態非零時顯示「擴充功能執行出錯，已結束。」標準錯誤輸出不會顯示。
- 執行失敗後保留最後一次成功的讀數，並標為舊資料。

## Pulse 不提供什麼

Pulse 不會為擴充功能讀取、儲存或傳遞任何憑證，登入由程式自行管理。程式以你的使用者權限執行，請只安裝信任的程式。

擴充功能不能繪製自己的介面，也不能向 Pulse 載入程式碼。一個程式不能回報多個帳號，指標也不能顯示在圓環上。
