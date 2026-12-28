# 在 Pulse 中配置 Helmcode

Pulse 显示 Helmcode 控制台上的用量：按积分计费的套餐显示本账单周期已用积分和周期结束时间；按 token 计费的套餐显示每个模型的每月上限（高级订阅还显示滚动限额）。

Pulse 目前只用样例回复验证过，没有用真实的 Helmcode 账号核对。

## 需要准备

Helmcode 两个控制台之一的账号，并已在浏览器中登录：

- **Helmcode Cloud**：[cloud.helmcode.com](https://cloud.helmcode.com/dashboard)
- **NaN Builders**：[cloud.nan.builders](https://cloud.nan.builders/dashboard)

推理用的 API key 在这里无效，控制台数据需要控制台的登录。

## 步骤

1. 在浏览器中登录控制台。
2. 在 Pulse 中打开「设置 → Helmcode」，开启 **在面板中显示**。
3. 在 **站点** 处选择 Helmcode Cloud 或 NaN Builders。两个站点各自保存登录信息，切换后需要重新读取。
4. 在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。
   - Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite：macOS 会请求一次钥匙串授权。
   - Safari：需要先在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限。
   - Firefox：无需额外操作。
5. 几秒后出现圆环。

如需改为粘贴登录信息，请复制控制台发往其 API（`cloud-api.helmcode.com` 或 `cloud-api.nan.builders`）请求的 `Cookie` 请求头，保存到同一栏。复制的 cURL 命令无效。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 没有找到登录信息。请先在 cloud.helmcode.com 登录。（或 cloud.nan.builders） | 浏览器中没有所选站点的登录信息。检查 **站点**，登录后再点击 **读取**。 |
| 请在设置中从浏览器读取登录信息。 | 点击 **从浏览器读取** 旁的 **读取**。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录控制台，再点击 **读取**。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Helmcode 返回了 Pulse 无法识别的内容，或没有返回任何额度。 |

## Pulse 读取的内容

Helmcode Cloud 只读取 `__Host-session` Cookie。NaN Builders 的会话 Cookie 没有公开名称，因此读取浏览器中 nan.builders 的全部 Cookie（分析类 Cookie 除外）。两者都加密保存在本机，查询用量时只发送给所选站点的 API；NaN Builders 只发送浏览器本来会发给该 API 的 Cookie。
