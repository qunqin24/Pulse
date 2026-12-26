# 在 Pulse 中配置 ZoomMate

Pulse 显示 ZoomMate AI 积分：当前账单周期预算上限中已用的部分，以及周期结束日期。

## 需要准备

带 ZoomMate 的 Zoom 账号，并在浏览器中登录了 [zoommate.zoom.us](https://zoommate.zoom.us)。

## 步骤

1. 在浏览器中登录 [zoommate.zoom.us](https://zoommate.zoom.us)。
2. 在 Pulse 中打开「设置 → ZoomMate」，开启 **在面板中显示**。
3. 在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。
   - Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite：macOS 会请求一次钥匙串授权。
   - Safari：需要先在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限。
   - Firefox：无需额外操作。
4. 几秒后出现圆环。卡片显示「积分额度」和周期结束时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 点击 **从浏览器读取** 旁的 **读取**。 |
| 没有找到登录信息。请先在 zoom.us 登录。 | 所选浏览器中没有 Zoom 的登录信息。请登录 zoommate.zoom.us，或选择你使用它的浏览器。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录 ZoomMate，再点击 **读取**。 |
| 未返回任何限额。 | 账号不限量或没有预算上限，没有可画圆环的基准。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | ZoomMate 返回了 Pulse 无法识别的内容。这些是 ZoomMate 网站自用的接口，可能发生变化。 |

## Pulse 读取的内容

Pulse 只保留浏览器中 Zoom 的会话 Cookie（及随附的 Cloudflare 验证 Cookie），加密保存在本机，只发送给 ZoomMate 的两个 API 主机 `ai.zoom.us` 和 `zoommate.zoom.us`。每次查询用会话换取一个短期令牌（与 ZoomMate 页面的做法相同），再用它读取积分状态。令牌不保存，账号内容不做任何修改。积分使用记录不读取。
