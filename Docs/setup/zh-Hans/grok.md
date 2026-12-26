# 在 Pulse 中配置 Grok

Pulse 显示账号的每周 Grok 额度池，即 SuperGrok 或 X Premium+ 套餐在 Grok 聊天、Imagine、语音、API 和 Grok Build 终端版之间共用的一项额度。它与 Grok Bot 不同，后者是通过 Grok Build（原 Cursor）单独计费的额度。

Grok Bot 的设置见[Grok Bot 配置](grok-bot.md)。

## 需要准备

SuperGrok、SuperGrok Plus、SuperGrok Heavy 或 X Premium+ 订阅，并已在本机安装并登录 Grok Build 终端版。

## 步骤

1. 如尚未安装 Grok Build 终端版，运行 `curl -fsSL https://x.ai/cli/install.sh | bash`（或 `npm install -g @xai-official/grok`）。
2. 在「终端」运行 `grok login`。它打开浏览器用 xAI/X 账号登录，并把登录保存在 `~/.grok/auth.json`。
3. 在 Pulse 中打开「设置 → Grok」，开启 **在面板中显示**。无需粘贴任何内容，Pulse 读取命令行工具刚保存的登录。**用量来源** 一行显示「Grok 自带的登录信息」。
4. 刷新 Pulse（或等待下一次自动检查），面板上 Grok 的圆环显示每周用量。

### 添加另一个 Grok 账号

如果使用多个 Grok 账号，请打开「设置 → Grok」，在 **账号** 部分点击 **添加另一个账号**，再点击 **登录…**。Pulse 显示一个验证码并打开 xAI 的登录页面，在页面上登录并批准该验证码。这是 Pulse 自己保存的独立登录，不影响 `~/.grok/auth.json` 和命令行工具的会话。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 登录 Grok 后才能读到用量。 | Pulse 复制命令 `grok`，请在「终端」运行。尚未登录时它会打开浏览器登录（也可直接运行 `grok login`）。 |
| Grok 的登录信息已过期，使用一次 Grok 即可续期。 | 在「终端」重新运行 `grok`（或 `grok login`）以续期会话。 |
| 请在设置中重新登录这个账号。（添加的账号） | 点击该账号旁的 **重新登录…**。 |
| 服务没有响应。 | 点击 **重试**。 |
| 查询过于频繁，正在降低刷新频率。 | 一分钟后点击 **重试**。 |
| 服务返回了错误。 | 点击 **重试**。 |
| 无法解析返回的数据。 | 返回格式发生了变化。稍后再试；持续出现时请[反馈](https://github.com/qunqin24/Pulse/issues)。 |
| 未返回任何限额。 | 账号没有返回任何用量窗口，请确认套餐处于生效状态。 |

## Pulse 读取的内容

主账号读取 Grok Build 终端版保存在本机 `~/.grok/auth.json` 的登录，不另存副本。添加的账号由 Pulse 自己登录，加密保存在本机，与命令行工具的登录分开。
