# 在 Pulse 中配置 ClinePass

Pulse 显示 ClinePass 订阅的三项限额：5 小时窗口、每周窗口和每月额度，各自给出 Cline 报告的百分比。

## 需要准备

Cline 账号上的 ClinePass 订阅。按量付费的积分是另一项内容，不显示。

## 步骤

1. 登录 [app.cline.bot](https://app.cline.bot)，创建 API key。
2. 在 Pulse 中打开「设置 → ClinePass」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出三项限额和重置时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 app.cline.bot 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 新建密钥后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Cline 返回了 Pulse 无法识别的内容，或账号目前没有 ClinePass 限额。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询用量时只发送给 Cline 自己的服务（`api.cline.bot`）。
