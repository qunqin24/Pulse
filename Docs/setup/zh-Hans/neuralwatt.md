# 在 Pulse 中配置 Neuralwatt

Pulse 显示 Neuralwatt 订阅在当前周期的 kWh 额度、你为密钥设置的支出限额（如有），以及以美元计的预付费积分余额。

## 需要准备

带 API key 的 Neuralwatt 账号。订阅和支出限额不是必需的；没有时 Pulse 只显示余额。

## 步骤

1. 打开 [portal.neuralwatt.com](https://portal.neuralwatt.com/dashboard)，创建或复制 API key。
2. 在 Pulse 中打开「设置 → Neuralwatt」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环（没有订阅时显示余额）。账号页面列出带周期结束时间的每月限额和密钥的支出限额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 portal.neuralwatt.com 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 新建密钥后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Neuralwatt 返回了 Pulse 无法识别的内容，或既没有余额也没有额度。 |

## Pulse 读取的内容

密钥加密保存在本机，查询用量时只发送给 Neuralwatt 自己的服务（`api.neuralwatt.com`）。
