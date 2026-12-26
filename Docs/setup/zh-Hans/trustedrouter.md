# 在 Pulse 中配置 TrustedRouter

Pulse 显示某个 TrustedRouter API key 上设置的支出限额：总限额以及每日、每周或每月限额，各自给出已用和剩余的美元金额。每日、每周、每月限额还显示重置时间（按 UTC 日、周一起算的周、自然月）。

没有任何限额的密钥显示「未返回任何限额。」：此时 TrustedRouter 只报告该密钥已花费的金额，Pulse 没有可对照的限额。在 TrustedRouter 控制台为密钥设置限额即可看到圆环。

## 需要准备

TrustedRouter 账号和用于调用模型的 API key，不需要管理密钥。

## 步骤

1. 在 TrustedRouter 控制台打开 [API keys](https://trustedrouter.com/console/api-keys)。新建或使用已有密钥，没有限额的请设置一个。
2. 在 Pulse 中打开「设置 → TrustedRouter」，开启 **在面板中显示**。在 **连接** 下把密钥（不带 `Bearer ` 前缀）粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面显示各项限额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 TrustedRouter 控制台的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 密钥错误、已停用或过期，新建后重新粘贴。 |
| 未返回任何限额。 | 该密钥没有支出限额，请在控制台设置。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | TrustedRouter 返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

密钥加密保存在本机，查询限额时只发送给 TrustedRouter 的 API（`api.trustedrouter.com`）。Pulse 从不用它调用模型。
