# 在 Pulse 中配置 ElevenLabs

Pulse 显示 ElevenLabs 订阅在本账单周期的字符额度：已用多少，何时重置。

## 需要准备

ElevenLabs 账号，以及带 **user_read** 权限（密钥权限中的「User」读取权限）的 API key。

## 步骤

1. 打开 [elevenlabs.io/app/settings/api-keys](https://elevenlabs.io/app/settings/api-keys)，创建密钥并授予 **User** 读取权限。
2. 在 Pulse 中打开「设置 → ElevenLabs」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面显示额度和重置时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 elevenlabs.io 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 密钥错误、已撤销或缺少 user_read 权限。修改权限或新建密钥后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | ElevenLabs 返回了 Pulse 无法识别的内容，或套餐没有字符上限。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询用量时只发送给 ElevenLabs 自己的 API（`api.elevenlabs.io`）。不会生成任何内容，也不消耗额度。
