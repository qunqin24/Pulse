# 在 Pulse 中配置 Factory

Pulse 显示 Factory（Droid）账号的用量限额，具体有哪些取决于计费方式：

- **Token 速率限额**：5 小时、每周和每月限额，各自显示 Factory 报告的百分比。套餐带有 **Core** 池时，其三项限额也会列出并标注「Core」。购买的超额积分显示为余额。
- **Standard 和 Premium token**（旧套餐）：本账单周期各项额度已用多少。

## 需要准备

Factory 账号及其 API key。

## 步骤

1. 登录 [app.factory.ai](https://app.factory.ai)，打开 **Settings → API keys**，创建密钥（以 `fk-` 开头）。
2. 在 Pulse 中打开「设置 → Factory」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出各项限额和重置时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 app.factory.ai 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 新建密钥后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Factory 返回了 Pulse 无法识别的内容，或账号目前没有限额。刚结束的窗口会暂时消失，直到 Factory 报告下一个。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询用量时只发送给 Factory 自己的服务（`api.factory.ai`）。Pulse 读取套餐名称、各项限额和超额积分余额，不读取对话内容，也不修改账号。
