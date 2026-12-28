# 在 Pulse 中配置 StepFun

Pulse 以圆环显示阶跃星辰（StepFun）的 Step Plan。Token Plan 显示本月额度和加购包中已用的积分，以及其中最早失效的日期；旧的 Coding Plan 显示 5 小时和每周窗口。

## 需要准备

Step Plan 订阅，并在浏览器中登录了 platform.stepfun.com（国际站为 platform.stepfun.ai）。不使用 Step 的 API key：它用于调用模型，看不到套餐。

## 步骤

1. 在浏览器中登录 https://platform.stepfun.com（或 https://platform.stepfun.ai），打开一次 Step Plan 用量页面，确认显示套餐。
2. 在 Pulse 中打开「设置 → StepFun」，开启 **在面板中显示**。
3. 在 **站点** 处选择登录的站点。之后切换站点会清除已保存的登录信息，以便读取新站点。
4. 在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。
   - Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite：macOS 会请求一次钥匙串授权。
   - Safari：需要先在「系统设置 → 隐私与安全性」中给 Pulse 开启完全磁盘访问权限。
   - Firefox：无需额外操作。
5. 面板上出现 StepFun 圆环即表示成功。卡片显示「积分额度」（Token Plan），或 5 小时和每周限额（Coding Plan）。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在浏览器里登录阶跃星辰开放平台后才能看到用量。 | 在 **站点** 所选的网站登录，然后再点击 **读取**。 |
| 未找到阶跃星辰的登录信息。请先在 platform.stepfun.com 登录。 | 浏览器中没有该站点的登录信息。确认 **站点** 与登录的网站一致，且 **从浏览器读取** 选的是正确的浏览器。 |
| 阶跃星辰的登录信息已过期，请在浏览器里重新登录。 | 重新登录后再点击 **读取**。 |
| 这个阶跃星辰账号没有订阅 Step Plan。 | StepFun 报告该账号没有套餐，无法画圆环。 |

## Pulse 读取的内容

Pulse 只读取所选站点的 StepFun 会话 Cookie（`Oasis-Token` 及随它发送的两个），只发送给该站点，提出与控制台用量页面相同的两个查询。两个站点的登录信息绝不互相发送。
