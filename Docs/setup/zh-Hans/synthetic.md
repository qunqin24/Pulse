# 在 Pulse 中配置 Synthetic

Pulse 显示 Synthetic 的配额：滚动 5 小时额度、每周 token 额度和每小时搜索额度，各为 Synthetic 报告的已用比例。

## 需要准备

带订阅的 Synthetic 账号及其 API key。

## 步骤

1. 登录 [synthetic.new](https://synthetic.new)，创建 API key（位置见 Synthetic 的 [API 指南](https://dev.synthetic.new/docs/api/getting-started)）。
2. 在 Pulse 中打开「设置 → Synthetic」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出各项额度。每小时搜索额度显示重置时间；5 小时和每周额度分批回补，因此没有单一的重置时间。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 synthetic.new 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 新建密钥后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Synthetic 返回了 Pulse 无法识别的内容，或账号当前没有配额。 |

## Pulse 读取的内容

密钥加密保存在本机，查询用量时只发送给 Synthetic 自己的 API（`api.synthetic.new`）。查询配额不消耗任何配额。
