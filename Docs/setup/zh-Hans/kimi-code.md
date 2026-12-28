# 在 Pulse 中配置 Kimi Code

Pulse 显示 Kimi Code 套餐的限额：套餐规定的时间窗口（例如 5 小时或 3 小时限额）和每周额度。

## 需要准备

Kimi Code 会员（月之暗面 Moonshot AI 的编程套餐）。

## 步骤

1. 打开 [www.kimi.com/code/console](https://www.kimi.com/code/console)，即 Kimi Code 文档中链接的 **Kimi Code Console**，用 Kimi 账号登录并创建 API key。
   - 请使用此控制台创建的密钥，不要使用 Moonshot 开放平台（`platform.kimi.ai`）的密钥。后者是按 token 计费的独立产品，用于开发自己的应用，不能用来读取 Kimi Code 套餐的窗口。
2. 在 Pulse 中打开「设置 → Kimi Code」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出套餐的窗口和每周额度。

Kimi Code 不像 OpenCode Go 那样有本机备用来源，Pulse 无法自行发现，必须粘贴密钥。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴在 Kimi Code Console 创建的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 密钥在此无效，请在 Kimi Code Console 新建后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Kimi 返回了 Pulse 无法识别的内容，或套餐当前没有可报告的窗口。稍后再试。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询用量时只发送给 Kimi 自己的服务。
