# 在 Pulse 中配置 Grok Bot

Pulse 显示 Grok Bot 的每周额度。Grok Bot 是 xAI 通过 Grok Build（原 Cursor）销售的助手，记在你的 **Grok Build** 账号上，而不是 Grok/SuperGrok 账号上，与「Grok」圆环是两份账单。

需要查看「Grok」圆环，请见[Grok 配置](grok.md)。

## 需要准备

通过 Grok Build（原 Cursor）Pro、Pro+ 或 Ultra 套餐、Teams 席位，或已关联的 SuperGrok/X Premium+ 账号获得的 Grok Bot 使用权。可以在 Pulse 设置中用浏览器登录（无需安装 Grok Build），或使用本机已登录的 Grok Build 应用。

Pulse **不**读取独立应用 `Grok Bot.app` 保存的凭据（`sand-secrets.json`）。如果只使用独立的 Grok Bot 应用而没有安装 Grok Build，请在设置中点击 **登录…**。

## 步骤

1. 在 Pulse 中打开「设置 → Grok Bot」，开启 **在面板中显示**。
2. 如果你在本机使用 Grok Build 应用并已登录，Pulse 自动读取它保存的登录。
3. 否则（例如没有安装 Grok Build，或想使用另一个 Grok Build 账号），请在 **连接** 部分点击 **Grok Build 账号** 旁的 **登录…**，在浏览器中打开的 Grok Build 页面完成登录。Pulse 把该登录加密保存在本机，约 60 天后需要重新登录；点击 **退出登录** 可删除它，改回使用 Grok Build 应用的登录。
4. 刷新 Pulse（或等待下一次自动检查），面板上 Grok Bot 的圆环显示数据。

### 添加另一个账号

如果有多个带 Grok Bot 的 Grok Build 账号，请打开「设置 → Grok Bot」，在 **账号** 部分点击 **添加另一个账号**，再点击 **登录…**。在浏览器中打开的 Grok Build 登录页面登录。该登录与主账号分开保存，约 60 天后需要重新登录。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置中登录后即可看到用量。 | 在「设置 → Grok Bot」中点击 **Grok Build 账号** 旁的 **登录…**（或在本机登录 Grok Build）。 |
| 请在设置中重新登录这个账号。 | 在 **连接诊断** 中点击 **重新登录…**（主账号则点击 **Grok Build 账号** 旁的 **重新登录…**）。 |
| Grok Build 保存的登录信息被拒绝，请打开 Grok Build 重新登录。 | 打开 Grok Build 重新登录，或在设置中点击 **Grok Build 账号** 旁的 **登录…**，改用浏览器登录。 |
| 读取 Grok Build 保存的登录信息需要钥匙串权限。请点击「刷新」重新请求。 | 点击 **重试** 并允许访问钥匙串，或在设置中点击 **Grok Build 账号** 旁的 **登录…**。 |
| 当前 Grok Build 套餐不含 Grok Bot。 | 当前 Grok Build/Grok 套餐不含 Grok Bot 额度。 |
| 服务没有响应。 | 点击 **重试**。 |
| 查询过于频繁，正在降低刷新频率。 | 一分钟后点击 **重试**。 |
| 服务返回了错误。 | 点击 **重试**。 |
| 无法解析返回的数据。 | 返回格式发生了变化。稍后再试；持续出现时请[反馈](https://github.com/qunqin24/Pulse/issues)。 |

## Pulse 读取的内容

如果你在 **Grok Build 账号** 旁登录（或添加了额外账号），Pulse 把通过 Grok Build 登录页面取得的登录加密保存在本机，并用它代替 Grok Build 应用的文件。否则，Pulse 读取 Grok Build 应用已保存在本机的登录，无需粘贴内容，也不另存任何内容，`Grok Bot.app` 的本地存储从不打开。
