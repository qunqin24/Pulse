# 在 Pulse 中配置 Tripo

Pulse 显示 Tripo API 账号剩余的积分，以及为仍在运行的任务冻结的积分。Tripo 只返回积分、没有额度，因此没有圆环，账号直接显示数值。

自 2026 年 12 月 1 日起，Tripo 控制台在积分旁还显示美元金额。API 仍返回积分，因此 Pulse 显示积分。

## 需要准备

Tripo API 账号和 API key。

## 步骤

1. 在 Tripo 控制台打开 [API Keys](https://developers.tripo3d.ai/en/keys)，点击 **Create Key**。密钥只显示一次，请当时复制。
2. 在 Pulse 中打开「设置 → Tripo」，开启 **在面板中显示**。在 **连接** 下把密钥（不带 `Bearer ` 前缀）粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后账号显示积分。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 Tripo 控制台的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 密钥错误或已删除，新建后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | Tripo 返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

密钥加密保存在本机，查询积分时只发送给 Tripo 的 API（`openapi.tripo3d.ai`）。Pulse 从不用它发起任务。
