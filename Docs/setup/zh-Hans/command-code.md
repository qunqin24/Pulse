# 在 Pulse 中配置 Command Code

Pulse 显示 Command Code 的支出情况：5 小时和每周的滚动限额、组织支出限额以及积分余额。订阅套餐生效时还显示估算的每月限额，界面上标明为估算值，因为 Command Code 只报告剩余量，不报告套餐每月赠额的总量。

## 需要准备

[commandcode.ai](https://commandcode.ai) 的 Command Code 账号（可免费注册），以及已登录的 Command Code 命令行工具，或账号 Studio 页面生成的 API key。

## 步骤

先开启服务商：打开「设置 → Command Code」，开启 **在面板中显示**。然后任选一种方式连接。两者同时存在时，以粘贴的密钥为准，避免手动填写的密钥被过期的命令行登录覆盖。

**方式一：使用命令行工具的登录（无需粘贴）**

1. 安装命令行工具：`npm install -g command-code@latest`，用 `cmd --version` 检查（原生 Windows 上命令是 `cmdc`）。
2. 运行 `cmd login`，在打开的浏览器中登录并点击「Authorize」。终端会提示「API key stored in ~/.commandcode/auth.json」。
3. 回到「设置 → Command Code」，无需填写任何内容，Pulse 自动读取已保存的登录。刷新后圆环显示数据。

**方式二：粘贴 API key**

1. 在 [commandcode.ai](https://commandcode.ai) 登录，打开 [API key 页面](https://commandcode.ai/studio/)，点击「Generate API key」。
2. 在「设置 → Command Code」中，把密钥粘贴到 **API key** 栏，点击 **保存**。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴密钥（方式二），或用命令行工具登录（方式一）。 |
| 这个 key 被拒绝，请在设置中检查。 | 检查密钥是否输入有误，或在 API key 页面重新生成。 |
| 服务没有响应。 | 点击 **重试**。 |
| 查询过于频繁，正在降低刷新频率。 | 一分钟后点击 **重试**。 |
| 服务返回了错误。 | 点击 **重试**。 |
| 无法解析返回的数据。 | 服务商返回的格式发生了变化。稍后再试；持续出现时请[反馈](https://github.com/qunqin24/Pulse/issues)。 |
| 未返回任何限额。 | 账号可能暂时没有可报告的周期、套餐或余额。 |

## Pulse 读取的内容

粘贴的密钥加密保存在本机，只发送给 Command Code 的账号 API。使用命令行工具登录时，Pulse 读取它保存在本机 `~/.commandcode/auth.json` 中的密钥，不另存副本。
