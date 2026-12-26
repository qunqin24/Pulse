# 在 Pulse 中配置 Windsurf

Pulse 显示 Windsurf 套餐的每日和每周配额，各为 Windsurf 报告的百分比，以及各自的重置时间。

> **正在使用 Devin？** Windsurf 现属 Cognition，Devin 应用即原来的 Windsurf 编辑器。如果使用 Devin 应用或 app.devin.ai，请在 Pulse 中配置 **Devin**，无需粘贴任何内容。本页的 Windsurf 条目读取 windsurf.com 自己的页面，适用于仍在那里管理的账号。

## 需要准备

Windsurf 账号，并在 Chrome、Edge、Brave 或其他 Chromium 浏览器中登录了 [windsurf.com](https://windsurf.com)。Windsurf 把登录保存在网页存储中而不是 Cookie 中，Safari 和 Firefox 不允许 Pulse 读取。

## 步骤

1. 打开 [windsurf.com/profile](https://windsurf.com/profile)，确认已登录。
2. 在 Pulse 中打开「设置 → Windsurf」，开启 **在面板中显示**。在 **连接** 下选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。
3. 几秒后出现圆环，账号页面列出每日和每周配额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 在 Windsurf 页面点击 **读取**。 |
| 没有找到登录信息。请先在 windsurf.com 登录。 | 在 Chromium 浏览器中登录 windsurf.com，然后再点击 **读取**。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | windsurf.com 已退出登录。重新登录后再点击 **读取**。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Windsurf 返回了 Pulse 无法识别的内容，或套餐没有配额。完全用尽的配额也可能缺失，因为 Windsurf 不发送为零的数值。 |

## Pulse 读取的内容

Pulse 读取的登录信息加密保存在本机，查询用量时只发送给 windsurf.com。Pulse 读取套餐名称和两项配额，不读取账号上的其他内容，也不做修改。退出 windsurf.com 会结束该会话。
