# 在 Pulse 中配置 Raycast AI

Pulse 显示 Raycast AI 积分：本周期额度已用多少，下一批积分何时到账。

## 需要准备

带 AI 积分的 Raycast 账号（Pro 或更高套餐），并在浏览器中登录了 raycast.com。

## 步骤

1. 在浏览器中登录 [www.raycast.com](https://www.raycast.com)。
2. 在 Pulse 中打开「设置 → Raycast AI」，开启 **在面板中显示**。在 **从浏览器读取** 处选择浏览器（也可保留 **默认浏览器**），点击 **读取**。
   - Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite 把 Cookie 存在登录钥匙串中，macOS 会请求一次授权。
   - Safari 需要在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限。
   - Firefox 无需额外操作。
3. 几秒后出现圆环，账号页面显示积分额度和续期时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 在浏览器中登录 www.raycast.com，然后再点击 **读取**。 |
| 没有找到登录信息。请先在 www.raycast.com 登录。 | Pulse 查看了浏览器，没有找到 Raycast 登录。登录后再点击 **读取**。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录 www.raycast.com，再点击 **读取**。Pulse 无法自行续期浏览器登录。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Raycast 返回了 Pulse 无法识别的内容，或账号没有积分总量（例如没有 AI 套餐）。 |

## Pulse 读取的内容

Pulse 只读取浏览器中 Raycast 的会话 Cookie 和 CSRF Cookie，加密保存在本机，只发送给 `www.raycast.com`，请求与 Raycast 设置页面查询积分时相同。本机 Raycast 应用的任何内容都不读取。
