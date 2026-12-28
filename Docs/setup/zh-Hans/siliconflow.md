# 在 Pulse 中配置 SiliconFlow

Pulse 显示国际站（siliconflow.com）SiliconFlow 账号的美元余额。SiliconFlow 只返回余额、没有额度，因此读数就是余额。圆环是 Pulse 的估算，而不是 SiliconFlow 报告的数字：账号页面的 **圆环计算方式** 决定基准，可选 **自上次充值**（默认）、**我的预算**，或 **只看余额**（不画圆环）。

## 中国站账号（siliconflow.cn）

这个服务商只读取国际站。中国站（硅基流动，siliconflow.cn）账号请使用 **SiliconFlow (China)**：硅基流动已于 2026 年 8 月 14 日停用返回中国站余额的 API（[更新日志](https://docs.siliconflow.cn/docs/release-notes/overview)），该服务商改从已登录的控制台会话读取。见[配置硅基流动（中国站）](siliconflow-china.md)。cloud.siliconflow.cn 的密钥在此会被拒绝。

## 需要准备

国际站的 SiliconFlow 账号及其 API key。

## 步骤

1. 登录 [cloud.siliconflow.com](https://cloud.siliconflow.com)，创建 API key。
2. 在 Pulse 中打开「设置 → SiliconFlow」，开启 **在面板中显示**。在 **连接** 下把密钥（不带 `Bearer ` 前缀）粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后账号显示余额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 cloud.siliconflow.com 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 密钥错误，或来自本服务商不读取的中国站。请在 cloud.siliconflow.com 新建后粘贴；中国站账号请使用 SiliconFlow (China)。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | SiliconFlow 返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

密钥加密保存在本机，查询余额时只发送给 SiliconFlow 的国际站 API（`api.siliconflow.com`）。
