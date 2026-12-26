# 在 Pulse 中配置阿里云 Coding Plan

Pulse 显示阿里云 Coding Plan 的三项额度：5 小时窗口、每周窗口和每月额度，各自给出已用量和套餐提供的总量。

## 需要准备

阿里云百炼（Model Studio）的 Coding Plan 订阅（国际站或中国站均可），以及随套餐提供的 API key。

## 步骤

1. 在百炼中打开 Coding Plan 页面（[国际站](https://modelstudio.console.alibabacloud.com/ap-southeast-1/?tab=coding-plan#/efm/coding_plan)或[中国站](https://bailian.console.aliyun.com/cn-beijing/?tab=model#/efm/coding_plan)），复制套餐的 API key。
2. 在 Pulse 中打开「设置 → Alibaba Coding Plan」，开启 **在面板中显示**。在 **连接** 下把密钥粘贴到 **API key** 栏，点击 **保存**。
3. 几秒后出现圆环，账号页面列出各项额度和重置时间。

不需要选择站点。Pulse 先查询国际站控制台，再查询中国站控制台，读取认得该密钥的那一个。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 在设置里填入 API key。 | 粘贴 Coding Plan 页面上的密钥。 |
| 这个 key 被拒绝，请在设置中检查。 | 回到 Coding Plan 页面重新复制。部分账号的控制台只接受浏览器登录，不接受密钥，Pulse 目前无法用密钥读取这类账号。 |
| 这个账号没有带用量额度的套餐。 | 控制台中这个账号没有 Coding Plan，或只有已过期的套餐。 |
| 未返回任何限额。 | 控制台有响应，但没有任何同时给出已用量和总量的额度。 |
| 服务没有响应。 / 查询过于频繁，正在降低刷新频率。 / 服务返回了错误。 | 网络或服务器的临时问题，稍后重试。 |
| 无法解析返回的数据。 | 控制台返回了 Pulse 无法识别的内容。 |

## Pulse 读取的内容

密钥加密保存在本机，Pulse 查询用量时只发送给阿里云自己的控制台（`modelstudio.console.alibabacloud.com`，不认得时再发给 `bailian.console.aliyun.com`）。
