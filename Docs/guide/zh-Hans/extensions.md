# 编写扩展

扩展是你自己的程序，用来报告一个账号的用量，Pulse 用自己的圆环和卡片显示它。本页是扩展格式第 1 版的完整说明。

Pulse 不支持的服务可以用扩展接入，例如 API 中转站、公司内部的配额接口或个人脚本。一个扩展对应一个账号。

## 文件夹

```text
~/Library/Application Support/Pulse/Extensions/
  acme-quota/
    pulse-extension.json
    run
```

每个扩展单独占一个文件夹，直接放在 `Extensions` 下，里面是名为 `pulse-extension.json` 的清单和一个程序。程序可以是任何可执行文件，用 `chmod +x run` 赋予执行权限。

设置中的 **管理扩展** 页面显示该文件夹（**在访达中显示** 会创建它），在 **已找到** 下列出识别到的扩展，在 **无法使用** 下列出有问题的文件夹及原因。

Pulse 在启动时和打开该页面时读取文件夹。新增或修改扩展后，请点击 **重新查找**。

## 清单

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

| 字段 | 必填 | 规则 |
| --- | --- | --- |
| `schemaVersion` | 是 | 数字 `1`。 |
| `id` | 是 | 1–64 个字符：小写字母、数字、`.`、`-`、`_`，以字母或数字开头。Pulse 以它保存账号设置，改动后视为新账号。两个文件夹使用同一 ID 时，保留文件夹名排在前面的一个。 |
| `name` | 是 | 显示在卡片、设置和通知中。去除首尾空白，最长 60 个字符，不做翻译。 |
| `executable` | 是 | 相对于扩展文件夹的路径。解析链接和 `..` 之后必须是文件夹内的可执行文件。 |
| `timeoutSeconds` | 否 | 默认 20，限制在 1 到 60 之间。 |
| `icon` | 否 | 文件夹内 PNG 图片的相对路径。 |

读取清单不会运行任何程序。

### 图标

图标以原有颜色替换默认的拼图标记。必须是文件夹内的单张 PNG，不超过 256 KiB，长宽各在 1–1024 像素之间。不支持网址和绝对路径。图标不可用时沿用拼图标记，扩展照常工作。更换图标后请点击 **重新查找**。

## 运行方式

- 只有为该扩展开启 **在面板中显示** 后才运行，新扩展默认关闭。
- 每次刷新时运行，点击它的圆环时也会运行。多个扩展并行执行。
- 不带参数，标准输入为空，工作目录是扩展文件夹。

程序得到的是一组精简的环境变量，而不是 Pulse 的全部环境：

| 变量 | 值 |
| --- | --- |
| `HOME`、`USER`、`LOGNAME`、`TMPDIR`、`LANG`、`LC_ALL`、`LC_CTYPE`、`SHELL` | 原样传递（如已设置） |
| 代理变量 | 当前生效的代理，含自定义代理；选择 **不使用代理** 时没有 |
| `PATH` | `/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin` |
| `PULSE_EXTENSION_ID` | 清单中的 `id` |
| `PULSE_EXTENSION_SCHEMA` | `1` |

在终端里导出的令牌不会传给程序。

## 输出

向标准输出打印一个 JSON 对象，并以状态 0 退出。

