# 在 Pulse 中配置硅基流动（中国站）

Pulse 显示硅基流动中国站（siliconflow.cn）账号的余额，单位为人民币，与控制台一致。硅基流动只返回余额、没有额度，因此读数就是余额。圆环是 Pulse 的估算，而不是硅基流动报告的数字：账号页面的 **圆环计算方式** 决定基准，可选 **自上次充值**（默认）、**我的预算**，或 **只看余额**（不画圆环）。

硅基流动已于 2026 年 8 月 14 日停用返回中国站余额的 API，因此 Pulse 改从已登录的控制台会话读取，而不使用密钥。国际站（siliconflow.com）账号请使用 [SiliconFlow](siliconflow.md)。

Pulse 目前只用样例回复验证过，没有用真实的硅基流动账号核对。

## 需要准备

硅基流动中国站账号，并在浏览器中登录了 [cloud.siliconflow.cn](https://cloud.siliconflow.cn)。

## 步骤

1. 在浏览器中登录 [cloud.siliconflow.cn](https://cloud.siliconflow.cn)。
2. 在 Pulse 中打开「设置 → SiliconFlow (China)」，开启 **在面板中显示**。
3. 在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。
   - Chrome 和 Edge：macOS 会请求一次钥匙串授权。
   - Safari：需要先在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限。
   - Firefox：无需额外操作。
4. 几秒后账号显示余额。

如需手动粘贴登录信息：打开[账单页面](https://cloud.siliconflow.cn/me/expensebill)和浏览器开发者工具（Network 标签页），刷新页面，选一个发往 `cloud.siliconflow.cn` 的请求，复制其 `Cookie` 请求头，粘贴到该服务商的设置页面并保存。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 没有找到登录信息。请先在 siliconflow.cn 登录。 | 浏览器中没有硅基流动的登录信息。在 cloud.siliconflow.cn 登录后再点击 **读取**。 |
| 请在设置中从浏览器读取登录信息。 | 点击 **从浏览器读取** 旁的 **读取**，或粘贴 Cookie 请求头。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 在同一浏览器中重新登录 cloud.siliconflow.cn，再点击 **读取**。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | 硅基流动返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

只读取浏览器为 siliconflow.cn 保存的 Cookie 中的控制台会话 `__SF_auth.session-token`。它加密保存在本机，查询余额时只发送给 cloud.siliconflow.cn。每次查询先打开账单页面以确定账号，再向控制台钱包查询该账号余额。账单页面给出的账号 ID 只用于这一次查询，不保存。
