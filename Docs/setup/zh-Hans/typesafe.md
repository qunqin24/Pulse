# 在 Pulse 中配置 TypeSafe

Pulse 显示 TypeSafe 控制台账单页面上的积分余额。TypeSafe 不返回额度或百分比，因此读数就是余额。圆环是 Pulse 的估算，而不是 TypeSafe 报告的数字：账号页面的 **圆环计算方式** 决定基准，可选 **自上次充值**（默认）、**我的预算**，或 **只看余额**（不画圆环）。

## 需要准备

TypeSafe 账号，并在浏览器中登录了 [console.typesafe.ai](https://console.typesafe.ai)。推理用的 API key 读不到账单。

**TypeSafe 暂时不能使用「从浏览器读取」。** Pulse 只保留能按名称识别的 Cookie，而控制台会话 Cookie 的名称未知。需要从浏览器复制一次完整的 Cookie 请求头。

## 步骤

1. 在已登录的浏览器中打开 [console.typesafe.ai/settings/billing](https://console.typesafe.ai/settings/billing)。
2. 打开浏览器开发者工具（Safari：**开发 → 显示网页检查器**；Chrome：**查看 → 开发者 → 开发者工具**），进入 **Network**，刷新页面。
3. 点击第一个请求 `billing`，在请求头中复制 **Cookie** 的值，即 `name=value; name=value` 这一长串内容。
4. 在 Pulse 中打开「设置 → TypeSafe」，开启 **在面板中显示**。在 **连接** 下把它粘贴到 **登录 Cookie** 栏，点击 **保存**。
5. 几秒后账号显示余额。

控制台退出登录后，复制的请求头失效，请重复第 1–4 步。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 粘贴 Cookie 请求头（第 1–4 步）。 |
| 没有找到登录信息。请先在 console.typesafe.ai 登录。 | 「从浏览器读取」找不到 TypeSafe 的会话，请改为粘贴请求头（第 1–4 步）。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录控制台，粘贴新的 Cookie 请求头。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | TypeSafe 修改了账单页面，Pulse 无法识别。 |

## Pulse 读取的内容

你粘贴的请求头加密保存在本机，查询余额时只发送给 TypeSafe 控制台（`console.typesafe.ai`）。为找到页面的账单请求，Pulse 还会在不带 Cookie 的情况下打开控制台的公开脚本。
