# 在 Pulse 中配置 Augment Code

Pulse 显示本账单周期中 Augment Code 积分额度已用多少，以及周期结束时间。

## 需要准备

Augment Code 账号，并在浏览器中登录了 [app.augmentcode.com](https://app.augmentcode.com)。Pulse 读取这份浏览器登录信息；没有 API key 方式。

## 步骤

1. 在浏览器中登录 [app.augmentcode.com](https://app.augmentcode.com)。
2. 在 Pulse 中打开「设置 → Augment Code」，开启 **在面板中显示**。在 **从浏览器读取** 处选择浏览器（也可保留 **默认浏览器**），点击 **读取**。
   - Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite 把 Cookie 存在登录钥匙串中，macOS 可能请求一次授权。
   - Safari 需要在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限。
3. 几秒后出现圆环，账号页面显示已用积分和重置时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 没有找到登录信息。请先在 app.augmentcode.com 登录。 | 在该浏览器中登录，然后再点击 **读取**。 |
| 请在设置中从浏览器读取登录信息。 | 点击 **从浏览器读取** 旁的 **读取**。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录 app.augmentcode.com，再点击 **读取**。Pulse 无法自行续期浏览器登录。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Augment 返回了 Pulse 无法识别的内容，或没有说明本周期的积分总量；Pulse 不猜测额度。 |

## Pulse 读取的内容

Pulse 只保留浏览器中 Augment 的登录 Cookie，加密保存在本机，查询用量时只发送给 `app.augmentcode.com`。它读取积分数据、套餐名称和周期结束日期，不修改账号内容，也不会自行保持会话。
