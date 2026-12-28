# 在 Pulse 中配置 OpenCode Go

Pulse 显示 OpenCode Go 套餐的剩余情况：5 小时限额、每周限额和每月限额。

## 需要准备

OpenCode Go 订阅（每月 10 美元）。无需安装任何软件，有密钥即可；如果你已经使用 `opencode` 命令行工具并在其中登录，Pulse 可以自动读取（见下文）。

## 步骤

1. 打开 [opencode.ai/auth](https://opencode.ai/auth) 并登录（或注册）。如尚未添加支付方式请添加，然后复制页面上显示的 API key。
   - 已经通过 `opencode` 命令行工具登录（`opencode auth login`，或在其中使用 `/connect`）时可跳过，Pulse 读取 OpenCode 自己保存的密钥。
2. 在 Pulse 中打开「设置 → OpenCode Go」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后面板上出现 OpenCode Go 圆环，账号页面列出 5 小时、每周和每月限额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 没有粘贴密钥，Pulse 也找不到 OpenCode 保存的密钥。请从 opencode.ai/auth 复制后粘贴。 |
| 这个 key 被拒绝，请在设置中检查。 | 密钥在此无效，请在 opencode.ai/auth 重新获取后粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | OpenCode 返回了 Pulse 尚无法识别的内容。本机无法处理，请稍后再试。 |

## Pulse 读取的内容

密钥加密保存在本机。设置中该栏留空时，Pulse 查找 OpenCode 命令行工具登录后自己保存的密钥；两种来源都没有密钥时不发送任何内容。密钥只在查询用量时发送给 OpenCode 自己的服务器。
