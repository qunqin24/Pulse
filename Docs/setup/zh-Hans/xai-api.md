# 在 Pulse 中配置 xAI API

Pulse 显示 xAI 开发者平台团队剩余的预付费额度。这里指 console.x.ai 的 API 平台，不是 Grok 或 SuperGrok 订阅；订阅请配置 **Grok**。

## 需要准备

[console.x.ai](https://console.x.ai) 上有预付费额度的团队，以及创建管理密钥（management key）的权限。

## 步骤

1. 在 xAI Console 打开 **Settings → Management Keys**，创建密钥。调用模型用的普通 API key 不能使用。
2. 找到**团队 ID**：在控制台地址栏和团队设置中。
3. 在 Pulse 中打开「设置 → xAI API」，开启 **在面板中显示**。在 **连接** 下把团队 ID、冒号和密钥（`TeamID:ManagementKey`）填入 **API key** 栏，点击 **保存**。
4. 几秒后账号卡片显示余额。预付费额度不是限额，因此圆环是 Pulse 的估算：账号页面的 **圆环计算方式** 决定基准，可选 **自上次充值**（默认）、**我的预算**，或 **只看余额**（不画圆环）。

余额是 xAI 的**已入账**数值，在账单周期结束时更新。周期中途它可能高于控制台显示的实时剩余。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 填写 `TeamID:ManagementKey`。 |
| 这个 key 被拒绝，请在设置中检查。 | 检查格式（团队 ID、冒号、密钥）、密钥是否为管理密钥、是否属于该团队。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，或 xAI 不认识该团队 ID。检查团队 ID 后重试。 |
| 无法解析返回的数据。 | xAI 返回了 Pulse 无法识别的内容，稍后再试。 |

## Pulse 读取的内容

团队 ID 和密钥加密保存在本机，查询余额时只发送给 `management-api.x.ai`。
