# 在 Pulse 中配置 LongCat

Pulse 显示 LongCat API 开放平台的额度：当前生效 token 包中已用的 token，没有 token 包时按账号额度计算；还显示加油包及最早到期的一个。

## 需要准备

LongCat 账号，以及在 [longcat.chat](https://longcat.chat/platform/) 登录过的浏览器（Safari、Chrome、Edge、Brave、Arc、Vivaldi、ego lite 或 Firefox）。

## 步骤

1. 在 [longcat.chat](https://longcat.chat/platform/) 登录，打开一次平台的用量页面。
2. 在 Pulse 中打开「设置 → LongCat」，开启 **在面板中显示**。在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。Mac 可能询问是否允许 Pulse 使用该浏览器的钥匙串条目。
3. 几秒后出现圆环，账号页面列出额度和加油包。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 在设置的 **从浏览器读取** 处点击 **读取**。 |
| 没有找到登录信息。请先在 longcat.chat 登录。 | 在所选浏览器中登录 longcat.chat，然后重新读取。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录 longcat.chat，再点击 **读取**。 |
| 未返回任何限额。 | LongCat 返回的数据中，没有同时给出总量和已用量或剩余量的额度或加油包。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | LongCat 返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

Pulse 只保留 `longcat.chat` 的 `passport_token` 和 `uid` 两个 Cookie，加密保存在本机，只发送给 `longcat.chat`。携带它们时从不跟随重定向。
