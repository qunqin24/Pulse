# 在 Pulse 中配置 Codebuff

Pulse 显示 Codebuff 积分：积分配额已用多少、何时重置，以及剩余积分。使用 `codebuff` 命令行工具的登录时，还显示每周限额和套餐。

## 需要准备

本机已登录的 `codebuff` 命令行工具（`codebuff login`），或 [codebuff.com](https://www.codebuff.com) 的 API key，二者任一。

## 步骤

1. 在终端运行 `codebuff login`，或在 codebuff.com 创建 API key。
2. 在 Pulse 中打开「设置 → Codebuff」，开启 **在面板中显示**。如果创建了密钥，请在 **连接** 下粘贴到 **API key** 栏并点击 **保存**。粘贴的密钥优先于命令行工具的登录。
3. 几秒后出现圆环，账号页面列出积分；使用命令行工具登录时还列出每周限额。

API key 只能读取积分；每周限额和套餐需要命令行工具的登录。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴密钥，或运行 `codebuff login`。 |
| 这个 key 被拒绝，请在设置中检查。 | 粘贴的密钥被拒绝，新建后重新粘贴。 |
| 已保存的登录信息已过期，请用该服务商的应用或工具重新登录。 | 命令行工具的登录被拒绝，请重新运行 `codebuff login`。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Codebuff 返回了 Pulse 无法识别的内容，或没有返回积分。 |

## Pulse 读取的内容

粘贴的密钥加密保存在本机。否则 Pulse 每次查询时读取 `~/.config/manicode/credentials.json` 中的令牌，不做修改。两种情况下令牌都只发送给 Codebuff（`www.codebuff.com`）。
