# Mac 接入

「设置 → 通用 → 使用 Rust 核心」默认为关，开关值单独保存在 `settings.usesRustCore`。切换会废弃旧批次，保留已有数据，立即按新选择刷新。原来的 Swift 入口继续可用。

打包后执行 `build.noindex/Pulse.app/Contents/MacOS/Pulse --rust-switch-check`。它用独立偏好、临时缓存和模拟网络检查三次实时刷新（Swift → Rust → Swift），不改当前设置，不启动常驻应用。

先安装稳定版 Rust。在根目录执行 `bash Scripts/build-rust.sh`，再运行 `swift build`、`swift test`。修改 Rust 后要重新构建静态库。修改导出接口时改用 `bash Scripts/build-rust.sh --bindings` 并提交生成的 Swift、头文件及模块映射。两处 Cargo.lock 分别锁定运行库和仅在开发时用的 UniFFI 生成器。

打包前运行 `rustup target add aarch64-apple-darwin x86_64-apple-darwin`。`Scripts/bundle.sh` 会重新构建两个架构的发布库并静态链接。签名和系统授权仍归 Pulse。

每次读取单独创建 Swift 回调对象。请求经 Pulse 的 URLSession，禁用自动 Cookie 和重定向，诊断沿用原来的脱敏逻辑。密钥回调只返回当前账号的值。Rust 判定额度提醒后同步回传事件，Swift 使用原来的文案、授权和发送代码。`RustBridgeTests` 用模拟网络验证异步回调，并检查同一阈值不会重复通知；测试不发系统通知。

Rust 计算自动刷新间隔和下一次唤醒时间。Swift 管理系统定时器、睡眠与网络事件、取消和读取顺序。缓存和额度历史由原来的 Swift 对象持有；一次只把一个账号交给 Rust 合并，仍由原写入队列原子保存。账本沿用原来的二进制文件、增量文件和归档。Rust 读取增长中的 Claude Code、Codex 日志和通用读取器支持的记录；Swift 仍负责文件发现、专用数据库入口、价格和展示。无法转换的格式由原读取器处理。

`bash Scripts/check-rust-copies.sh` 在临时目录核对本机已有的缓存、额度历史、账本与 `keys.dat` 副本。密钥仍由 APIKeyStore 解封；只比较结果，不打印内容。另用合成数据检查 Swift 写、Rust 读写、Swift 再读。

浏览器导入沿用 Pulse 的浏览器选择、Cookie 作用域、密钥解封和保存入口。Devin 的本地存储、Cursor 登录和 Claude Desktop 的账号匹配留在 Swift。Claude Desktop 与 Antigravity 由 Swift 发现并连接，Rust 解析成功回复。WorkBuddy 由 Swift 打开已认证连接，只允许四个固定用量路径，Rust 处理企业和个人额度。额外账号按原 slot 获取登录或网关密钥；续期仍须通过原登录存储的并发检查。Codex 额外账号带自己的账号标识。用户安装的扩展程序仍由 Swift 调用。
