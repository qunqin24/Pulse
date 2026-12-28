# 在 Pulse 中配置小米 Coding Plan

Pulse 以圆环显示小米 Coding Plan 的每月 token 额度（套餐上限中已用的部分），并附账户余额。账号只有按量推理、没有 Coding Plan 时，Pulse 会如实说明而不画圆环。

## 需要准备

带 Coding Plan 的小米 MiMo 开放平台账号，并在浏览器中登录了 https://mimo.mi.com（原 platform.xiaomimimo.com 控制台）。

## 步骤

1. 在浏览器中登录 https://mimo.mi.com/platform/console/plan-manage。
2. 在 Pulse 中打开「设置 → Xiaomi Coding Plan」，开启 **在面板中显示**。在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。
   - Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite：macOS 会请求一次钥匙串授权。
   - Safari：需要先在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限。
   - Firefox：无需额外操作。
3. 面板上出现圆环并显示本月已用 token 和账户余额，即表示成功。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在浏览器里登录小米开放平台后才能看到用量。 | 登录 https://mimo.mi.com，然后再点击 **读取**。 |
| 小米的登录信息已过期，请在浏览器里重新登录。 | 重新登录 https://mimo.mi.com，再点击 **读取**。 |
| 这个小米账号上没有 Coding Plan。 | 只按用量付费推理时属于正常情况，没有可画圆环的每月套餐。 |

## Pulse 读取的内容

Pulse 从浏览器读取 mimo.mi.com 的会话，以及 mi.com 与它共用的小米账号 ID Cookie，只保留该站点应答所需的 Cookie，只发送给 mimo.mi.com。浏览器中的其他内容不读取。
