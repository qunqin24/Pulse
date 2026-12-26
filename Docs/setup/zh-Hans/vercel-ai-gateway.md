# 在 Pulse 中配置 Vercel AI Gateway

Pulse 显示 Vercel 团队的 AI Gateway 剩余额度（美元）。网关没有额度和周期，因此读数就是余额。圆环是 Pulse 的估算，而不是 Vercel 报告的数字：账号页面的 **圆环计算方式** 决定基准，可选 **自上次充值**（默认）、**我的预算**，或 **只看余额**（不画圆环）。

## 需要准备

开通了 AI Gateway 的 Vercel 团队，以及该团队的 AI Gateway API key。

## 步骤

1. 在 Vercel 控制台为要查看的团队创建 AI Gateway API key。
2. 在 Pulse 中打开「设置 → Vercel AI Gateway」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后账号卡片显示余额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 AI Gateway 的 API key。 |
| 这个 key 被拒绝，请在设置中检查。 | 新建密钥后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | Vercel 返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

密钥加密保存在本机，查询余额时只发送给 Vercel 的 AI Gateway（`ai-gateway.vercel.sh`）。要查看其他团队，请使用该团队的密钥。
