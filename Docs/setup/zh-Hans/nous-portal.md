# 在 Pulse 中配置 Nous Portal

Pulse 以圆环显示 Nous Portal 订阅的每月积分赠额（本月已用多少、何时续期），并以余额显示仍可花费的积分。

## 需要准备

本机上已登录 Nous Portal 的 [Hermes Agent](https://github.com/NousResearch/hermes-agent)。Nous Portal 的账号页面只接受 Hermes 生成的登录，Nous API key 读不到它，因此没有可粘贴的密钥。

## 步骤

1. 在终端运行 `hermes` 并选择 Nous Portal（或 `hermes auth add nous`），完成登录。Hermes 把登录保存在 `~/.hermes/auth.json`。
2. 在 Pulse 中打开「设置 → Nous Portal」，开启 **在面板中显示**。
3. 几秒后出现圆环，账号页面显示套餐、余额和赠额续期时间。

Hermes 的登录约一小时后过期，Pulse 从不为它续期（从第二个应用续期会使 Hermes 退出登录）。使用 Hermes 即会续期，任一 `hermes` 命令即可。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请先用该服务商的应用或命令行工具登录。 | 用 Hermes Agent 登录 Nous Portal（第 1 步）。 |
| 已保存的登录信息已过期，请用该服务商的应用或工具重新登录。 | 运行任一 `hermes` 命令让 Hermes 续期，然后刷新 Pulse。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | Nous 返回了 Pulse 无法识别的内容，或账号既没有每月赠额也没有余额。 |

## Pulse 读取的内容

Pulse 从 `~/.hermes/auth.json`（或 Hermes 的共享副本 `~/.hermes/shared/nous_auth.json`）读取访问令牌，只发送给 Nous Portal（`portal.nousresearch.com`，或 Hermes 保存的其他 `nousresearch.com` 地址）。Pulse 不保存该令牌，不修改 Hermes 的文件，也不为登录续期。