```json
{
  "schemaVersion": 1,
  "plan": "Team",
  "limits": [
    {
      "id": "monthly",
      "label": "每月请求数",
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
      "label": "首字时间",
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

### 字段说明

| 字段 | 必填 | 规则 |
| --- | --- | --- |
| `schemaVersion` | 是 | `1`。 |
| `status` | 否 | 默认 `"ok"`，见[没有读数时](#没有读数时)。 |
| `plan` | 否 | 卡片上显示的套餐名，最长 60 个字符。 |
| `limits` | 否 | 数组或 `null`。每个可用条目是卡片上的一行。 |
| `limits[].label` | 是 | 行名称，最长 60 个字符。 |
| `limits[].id` | 否 | 建议提供且不重复。圆环固定到某条限额时按它记录；缺省时使用条目的位置。重复的 ID 只显示一次。 |
| `limits[].usedPercent` | 两种写法取其一 | 已用百分比，0 或更大；达到 100 视为用尽。 |
| `limits[].used`、`limits[].limit` | 两种写法取其一 | 数字，`used` 不小于 0，`limit` 大于 0。提供了 `usedPercent` 时忽略。 |
| `limits[].resetsAt` | 否 | ISO 8601 时间，可带小数秒。 |
| `limits[].windowSeconds` | 否 | 周期长度，整数秒。与 `resetsAt` 一起用于时间弧线；不确定时请省略。 |
| `balance` | 否 | 预付费余额。 |
| `balance.amount` | 有 `balance` 时必填 | JSON 数字，允许为负。 |
| `balance.currency` | 有 `balance` 时必填 | 三位 ISO 4217 代码，例如 `USD`、`CNY`。 |
| `metrics` | 否 | 不属于限额的指标数组。 |
| `metrics[].label` | 是 | 行名称，最长 60 个字符。 |
| `metrics[].value` | 是 | 有限的 JSON 数字。 |
| `metrics[].id` | 否 | 缺省时使用位置；重复的 ID 只显示一次。 |
| `metrics[].unit` | 否 | 显示在数值后面，不做换算，最长 16 个字符。 |
| `metrics[].history` | 否 | `{"t": 时间, "v": 数字}` 组成的数组，顺序不限。同一时间只保留一个点，最多保留最新的 120 个点。 |

### 限额与余额

除非用 **圆环显示** 固定了某一条，圆环显示用量最高的限额。Pulse 不编造数字：缺少可用数值或类型错误的条目会被略去，其余照常读取。余额缺少金额或货币代码时也会略去。限额和余额都没有时，卡片显示「未返回任何限额。」

只有余额、没有限额时，余额就是读数，扩展页面提供 **圆环计算方式**：**自上次充值**、**只看余额** 或 **我的预算**。余额为零或负数不会把账号标记为用尽。报告过余额后，页面提供 **余额提醒线**。

### 指标

最多按顺序读取四个指标。它们显示在卡片上限额和余额的下方，保留两位小数（极小的数值保留两位有效数字）。前两个带有至少两个不同时间数据点的指标会画出趋势线。扩展页面的 **指标** 部分列出全部指标，指针移到曲线上可查看每个点。指标不驱动圆环，单独也不算作读数。

### 没有读数时

把 `status` 设为下列值之一。Pulse 显示自己的文字，程序提供的自由文本不会显示。

| `status` | 显示内容 |
| --- | --- |
| `signedOut` | 扩展报告其登录信息已过期。 |
| `unreachable` | 服务没有响应。 |
| `rateLimited` | 查询过于频繁，正在降低刷新频率。 |
| `serverError` | 服务返回了错误。 |
| `noLimits` | 未返回任何限额。 |

其他状态值，或输出不是上述格式的对象，显示「无法解析返回的数据。」

## 完整示例

把下面内容保存为 `run`，与清单放在一起并赋予执行权限。它从自己的文件中读取密钥，报告中转站 `GET /v1/usage` 返回的余额。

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

请按你的服务修改地址和字段名。按点数计费的服务，请用带 `used` 和 `limit` 的限额来报告，不要当作余额。`/usr/bin/python3` 需要安装 Apple 的命令行开发者工具。

## 测试与开启

1. 在扩展文件夹中手动运行程序，应打印出 JSON 对象并以 0 退出。
2. 在设置中打开 **管理扩展**，点击 **重新查找**。
3. 打开扩展的页面，开启 **在面板中显示**。

页面中的 **扩展** 部分显示 **程序**、**时间限制** 和 **ID**。

## 限制与错误

- 超过时间限制仍在运行的程序会被终止，卡片提示扩展没有及时返回。
- 超过 256 KiB 的输出会被丢弃，因此无法解析。
- 退出状态非零时显示「扩展运行出错，已退出。」标准错误输出不会显示。
- 运行失败后保留最后一次成功的读数，并标为旧数据。

## Pulse 不提供什么

Pulse 不会为扩展读取、保存或传递任何凭据，登录由程序自己管理。程序以你的用户权限运行，请只安装信任的程序。

扩展不能绘制自己的界面，也不能向 Pulse 加载代码。一个程序不能报告多个账号，指标也不能显示在圆环上。
