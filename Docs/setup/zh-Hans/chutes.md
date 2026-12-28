# 在 Pulse 中配置 Chutes

Pulse 显示 Chutes 订阅的用量：滚动窗口和每月额度，各自给出 Chutes 报告的已用量与上限。

## 需要准备

Chutes 订阅和 API key（`cpk_…`）。没有订阅的按量付费账号没有可显示的额度。

## 步骤

1. 登录 [chutes.ai](https://chutes.ai)，创建 API key（见 Chutes 的[身份验证指南](https://chutes.ai/docs/getting-started/authentication)）。
2. 在 Pulse 中打开「设置 → Chutes」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出各项额度和重置时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 chutes.ai 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 新建密钥后重新粘贴。 |
| 这个账号没有带用量额度的套餐。 | Chutes 表示该账号没有生效的订阅。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Chutes 返回了 Pulse 无法识别的内容，或没有任何注明周期长度的额度。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询用量时只发送给 Chutes 自己的 API（`api.chutes.ai`）。
