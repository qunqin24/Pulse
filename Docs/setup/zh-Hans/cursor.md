# 在 Pulse 中配置 Grok Build

Grok Build 是 Cursor 自 2026 年 11 月 30 日起的新名称。尚未更新的版本可能仍叫 Cursor，Pulse 对两者的读取方式相同。

Pulse 显示 Grok Build 的两个用量池：「Grok Build Models」（Composer 及应用自有模型）和「Other Models」（其他模型）；套餐包含时，还显示超额支出限额和积分余额。采用每周用量限额的套餐（例如 Premium）显示每周限额，代替两个用量池。只报告一项共享额度的企业账号显示金额，例如已用 `$0.80 / $800.00`。

## 需要准备

Grok Build（原 Cursor）账号，并已在本机的 Grok Build 桌面应用中登录。除应用本身外无需安装其他内容。

## 步骤

1. 打开 Grok Build 并登录账号（如尚未登录）。
2. 在 Pulse 中打开「设置 → Grok Build」，开启 **在面板中显示**。无需粘贴任何内容，Pulse 使用应用保存在本机的登录信息发起查询。
3. 面板上出现 Grok Build 的圆环并显示两个用量池（每周限额套餐则显示每周限额），即表示成功。

Pulse 不支持为 Grok Build 添加第二个账号，用量始终来自本机 Grok Build 应用当前登录的账号。Grok Bot 是 Pulse 中的另一个服务商，与它记在同一账号上，但有自己的圆环和登录。Grok Build 的终端版（`grok`）属于 Grok 圆环，见 [Grok 配置](grok.md)。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在 Grok Build 中登录后才能读到用量。 | 打开 Grok Build 并登录，然后点击 **重试**。 |
| Grok Build 保存的登录信息被拒绝，请打开 Grok Build 重新登录。 | 打开 Grok Build 使用片刻（它会自动续期登录），然后点击 **重试**。 |
| 读取 Grok Build 保存的登录信息需要钥匙串权限。请点击「刷新」重新请求。 | 点击 **重试**，在 macOS 弹出钥匙串提示时允许。新版应用会加密该登录信息，Pulse 需要应用存在钥匙串中的同一密钥，其名称仍为 `Cursor Safe Storage`。 |

## Pulse 读取的内容

Pulse 从应用在本机的数据库中读取它的登录令牌（与应用使用的相同，仍位于 `~/Library/Application Support/Cursor`），只发送给该应用自己的服务，用于查询用量摘要。令牌经应用加密时，Pulse 还会向登录钥匙串请求一次 `Cursor Safe Storage`，方式与读取浏览器或 Claude 桌面应用的登录相同。Pulse 不为此另存凭据，也不读取浏览器 Cookie。
