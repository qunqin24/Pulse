# 在 Pulse 中配置 Atlas Cloud

Pulse 显示 Atlas Cloud 账号的可用余额。它是余额而不是额度，因此读数就是余额，也可以让 Pulse 在余额不足时提醒。圆环是 Pulse 的估算：账号页面的 **圆环计算方式** 决定基准，可选 **自上次充值**（默认）、**我的预算**，或 **只看余额**（不画圆环）。

## 需要准备

有权读取账号余额的 Atlas Cloud API key：账号所有者的密钥，团队账号则需 Account Admin 或 Finance 角色的密钥。公开密钥 ID（`ak_…`）不能使用。

## 步骤

1. 登录 [atlascloud.ai](https://www.atlascloud.ai)，创建有余额读取权限的 API key。
2. 在 Pulse 中打开「设置 → Atlas Cloud」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后账号页面显示余额。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 atlascloud.ai 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 密钥错误、已撤销或无权读取余额。请使用所有者密钥或 Account Admin/Finance 密钥。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | Atlas Cloud 返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询余额时只发送给 Atlas Cloud 自己的 API（`api.atlascloud.ai`）。Coding Plan 配额不读取。
