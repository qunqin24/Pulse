# 在 Pulse 中配置 ClawRouter

Pulse 显示 ClawRouter 密钥所属策略的每月预算，圆环表示本月已花费金额与预算之比。

## 需要准备

托管服务上的 ClawRouter 密钥，且其策略设有每月预算。不计量的策略没有预算，也没有圆环。

## 步骤

1. 在 [clawrouter.openclaw.ai](https://clawrouter.openclaw.ai) 创建或复制 ClawRouter 密钥。
2. 在 Pulse 中打开「设置 → ClawRouter」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出每月限额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 ClawRouter 密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 检查密钥及其策略是否启用，然后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 未返回任何限额。 | 该密钥的策略不计量，没有每月预算。 |
| 无法解析返回的数据。 | ClawRouter 返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询用量时只发送给 ClawRouter 的托管服务（`clawrouter.openclaw.ai`）。该接口只返回计费数据，从不返回提示词或回复内容。
