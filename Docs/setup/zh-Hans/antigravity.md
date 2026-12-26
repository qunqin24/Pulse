# 在 Pulse 中配置 Antigravity

Pulse 显示 Antigravity 的配额：Gemini 模型的 5 小时限额和每周限额，Claude/GPT 模型的同样两项，以及套餐名称。

## 需要准备

已安装、已登录并且**正在运行**的 Antigravity（桌面应用或独立 IDE）。无需另外添加凭据：只有 Antigravity 打开时，Pulse 才能读到这些数据。

## 步骤

1. 从 https://antigravity.google/download 下载并安装 Antigravity，打开并登录。
2. 在 Pulse 中打开「设置 → Antigravity」，开启 **在面板中显示**。无需粘贴任何内容，Pulse 直接与 Antigravity 运行时的本地服务通信。如需把 Gemini 额度和 Claude/GPT 额度分成两个圆环，请在同一页面开启 **按模型分组拆成多个圆环**。
3. Antigravity 打开时面板上出现它的圆环即表示成功。Antigravity 关闭时没有读数，这是正常现象，不是故障。

Pulse 不支持为 Antigravity 添加第二个账号。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 打开 Antigravity 才能读到它的用量。 | 打开 Antigravity（应用或 IDE）并登录。 |
| Antigravity 正在运行但没有响应，重启应用通常可以解决。 | 退出后重新打开 Antigravity，然后点击 **重试**。 |
| 未返回任何限额。 | 等 Antigravity 完全启动后再刷新；仍然如此时，请在 Antigravity 中确认账号有生效的套餐。 |

## Pulse 读取的内容

Antigravity 运行时，Pulse 通过本机回环地址（不经过互联网）向它的本地语言服务进程查询配额摘要，使用该进程为本次运行生成的连接令牌。Pulse 不保存任何 Antigravity 凭据，Antigravity 关闭时不读取任何内容。
