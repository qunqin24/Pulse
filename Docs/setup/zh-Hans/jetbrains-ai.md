# 在 Pulse 中配置 JetBrains AI

Pulse 以圆环显示 JetBrains AI 配额已用多少、何时补充。它读取 JetBrains IDE 保存在本机的数据。2026.3 及以后版本的 IDE 不再保存配额，这种情况下可以在 Pulse 中登录 JetBrains 账号，由 Pulse 向 JetBrains 查询。

## 需要准备

已登录 AI Assistant 并至少使用过一次的 JetBrains IDE（IntelliJ IDEA、PyCharm、WebStorm、GoLand、Rider、Android Studio 等）。使用 2026.3 及以后的 IDE 时，还需要带 JetBrains AI 的 JetBrains 账号（例如 AI Pro 许可证，或组织中的席位）。

## 步骤

1. 打开 IDE，使用一次 AI Assistant（随便问一个问题），让它查询配额。
2. 在 Pulse 中打开「设置 → JetBrains AI」，开启 **在面板中显示**。
3. 几秒后出现圆环。有多个 IDE 时，Pulse 读取最近一次保存配额的那一个。

如果 Pulse 显示「应用没有在本机保存可读的额度。」，说明 IDE 只在内存中保存配额，请登录：

1. 在「设置 → JetBrains AI → **连接**」中，点击 **JetBrains 账号** 一行的 **登录…**。
2. 浏览器打开 JetBrains 的 **Junie CLI** 授权页面。Pulse 使用这个公开的登录方式，没有自己的登录入口，因此页面显示的是 Junie 而不是 Pulse。登录并批准。
3. 浏览器提示已登录、可以关闭页面后，下一次刷新时出现圆环。

IDE 的文件中有配额时，Pulse 仍读取该文件，不发送任何请求。同一行的 **退出登录** 会从本机删除该登录。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 本机还没有保存任何数据。请先打开一次该服务商的应用，再重试。 | 还没有 IDE 保存过配额。打开 IDE，使用一次 AI Assistant，然后刷新。 |
| 应用没有在本机保存可读的额度。 | IDE（2026.3 或更高版本）只在内存中保存配额。在 **JetBrains 账号** 一行登录。 |
| 请在设置中重新登录这个账号。 | Pulse 保存的 JetBrains 登录已过期或被拒绝。在 **JetBrains 账号** 一行点击 **重新登录…**。 |
| 这个账号没有带用量额度的套餐。 | 登录的 JetBrains 账号没有开启 JetBrains AI 的许可证或席位。请确认登录的是 IDE 使用的账号。 |
| 未返回任何限额。 | JetBrains 或 IDE 返回的配额没有总量（例如免费或不限量许可证），无法画圆环。 |
| 先完成或关闭正在进行的登录，然后重试。 | Junie 登录可用的本机端口（62345–62364）全部被占用，通常是另一个登录正在进行。完成或关闭它后重试。 |
| 浏览器没有返回结果。如果页面显示了错误，请重试。 | 五分钟内没有完成登录，请再次点击 **登录…**。 |
| 无法解析返回的数据。 | IDE 文件或 JetBrains 回复的格式与 Pulse 所知的不同，可能因更新而改变。 |

## Pulse 读取和发送的内容

Pulse 只读取一个文件：`~/Library/Application Support/JetBrains`（Android Studio 为 `~/Library/Application Support/Google`）下 IDE 设置文件夹中的 `options/AIAssistantQuotaManager2.xml`。它从不写入该文件，也不读取 IDE 自身的登录或钥匙串。

只有在你登录之后、且该文件中没有配额时，Pulse 才向 `oauth.account.jetbrains.com`、`api.jetbrains.cloud` 和 `api.jetbrains.ai` 发送请求读取配额。登录信息加密保存在本机。
