# 在 Pulse 中配置 z.ai / 智谱（GLM Coding Plan）

z.ai 和智谱（BigModel）是同一家公司面向国际和中国大陆的两个站点，销售同一个 GLM Coding Plan。两者是**账号和密钥相互独立**的站点：z.ai 的密钥在智谱会被拒绝，智谱的密钥在 z.ai 也会被拒绝。Pulse 把它们分成两行，名为 **z.ai** 和 **Zhipu**，请选择你实际订阅的那一个。

两者都显示 Coding Plan 的限额窗口（例如 5 小时限额和每周限额）。

## z.ai

### 需要准备

在 z.ai 购买的 GLM Coding Plan 订阅（见 [z.ai/subscribe](https://z.ai/subscribe)）。

### 步骤

1. 打开 [z.ai/manage-apikey/apikey-list](https://z.ai/manage-apikey/apikey-list)，登录，点击 **+ Create a new API key** 并复制。
2. 在 Pulse 中打开「设置 → z.ai」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现 z.ai 圆环和套餐窗口。

## 智谱（GLM Coding Plan，中国大陆）

### 需要准备

在 BigModel / 智谱购买的 GLM Coding Plan 订阅（见 [open.bigmodel.cn/glm-coding](https://open.bigmodel.cn/glm-coding)）。

### 步骤

1. 打开 [open.bigmodel.cn](https://open.bigmodel.cn) 登录，订阅或确认 Coding Plan。在账号的密钥管理页面（有时标为「我的密钥」）找到 API key 并复制。
2. 在 Pulse 中打开「设置 → Zhipu」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
   - 如果其他编程工具已经把 GLM 密钥保存到 `~/.coding-relay/glm-api-key`、`~/.config/bigmodel/api_key` 或 `~/.config/zhipu/api_key`，Pulse 会自动找到，无需粘贴。这一备用来源**仅用于中国大陆站**，从不用于 z.ai。
3. 几秒后出现 Zhipu 圆环和套餐窗口。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 从上述对应控制台复制密钥并粘贴（粘贴栏和本机文件中都没有找到）。 |
| 这个 key 被拒绝，请在设置中检查。 | 常见原因是密钥来自另一个站点，请确认 z.ai 的密钥填在 z.ai、智谱的密钥填在 Zhipu。否则密钥可能错误或过期。 |
| 密钥有效，但这个账号下没有正在生效的 Coding Plan。 | 密钥有效，但该账号的 Coding Plan 已失效或从未购买。订阅或续订后重试。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 / 未返回任何限额。 | 服务商返回了 Pulse 尚无法识别的内容，稍后再试。 |

## Pulse 读取的内容

每个密钥加密保存在本机，只发送给对应公司自己的服务器：z.ai 的密钥只发给 z.ai，智谱的密钥只发给 open.bigmodel.cn。智谱没有粘贴密钥时，Pulse 可能读取上述本机密钥文件之一。
