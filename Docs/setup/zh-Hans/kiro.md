# 在 Pulse 中配置 Kiro

Pulse 以每月窗口显示 Kiro 订阅的积分池（例如 vibe 或 spec 积分），总量和上限以 Kiro 自己报告的为准，并附套餐名称和账单周期重置日期。

## 需要准备

已安装并登录的 Kiro CLI，且套餐能报告用量。

## 步骤

1. 安装 Kiro CLI（`curl -fsSL https://cli.kiro.dev/install | bash`，习惯使用 Homebrew 也可以），运行 `kiro-cli login`，在打开的浏览器中选择登录方式（AWS Builder ID、Google、GitHub 或组织账号）。没有浏览器的机器请用 `kiro-cli login --device`。
2. 在 Pulse 中打开「设置 → Kiro」，开启 **在面板中显示**。无需粘贴任何内容，Pulse 通过本地协议直接向 Kiro CLI 查询用量，方式与 Kiro 的 `/usage` 面板相同。
3. 面板上出现 Kiro 的圆环并显示积分池，即表示成功。

Pulse 不支持为 Kiro 添加第二个账号。

## 如果无法使用

| Pulse 显示 | 处理方法 |
|---|---|
| 未检测到 Kiro CLI。 | 安装 Kiro CLI（第 1 步），然后点击 **重试**。 |
| 请更新 Kiro CLI 以读取订阅用量。 | 把 Kiro CLI 更新到最新版本，然后点击 **重试**。 |
| 请先登录 Kiro CLI 以查看用量。 | 运行 `kiro-cli login`，然后点击 **重试**。 |
| 未返回任何限额。 | 确认 Kiro 账号有带用量上限的订阅套餐，Kiro 自己的用量页面显示的结果相同。 |

## Pulse 读取的内容

Pulse 启动一个短时运行的 Kiro CLI 进程，通过本地协议查询用量后关闭它。Pulse 不打开 Kiro 的数据库，不请求钥匙串权限，不复制访问令牌，也不保存任何 Kiro 凭据；登录及其保持由 Kiro 自己负责。
