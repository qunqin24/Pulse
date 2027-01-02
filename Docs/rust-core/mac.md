# Mac 接入

Mac 版默认使用 Rust 核心（用户 2027-01-02 决定）。数字不对时，可在「设置 → 实验性功能」中关闭「使用 Rust 核心」，改回 Swift。开关值单独保存在 `settings.usesRustCore`；没有保存过时为开，曾经手动关闭或被自动关闭的保持关闭。`Pulse --json` 和 `--recap` 使用同一个开关。切换会取消旧批次，保留已有数据，立即按新选择刷新。缓存写入前检查取消状态，Rust 读取的 Claude 主账号身份也要等该批次通过检查后才保存。

打包后执行 `build.noindex/Pulse.app/Contents/MacOS/Pulse --rust-switch-check`。它用独立偏好、临时缓存和模拟网络检查三次刷新（Rust → Swift → Rust）。两条请求途径使用不同的模拟读数，以确认开关实际改变了读取途径。检查不改当前设置，不启动常驻应用。

先安装稳定版 Rust。在根目录执行 `bash Scripts/build-rust.sh`，再运行 `swift build`、`swift test`。修改 Rust 后要重新构建静态库。修改导出接口时改用 `bash Scripts/build-rust.sh --bindings` 并提交生成的 Swift、头文件及模块映射。两处 Cargo.lock 分别锁定运行库和仅在开发时用的 UniFFI 生成器。

打包前运行 `rustup target add aarch64-apple-darwin x86_64-apple-darwin`。`Scripts/bundle.sh` 会重新构建两个架构的发布库并静态链接。签名和系统授权仍归 Pulse。

每次读取单独创建 Swift 回调对象。请求经 Pulse 的 URLSession，禁用自动 Cookie 和重定向，诊断沿用原来的脱敏逻辑。密钥回调只返回当前账号的值。Rust 判定额度提醒后同步回传事件，Swift 使用原来的文案、授权和发送代码。`RustBridgeTests` 用模拟网络验证异步回调，并检查同一阈值不会重复通知；测试不发系统通知。

