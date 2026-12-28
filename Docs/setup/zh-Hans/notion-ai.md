# 在 Pulse 中配置 Notion AI

Pulse 显示 Notion AI 的用量额度，与 Notion 在 **Settings → Notion AI → Usage** 中报告的一致：滚动窗口（编写本页时为六小时）和账单周期，各自为已用积分与上限。

## 需要准备

**Business** 或 **Enterprise** 工作区中的 Notion 账号，并在浏览器中登录了 [app.notion.com](https://app.notion.com)。Free、Plus 和个人工作区没有可显示的用量额度。

如果你属于多个工作区，Pulse 读取第一个 Business 或 Enterprise 套餐的工作区。

## 步骤

1. 在浏览器中登录 Notion。
2. 在 Pulse 中打开「设置 → Notion AI」，开启 **在面板中显示**。
3. 在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。
   - Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite：macOS 会请求一次钥匙串授权。
   - Safari：需要先在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限。
   - Firefox：无需额外操作。
4. 几秒后出现圆环，账号页面列出两个窗口和各自的重置时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 点击 **从浏览器读取** 旁的 **读取**。 |
| 没有找到登录信息。请先在 notion.com 登录。 | 所选浏览器中没有 Notion 的登录信息。请登录，或选择你使用 Notion 的浏览器。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录 Notion，再点击 **读取**。 |
| 这个账号没有带用量额度的套餐。 | 工作区不是 Business 或 Enterprise 套餐，或你没有工作区。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Notion 返回了 Pulse 无法识别的内容。这些是 Notion 内部接口，可能发生变化。 |

## Pulse 读取的内容

Pulse 只保留浏览器中 Notion 的 `token_v2` 会话 Cookie，加密保存在本机，只发送给 `app.notion.com`，查询内容与 Notion 用量页面相同：你能看到哪些工作区，以及该工作区的额度。Custom Agents 和 Workers 按 Notion credits 计费，不在此额度内，Pulse 不读取。
