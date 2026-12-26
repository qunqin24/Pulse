# 在 Pulse 中配置 MiniMax

MiniMax 在两个站点销售同一产品：minimax.io（国际站）和 minimaxi.com（中国大陆站）。两者是**账号和密钥相互独立**的站点，一方的密钥会被另一方拒绝，因此 Pulse 会询问你的密钥来自哪个站点。

两个站点：[minimax.io](https://platform.minimax.io)、[minimaxi.com](https://platform.minimaxi.com)。

Pulse 显示 Coding Plan 的限额窗口（通常是一个较短的滚动窗口和一个每周窗口）。

## 需要准备

任一站点上订阅了 Coding Plan 的 MiniMax 账号。中国大陆站需要实名认证。

## 步骤

1. 在你的站点创建密钥：
   - **minimax.io**：登录 [platform.minimax.io](https://platform.minimax.io)，按提示添加支付方式，进入 **API Keys** 新建密钥。
   - **minimaxi.com**：登录 [platform.minimaxi.com](https://platform.minimaxi.com)，在左侧栏打开 **接口密钥**（API Key），点击 **创建新的 API Key**。

   密钥只显示一次，请立即复制。
2. 在 Pulse 中打开「设置 → MiniMax」，开启 **在面板中显示**。在 **连接** 下选择 **站点**，把密钥粘贴到 **API key** 栏并点击 **保存**。
3. 几秒后出现 MiniMax 圆环和套餐窗口。

两个站点各自保存密钥，之后切换 **站点** 不会丢失另一个站点保存的密钥。Pulse 同一时间只查看一个站点。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 **站点** 所选站点的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 常见原因是密钥来自另一个站点，请检查 **站点**。否则可能是密钥错误、已撤销，或账号没有 Coding Plan。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | 服务商返回了 Pulse 无法识别的内容，或账号当前没有可报告的套餐窗口。稍后再试。 |

## 旧版本

在旧版 Pulse 中，两个站点是两个服务商：**MiniMax** 和 **MiniMax CN**。更新后两个密钥都保留：MiniMax CN 的密钥成为 minimaxi.com 站点的密钥；如果此前开启的是 MiniMax CN，站点会设为 minimaxi.com，圆环的位置和设置不变。

## Pulse 读取的内容

每个密钥加密保存在本机。minimax.io 的密钥只发送给 minimax.io 的 API，minimaxi.com 的密钥只发送给 minimaxi.com，两者从不混用。
