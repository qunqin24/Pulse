# Windows 外壳：原型、待办与待决定的问题

状态：**原型代码已写成，尚未在 Windows 上编译和运行**（2026-12-23，`windows/core` 分支）。本文回应 [issue #98](https://github.com/qunqin24/Pulse/issues/98)。「原型」一节描述现有代码，其余各节是计划。

读取用量的部分（85 个服务商的读取、刷新、缓存、账本、提醒）由两个平台共用的 Rust 核心负责，见 [rust-core/README.md](rust-core/README.md)。本文只记录 Rust 核心之外、只属于 Windows 的工作，供以后规划 Windows 外壳时使用。外壳的正式规划要等原型验证之后再写。

## 已定的方向

用户 2026-12-20 决定（见 [decisions/rust-core.md](decisions/rust-core.md)）：

- **外壳用 C#。** Win32 负责窗口和输入，Composition 与 Direct2D 负责面板绘制，WinUI 3 负责设置窗口。
- **外壳通过 C 接口调用 Rust 核心。** 绑定用 csbindgen 或 uniffi-bindgen-cs 生成，见 Rust 规划的第 3 步。
- **先做原型验证，再写正式规划。**

## 原型

`windows/Pulse` 是 C# 程序，`core/crates/pulse-shell` 是它调用的 Rust 库。

**分工。** 显示什么由 Rust 决定，C# 只负责绘制和点击。`pulse-shell` 把读数、提示、重置时间和六种语言的文字整理成一份 JSON，内容有变化时整份发给窗口；窗口发回的只有命令（打开了面板、刷新、开关服务商、保存 key、服务器地址、站点）。这样，文字和规则可以在 Mac 上测试，绘制方式以后也可以单独更换。C 接口只有 `pulse_open`、`pulse_send`、`pulse_close` 三个函数，手写绑定即可，没有使用绑定生成工具。

**绘制用 WPF，与上文已定的 Composition、Direct2D 和 WinUI 3 不同。** 原因是 WPF 随 .NET SDK 安装，不需要任何 NuGet 包，代码量也小得多，适合先确认布局和操作。正式版是否改用已定的方案，等原型在 Windows 上运行之后再决定。

**已有的功能。** 托盘图标显示最满的一项限额；左键点击弹出面板，右键打开菜单；面板有概览、单个账号和选择服务商三种页面，布局参照 Mac 的菜单栏面板；浅色、深色和高对比度跟随系统设置。

**文字。** 直接使用 Mac 的 `Localizable.strings`；只有 Windows 上说法不同的句子写在 `pulse-shell/words/`，六种语言必须齐全，由测试检查。

**图标。** `windows/Pulse/icons.txt` 由 `Scripts/windows-icons.py` 从 `Sources/Pulse/Resources` 的 SVG 生成。增改图标后重新运行该脚本；加 `--check` 只检查是否最新。

在 Windows 上编译和运行（需要 .NET 10 SDK 和 Rust）：

```powershell
dotnet build windows\Pulse -c Release
windows\Pulse\bin\Release\net10.0-windows\Pulse.exe --demo
windows\Pulse\bin\Release\net10.0-windows\Pulse.exe --demo --shots windows\shots
```

`--demo` 使用示例数据，不读取、不联网、不保存。`--shots` 把每个页面的浅色和深色样式保存成图片后退出。`--language zh-CN` 指定界面语言。Pulse 同时只能运行一个，再次启动会打开已有的面板。

**尚未包含。** 通知、开机启动、语言选择、刷新间隔、代理设置、账号改名与排序、额外账号、安装包和自动更新。Copilot、Grok Bot、JetBrains AI、Windsurf 和 Devin 不在列表中，因为它们需要 Pulse 自己的登录流程或读取浏览器存储，Windows 上还没有。Pulse 也还不会根据 agent 的活动加快刷新。与 Mac 一样，一轮刷新要等所有服务商都有结果才更新，某个服务商响应很慢时，其他读数会一起推迟。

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

1. **正式版用什么绘制？** 继续使用 WPF，还是改用 Composition 与 Direct2D 加 WinUI 3，等原型运行之后决定。
2. **首版先做哪些服务商？** 建议先做 A 类里用户最多的若干个，加上 Codex 和 Claude Code（它们在 Windows 上的凭据都是文件，改动可能不大）。需要给出名单，或者从 issue 里统计。
3. **通过什么渠道发布？** GitHub Releases 上的安装包和便携版是最低要求；winget、Scoop、Microsoft Store 各有额外的审核或打包工作。签名证书是否付费，也取决于这里。
4. **如何对待已有的社区工作？** issue #98 评论里有一个 Go 移植和准备提交的 PR：是邀请它们改为基于 Rust 核心，还是保持各自独立。
5. **支持级别。** Windows 版是否标为预览、是否与 macOS 同时发版、issue 模板是否加平台字段。
