# 在 Pulse 中配置 Qwen Cloud

Pulse 显示 Qwen Cloud 个人 Token Plan 的额度：5 小时窗口、每周窗口，以及套餐包含时的每月额度，各为 Qwen Cloud 报告的已用比例。

## 需要准备

Qwen Cloud 个人 Token Plan，以及在 [home.qwencloud.com](https://home.qwencloud.com/billing/subscription/token-plan-individual) 登录过的浏览器（Safari、Chrome、Edge、Brave、Arc、Vivaldi、ego lite 或 Firefox）。

## 步骤

1. 在 [home.qwencloud.com](https://home.qwencloud.com/billing/subscription/token-plan-individual) 登录，打开一次 Token Plan 页面。
2. 在 Pulse 中打开「设置 → Qwen Cloud」，开启 **在面板中显示**。在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。Mac 可能询问是否允许 Pulse 使用该浏览器的钥匙串条目。
3. 几秒后出现圆环，账号页面列出各窗口和重置时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 在设置的 **从浏览器读取** 处点击 **读取**。 |
| 没有找到登录信息。请先在 qwencloud.com 登录。 | 在所选浏览器中登录 home.qwencloud.com，然后重新读取。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录 home.qwencloud.com，再点击 **读取**。 |
| 这个账号没有带用量额度的套餐。 | Qwen Cloud 认为该账号没有 Token Plan 订阅。 |
| 未返回任何限额。 | Qwen Cloud 没有返回 5 小时、每周或每月数据。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | Qwen Cloud 返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

Pulse 只保留 `qwencloud.com` 的登录 Cookie（登录票据、账号标记、CSRF 令牌、浏览器标识和安全令牌），加密保存在本机，只发送给 Qwen Cloud 自己的主机（`home.qwencloud.com` 和 `cs-data.qwencloud.com`）。携带它们时从不跟随重定向。
