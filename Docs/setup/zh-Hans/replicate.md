# 在 Pulse 中配置 Replicate

Pulse 显示 Replicate 账号剩余的预付费额度。Replicate 不返回额度或百分比，因此读数就是余额。圆环是 Pulse 的估算，而不是 Replicate 报告的数字：账号页面的 **圆环计算方式** 决定基准，可选 **自上次充值**（默认）、**我的预算**，或 **只看余额**（不画圆环）。

## 需要准备

Replicate 账号，并在本机浏览器中登录了 [replicate.com](https://replicate.com)。Replicate 的 API token 读不到账单，因此不使用。

## 步骤

1. 在本机的 Safari、Chrome、Firefox 或其他浏览器中登录 [replicate.com](https://replicate.com)。
2. 在 Pulse 中打开「设置 → Replicate」，开启 **在面板中显示**。
3. 在 **连接** 下 **从浏览器读取** 处选择浏览器（也可保留 **默认浏览器**），点击 **读取**。Chrome 系浏览器可能请求钥匙串授权，以访问其 Cookie 存储。
4. 几秒后账号显示余额。

如果你属于某个组织，Pulse 读取 Replicate 账单页面打开的那个账号。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 执行第 3 步。 |
| 没有找到登录信息。请先在 replicate.com 登录。 | 在所选浏览器中登录 replicate.com，然后再点击 **读取**。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录 replicate.com，再点击 **读取**。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | Replicate 修改了账单页面，Pulse 无法识别。 |
| 未返回任何限额。 | Replicate 没有返回该账号的余额。 |

## Pulse 读取的内容

Pulse 只保留 replicate.com 的 `sessionid` 和 `csrftoken` Cookie，加密保存在本机，只发送给 replicate.com：一次访问账单页面（以确定账号），一次查询该账号的余额。
