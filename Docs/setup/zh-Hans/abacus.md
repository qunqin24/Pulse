# 在 Pulse 中配置 Abacus AI

Pulse 显示你的 Abacus AI（ChatLLM / RouteLLM）算力积分：套餐总量中已用的部分，重置时间为下一个账单日。

## 需要准备

Abacus AI 订阅，并在浏览器中登录了 [apps.abacus.ai](https://apps.abacus.ai)。

## 步骤

1. 在浏览器中登录 [apps.abacus.ai](https://apps.abacus.ai)。
2. 在 Pulse 中打开「设置 → Abacus AI」，开启 **在面板中显示**。
3. 在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。
   - Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite：macOS 会请求一次钥匙串授权。
   - Safari：需要先在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限。
   - Firefox：无需额外操作。
4. 几秒后出现圆环。卡片显示「积分额度」，Abacus 返回时还显示下一个账单日和套餐。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 点击 **从浏览器读取** 旁的 **读取**。 |
| 没有找到登录信息。请先在 abacus.ai 登录。 | 所选浏览器中没有 Pulse 能识别的 Abacus 登录信息。请登录，或选择你使用 Abacus 的浏览器。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录 Abacus AI，再点击 **读取**。 |
| 未返回任何限额。 | Abacus 没有返回这个账号的积分总量。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | Abacus 返回了 Pulse 无法识别的内容。这些是 Abacus 网站自用的接口，可能发生变化。 |

## Pulse 读取的内容

Pulse 只保留浏览器中 Abacus 的登录 Cookie，加密保存在本机，只发送给 `apps.abacus.ai`，查询的内容与其网页相同：算力积分，以及账单日和套餐。
