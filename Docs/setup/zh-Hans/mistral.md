# 在 Pulse 中配置 Mistral

Pulse 显示 Mistral 订阅包含的额度（API 和 Vibe），各自为 Mistral 报告的百分比，以及账号上可用的积分。

## 需要准备

能登录 [admin.mistral.ai](https://admin.mistral.ai) 的 Mistral 账号。只有订阅包含额度时才显示额度；积分余额始终显示。

## 步骤

1. 在浏览器中登录 [admin.mistral.ai](https://admin.mistral.ai/organization/usage)。
2. 在 Pulse 中打开「设置 → Mistral」，开启 **在面板中显示**。在 **连接** 下选择登录所用的浏览器，点击 **读取**。浏览器可能请求钥匙串授权。
3. 几秒后账号出现，每项额度一个圆环，并显示可用积分。

如果读取找不到登录信息，可以把任意发往 `admin.mistral.ai` 的请求的 **Cookie** 请求头（在浏览器开发者工具的 **Network** 标签页中）粘贴到 **登录 Cookie** 栏，点击 **保存**。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 点击 **读取**，或粘贴 Cookie 请求头。其中必须包含名称以 `ory_session_` 开头的 Cookie。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录 admin.mistral.ai，再点击 **读取**。 |
| 没有找到登录信息。请先在 mistral.ai 登录。 | 在所选浏览器中登录 admin.mistral.ai，然后再点击 **读取**。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 未返回任何限额。 | Mistral 没有返回该账号的额度，也没有返回积分余额。 |

## Pulse 读取的内容

登录信息加密保存在本机。其中只有 `ory_session_…` 和 `csrftoken` 两类 Cookie 会被发送，且只发给 Mistral 自己的站点：`admin.mistral.ai`，以及订阅页面没有 Vibe 数据时访问的 `console.mistral.ai`。
