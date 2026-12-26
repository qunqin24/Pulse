# 在 Pulse 中配置 Gemini CLI

Pulse 显示 Gemini CLI 中各 Gemini 模型配额的剩余情况，每个模型一行，比例以 Google 返回为准，并附重置时间。

## 需要准备

[Gemini CLI](https://github.com/google-gemini/gemini-cli)，用 Google 账号登录（**Login with Google**）。Gemini API key 或 Vertex AI 登录没有 Pulse 可读取的配额。

Google 已于 2026 年 6 月停止向个人、AI Pro 和 Ultra 账号提供 Gemini CLI。Workspace、教育版以及 Code Assist Standard/Enterprise 账号仍可使用。

## 步骤

1. 在「终端」运行 `gemini`，按提示用 Google 账号登录。
2. 在 Pulse 中打开「设置 → Gemini CLI」，开启 **在面板中显示**。无需粘贴任何内容，Pulse 读取 Gemini CLI 保存的登录。
3. 几秒后出现圆环，账号页面列出各模型的配额和重置时间。

Gemini CLI 的登录约一小时后过期，且只有 Gemini CLI 能续期。一段时间没有使用时，Pulse 会提示登录已过期，运行任一 `gemini` 命令后刷新即可。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请先用该服务商的应用或命令行工具登录。 | 运行 `gemini` 并选择 **Login with Google**。如果 Gemini CLI 设为使用 API key 或 Vertex AI，请改为 Google 登录。 |
| 已保存的登录信息已过期，请用该服务商的应用或工具重新登录。 | 使用一次 Gemini CLI（任意命令）后刷新；仍不行时在 Gemini CLI 中重新登录。 |
| 这个账号没有带用量额度的套餐。 | Google 不再为该账号的档位提供 Gemini CLI。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Google 返回了 Pulse 无法识别的内容，或没有返回该账号的配额。 |

## Pulse 读取的内容

`~/.gemini/settings.json`（仅用于判断 Gemini CLI 的登录方式）和 `~/.gemini/oauth_creds.json` 中的访问令牌。Pulse 不写入这两个文件，也不续期令牌。查询配额时，令牌只发送给 Google（`cloudcode-pa.googleapis.com`）。
