# 在 Pulse 中配置 GitHub Copilot

Pulse 显示 GitHub Copilot 每月请求配额还剩多少，分为三项：高级请求、聊天和代码补全（以套餐实际包含的为准）。

## 需要准备

任意 GitHub Copilot 套餐（Free、Pro、Pro+、Business 或 Enterprise），以及能在浏览器中登录的 GitHub 账号。

## 步骤

1. 在 Pulse 中打开「设置 → GitHub Copilot」，开启 **在面板中显示**。
2. 在同一页面的 **GitHub 账号** 处点击 **登录…**。
3. Pulse 把一个简短的验证码复制到剪贴板，并在浏览器中打开 GitHub 的设备登录页面。如尚未登录 GitHub，请先登录。页面要求时粘贴验证码（GitHub 有意不自动填写），然后点击「Authorize」。
4. 回到 Pulse，**GitHub 账号** 一行显示已登录，面板上 GitHub Copilot 的圆环显示数据。

Pulse 只向 GitHub 申请 `read:user` 权限，除配额数字外，看不到也改不了你的仓库或 Copilot 的请求记录。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中重新登录这个账号。 | 点击 **重新登录…**，重复上述步骤。 |
| 服务没有响应。 | 点击 **重试**，多半是临时的网络问题。 |
| 查询过于频繁，正在降低刷新频率。 | 一分钟后点击 **重试**；Pulse 正在暂停查询，避免频繁访问 GitHub。 |
| 服务返回了错误。 | 点击 **重试**。持续出现时，可能是 GitHub 端的问题。 |
| 无法解析返回的数据。 | 返回格式发生了变化。稍后再试；持续出现时请[反馈](https://github.com/qunqin24/Pulse/issues)。 |
| 未返回任何限额。 | 该套餐没有返回 Pulse 查找的三项配额中的任何一项。 |

## Pulse 读取的内容

GitHub 登录令牌加密保存在本机，只发送给 GitHub（附带 Copilot 请求头）以查询当前配额。Pulse 不会看到你的代码或 Copilot 聊天记录。
