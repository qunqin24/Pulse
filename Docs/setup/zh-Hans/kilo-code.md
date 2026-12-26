# 在 Pulse 中配置 Kilo Code

Pulse 显示 Kilo Code 的积分余额；有 Kilo Pass 时，还显示本账单周期已用的 Pass 积分（基础加赠送）。

## 需要准备

Kilo Code 账号，以及 Kilo 的 API key 或本机已登录的 Kilo 命令行工具。

## 步骤

1. 登录 [app.kilo.ai](https://app.kilo.ai)，在个人资料页复制 API key。（如果使用 Kilo 命令行工具且已运行 `kilo auth login`，可跳过。）
2. 在 Pulse 中打开「设置 → Kilo Code」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。没有密钥时，Pulse 改用 Kilo 命令行工具的登录。
3. 几秒后账号出现。有 Kilo Pass 时显示 Pass 的圆环；余额始终显示。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 app.kilo.ai 的密钥，或用 Kilo 命令行工具登录（`kilo auth login`）。 |
| 这个 key 被拒绝，请在设置中检查。 | 在 app.kilo.ai 重新复制并粘贴。 |
| 请先用该服务商的应用或命令行工具登录。 | Kilo 命令行工具的登录文件中没有令牌。运行 `kilo auth login`，或粘贴密钥。 |
| 已保存的登录信息已过期，请用该服务商的应用或工具重新登录。 | 重新运行 `kilo auth login`，或粘贴密钥。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Kilo 返回了 Pulse 无法识别的内容，或既无余额也无 Pass。 |

## Pulse 读取的内容

粘贴的密钥加密保存在本机。没有密钥时，Pulse 读取 `~/.local/share/kilo/auth.json` 中的令牌，从不写入。两者都只发送给 Kilo 自己的服务（`app.kilo.ai`）。组织账号暂不显示，只显示个人账号。
