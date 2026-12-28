# 在 Pulse 中配置 Open Design

Pulse 显示 Open Design 套餐（含 OpenDesign Go）的积分限额和各自的重置时间（Go 为 5 小时和 7 天，Plus、Pro 和 Max 为 7 天），套餐名称，以及 Open Design 返回时的钱包余额。

## 需要准备

带套餐的 Open Design 账号，以及本机上的以下任一项：

- **在 [open-design.ai](https://open-design.ai/cloud/dashboard) 登录过的浏览器。** 即使你只在 Codex、Claude Code 或 CC Switch 中使用 OpenDesign Go 的 API key、从未安装过应用，这种方式也适用。
- **已登录的 Open Design 应用。** 它把登录保存在 `~/.amr/config.json`，Pulse 无需其他步骤即可读取。

OpenDesign Go 的 API key 本身不能使用：Open Design 只向账号登录显示用量，不向调用模型的密钥显示。

## 步骤

1. 在浏览器中登录 [open-design.ai](https://open-design.ai/cloud/dashboard)（或登录 Open Design 应用）。
2. 在 Pulse 中打开「设置 → Open Design」，开启 **在面板中显示**。
3. 在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。改用应用登录时跳过此步。
   - Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite：macOS 会请求一次钥匙串授权。
   - Safari：需要先在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限。
   - Firefox：无需额外操作。
4. 几秒后出现圆环，账号页面显示各项限额、套餐和余额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请在设置中从浏览器读取登录信息。 | 登录 open-design.ai 并点击 **读取**（第 3 步），或登录 Open Design 应用。 |
| 浏览器登录信息已过期。请先在网站上登录，再到设置里重新读取。 | 重新登录 open-design.ai，再点击 **读取**。 |
| 已保存的登录信息已过期，请用该服务商的应用或工具重新登录。 | 重新登录 Open Design 应用，然后刷新 Pulse。 |
| 这个账号没有带用量额度的套餐。 | 账号没有个人工作区，或没有 Open Design 报告限额的套餐。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Open Design 返回了 Pulse 无法识别的内容，或套餐既无限额也无钱包。 |

## Pulse 读取的内容

从浏览器只读取 open-design.ai 的登录 Cookie（`__Secure-better-auth.…`）；从应用读取 `~/.amr/config.json` 中 `prod` 配置的控制密钥和 API 地址。两者都只发送给 Open Design（`amr-api.open-design.ai`，应用登录时也可能是它保存的 `open-design.ai` 上的其他 `https` 地址）。Pulse 不修改 Open Design 的文件，也不会让你在任何地方退出登录。
