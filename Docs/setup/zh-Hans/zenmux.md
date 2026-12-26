# 在 Pulse 中配置 ZenMux

Pulse 显示 ZenMux 订阅的滚动 5 小时和 7 天配额，各为 ZenMux 报告的百分比，以及按量付费余额。

## 需要准备

ZenMux 订阅和**管理 API key**（Management API key）。调用模型用的普通 ZenMux API key 会被 Pulse 读取的接口拒绝。

## 步骤

1. 打开 [ZenMux 管理控制台](https://zenmux.ai/platform/management)，创建管理 API key。
2. 在 Pulse 中打开「设置 → ZenMux」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出 5 小时和每周限额及重置时间、套餐和余额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴管理 API key。 |
| 这个 key 被拒绝，请在设置中检查。 | 确认它是管理密钥而不是普通 API key，然后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | ZenMux 返回了 Pulse 无法识别的内容，或账号当前没有订阅配额。 |

## Pulse 读取的内容

密钥加密保存在本机，查询用量时只发送给 ZenMux 自己的服务（`zenmux.ai`）。
