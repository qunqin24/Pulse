# 在 Pulse 中配置火山引擎

Pulse 显示火山引擎方舟 Coding Plan（在方舟平台销售的编程 Agent 套餐）的用量：5 小时、每周和每月窗口，以套餐实际返回的为准。

## 需要准备

火山引擎上的方舟 Coding Plan（或 Agent Plan），以及已登录的 `arkcli` 命令行工具，或火山引擎控制台的访问密钥对。

## 步骤

先开启服务商：打开「设置 → Volcengine」，开启 **在面板中显示**。然后任选一种方式连接。填写了访问密钥时 Pulse 先使用密钥，否则使用 `arkcli` 保存的登录。

**方式一：arkcli（无需粘贴）**

1. 安装：`npm install -g @volcengine/ark-cli@latest`，用 `arkcli --version` 检查。
2. 登录：`arkcli auth login`（推荐使用火山引擎 SSO）。询问时选择 Coding Plan 用量类型。
3. 回到「设置 → Volcengine」，**用量来源** 保持 **自动**（或选择 **官方工具**，只使用 arkcli）。刷新后出现圆环。

**方式二：粘贴访问密钥对**

1. 登录[火山引擎控制台](https://console.volcengine.com/iam/keymanage/)，进入 IAM → Access Keys，点击「Create Key」。确认安全提示，下载或复制显示的 AccessKeyId 和 SecretAccessKey。
2. 在「设置 → Volcengine」的 **访问密钥** 栏中按 `AccessKeyID:SecretAccessKey` 填写（中间一个冒号，没有空格），点击 **保存**。
3. 此后即使两种方式都存在，Pulse 也优先使用粘贴的密钥对，以便读取你指定的账号，而不是 arkcli 当前登录的账号。**用量来源** 可保持 **自动**。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请安装 arkcli 并执行 `arkcli auth login`，或在设置里填入访问密钥。 | 按方式一或方式二操作。 |
| arkcli 尚未登录，请运行 `arkcli auth login`。 | 在「终端」运行该命令后重试。 |
| 在设置里填入 API key。 | 粘贴访问密钥对（见方式二）。 |
| 这个 key 被拒绝，请在设置中检查。 | 检查密钥对，常见错误是 Access Key ID 和 Secret 颠倒，或缺少中间的冒号。 |
| 服务没有响应。 | 点击 **重试**。 |
| 查询过于频繁，正在降低刷新频率。 | 一分钟后点击 **重试**。 |
| 服务返回了错误。 | 点击 **重试**。 |
| 无法解析返回的数据。 | 返回格式发生了变化。稍后再试；持续出现时请[反馈](https://github.com/qunqin24/Pulse/issues)。 |
| 未返回任何限额。 | 账号可能没有生效的 Coding Plan 或 Agent Plan。 |

## Pulse 读取的内容

粘贴的访问密钥对加密保存在本机，只用于对火山引擎用量 API 的请求签名。使用 `arkcli` 时，Pulse 运行它，由它读取自己保存的登录，登录内容不会复制到 Pulse。
