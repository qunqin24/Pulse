# 在 Pulse 中配置 Hyper

Pulse 显示 Charm Hyper 的 Hypercredit 余额。Hyper 只返回余额，没有额度和周期，因此没有圆环，只在账号页面显示余额。

## 需要准备

Charm Hyper 账号和 API key。

## 步骤

1. 登录 [hyper.charm.land](https://hyper.charm.land)，创建 API key。
2. 在 Pulse 中打开「设置 → Hyper」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后账号页面显示余额，单位为 HC（Hypercredits）。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 hyper.charm.land 的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 新建密钥后重新粘贴。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | Hyper 返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询余额时只发送给 Hyper 自己的 API（`hyper.charm.land`）。
