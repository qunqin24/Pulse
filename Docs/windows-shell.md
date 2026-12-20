# Windows 外壳：待办与待决定的问题

状态：**计划，尚未开始**（2026-12-20）。本文回应 [issue #98](https://github.com/qunqin24/Pulse/issues/98)，不描述现有行为。

读取用量的部分（85 个服务商的读取、刷新、缓存、账本、提醒）由两个平台共用的 Rust 核心负责，见 [rust-core/README.md](rust-core/README.md)。本文只记录 Rust 核心之外、只属于 Windows 的工作，供以后规划 Windows 外壳时使用。外壳的正式规划要等原型验证之后再写。

## 已定的方向

用户 2026-12-20 决定（见 [decisions/rust-core.md](decisions/rust-core.md)）：

- **外壳用 C#。** Win32 负责窗口和输入，Composition 与 Direct2D 负责面板绘制，WinUI 3 负责设置窗口。
- **外壳通过 C 接口调用 Rust 核心。** 绑定用 csbindgen 或 uniffi-bindgen-cs 生成，见 Rust 规划的第 5 阶段。
- **先做原型验证，再写正式规划。**

## 首版能覆盖哪些服务商

按「在 Windows 上要做多少事」，85 个服务商分三类（分类依据和名单见 [rust-core/packages.md](rust-core/packages.md)）：

- **A 类，50 个：HTTP 加用户在 Pulse 里填写的凭据。** 只需要网络、凭据存储和 Pulse 自己的登录流程，首版可以直接使用。其中 10 个另有读取本机文件、CLI 或浏览器的备用路线，首版可以只提供填写凭据的路线。
- **B 类，24 个：浏览器会话。** 都已支持粘贴 `Cookie:` 头或令牌，首版可以使用。从浏览器自动导入要按 Windows 重写，见下文「浏览器 cookie」。
- **C 类，11 个：本机其他工具的登录或进程。** 要逐个核实 Windows 上的文件位置、CLI 名称和启动方式。Claude Code、Codex、Grok 的额外账号走 Pulse 自己的 OAuth，属于 A 类。

Token 消耗读的是各个 agent 在本机的记录，默认位置按 macOS 写成，全部要按 Windows 重新核实，放在最后。

## 只属于 Windows 的工作

- **托盘与面板。** 托盘图标显示读数，点击弹出面板。macOS 的悬浮胶囊、侧边停靠和液态玻璃（[ui/panel-geometry.md](ui/panel-geometry.md)、[ui/input.md](ui/input.md)）不照搬。首版只做托盘弹出面板和一个简单的设置窗口（启用服务商、填写凭据、语言、通知），其余按需求再加。
- **凭据存储。** Rust 核心的 `SecretStore` 在 Windows 上用 DPAPI（`CryptProtectData`，按当前用户）加密，保留现有的文件格式和「读、改一条、写回」的锁。凭据管理器（`CredWrite` / `CredRead`）单条长度有上限，整段会话 cookie 可能放不下，所以不用。
- **浏览器 cookie。** Windows 上 Chromium 的 cookie 密钥存在 `Local State` 的 `os_crypt.encrypted_key` 里，用 DPAPI 解开后按 AES-GCM 解密 `v10` 记录。但 Chrome 从 127 版起在 Windows 上改用绑定到浏览器本身的加密（`v20`），第三方程序无法正常解开；Edge、Brave 等是否跟进，要逐个实测。浏览器运行时还可能独占锁住 cookie 数据库。Firefox 的 cookie 是明文 SQLite，可以读取。因此首版只支持粘贴和 Firefox；Chromium 自动导入在实测可行之后再做，做不到就在界面上如实说明。`localStorage`（LevelDB）不加密，只需改路径。
- **各服务商的路径。** C 类的 11 个服务商和 A 类的 10 条备用路线，逐个确认 Windows 上的凭据文件、数据库和 CLI 位置，写进各自的 `Docs/providers/*.md`。
- **通知。** 使用 WinRT toast，需要 AppUserModelID，由安装程序创建开始菜单快捷方式。规则不变：默认关闭，只说 Pulse 亲眼看到的事（[notifications.md](notifications.md)）。
- **开机启动。** 安装时可选，写入当前用户的 `Run` 注册表项或启动文件夹；与 macOS 一样只决定一次。
- **自动更新。** 使用 WinSparkle，它读取 Sparkle 格式的 appcast。更新源可以复用现有的镜像（[update-mirror.md](update-mirror.md)），`Scripts/changelog.py` 生成的发布说明两个平台共用。
- **签名。** 未签名的安装包会被 SmartScreen 拦截，需要 Authenticode 签名（Azure 的代码签名服务，或购买 OV / EV 证书），并在 CI 里签名。
- **CI 与发版。** Rust 核心在 `windows-latest` 上的编译已经由 Rust 规划的 CI 负责；外壳另需构建、签名和打包安装包。与 macOS 共用版本号和 CHANGELOG。
- **`pulse://` 链接与 `--json`。** 注册 URL 协议；`pulse-core --json` 在 Windows 上保持同一格式，现有的状态栏集成（[integrations.md](integrations.md)）可以照用。

## 待决定的问题

1. **有没有可用的 Windows 机器或虚拟机？** Apple 芯片的 Mac 可以运行 Windows 11 ARM 虚拟机，但 x64 安装包在 ARM 上的表现要另行确认。外壳原型和之后的测试都需要它。
2. **首版先做哪些服务商？** 建议先做 A 类里用户最多的若干个，加上 Codex 和 Claude Code（它们在 Windows 上的凭据都是文件，改动可能不大）。需要给出名单，或者从 issue 里统计。
3. **通过什么渠道发布？** GitHub Releases 上的安装包和便携版是最低要求；winget、Scoop、Microsoft Store 各有额外的审核或打包工作。签名证书是否付费，也取决于这里。
4. **如何对待已有的社区工作？** issue #98 评论里有一个 Go 移植和准备提交的 PR：是邀请它们改为基于 Rust 核心，还是保持各自独立。
5. **支持级别。** Windows 版是否标为预览、是否与 macOS 同时发版、issue 模板是否加平台字段。