Rust 计算自动刷新间隔和下一次唤醒时间。Swift 管理系统定时器、睡眠与网络事件、取消和读取顺序。缓存和额度历史由原来的 Swift 对象持有；一次只把一个账号交给 Rust 合并，仍由原写入队列原子保存。账本沿用原来的二进制文件、增量文件和归档。账本文件由 Swift 编解码：两边写出的格式相同，交给 Rust 要经 JSON 来回转换，日志有新增时的刷新会多花约一半时间。Rust 读取增长中的 Claude Code、Codex 日志和通用读取器支持的记录；Swift 仍负责这些日志的文件发现和展示。无法转换的格式由原读取器处理。其余交给 Rust 的计算见[下节](#开关打开时由-rust-计算的部分)。

`bash Scripts/check-rust-copies.sh` 在临时目录核对本机已有的缓存、额度历史、账本与 `keys.dat` 副本。密钥仍由 APIKeyStore 解封；只比较结果，不打印内容。另用合成数据检查 Swift 写、Rust 读写、Swift 再读。

浏览器导入沿用 Pulse 的浏览器选择、Cookie 作用域、密钥解封和保存入口。Devin 的本地存储、Cursor 登录和 Claude Desktop 的账号匹配留在 Swift。Claude Desktop 与 Antigravity 由 Swift 发现并连接，Rust 解析成功回复。WorkBuddy 由 Swift 打开已认证连接，只允许四个固定用量路径，Rust 处理企业和个人额度。额外账号按原 slot 获取登录或网关密钥；续期仍须通过原登录存储的并发检查。Codex 额外账号带自己的账号标识。用户安装的扩展程序仍由 Swift 启动，输出由 Rust 解析。

**Rust 内部出错会使应用退出**，而开关会被记住，所以 Pulse 记录 Rust 核心启动后没有撑过第一次刷新及之后 20 秒的次数（`CoreStarts`，`settings.rustCoreStarts`）。连续三次如此，下次启动时关闭开关，改用 Swift。撑过这段时间、正常退出或改动开关都会清零。

**读取本机记录的开销**（2027-01-02，M4，优化构建，合成的 400 个 Claude Code 会话共 373 MB）：

| 步骤 | Swift | Rust |
|---|---|---|
| 首次读取全部记录 | 4.6–4.9 秒，约 22 J | 1.3 秒，约 6.3 J |
| 日志有新增后的刷新 | 0.19 秒，约 0.9 J | 0.27 秒，约 1.3 J |
| 峰值内存 | 约 97 MB | 约 177 MB |

没有变化的刷新两边都在 3 毫秒左右。

切换只取消结果的保存，不中断已经发出的请求（`UsageStore.toItsEnd`）：额外账号可能正在续期，服务器已经换了新的登录凭据，丢掉回复会使这个账号退出登录。

**开关关闭时，SQLite 也来自 Rust 核心。** Rust 核心自带 SQLite 3.51，链接后 Swift 代码也使用它，不再使用 macOS 的 `libsqlite3`。Pulse 读取其他应用的数据库时都以只读方式打开；2026-12-28 用五种 WAL 状态对比两个版本，读到的内容和留下的文件相同。升级 `rusqlite` 时要重新对比。

## 开关打开时由 Rust 计算的部分

| 部分 | 内容 |
|---|---|
| 预测 | 用尽时间、额度价值估算及其模型范围、余额圆环和余额基准、重置判定 |
| 价格和金额 | 价格表解析、型号匹配、默认价格、按用量计费、币种换算、汇率解析和更新时机（下载仍由 Swift 完成） |
| Token 消耗 | 账本定价和会话汇总、各项区间汇总、多个账本相加、通用读取器记录建账本，以及 OpenCode、Kimi CLI、Grok Build、Devin CLI 的专用读取 |
| 提醒和卡片 | 重置提醒、服务故障提醒、窗口启动器的判断、回顾通知的月份和标识、额度曲线 |
| 其他 | 扩展输出解析、连接诊断报告、回复脱敏、`Pulse --json` |

导出接口在 `core/crates/pulse-ffi/src/{calc,ledger,rules}.rs`，Swift 侧在 `Usage/{RustCalc,RustLedger,RustRules}.swift`。数值用 UniFFI Record 传递；价格表只传一次，之后复用。Rust 返回空，或遇到两边处理方式可能不同的输入（非公历日历、含组合字符的脱敏文字、Foundation 日期格式之外的扩展日期）时，改用 Swift 计算。`RustParityTests` 对每一项分别运行两边，确认由 Rust 作答且结果一致；开关按测试任务单独设置（`RustMode.override`）。

仍由 Swift 计算：界面、翻译和数字格式、`TokenTally` 的相加和校验、`UsageStore` 的状态、回复正文的 JSON 排版、回顾通知是否发送，以及 Rust 计划里没有的汇总展示（`SpendSummary`、`ModelSpendSummary`、`Recap*`）和其他代理的归档（`AgentArchive`）。网络请求、密钥、浏览器导入、系统通知、外部程序和系统定时器同样归 Swift。

## 打包后的只读核对

`./Scripts/bundle.sh` 完成后，在根目录运行：

```bash
python3 Scripts/compare-rust-mac.py enabled
python3 Scripts/compare-rust-mac.py codex-server
python3 Scripts/compare-rust-mac.py agy
python3 Scripts/compare-rust-mac.py console
```

第一条检查已启用主账号中的 Claude Desktop、Codex 用量接口、Antigravity 桌面和 OpenCode Go。为避免自动启动外部命令，Codex 和 Antigravity 的命令行路线用第二、三条单独核对。脚本使用 macOS 沙盒限制外部工具的文件写入，Codex 使用独立目录和私有管道，不传续期凭据。最后一条只试用已经保存的 OpenCode Go 网页会话，不启动浏览器导入。其他账号、缓存、过期结果和两边都失败的请求都不能计为通过。

本地重新打包后，macOS 可能再次询问是否允许读取 Claude Desktop 的钥匙串项目。若出现 `claudeDesktopKeyRefused`，可在解锁的 Mac 上重跑第一条命令，并在系统询问时允许本次读取。`sessionMissing` 表示没有可用的网页会话。核对脚本不会更改授权选择或登录状态。

每次按同一途径分别调用 Swift 和 Rust，比较账号位置、途径、各窗口的标识、时长、用量、耗尽标记、重置时间和余额。Codex 同时比较未舍入的余额和按界面语言格式化的文字。已用比例允许 `1e-9` 的浮点误差，重置时间差须小于 1 毫秒。结果只列服务商、序号、窗口数、重置时间数量、是否报告余额及差异类别。两次请求之间的实际用量可能变化。检查入口在应用启动前退出，避开偏好迁移、历史写入和提醒。日常刷新遇到 Rust 无法解析的桌面回复或 Codex 历史时，保留 Swift 可读的结果；只读核对禁用桌面回退，以免把 Swift 的结果算成 Rust 通过。
