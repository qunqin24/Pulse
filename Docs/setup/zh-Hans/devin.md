# 在 Pulse 中配置 Devin

套餐返回相应数据时，Pulse 显示 Devin 每日和每周用量的剩余百分比；账号带有积分余额时一并显示。没有百分比的免费套餐则显示剩余消息条数。

## 需要准备

Devin（Cognition）账号。已登录的 Devin Mac 应用，或在 app.devin.ai 登录过的 Chromium 浏览器（Chrome、Edge、Brave、Arc、Vivaldi 或 ego lite，不支持 Safari 和 Firefox）。

## 步骤

1. 在 Chromium 浏览器中登录 https://app.devin.ai，或打开 Devin Mac 应用并登录。任一方式即可。
2. 在 Pulse 中打开「设置 → Devin」，开启 **在面板中显示**。在 **从浏览器读取** 处选择登录所用的浏览器（也可保留 **默认浏览器**），点击 **读取**。无需粘贴任何内容，也不会弹出钥匙串提示。
3. 面板上出现 Devin 的圆环并显示每日和每周剩余用量（免费套餐显示剩余消息条数），即表示成功。

读取 Devin 只支持 Chrome、Edge、Brave、Arc、Vivaldi 和 ego lite。如果你使用 Safari 或 Firefox，可以在上述浏览器中登录一次 app.devin.ai，或直接打开 Devin Mac 应用：没有浏览器登录信息时，Pulse 显示应用上次启动时保存的套餐数据。这是一份快照，卡片会标明应用上次启动的时间；重新打开应用即可更新。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 没有安装 Devin。 | 安装 Devin Mac 应用，或改用浏览器登录信息。 |
| 请打开 Devin 并登录，以记录当前套餐。 | 打开 Devin Mac 应用并登录，应用启动时即保存套餐数据。 |
| 未找到 Devin 的登录信息。请先在 app.devin.ai 登录。 | 在 Pulse 设定读取的浏览器中登录 app.devin.ai，然后再点击 **读取**。 |

## Pulse 读取的内容

Pulse 每次查询时从 Chromium 浏览器的本地存储读取 app.devin.ai 的登录信息，只发送给 app.devin.ai，不在本机保存。备用的套餐快照是 Devin Mac 应用写在「Application Support」文件夹中的文件，Pulse 只读取它，无需任何权限和网络访问。
