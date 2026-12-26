# 在 Pulse 中配置 V2EX

Pulse 显示 V2EX AI Chat 额度：当前 5 小时配额窗口中已用的 token；购买过加购包时还显示第二项额度。V2EX 的窗口从你发送第一条聊天消息时开始计时，因此圆环显示已用 0% 且没有倒计时，只表示窗口尚未开始，并非故障。

## 需要准备

有 AI Chat 使用权限的 V2EX 账号。

## 步骤

1. 在 https://v2ex.com 登录，打开 https://v2ex.com/settings/tokens（也可从站内帮助页的「个人访问令牌」/ Personal Access Token 进入）。新建令牌，有效期最长 180 天，并立即复制：V2EX 只在创建后约十分钟内显示完整令牌。
2. 在 Pulse 中打开「设置 → V2EX」，开启 **在面板中显示**。把令牌粘贴到 **API key** 栏，点击 **保存**。
3. 面板上出现 V2EX 圆环并显示当前 5 小时窗口的已用 token（有加购包时出现第二个圆环），即表示成功。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 把个人访问令牌粘贴到 **API key** 栏。 |
| 这个 key 被拒绝，请在设置中检查。 | 令牌错误或已过期（V2EX 令牌最长 180 天）。在 v2ex.com/settings/tokens 新建后粘贴。 |

## Pulse 读取的内容

Pulse 把个人访问令牌作为 Bearer 令牌发送到 `https://edge.v2ex.com/api/v2/chat/quota`，读取当前窗口的总量。这一查询本身不会开始新窗口。令牌加密保存在本机（`keys.dat`），只发送给 V2EX。
