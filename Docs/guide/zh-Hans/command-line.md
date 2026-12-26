# 命令行：`Pulse --json`

`Pulse --json` 以 JSON 格式输出最近一次读数，供状态栏、提示符和脚本使用。本页说明运行方法和全部输出字段。

## 运行

```bash
/Applications/Pulse.app/Contents/MacOS/Pulse --json
```

它输出运行中的应用最后保存的数据，不访问任何服务商，不打开凭据，也不修改任何内容，每隔几秒运行一次也没有问题。

- 应用未运行时数据不再变化，请检查 `ageSeconds`。
- 只列出面板上显示的账号，顺序与面板一致。
- 从未运行过 Pulse 时，列表为空。
- 输出内容不做翻译，你起的名称和扩展自带的文字除外。

## 顶层字段

| 字段 | 含义 |
| --- | --- |
| `generatedAt` | 生成时间，ISO 8601 |
| `accounts` | 每个账号一个对象 |

## 账号

没有值的字段会省略。

| 字段 | 含义 |
| --- | --- |
| `id` | `claudeCode`；添加的账号为 `claudeCode#<slot>`；扩展为 `extension#<id>` |
| `provider` | 服务商标识；所有扩展均为 `extension` |
| `name` | 产品名称；扩展为 `Extension` |
| `label` | 应显示的名称：你起的名称、扩展名称或产品名称 |
| `plan` | 套餐名称（如有返回） |
| `creditBalance` | 余额的显示文字（如有返回） |
| `unitBalance` | 非货币单位的余额：`amount`、`unit`（credits、points 或 HC），冻结部分为 `reserved` |
| `observedAt` | 读数时间；没有读数时省略 |
| `ageSeconds` | `generatedAt` 减去 `observedAt` |
| `source` | 数据的获取方式，见下文 |
| `settingsURL` | 打开该账号设置的 `pulse://` 链接 |
| `headline` | 圆环显示的限额 |
| `windows` | 全部限额 |
| `metrics` | 扩展的指标；没有时省略 |

`source` 的取值有 `endpoint`、`statusLine`、`desktopSession`、`appServer`、`kiroACP`、`languageServer`、`webSession`、`arkCLI`、`antigravityCLI`、`appCache` 和 `extension`。遇到未知值请照常处理。

## headline

| 字段 | 含义 |
| --- | --- |
| `windowId` | 该限额的 `id` |
| `usedPercent` | 整数，与圆环显示一致 |
| `exhausted` | 服务商是否报告已用尽 |
| `resetsAt` | 重置时间（如已知） |

## windows

| 字段 | 含义 |
| --- | --- |
| `id` | 限额标识 |
| `kind` | `fiveHour`、`daily`、`weekly`、`monthly`、`spend`、`balance`、`messages`、`topUp`、`credits`、`sharedCredits`、`planCredits`、`dedicatedCredits`、`rewardCredits` 或 `other:<秒数>` |
| `scope` | 限额所属的产品或模型分组（如有） |
| `label` | 扩展为该限额起的名称 |
| `usedPercent` | 显示用整数：只要用过就大于 0，未完全用满则小于 100 |
| `usedFraction` | 未取整的读数，1 表示用满 |
| `exhausted` | 以服务商报告为准，不等于 `usedPercent >= 100` |
| `windowSeconds` | 周期长度 |
| `reportsLength` | 为 `false` 时，不要把 `windowSeconds` 当作真实长度 |
| `estimated` | 额度总量由 Pulse 推算时为 `true` |
| `estimatedFrom` | `planPrice`、`sinceTopUp` 或 `yourBudget` |
| `resetsAt` | 重置时间（如已知） |
| `expiresAt` | 部分或全部额度作废的时间（不是重置） |
| `expiringAmount` | 届时作废的数量 |

`kind` 为 `balance` 的条目是预付费余额，不是限额，不会重置。

## metrics

| 字段 | 含义 |
| --- | --- |
| `id`、`label`、`unit` | 扩展原样提供的内容；`unit` 可能没有 |
| `value` | 未取整的数值 |
| `history` | 数据点 `{ "t", "v" }`，按时间从早到晚；没有时省略 |

## jq 示例

用 `brew install jq` 安装 `jq`。下面的 `Pulse` 代表上文的完整路径。

```bash
# 每个账号一行
Pulse --json | jq -r '.accounts[] | "\(.label) \(.headline.usedPercent // "–")%"'

# 所有账号中用量最高的限额
Pulse --json | jq -r '[.accounts[] | select(.headline) | {n: .label, p: .headline.usedPercent}]
  | max_by(.p) | "\(.n) \(.p)%"'

# 数据超过 30 分钟的账号
Pulse --json | jq -r '.accounts[] | select((.ageSeconds // 1e9) > 1800) | .label'
```

以后的版本可能增加字段，请忽略用不到的字段。现成的脚本见[集成](integrations.md)。
