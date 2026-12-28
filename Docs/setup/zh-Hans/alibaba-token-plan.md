# 在 Pulse 中配置阿里云 Token Plan

Pulse 显示阿里云 Token Plan 的滚动额度：5 小时窗口、每周窗口，使用较新的命令行工具时还有每月额度，各自给出阿里云报告的已用比例。

## 需要准备

- 阿里云百炼（Model Studio）国际站或中国站的 Token Plan 订阅。
- 本机已安装并登录阿里云百炼命令行工具 `bl`。Pulse 运行它，不会向你索要密钥或密码。

## 步骤

1. 按阿里云的说明安装百炼命令行工具并登录。在「终端」中确认 `bl usage token-plan --output json` 可以运行。
2. 在 Pulse 中打开「设置 → Alibaba Token Plan」，开启 **在面板中显示**。无需粘贴任何内容。
3. 几秒后出现圆环，账号页面列出各个窗口和重置时间。

不需要选择站点。Pulse 先查询国际站，再查询中国站，读取你的登录所属的那一个。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 请先用该服务商的应用或命令行工具登录。 | Pulse 找不到 `bl`。请安装在 Pulse 查找的位置：`/opt/homebrew/bin`、`/usr/local/bin`、`~/.local/bin`、`~/.npm-global/bin` 或 `~/.bun/bin`。 |
| 已保存的登录信息已过期，请用该服务商的应用或工具重新登录。 | 用 `bl` 重新登录，然后刷新。 |
| 未返回任何限额。 | `bl` 没有返回 5 小时、每周或每月数据。团队套餐的共享积分池目前不读取。 |
| 无法解析返回的数据。 | `bl` 输出了 Pulse 无法识别的内容，通常是版本过旧、没有 `usage token-plan`，请更新。 |
| 服务没有响应。 / 服务返回了错误。 | `bl` 运行超过 15 秒，或控制台报告失败，稍后重试。 |

## Pulse 读取的内容

Pulse 使用 `bl` 已保存的登录运行 `bl usage token-plan --console-region … --console-site … --output json`。它不向 `bl` 传递任何凭据，不读取 `bl` 的文件，只传给它主目录、区域设置、时区、`PATH` 和代理设置，不传 Pulse 自身环境中的密钥或 Cookie。
