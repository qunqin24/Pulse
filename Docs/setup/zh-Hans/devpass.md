# 在 Pulse 中配置 DevPass

Pulse 显示 DevPass 套餐在本账单周期的积分、高级模型的每周额度，以及密钥自身的支出上限（如有）。

## 需要准备

LLM Gateway 账号和普通 API key。可公开密钥（publishable key）读不到套餐状态。

## 步骤

1. 登录 [llmgateway.io](https://llmgateway.io)，创建或复制 API key。
2. 在 Pulse 中打开「设置 → DevPass」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出每周限额、积分额度和支出限额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 llmgateway.io 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 密钥未启用或是可公开密钥，请粘贴普通 API key。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 这个账号没有带用量额度的套餐。 | 账号为按量付费，且密钥没有支出上限。 |
| 无法解析返回的数据。 / 未返回任何限额。 | LLM Gateway 返回了 Pulse 无法识别的内容，或各项额度均为零。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询用量时只发送给 LLM Gateway 自己的 API（`api.llmgateway.io`）。
