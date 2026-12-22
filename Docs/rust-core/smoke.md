# 在 Mac 上核对 Rust 实时读数

由账号持有人在自己的终端运行。脚本会用现有登录信息向所选服务商查询用量，Claude Code 可能弹出钥匙串授权。**命令中只填写服务商标识。不要粘贴密钥、Cookie 或登录信息。**

## 怎么核对

1. 在 Pulse 中刷新要检查的账号，记下本次读取途径、已用额度和重置时间。用量仍在变化时，两次读取可能有少量差异。
2. 在仓库根目录运行以下命令。可以删掉不使用的服务商。脚本按顺序检查已启用的主账号，遇到关闭的账号会显示 `disabled` 并继续。

   ```bash
   ./Scripts/rust-smoke.sh claudeCode codex antigravity kiro
   ```

3. 再从下面的列表选择已启用的密钥或网页会话，例如 `./Scripts/rust-smoke.sh deepSeek kimiCode zed`。
4. 查看每行的 `liveRead`。只有 `true` 表示拿到了本次实时读数。`route` 是读取途径，`usedFraction` 是已用比例（`0.25` 表示已用 25%），`resetsAt` 是 UTC 时间，`balance` 是余额。`null` 表示此处没有提供数字。请在本机核对数值，反馈时只需说明哪些服务商一致，哪些不一致或无法验证，以及失败原因代码。无需发送完整输出。

| 服务商标识 | 检查范围 |
|---|---|
| `claudeCode` | 主账号用量接口。`statusLine` 不计为实时通过。用 `claudeCode:desktopApp` 读取 Claude Desktop 会话，可能弹出钥匙串授权，不记录授权选择。 |
| `codex` | `codex:endpoint` 和 `codex:tooling` 分别检查用量接口和 `app-server`，包括可解析的数字余额。不会更改所选路线。 |
| `antigravity` | `antigravity:tooling` 检查 `agy`；`antigravity:desktopApp` 复用 Swift 的语言服务器发现、HTTPS 和 HTTP（#142），两个协议均绕过代理。脚本在自动模式下单独检查 CLI。 |
| `openCodeGo` | 默认按设置读取。`openCodeGo:apiKey` 用密钥，`openCodeGo:browserSession` 用已保存的控制台会话。 |
| `kiro` | 通过 `kiro-cli` 的 ACP 接口读取用量。 |
| `codebuff` | 已保存的密钥或 CLI 登录，后者还查询订阅。 |
| `deepSeek` | 已保存的密钥或控制台会话，沿用所选币种。 |
| `kimiCode`、`elevenLabs`、`synthetic`、`venice` | 用 Pulse 已保存的密钥读取额度或余额。 |
| `zed`、`ollamaCloud` | 用 Pulse 已保存的网页会话读取；不会启动浏览器导入。 |

`disabled` 表示没有明确启用该主账号。`unsupportedRoute` 表示所选途径暂不支持。`proxy` 表示代理设置无法解码。`hostUnavailable` 表示辅助程序没有正常响应。账号未登录、未安装工具、请求失败或只读到旧数据时，查看 `state` 和 `attempts`，这些情况都不能证明实时读取通过。

## 实现和离线复测

在仓库根目录运行 `bash Scripts/check-rust-mac.sh`，执行 Rust、Swift、本地化及双向对拍检查。

需要 macOS 14 以上、Xcode 和稳定版 Rust。脚本离线构建，首次缺少依赖时在 `core/` 运行 `cargo build --locked --bin pulse-core`。执行 `./Scripts/rust-smoke.sh --self-test` 只使用合成输入、模拟网络和临时命令，另需 Python 3。自检覆盖表中 13 个服务商、Codex 两条路线、关闭账号、不支持的途径、损坏的代理设置、401 和中断。桌面适配器使用原有 Swift 登录和端口选择逻辑，仅将最终用量回复交给 Rust 解析。

- [脚本](../../Scripts/rust-smoke.sh)在私有临时目录中放置 `pulse-core` 和 [Swift 辅助程序](../../core/mac-smoke/Host.swift)，退出时移除。每次 `pulse-core smoke <标识>` 只读取一个主账号。单独运行常规构建的 `pulse-core` 没有配套辅助程序。
- 辅助程序核对父进程与管道，先检查启用状态，再读取相应设置或调用现有 `APIKeyStore`。每次 HTTP 请求都重新检查启用状态，只允许表中服务商的指定地址与方法，沿用 [Pulse 的网络设置](../networking.md)，不跟随重定向，不复用 Cookie 或凭据缓存。请求和响应通过管道传递。单个响应上限 8 MiB。
- [Rust 进程适配器](../../core/crates/pulse-platform/src/mac.rs)只启动规定的命令和参数，限制输出、等待时间和进程生命周期。第三方 CLI 沿用自己的登录管理方式，可能更新自己的本地状态。脚本不运行扩展、不写 Pulse 的缓存、账本或凭据，不发起聊天或启动用量窗口。
- [结果输出](../../core/crates/pulse-cli/src/smoke.rs)只包含预定字段，不输出账号名、请求头、回复原文、命令输出或服务商返回的自由文本。退出码 `0` 表示全部取得实时读数，`1` 表示有账号未取得实时读数，`2` 表示有检查未能执行。`pulse-core --json` 仍然只读缓存。
