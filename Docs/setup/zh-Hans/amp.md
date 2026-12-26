# 在 Pulse 中配置 Amp

Pulse 显示 Amp 报告的账号信息：Amp Free 的额度、付费档位的每月 Agent 额度和 Orb 时长，以及个人积分余额。

## 需要准备

[ampcode.com](https://ampcode.com) 的 Amp 账号。账号有 Amp Free、付费档位还是积分，就显示哪一项。

## 步骤

1. 登录 [ampcode.com/settings](https://ampcode.com/settings)，创建访问令牌（access token）。
2. 在 Pulse 中打开「设置 → Amp」，开启 **在面板中显示**。在 **连接** 下把令牌粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环。账号页面列出各项额度，付费档位还显示账单周期的续订时间。个人积分显示为余额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴在 ampcode.com/settings 创建的访问令牌。 |
| 这个 key 被拒绝，请在设置中检查。 | 令牌已撤销或过期，请新建后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | Amp 返回的用量格式 Pulse 无法识别。在终端运行 `amp usage` 可查看其内容。 |

## Pulse 读取的内容

令牌加密保存在本机，Pulse 查询用量时只发送给 Amp 自己的服务（`ampcode.com`）。Pulse 提出与 `amp usage` 相同的查询，读取返回的文字行；不运行 Amp 命令行工具，也不读取它的文件。工作区积分余额不显示。
