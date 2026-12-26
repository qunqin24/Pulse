# 在 Pulse 中配置 GitKraken AI

Pulse 显示 GitKraken AI 积分已用多少；组织有共享池时一并显示。

## 需要准备

带 AI 积分的 GitKraken 账号。GitKraken 不提供用于此目的的 API key；Pulse 使用 GitKraken 用量页面发送的访问令牌，需要手动复制。令牌会过期，过期后重新复制。

## 步骤

1. 登录 [gitkraken.dev/account#ai-usage](https://gitkraken.dev/account#ai-usage)。打开浏览器开发者工具（Network 标签页），刷新页面，选中发往 `api.gitkraken.dev/v1/ai-tasks/usage` 的请求，复制 **Authorization** 请求头中 `Bearer ` 之后的全部内容（连同 `Bearer ` 粘贴也可以）。
2. 在 Pulse 中打开「设置 → GitKraken AI」，开启 **在面板中显示**。在 **连接** 下把令牌粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出积分（及组织共享池）和重置时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴从用量请求中复制的令牌。 |
| 这个 key 被拒绝，请在设置中检查。 | 令牌已过期或复制不完整，按同样步骤重新复制。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | GitKraken 返回了 Pulse 无法识别的内容，或额度为无限或零，两种情况都没有百分比可显示。 |

## Pulse 读取的内容

令牌加密保存在本机，Pulse 查询用量时只发送给 GitKraken 自己的 API（`api.gitkraken.dev`）。读取的是令牌默认组织的数据，暂不支持选择其他组织。
