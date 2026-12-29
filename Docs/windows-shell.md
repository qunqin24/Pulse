# Windows 外壳：原型、待办与待决定的问题

状态：**托盘、面板、侧边圆环、悬停卡片、动画、通知和按 Mac 重做的设置窗口已在 Windows 上编译运行，用示例数据检查过；还没有用真实账号试过**（2026-12-24，`windows/core` 分支）。本文回应 [issue #98](https://github.com/qunqin24/Pulse/issues/98)。「原型」一节描述现有代码，其余各节是计划。

读取用量的部分（87 个服务商的读取、刷新、缓存、账本、提醒）由两个平台共用的 Rust 核心负责，见 [rust-core/README.md](rust-core/README.md)。本文只记录 Rust 核心之外、只属于 Windows 的工作，供以后规划 Windows 外壳时使用。外壳的正式规划要等原型验证之后再写。

## 已定的方向

用户 2026-12-20 决定（见 [decisions/rust-core.md](decisions/rust-core.md)）：

- **外壳用 C#。** Win32 负责窗口和输入，Composition 与 Direct2D 负责面板绘制，WinUI 3 负责设置窗口。
- **外壳通过 C 接口调用 Rust 核心。** 绑定用 csbindgen 或 uniffi-bindgen-cs 生成，见 Rust 规划的第 3 步。
- **先做原型验证，再写正式规划。**

## 原型

`windows/Pulse` 是 C# 主程序，`core/crates/pulse-shell` 是它调用的 Rust 库，`windows/PulseSettings` 是设置窗口。

**分工。** 显示什么由 Rust 决定，C# 只负责绘制和点击。`pulse-shell` 把读数、提示、重置时间和六种语言的文字整理成一份 JSON，内容有变化时整份发给窗口；窗口发回的只有命令（打开了面板、打开了某个账号的卡片、刷新全部或某个账号、修改某一项设置、保存 key 和服务器地址、登录和增减账号、圆环拖动后的位置、正在查看哪个账号的页面）。这样，文字和规则可以在 Mac 上测试，绘制方式以后也可以单独更换。C 接口只有 `pulse_open`、`pulse_send`、`pulse_close`，以及计算位置用的 `pulse_place`（见下文「位置」）；机器人的画面也由 `pulse_open` 给出的回调送回。手写绑定即可，没有使用绑定生成工具。

**面板、圆环和卡片用 WPF 绘制，与上文已定的 Composition 和 Direct2D 不同；设置窗口按已定的方案使用 WinUI 3。** 原因是 WPF 随 .NET SDK 安装，不需要任何 NuGet 包，代码量也小得多，适合先确认布局和操作。正式版是否改用已定的方案，等原型在 Windows 上运行之后再决定。

**已有的功能。** 托盘图标是单色的 Pulse 标志，颜色随任务栏深浅变化，不显示用量（用户 2026-12-24 决定去掉原来的用量环）；指针停在图标上时，提示文字给出用得最多的一项限额；左键点击弹出面板，右键打开菜单；面板有概览和单个账号两种页面，页面划分与 Mac 的菜单栏面板相同，样式是 Windows 版自己的（见下文「托盘面板」）；浅色、深色和高对比度跟随系统设置。

**托盘面板。** 2026-12-24 按用户选定的效果图重做。单个账号页：圆环所指的限额用大号数字，其余限额各占一块；下面是本机记录的 Token、估算金额和每日柱状图，可以切换今天、7 天和 31 天。概览页：顶部是今天所有服务商在本机的用量合计，下面每个账号一行，带一个小圆环。规则如下：

- 合计只包含已开启且在本机有记录的服务商。还有没读完的，数字显示为「–」；有一项读取失败就不显示合计，避免给出偏小的数字。打开面板时读取全部记录，5 分钟内不重复读取。
- 大号数字右边的走势线是这项限额在本周期内的变化，只画打开的那个账号，至少有两次读数才显示。它不受卡片内容开关的影响。
- 没有百分比的账号用余额作大号数字；没有本机记录的服务商不显示柱状图。
- 面板顶部的颜色来自服务商的品牌色，写在 `Theme.cs` 的 `Brands` 中，没有列出的用灰色。限额的数字、圆环和进度条仍按用量显示绿、黄、红。高对比度下没有品牌色。

**设置窗口。** `windows/PulseSettings` 是单独的 WinUI 3 程序（`PulseSettings.exe`），结构与 Mac 的设置窗口相同，控件使用 Windows 11 的样式；Windows 10 没有 Mica，使用纯色背景。

- 左侧顶部是搜索框，可以搜索页面、设置项和服务商。下面依次是「面板」（外观、圆环与数字、位置与行为、Token 消耗）、「应用」（通用、通知、网络与刷新）、「已启用」「订阅」「API 与按量付费」三组服务商，以及底部的「关于」。每个服务商各有一页，包含开关、名称、圆环显示哪条限额、站点和连接方式。
- 有哪些页面、每页有哪些设置、文字和可选的值，都由核心的 `pulse-shell/src/options.rs` 决定，设置窗口只负责绘制（`OptionRow.cs`、`SectionList.cs`）。增加一项设置时修改 `options.rs`，并在使用它的地方处理；测试会检查每个选项能否保存和读回、六种语言是否齐全、图标是否存在。
- 额外账号各有一页，紧跟在服务商之后或按圆环的顺序排在「已启用」里。新增账号后自动打开它的页面，移除后回到第一页。
- 只有「开机自启」不经过核心：它就是当前用户的 `Run` 注册表项，由 `Login.cs` 读写。在任务管理器里禁用后，这里显示为关闭。
- 只列出在 Windows 上起作用的设置。Mac 上有、这里没有的：液态玻璃、实验性功能，以及菜单栏图标的各项设置。

- 打开设置时由 `SettingsLink.cs` 启动，关闭窗口即退出，Pulse 退出时它也退出。这样 WinUI 3 平时不占内存，也不会影响 WPF 窗口。
- 两个程序通过命名管道通信，格式见 `Lines.cs`：主程序转发核心的整份 JSON，设置窗口发回命令，由主程序原样交给核心。管道只允许当前用户连接，名称每次随机。设置窗口自己不读写任何文件，也不保存 key。
- 只引用 Windows App SDK 的 WinUI 组件包，运行库随程序一起发布，用户不需要另外安装（见 [windows-packaging.md](windows-packaging.md)）。此前引用整个 `Microsoft.WindowsAppSDK` 时 `Settings` 文件夹有 158 MB、335 个文件（2026-12-23 实测）；改为组件包后是 92.3 MB、106 个文件（2026-12-24 CI 实测）。
- WinUI 3 遇到未处理的异常时只留下 `0xC000027B`，所以 `Trouble.cs` 会先把原因写入临时文件夹的 `PulseSettings-error.txt`（使用 `--shots` 时写入图片文件夹），再退出；主程序随后提示无法打开设置。
- **编译设置窗口时不能使用 `dotnet build -o`。** 使用 `-o` 时，入口 `App.xbf` 会按输出文件夹的名称改名（输出到 `Settings` 时成为 `SettingsApp.xbf`），`App.xaml` 因此找不到，其中的样式全部缺失，窗口启动即崩溃，只留下 `0xC000027B`（2026-12-23 查明，与 Windows 版本无关）。`Pulse.csproj` 先在 `PulseSettings` 自己的输出目录编译，再复制到 `Settings`，并把 `PulseSettings.pri` 另存为 `resources.pri`。
- 编译 `windows/Pulse` 时会一并编译，放在输出目录的 `Settings` 文件夹里；`dotnet publish` 同样带上它。

**侧边圆环和卡片。** 用户 2026-12-23 决定首版就要有。圆环贴在屏幕的一条边或自由放置（`Rail.cs`），指针停留约 0.1 秒后在旁边弹出卡片（`Card.cs`）；尺寸和样式参照 Mac。圆环可以拖到任意位置和另一块屏幕，位置由核心保存；点击圆环只刷新这个账号，右键打开托盘菜单。大小、间距、两端形状、颜色、进度条样式、百分比、第二圈、时间圈、自动收起等都随设置变化。实现时要遵守这几条：

- 屏幕放不下整张卡片时，标题固定不动，下面的内容可以用滚轮滚动，没显示完的一端渐隐。
- 圆环和卡片是两个独立的窗口，打开卡片不改变圆环窗口。两个窗口都不获取焦点（右键菜单除外），也不出现在 Alt+Tab 里。
- 右键菜单必须先取得焦点，否则点击别处时不会关闭；菜单关闭后要把焦点还给原来的窗口。
- 位置一律按物理像素计算，因为各屏幕的缩放比例可能不同。Windows 不一定通知缩放变化（[dotnet/wpf#10422](https://github.com/dotnet/wpf/issues/10422)），所以每秒核对一次。
- 打开卡片靠鼠标事件，关闭靠读取指针位置，不依赖「鼠标离开」事件；圆环与卡片之间的空隙也算在内。
- 动画的时长和弹性照 Mac（`Motion.cs`）：读数变化时圆弧平滑移动；刷新时圆弧变淡但不移动，另有一小段同色圆弧绕圈，至少显示 0.65 秒；卡片从圆环一侧弹出，在圆环之间切换时滑动并改变高度。卡片窗口留有每个圆环的卡片所需的空间，动画只移动里面的内容，不移动窗口，透明部分不挡点击。拖动圆环时直接跟随指针，不加动画。Windows 关闭「动画效果」后，除刷新时的绕圈以外都直接到位；没有刷新、也没有 agent 工作时，不留任何动画在运行。
- 整体大小有三档：小 46/64、标准 52/64、大 1（`options.rs` 的 `scale`）。「大」等于 Mac 的标准尺寸：Windows 屏幕在 100% 缩放下，一个像素比 Mac 的一点大两到四成，照搬 Mac 的数值会显得过大（用户 2026-12-24 决定调小）。通过窗口内容的 `LayoutTransform` 实现，里面的尺寸按「大」书写；换算像素时使用「屏幕缩放 × 整体大小」。
- 圆环下的数字和卡片里的文字不跟着缩放：字号取整数，标准和大不小于 11，小不小于 10（`Parts.Letters`），否则小字会发虚。
- 自动收起时窗口不移动、不改变尺寸：面板缩成贴边的 6 × 96 细条；鼠标指向细条时展开，离开约 0.25 秒后收起。细条和面板是同一个形状（`Berth.cs`，对应 Mac 的 `DockBerthShape`），大小、圆角和喇叭口一起变化，弹簧参数与 Mac 相同；圆环在展开 0.12 秒后淡入，收起时先淡出。提醒色随展开淡去。显示或隐藏整个面板时才滑出边缘。有账号的圆环变红或用完时，细条用这个颜色提醒，可以在「圆环与数字」页关闭「贴边警报色」。
- 圆环颜色可以按账号自选（服务商页的「圆环颜色」，`pulse-shell/src/ring_colour.rs`），规则与 Mac 相同：外圈、内圈和刷新标记用所选颜色，已用完的限额仍显示用完的颜色，卡片里的进度条不受影响。
- 圆环所在的屏幕有全屏程序时隐藏，可以在设置里关闭。只看那一块屏幕，自动隐藏任务栏时的最大化窗口不算全屏。

**圆环里的机器人。** 按账号开启（服务商页的「在圆环里显示机器人」，默认关闭），用一个会动的形象代替服务商图标。形象、动作和眼睛来自 Dominik Scholz 的 [Open Bot Avatar](https://github.com/DominikScholz/open-bot-avatar)（MIT）。设置项（包括「材质」：纯色或毛绒）、心情和手势、尺寸和颜色与 Mac 相同，纯色机器人的帧率也相同，规则见 [ui/rings-and-surface.md](ui/rings-and-surface.md#robot)。

- 运行的是 Mac 打包的同一份原版脚本，引擎换成 QuickJS（`core/crates/pulse-robot`）。脚本在自己的线程上运行，内存限制 96 MB，单次调用超过 10 秒中止；出错一次后不再尝试，圆环换回图标。没有开启机器人时不启动线程，也不加载脚本。
- 收到第一帧之前显示图标。圆环隐藏、收进屏幕边缘或被全屏程序挡住时不请求画面。关闭 Pulse 的圆环活动动画或 Windows 的「动画效果」后，每个机器人只画一张静态图，手势结束时再画一张。
- 机器人画出来以后，不再叠加表示 agent 正在工作的标记（与 Mac 相同）；刷新时的绕圈照旧。
- **毛绒材质。** Windows 上没有 Metal 渲染器，绘制部分另外用 Rust 写成、在处理器上运行（`pulse-robot` 的 `fluffy` 和 `wardrobe`），不使用 GPU，没有新增依赖。网格、细节层次、眼窝和染色仍由原版脚本给出。每个圆环画出一张图（预乘 BGRA，base64），随画面交给 C#，C# 按矩阵贴在缎带和标记下面。为节省处理器时间，与 Mac 有四处不同：网格合并到约一个像素一个三角形；细丝根数减半、加宽一倍，每根只画一个三角形；帧率是忙碌时每秒 15 帧、平静时 10 帧；图的分辨率最高为每个形象单位 0.6 像素（相当于 220% 缩放），更高缩放下由窗口放大。网格在单独的线程上用单独的脚本实例建立，建好之前这个圆环显示纯色机器人，其他圆环照常绘制；没有圆环使用毛绒材质后，网格和图全部释放。建不出网格或读不到染色时保持纯色。
- 与 Mac 不同的地方：关闭圆环活动动画时机器人也静止（Mac 只是不显示工作和刷新这两种心情，仍然呼吸和眨眼）；系统处于高对比度时不画机器人，图标沿用系统颜色。
- **同一时刻一起更新。** 圆环窗口是透明的，其中任何一处变化，Windows 都要重新接收整个窗口。所以所有机器人的帧都落在每秒 30 次的同一组时刻上（`stage.rs` 的 `TICK`），同一时刻的帧合成一条消息，窗口只画一次；与上一帧完全相同的不再发送。纯色机器人忙碌时每秒 30 帧、平静时 15 帧，与 Mac 相同；WPF 报告没有硬件加速（`RenderCapability.Tier` 为 0）时各慢一档，为 15 帧和 10 帧；没有显卡的虚拟机不一定报告 0，GitHub 的 Windows 机器就报告 2，所以不慢。身体的轮廓从不变化，脚本每个只交出一次，由 `Outlines` 保存。C# 绘制时用到的变换、画笔和渐变一律先冻结（`Freeze`）：WPF 会持续监视没有冻结的对象。
- **性能**（2026-12-24，Apple M5，release 构建，`cargo test --release -p pulse-robot -- --ignored --nocapture`）：加载脚本约 80 毫秒；一个形象的第一帧 70–170 毫秒；之后每帧中位数 0.18 毫秒，99% 在 2.9 毫秒以内，最长约 9 毫秒（2026-12-28 重测）；每帧交给窗口约 3 KB；全部 23 个形象加载后引擎约占 25 MB。几个圆环按每秒 30 帧绘制没有困难，因此帧率与 Mac 相同，也不预先生成。**Windows 上的耗时、C# 的绘制开销和实际观感还没有测过。**
- **毛绒材质的性能**（2026-12-28，同一台 Mac，release 构建，`-- --ignored --nocapture measure`）：一个网格在后台建立需要 0.3–1.0 秒，八个圆环在开启约 4 秒后全部换上毛绒。200% 缩放下画一张图中位数约 3 毫秒、最长约 6 毫秒，视角几乎没变时沿用上一张；连同脚本和编码，一帧每个圆环平均 3.4–4.2 毫秒。八个忙碌的毛绒圆环占一个处理器核心约 41%，平静时约 27%，每秒向窗口传送约 2.7 MB（忙碌时）。一张网格不写入磁盘。**同样没有在 Windows 上测过。**

**本机用量。** 卡片下半部分显示今天、7 天和 31 天的 Token 与估算金额、每日用量、主力模型、缓存命中率，以及 Claude Code 的提示缓存；限额下方显示按公开价格估算的价值。由 `pulse-shell/src/history.rs` 读取，规则与 Mac 的 `CardLedgers.swift` 相同。omp pass 是 Oh My Pi 的一个登录，卡片只计 Oh My Pi 记录中服务端为 `stencil` 的部分，这一部分不写缓存和历史记录。只在打开卡片时读取，只读已启用的服务商，结果保留 5 分钟；除 Claude Code 和 Codex 外，卡片与「Token 消耗」页走同一套读取、缓存和历史记录，两处对同一份记录算出的数字一致；价格每天从 models.dev 下载一次。**与 Mac 不同，Windows 上默认开启**，可以在设置里关闭。与 Mac 的 `ElsewhereWatch` 相同：百分比上升而本机记录几乎没有消费时，说明限额在别处也有使用，本周期不再显示估算价值（只针对 Claude Code 和 Codex，记录写在数据文件夹的 `used-elsewhere.json`，格式与 Mac 相同）。比对需要读取本机记录，即使卡片没有打开也会读取；关闭「读取本机用量记录」后不比对。

**Token 消耗。** 设置窗口的「Token 消耗」页与 Mac 相同。两个开关：「读取本机用量记录」（`localUsage`，决定卡片和面板是否读本机记录，Windows 上默认开启）和「所有 agent 的 Token 消耗」（`tokenSpend`，默认关闭，前者关闭时不可用）。开启后在后台读取这台电脑上所有 agent 的记录（`pulse-spend`，54 个 agent）：启动 20 秒后读一次，之后每 10 分钟一次，页面打开时超过 2 分钟就重读；「重新扫描」忽略缓存。关闭开关立即停止读取并丢掉内存里的结果，已经写下的历史记录保留。

- 页面内容由 `pulse-shell/src/spend.rs` 生成，只在页面打开时以 `{"spend":` 开头单独发给设置窗口（`SpendPage.cs` 绘制）：时间范围（含自定义日期）、合计、近一年的活动图、Token 构成、使用规律、按小时和按天、按月、各 agent、模型、项目、会话，可以点进某个 agent 或模型。
- 价格来自 models.dev；在模型页可以自己填价格（与 Mac 相同的设置项），可以逐个或全部恢复。
- **被工具删除的记录仍然计入**，规则与 Mac 相同（[token-spend.md](token-spend.md#history-the-tools-have-deleted)）。Claude Code 和 Codex 按文件保留（`archive-ledger-*.json`）；其他 agent 按高水位保留（`archive-agent-<agent>.json`，格式与 Mac 相同，在数据文件夹里，`pulse-spend/src/archive.rs`）。只有稳定的读取（读取完整、读取期间记录没有变化）才会提高记录；读不出来的文件（损坏、来自更新的版本、被其他程序占用）既不使用也不覆盖；Devin Desktop 不保留。
- 与 Mac 不同：历史记录先写，上一次读取结果的缓存（`spend-<agent>.json`）后换；历史记录写不进去或读不出来时，缓存保持原样，下次还能据此补记。上一次缓存如果是在别的时区里写的，只取它的十五分钟记录和会话，不取按天的数字，避免重复计算。Grok 跟随 `GROK_HOME`。
- 历史记录无法从别处重建，删除数据文件夹就没有了。

**货币。** 「通用」页的「估算金额显示为」可以选美元以外的货币，只换算 Pulse 按 API 价格估算的金额，服务商报告的余额保持原币种。非美元时显示「汇率」一项：默认用当天汇率（与 Mac 同一来源，只在选了其他货币时请求，记录在本机），也可以自己填；没有汇率时仍以美元显示。规则在 `pulse-engine/src/money.rs`、`pulse-shell/src/money.rs` 和 `service/rates.rs`。

历史记录只用虚构的数据测试过，没有在 Windows 上读过真实记录。

**用量回顾。** 日、周、月度和年度回顾，内容、规则和措辞照 Mac（[recap.md](recap.md#windows)）。数字、句子、卡片顺序和名次都在 `pulse-shell` 的 `recap` 模块里算好，沿用「Token 消耗」读到的记录，不另外读取；窗口打开期间另发一行以 `{"recap":` 开头的 JSON，C# 只负责画。每周从哪一天开始，按 Windows 区域格式的设置，由托盘程序启动时读取。需要先开启「读取本机用量记录」，未开启时窗口里有「开启并继续」按钮。回顾窗口属于设置程序（`RecapWindow.cs`），从「Token 消耗」页的按钮或月度通知打开；卡片按 1080 × 1920 绘制（`RecapPoster.cs`、`RecapStory.cs`、`RecapCalendar.cs`、`RecapNumbers.cs`），可以保存单张、保存全部或拷贝为图片（`RecapPictures.cs`），也可以通过 Windows 的共享面板分享（`RecapShare.cs`）：图片先写到临时文件夹下的 `Pulse Recap`，关闭回顾窗口时删除；系统不支持共享时不显示该按钮。`--shots` 会把样例的月度和年度卡片存为 `recap-*.png`，日和周的卡片存为 `recap-day-*.png`、`recap-week-*.png`。

**年度回顾。** 与 Mac 播放同一份页面，规则也相同（[recap.md](recap.md#the-year-in-review)、[Windows 部分](recap.md#windows)）。每年 12 月 1 日到次年 1 月 30 日，托盘菜单、圆环右键菜单和设置页顶部的横幅都可以打开；示例数据全年可以打开。窗口属于设置程序（`YearRecapWindow.cs`），需要 WebView2 Runtime，没有时在窗口里说明。从菜单打开时，设置程序以 `--quiet` 启动，不显示设置窗口；播放期间关闭设置窗口只是把它隐藏，关闭回顾后设置程序才退出。

**位置。** 与 Mac 相同，有左、上、下、右四条边和「自由（横向）」「自由（竖向）」六种，在「位置与行为」页选择，或直接拖动；「自动吸附到屏幕边缘」默认开启。尺寸、间距、数字的位置、拖动时落在哪里、卡片往哪边打开，都由 `pulse-shell/src/placement.rs` 计算并有测试；窗口在拖动的每一步同步询问（`Placement.cs`、`pulse_place`），只负责绘制。保存的是圆环在可移动范围内的横向和竖向比例，换屏幕或改变缩放后仍在相应的位置。早期测试版保存的左右位置不再读取，会回到右侧。与 Mac 不同的地方：

- 停靠在任务栏所在的边时，圆环贴着任务栏，不与它重叠：Windows 任务栏占满整条边，不像程序坞两旁有空位。因此没有 Mac 上「程序坞上方变为横向自由放置」这一段，指针靠近底边就停靠。
- 停靠在顶部时与底部一样，圆环本身离开边缘 32 点才脱离。Mac 只在底部这样处理，顶部靠菜单栏的高度留出余量。
- 任务栏自动隐藏时，圆环在那条边留出 2 像素，指针仍然可以碰到屏幕边缘叫出任务栏；任务栏显示时，圆环不会盖到它上面。
- 关闭自动吸附后可以放在任务栏上。任务栏被点击时会盖住圆环，圆环在 1 秒内回到上面。
- 没有 Mac 的水滴效果（拉伸和断开的过渡）。

**快捷键。** 「通用」页可以为「打开设置」和「显示或隐藏面板」各设一个组合键，在任何程序中都有效，默认没有设定。组合键至少含 Ctrl、Alt 或 Win 之一；录制时单独按 Esc 取消，单独按 Delete 或退格键清除。Pulse 用 `RegisterHotKey` 注册，不监听其他按键；Windows 拒绝时，那一行会说明组合键已被占用。录制期间已设定的快捷键暂停，否则按下它会执行操作而不是被录制。组合键的规则和写法在 `pulse-shell/src/shortcuts.rs`，注册在 `Shortcuts.cs`，录制控件在 `ShortcutField.cs`：它只在录制时用本线程的键盘钩子截取按键，因此 Alt+F4 也能录制而不会关闭窗口。Win 组合键大多由 Windows 自己使用，通常录不到或被拒绝。

**截图时隐藏。** 「位置与行为」页的开关，默认关闭。圆环和卡片显示后调用 `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`，截图、录屏和共享屏幕都看不到它们，需要 Windows 10 2004 或更新版本。GitHub 的 Windows Server 2025 上透明窗口可以这样隐藏（2026-12-24，用 BitBlt 截图检查）；此前一次测试返回过错误 8，原因没有查明，所以 Windows 拒绝时设置里会写明，下次重绘再试。`Pulse.exe --capture-trial 文件夹`（`CaptureTrial.cs`）会逐一测试几种窗口并写出结果，CI 每次运行。

多显示器、不同缩放、自动隐藏的任务栏和全屏程序都需要实机检查。

**唤醒和断网之后。** 与 Mac 相同（[refresh-and-data.md](refresh-and-data.md)）：电脑唤醒时刷新；网络断开后恢复时也刷新，因为唤醒通常早于 Wi-Fi 连上，而下一次定时刷新可能在半小时后。规则在 `windows/Pulse/Reach.cs`：有网关的连接才算能上网，虚拟机之间的网络不算；恢复后等 2 秒再读取。`--demo` 和 `--shots` 不监听。**尚未在真机上试过唤醒。**

**意外退出的记录。** 主程序遇到未处理的异常时，把版本、系统版本、时间和异常写入临时文件夹的 `Pulse-error.txt`（`windows/Pulse/Trouble.cs`）。核心的线程出错时在同一个文件追加一行，只写代码位置，不写内容，因为内容可能与账号有关。设置窗口写自己的 `PulseSettings-error.txt`。这些文件只留在本机，由用户自己决定是否附在反馈里。

**按 agent 活动调整刷新。** 自动刷新与 Mac 一样，在 agent 工作时更快（2 到 30 分钟，单次定时器；选了固定间隔时不受影响）。只看已启用的服务商：Claude Code 的 `%USERPROFILE%\.claude\projects` 和 Codex 的 `%USERPROFILE%\.codex\sessions`。调整刷新只用会话文件的修改时间（`pulse-engine/src/agent_activity.rs`），与 Mac 一样，结果在安排下一次刷新时使用，不会打断已经排好的定时器。Kiro、ZCode、Command Code 和 Antigravity 在 Windows 上的文件夹尚未确认（[rust-core/windows-paths.md](rust-core/windows-paths.md)），没有包括在内。用 `CLAUDE_CONFIG_DIR` 或 `CODEX_HOME` 改过位置时，会跟随新的位置。

**圆环上的「正在工作」标记。** agent 回答期间，圆环和图标之间有一小段弧线绕圈，每秒一圈，规则与 Mac 相同（[refresh-and-data.md](refresh-and-data.md)）：只读最近 5 分钟内写过的会话文件的末尾（最多 128 KB），从最后一条有意义的记录判断这一轮是否结束（`pulse-engine/src/agent_turn.rs`），只在内存里记下「在等工具」「在等模型」或「已结束」，不保存也不发送任何内容；等工具最多算 5 分钟，等模型最多算 90 秒。同一服务商的所有账号一起显示。

- 有会话可能在进行时每 2 秒查看一次；其余时间由 Windows 告知文件夹有变化（`pulse-native/src/win_folder.rs`，`ReadDirectoryChangesW`）时才查看，另外每 30 秒查看一次、每 5 分钟遍历一次作为补充。文件夹无法监视时，每 30 秒遍历一次。
- 关闭「圆环活动动画」、关闭侧边圆环，或没有启用这两个服务商时，不读取任何内容；此时自动刷新仍需要的修改时间每 30 秒查看一次。
- Windows 关闭「动画效果」后不显示这个标记。没有 agent 工作、圆环收进边缘或因全屏程序隐藏时，不留动画在运行。
- 文件夹监视和绘制尚未在 Windows 上实测。

**当前用量。** 服务商页面的这一组与 Mac 的 `AccountLiveUsageGroup` 相同：上次读取时间和「刷新」、每个限额的进度条、数字和重置时间、本周用量占比、套餐和余额（`pulse-shell/src/usage_now.rs`）。与 Mac 不同，本周用量占比只用文字列出，没有分段条。

**Antigravity ACP 文件夹。** 与 Mac 的 `AntigravityFolderRows` 相同：Antigravity 的服务商页面列出手动添加的文件夹，可以添加和移除；移除不会删除任何文件。规则和文件（数据文件夹的 `antigravity-folders.json`）与 Mac 一致（`pulse-spend/src/readers/antigravity_folders.rs`）。与 Mac 不同，添加时输入完整路径后按 Enter，没有文件夹选择窗口。

**文字。** 默认使用系统字体（Segoe UI 加各语言的系统中日韩字体）；设置「外观」页的「字体」可以改用电脑上已安装的任何字体，缺少的字仍由系统字体补上。字体列表由 `Parts.cs` 在启动后列出，交给核心保存选择。设置窗口在下次打开时换用新字体。圆环、卡片和面板的文字在 150% 缩放以下对齐像素（`Display`），否则笔画多的小号汉字会发虚；2026-12-24 试过不对齐像素（`Ideal` 加 `TextHintingMode.Animated`），截图对比后改回。汉字在 11、12 号时像素太少，看上去有颗粒感，所以卡片和面板的小字比 Mac 大一号，卡片也相应加宽到 288。这些窗口是透明的，用不了 ClearType。设置窗口由 WinUI 绘制，没有对应的开关。

**读取来源。** 与 Mac 一样，服务商页面第一个账号的「连接」部分以「用量来源」开头（`pulse-shell/src/service/source.rs`）：有多条读取通道时可以选择，只有一条时写出它的名称。选择保存在 `settings.json`，改动后立即重新读取。只列出在 Windows 上可用的通道：

- **WorkBuddy** 只能用浏览器会话。Pulse 在 Windows 上无法向 WorkBuddy 应用查询，所以没有「桌面应用」。
- **Antigravity** 提供「桌面应用」和「命令行」两项。自动模式在 Windows 上不运行 `agy`，与只读桌面应用相同。
- **Claude Code** 的「桌面应用」在这台电脑上有 Claude 桌面应用的 cookie 时列出，已经选中时也保留。
- **Grok Bot** 选「Grok Build 应用的登录」时只用该应用保存的登录信息，选「Grok Build 账号」时只用在 Pulse 中登录的账号（`pulse-host/src/accounts.rs`）。

选「用量接口」时，Claude Code 的页面与 Mac 一样不显示状态栏开关。

**登录和额外账号。** Claude Code、Codex、Grok 和 Grok Bot 可以再登录其他账号，sub2api 和 New API 可以按地址和 key 添加其他网关；Copilot（GitHub 设备登录）和 Grok Bot 的首个账号也在设置窗口里登录。各服务商的登录参数见 [providers/authentication.md](providers/authentication.md)，规则与 Mac 相同；核心部分见 [rust-core/windows.md](rust-core/windows.md#signing-in)。

- 同一时间只有一个登录，由 `pulse-shell/src/service/accounts.rs` 管理。设置窗口在按下按钮的那个账号下显示正在等待、要输入的验证码或失败原因；取消、关闭该账号或移除它都会立即结束登录。
- 登录之前先说明两点：授权页面上显示的是哪个产品的名称，以及 Pulse 不是官方集成。
- 验证码出现时由设置窗口复制到剪贴板。令牌不会发给任何窗口。
- 移除账号时先删除它的登录信息或 key，删除失败就保留账号并提示；成功后再清除设置、缓存的读数、通知记录和余额基准。之后才到的登录、续期或改名都不会让它重新出现。
- 与 Mac 不同：移除唯一启用的账号后，不会自动启用它的服务商，因为 Windows 允许一个都不启用。
- Cursor 读取编辑器（现名 Grok Build）自己的登录；Grok Bot 没有登录时也使用它，规则与 Mac 相同。Claude Code 可以使用 Claude 桌面应用的登录。这两处每次刷新时读取，不保存，见 [rust-core/windows.md](rust-core/windows.md#logins-borrowed-from-desktop-apps)。Grok Bot 自己的登录没有续期接口，过期后需要重新登录。

以上流程只用虚构的数据测试过，没有完成过真实登录；打开浏览器和复制验证码还没有在 Windows 上试过。

**预测、用量曲线、服务状态和连接诊断。** 都在服务商的页面里，每个启用的账号各自设置，文字和规则与 Mac 相同。

- **卡片内容。** 可以选择这个账号的卡片显示哪些部分，写在设置文件的 `cardParts`，规则在 `pulse-shell/src/card_parts.rs`。与 Mac 不同，原来卡片上已有的部分默认仍然开启；预测、用量曲线、配额数值、本周用量占比和限额重置次数默认关闭。没有「上一步的速度」，因为 Windows 上还不读取会话内容；卡片上没有 Qoder 每天的积分用量（设置页有：见 `pulse-shell/src/credits.rs`，打开页面、按「刷新」或更换会话时读取）。开启「限额重置次数」后，每次刷新都会询问 Codex 的 app server。
- **预测。** 只显示在卡片的限额下方，由 `pulse-engine` 的 `BurnRate` 计算；已用完、读数不是最新或信息不足时不显示。
- **用量曲线。** 每次新读数由核心记到数据文件夹的 `quota-history.json`，格式与 Mac 相同，保留 8 天；更换 key、登录或移除账号时一并清除。设置里可以选择限额和时间范围（当前窗口、24 小时、7 天），卡片使用同样的选择。
- **服务状态。** 由 `pulse-engine/src/service_history.rs` 读取状态页，包括每天的记录和页面自己公布的可用率，只在页面打开时读取，之后每 5 分钟一次。读不到时说明原因，不保留旧的结果。它与「服务商故障」通知分开读取。
- **提示缓存。** Claude Code 第一个账号的页面列出仍持有提示缓存的每个对话，最先过期的在前，剩余不到 5 分钟时用红色；与 Mac 的 `PromptCacheSessionsGroup` 相同。页面打开期间每 30 秒读取一次最近一小时写过的会话文件，关闭「本机用量」后不读取。界面在 `CachesGroup.cs`。
- **连接诊断。** 显示最近一次检查的结果、来源和尝试过的读取通道，以及能在这里完成的下一步。服务器的回复由 `pulse-engine/src/recorded_http.rs` 在请求经过时记录，凭据由 `response_log` 隐藏，只留在内存里；用户展开「服务器回复」后才发给设置窗口，收起或离开页面后清除。Pulse 续期自己的登录时，回复不会记录。需要连接状态栏时，按钮「连接状态栏」先弹出与开关相同的确认框，连接后这里改为提示产生新数据的方法。需要重新读取浏览器时，按钮「从浏览器读取」用页面上选定的浏览器读取；默认浏览器 Pulse 读不了时，或读过后发现浏览器不允许其他程序读取时，改为「编辑凭据」或「配置帮助」，并写出原因。与 Mac 不同，需要打开某个应用时只有说明，没有按钮：现有代码只查找应用的数据文件夹或正在运行的进程，不知道它的程序装在哪里，Pulse 不猜测路径。「配置帮助」、扩展页的编写说明和开发者集成页的安装指南打开网站上与 Pulse 所选语言对应的页面，地址规则在 `pulse-shell/src/documentation.rs`，与 Mac 的 `Documentation.swift` 相同（[website.md](website.md#documentation)）。

这些内容不在整份 JSON 里（卡片上的部分除外，曲线只随最近打开的那张卡片发送）。设置窗口打开某个账号的页面时发送 `watch` 命令，核心才计算并另外发送一份以 `{"detail":` 开头的 JSON（`pulse-shell/src/detail.rs`，C# 对应 `Detail.cs`）；切换页面、最小化或关闭窗口后停止。界面在 `ContentsSection.cs`、`CurveSection.cs`、`DiagnosticsSection.cs`、`StatusSection.cs` 和卡片的 `CardCharts.cs`，图表都是直接画的，没有引入其他包。规则和发送内容用虚构的数据在 Mac 上测试过，**C# 部分还没有编译，也没有在 Windows 上看过**；真实服务器的回复也没有试过。

**扩展。** 与 Mac 相同：用户在数据文件夹的 `Extensions` 里放一个文件夹，里面是 `pulse-extension.json` 和一个程序，每个扩展算一个账号，发现后默认关闭。格式和规则见 [extensions.md](extensions.md)，Windows 上允许的文件类型、启动方式、环境变量和 PowerShell 执行策略见其中的「On Windows」。

- 扫描和运行在 `pulse-native/src/extensions.rs`，窗口部分在 `pulse-shell/src/extensions.rs` 和 `service/extensions.rs`。启动、点开设置窗口和按「重新查找」时扫描，不监视文件夹。
- 设置窗口侧栏有单独的「扩展」分组：管理页和每个扩展一页。开启前，页面上写明它会运行什么。
- 指标显示在卡片上（前两个带折线），服务商页面的「指标」组画出每条序列。扩展自带的图片复制到数据文件夹的 `ExtensionIcons`，按内容命名。
- `--demo` 里有一个示例扩展，不运行任何程序。
- **尚未在 Windows 上试过**：各类文件的启动、时限结束时整个进程树退出、PowerShell 的编码和执行策略都要实机确认。

**网页登录。** 靠浏览器会话读取的服务商，除了粘贴和从浏览器读取，还可以在连接卡片上按「登录…」。设置程序用 WebView2 打开一个 Pulse 自己的窗口（`windows/PulseSettings/SignInWindow.cs`，核心部分在 `pulse-shell/src/service/web_sign_in.rs`），细节见 [rust-core/windows.md](rust-core/windows.md#sign-ins-read-from-a-browser-or-a-window-of-pulses)。

- 只在用户点击时打开，只打开该服务商自己的页面，窗口上方显示当前地址（不含问号之后的部分）。
- 浏览器资料单独建在 `%LOCALAPPDATA%\Pulse\WebSignIn`，窗口关闭时清除并删除。
- 用户登录后按「保存登录」，只把该服务商的 cookie 或指定的 `localStorage` 值交给核心，按粘贴的 cookie 保存；内容不写日志，也不发回任何窗口。
- Google 不允许在内嵌浏览器里登录，界面上直接说明。T3 Chat 目前只确认到 Google 登录，Devin 每次刷新都要重新读取，这两个没有这个按钮。Muse（muse.ai，保存整个会话并记录每个 cookie 的范围）也有这个按钮；Meta 是否允许在内嵌浏览器里登录，还没有试过。
- `--shots` 另外保存一张这个窗口的上下两栏（`settings-sign-in-window-dark.png`，打开的是空白页；网页内容拍不进图片）。
- 登录页不能向 Pulse 发消息，也不能使用摄像头、位置、通知等权限。网页崩溃时窗口说明页面已停止运行，请用户关闭后重新打开；年度回顾的窗口也一样。WebView2 其他辅助进程出错会自行恢复，不提示。
- 不需要新的 NuGet 包；电脑上要有 WebView2 Runtime。**还没有在 Windows 上试过任何一个服务商的登录。**

**网页控制台（DeepSeek、OpenCode Go）。** 与 Mac 的两个「控制台」分组相同：服务商页面多一组，可以从浏览器读取控制台登录信息，也可以按「登录…」在 Pulse 的窗口里登录，还可以移除。登录信息与密钥分开保存（`pulse-host/src/consoles.rs`，`console` 槽位），路线选「浏览器会话」或没有密钥时用它读取余额和限额。保存后，卡片下半部分改为显示整个账号的记录，标题为「整个账号」（`pulse-engine/src/console_history.rs`）：DeepSeek 按天取 30 天；OpenCode 翻页读取 31 天的请求记录，结果缓存在数据文件夹的 `opencode-console-log.json`，每次只补读新的部分。这部分不计入概览里的本机合计。与 Mac 的差别：读取完成后一次显示，不边读边更新；控制台拒绝时卡片只说读取失败；OpenCode 读取登录信息后不显示工作区名称；设置页没有单独的用量历史图。DeepSeek 只有从浏览器读到的登录信息会在被拒绝时自动向同一浏览器重读一次。

**分组圆环。** 与 Mac 相同：Antigravity 的服务商页面可以打开「每个模型分组一个圆环」，每个分组一个圆环（最多三个），各有自己的数字、颜色和机器人，悬停时打开这一组的卡片，点击任一个都刷新整个账号；不需要的分组可以逐个关闭，最后一个显示中的分组不能关闭。规则在 `pulse-shell/src/service/split.rs`，只有圆环按分组排列（JSON 的 `rings`），托盘面板、设置和通知仍按账号。与 Mac 不同，Windows 的圆环窗口按实际显示的圆环数量调整大小，不预留位置。`--shots` 另存 `rail-split*.png`。

**Qoder 积分分项。** Qoder 页面的「分别显示积分的各个部分」与 Mac 相同（[providers/qoder.md](providers/qoder.md)），默认关闭；打开后重新读取，原本固定在总额上的圆环改回自动选择。

**Antigravity。** 桌面版运行时，读它写在 `%USERPROFILE%\.gemini\antigravity\daemon` 里的本机服务端口和令牌；也可以在服务商页面把来源改成命令行 `agy`。自动模式在 Windows 上不运行 `agy`。见 [providers/antigravity.md](providers/antigravity.md)，尚未在 Windows 上实测。

**通知。** 规则与 Mac 相同（[notifications.md](notifications.md)），全部默认关闭，在设置的「通知」页开启；余额提醒在各服务商自己的页面填写金额。「回顾已生成」的通知在每月初发一次，需要先开启读取 Token 消耗。窗口启动器发送失败时会通知一次，与该开关一起开启。

- 是否提醒由 `pulse-engine` 判断，`pulse-shell/src/service.rs` 每次收到读数后判断一次，并且至少每 30 秒检查一次到期提醒。记录写在数据文件夹的 `alerts.json`、`reset-reminders.json` 和 `status-alerts.json`，格式与 Mac 相同。
- 文字在 `pulse-shell/src/notices.rs` 里生成，随 JSON 的 `notices` 发给主程序。每条只出现在一份 JSON 里，主程序收到就显示，不需要去重。
- 服务商故障读取各自的状态页（`pulse-engine/src/service_status.rs`），每 5 分钟一次，只读已启用的服务商；通知只用当前状态，不读历史。状态页迁移到新地址时跟随 https 跳转，读不到时什么也不说。
- 主程序用托盘图标的气泡通知（`Notices.cs`），Windows 10 和 11 会显示成普通通知并播放默认提示音。一个图标同时只能有一条，所以多条依次显示，间隔 6 秒；标题最多 63 个字符，正文最多 255 个字符。点击通知打开设置窗口。
- Pulse 无法得知用户是否在 Windows 设置里关闭了通知，因此「测试通知」一行直接说明没有看到时该检查哪里。

**文字。** 直接使用 Mac 的 `Localizable.strings`；只有 Windows 上说法不同的句子写在 `pulse-shell/words/`，六种语言必须齐全，由测试检查。

**图标。** `Pulse.ico` 由 Mac 的 App 图标转换而来。`windows/Pulse/icons.txt` 由 `Scripts/windows-icons.py` 从 `Sources/Pulse/Resources` 的 SVG 生成。增改图标后重新运行该脚本；加 `--check` 只检查是否最新。设置窗口的线性图标与 Mac 相同（Kubai Icons，MIT），由同一脚本加 `--lines <kubai-icons-swift 的目录>` 生成到 `windows/PulseSettings/lines.txt`。

在 Windows 上编译和运行（需要 .NET 10 SDK 和 Rust；首次编译会从 NuGet 下载 WinUI 3）：

```powershell
dotnet build windows\Pulse -c Release
windows\Pulse\bin\Release\net10.0-windows\Pulse.exe --demo
windows\Pulse\bin\Release\net10.0-windows\Pulse.exe --demo --shots windows\shots
```

`--demo` 使用示例数据，不读取、不联网、不保存；每次读取故意用 0.6 秒，以便看到刷新时的动画。`--shots` 把面板和设置窗口每个页面的浅色和深色样式、圆环和每张卡片，以及首次运行窗口的两步（`setup-choose-*.png`、`setup-done-*.png`）保存成图片后退出。编译前先退出正在运行的 Pulse，否则文件被占用。`--language zh-CN` 指定界面语言。Pulse 同时只能运行一个，再次启动会打开已有的面板。

**检查和安装更新。** 检查可以自动进行；下载和安装默认要用户点击，开启「自动安装」后由 Pulse 完成。检查在 `pulse-shell/src/updates.rs`，下载、校验和运行安装包在 `update_install.rs`，规则和签名格式见 [windows-packaging.md](windows-packaging.md#自动更新)。

- 向 `https://api.github.com/repos/qunqin24/Pulse/releases?per_page=20` 请求，不登录，只带通用的 `User-Agent: Pulse`，走设置里选的代理。只认不是草稿、并带有名为 `Pulse-Windows-<版本>-x64-Setup.exe` 的文件的发布（预发布也算），因此只有 macOS 文件的版本会被忽略。版本号逐段比较，`-preview.2` 之类的预发布版早于同号的正式版。
- 只打开以 `https://github.com/qunqin24/Pulse/releases/tag/` 开头、标签名不含路径或查询字符的地址，回复里写什么都一样。
- 启动约一分钟后，如果距上次检查已超过所选间隔，就检查一次，之后按间隔检查。「检查间隔」在「自动检查」开启时显示，选项与 Mac 相同：1、2、6、12 小时，1、3、7 天，默认 2 小时，改动后立即按新间隔计算。上次检查时间记在数据文件夹的 `updates.json`，重启不会重新请求；系统时间被调回时按很久以前处理。自动检查失败时不提示，手动检查失败时在「版本」一行说明。
- 设置「关于」页的「版本」一行显示当前状态：正在检查、已是最新、有新版本（按钮下载）、下载进度（按钮取消）、可以安装（按钮安装并重新启动）、正在安装、失败原因（按钮重试）。下面是这个版本的更新说明（中文界面取中文段落，其他语言取英文段落，纯文本，不含 macOS 的安装说明）和发布页链接。
- 便携版、从源码编译的版本，以及没有附带签名文件的发布，按钮仍是打开发布页。
- 自动检查开启时，每个新版本只发一次通知。「自动检查」开关默认开启，关闭后不再自动请求。
- **自动安装**默认关闭，在「自动检查」开启时显示。定时检查发现新版本后自动下载并按同样的签名规则校验（「立即检查」不会引起下载）；刚打开开关时如果已经知道有新版本，立即检查一次并下载。便携版、从源码编译的版本不显示这个开关；发现的版本没有签名文件时也不显示。`--demo` 中开关只改变页面，不下载、不安装。
- **何时安装。** 下载好的版本在 Pulse 空闲时安装并重新启动。窗口程序在版本等待期间每 20 秒检查一次，以下各项都不成立时才告诉核心：设置程序正在运行（设置窗口、回顾、年度回顾、登录窗口都在其中）、开发者留言窗口打开、托盘面板打开、圆环正被按住或拖动、托盘或圆环的菜单打开、任意鼠标按键按下（`windows/Pulse/Shell.cs` 的 `Busy`）。核心收到后还要确认开关仍然开启、没有窗口启动器的消息正在发送，然后再次校验安装包并运行（`pulse-shell/src/updates.rs` 的 `install_when_idle`）。安装程序装完后自行启动 Pulse，不显示向导。
- 版本等待期间按钮「安装并重新启动」随时可用。开关关闭后，只有这个按钮能安装它。与 Mac 不同，退出 Pulse 时不会安装：安装程序会在结束后重新启动 Pulse，与用户退出的意图相反。重新启动 Pulse 会清除已下载的安装包，下一次定时检查时重新下载。
- 同一个版本 Pulse 只自动安装一次（记在 `updates.json`）。安装程序没有完成时不再自动重试，避免反复重启；按钮仍可使用。
- `--demo` 显示一个虚构的新版本和说明，按钮只改变界面状态，不下载、不运行任何程序。
- 本机版本取自 `VERSION`。`windows/package.ps1` 用环境变量 `PULSE_WINDOWS_VERSION` 写入与安装包文件名相同的版本号，三个程序都使用它，带后缀的预览版因此也能收到下一个预览版。正式版不会被提示更新到预览版，与 Mac 相同。

**首次运行和新服务商。** 与 Mac 相同（[architecture.md](architecture.md)、`ProviderSetupView.swift`）。规则、文字和顺序在 `pulse-shell/src/service/setup.rs`，窗口是设置程序的 `SetupWindow.cs`，只打开这个窗口时不显示设置。

- 没有任何服务商开启时，启动后打开选择窗口：按订阅和 API 分组，本机检测到的排在前面，每个服务商写明读取什么。点「完成」之前不读取任何服务商。「暂不」不保存，下次启动再问；在设置里开启服务商后窗口自动关闭。
- 完成首次选择后，窗口说明面板在屏幕哪一侧、设置在任务栏通知区域的图标菜单里。
- 没有服务商开启时，托盘面板的「选择服务商」按钮和托盘菜单中的同名项重新打开该窗口。
- 更新后，新版本支持、并在本机检测到的服务商提示一次。`settings.json` 的 `offeredProviders` 记录上次运行的版本有哪些服务商；旧文件没有这一项时视为全部已知。已经开启过服务商的用户不会看到首次运行窗口，设置文件读不出来时也不打开。
- `--demo` 不自动打开。C# 部分还没有编译，也没有在 Windows 上看过。

**更新后的开发者留言。** 规则与 Mac 相同（[update-message.md](update-message.md)）：更新后的每次启动都显示，直到点「不再显示」；首次安装不显示；没有留言或取不到时什么都不显示。代码在 `pulse-shell/src/message.rs`，窗口在 `windows/Pulse/MessageWindow.cs`（440 × 360 的普通窗口）。记录在数据文件夹的 `update-message.json`；「是否运行过旧版本」看 `settings.json`、`updates.json`、`last-readings.json` 是否存在，在本次启动写入任何文件之前判断。留言是远程文字，只识别粗体、斜体、代码和 `https` 链接，其余原样显示，不解释 HTML；链接由核心打开，并且只能打开当前留言里的链接。`--demo` 显示一段示例留言，`--shots` 保存为 `message.png`。

**请求 Star。** 规则与 Mac 相同（[ui/settings.md](ui/settings.md#star-request)）：第一次运行满 14 天、其中至少 7 天用过 Pulse 后，在设置窗口顶部显示一次，显示后不再出现。代码在 `pulse-shell/src/service/star.rs` 和 `StarBanner.cs`，记录在数据文件夹的 `star-request.json`。

**窗口启动器。** 与 Mac 相同（[window-starter.md](window-starter.md#windows)）：默认关闭，只用于 Claude Code 和 Codex 的第一个账号，在该账号的页面确认风险后开启。这是 Pulse 唯一代替用户发送内容的功能；示例数据不发送任何内容。

**链接与开发者集成。** 见 [integrations.md](integrations.md#windows) 与 [json-output.md](json-output.md#windows)。安装包只为当前用户注册 `pulse://`；链接启动的是 `Pulse.exe --link …`，之后的参数一律不再读取，已运行的 Pulse 通过只有当前用户能打开的命名管道接收它。链接只决定打开哪个设置页。`pulse-json.exe --json` 只读设置和缓存。设置里的「开发者集成」页导出一个 PowerShell 脚本。

**Claude Code 状态栏。** Claude Code 第一个账号的页面有「Claude Code 状态栏」开关，默认关闭，确认后才连接；与 Mac 不同，不在首次运行时询问。它把 `~/.claude/settings.json`（设置了 `CLAUDE_CONFIG_DIR` 时在那个文件夹）的 `statusLine` 改为 `pulse-json.exe --statusline`，原来的整项设置记在 Pulse 的 `settings.json` 里，继续以同样的输入运行，断开时放回；文件无法解析时不改动，第一次改动前留一份 `settings.json.pulse-backup`。Claude Code 在装有 Git Bash 时用它运行命令，否则用 PowerShell，只有不带引号、使用正斜杠的路径在两者中都能运行；用户文件夹的名称含空格时写成 `~/…`，其余含空格或特殊字符的路径不连接，并说明原因。Pulse 移动位置后，下次启动时更新命令；卸载时放回原来的状态栏。代码在 `pulse-shell/src/status_line.rs`，两种 shell 都由 `windows/smoke.ps1` 实际运行；还没有在真实的 Claude Code 里试过。

**服务商用量页面。** 名单在 `pulse-shell/src/usage_pages.rs`，测试核对它与 Mac 的 `UsagePages.swift` 一致。托盘面板的单个账号页面右下角和设置里该服务商的页面都可以打开；没有已知页面的服务商不显示。

**余额圆环。** 规则与 Mac 相同（`BalanceRing`）。圆环按「圆环计算方式」的选择绘制；与 Mac 不同，圆环旁的数字仍是服务商报告的余额，不显示推算的百分比，卡片上那一行注明「自上次充值」或「占你的预算」。

### 实用工具

与 Mac 相同的五项（[ui/utilities.md](ui/utilities.md)）：电池、CPU、GPU、内存、网速，默认全部关闭，在设置的「实用工具」页开启，读取间隔 1、2、3、5、10 秒（默认 3 秒）。排在服务商圆环之后，两者之间有一条分隔线；屏幕放不下时先省去服务商的圆环。点击实用工具没有操作。这台电脑提供不了的项（没有电池、没有 GPU 计数器）不出现。规则和文字在 `pulse-shell/src/utilities`，读取在 `pulse-native` 的 `machine.rs` 与 `win_machine.rs`、`win_gpu.rs`、`win_apps.rs`、`win_bluetooth.rs`，全部不需要管理员权限，不记录也不发送任何内容。只有圆环可见时读取；收进边缘、被全屏程序遮住、锁定屏幕或关闭显示器时停止。

| 项 | 来源 |
|---|---|
| 电池 | `GetSystemPowerStatus`。Windows 不提供充满所需时间，卡片只在使用电池时显示剩余时间 |
| CPU | `GetSystemTimes` 两次读数之差。任务管理器显示的是「% Processor Utility」，会随主频变化，两者数字可能不同 |
| GPU | PDH 的 `\GPU Engine(*)\Utilization Percentage` 和 `\GPU Adapter Memory(*)`，用英文计数器名。与任务管理器一样：每个引擎把各进程相加，GPU 取最忙的引擎（[微软的说明](https://devblogs.microsoft.com/directx/gpus-in-the-task-manager/)）；有多块显卡时取更忙的一块。需要 WDDM 2 驱动 |
| 内存 | `GlobalMemoryStatusEx`。内存占比高不变红；只有低内存资源通知（`CreateMemoryResourceNotification`）发出信号时变红，卡片写「危急」。微软没有公开它的阈值 |
| 网速 | `GetIfTable2` 的 64 位计数，只计硬件网卡中的以太网、Wi-Fi 和移动宽带，过滤驱动和 VPN 的虚拟网卡不计。计数变小时丢弃这次读数 |
| 应用列表 | Toolhelp 快照加 `GetProcessTimes`、`GetProcessMemoryInfo`（专用工作集）和文件的版本说明。读不到的系统进程不在 CPU、内存列表里。位于父进程程序文件夹内的子进程计入父进程（浏览器的辅助进程），`msedgewebview2.exe` 计入打开它的应用 |
| 蓝牙设备电量 | 设备节点上的 `{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2`。**微软没有公开这个属性**，是否已连接用 `{83DA6326-97A6-4088-9453-A1923F573B29} 15`。只列出已连接且报告电量的设备，每个设备一个数字（耳机不分左右耳和充电盒），没有充电状态，最多五个 |

与 Mac 的其他不同：内存开关的说明文字不同；网速项与圆环占同样长的位置；设备和应用没有按类别区分的图标。

**还没有在 Windows 上运行过。** C# 部分没有编译过。要在实机上核对：各项数字与任务管理器对照；GPU 计数器的实例名和进程列表（通配符计数器应自行包含新进程）；蓝牙电量属性在常见鼠标、键盘、耳机上是否存在；受 VPN 影响时网速是否只计一次；锁屏和关闭显示器后读取是否停止；应用图标（应用商店的应用可能读不到，改用通用图标）；超过 64 个逻辑处理器时 CPU 数字是否正确。

**尚未包含。** 安装包和便携版由 CI 打包，见 [windows-packaging.md](windows-packaging.md)。与 Mac 一样，一轮刷新要等所有服务商都有结果才更新，某个服务商响应很慢时，其他读数会一起推迟。

## 首版能覆盖哪些服务商

按「在 Windows 上要做多少事」，87 个服务商分三类（分类依据和名单见 [rust-core/packages.md](rust-core/packages.md)）：

- **A 类，51 个：HTTP 加用户在 Pulse 里填写的凭据。** 只需要网络、凭据存储和 Pulse 自己的登录流程，首版可以直接使用。其中 10 个另有读取本机文件、CLI 或浏览器的备用路线，首版可以只提供填写凭据的路线。
- **B 类，25 个：浏览器会话。** 都已支持粘贴 `Cookie:` 头或令牌，首版可以使用。也可以从浏览器读取或在 Pulse 的窗口里登录，见上文「网页登录」和下文「浏览器 cookie」。
- **C 类，11 个：本机其他工具的登录或进程。** 要逐个核实 Windows 上的文件位置、CLI 名称和启动方式。Claude Code、Codex、Grok 的额外账号走 Pulse 自己的 OAuth，属于 A 类。

Token 消耗读的是各个 agent 在本机的记录，已经可以使用（见上文「原型」）；各 agent 在 Windows 上的默认位置见 [rust-core/windows-paths.md](rust-core/windows-paths.md)，都还没有在实机上核实。

## 只属于 Windows 的工作

- **托盘与面板。** 托盘图标只显示 Pulse 标志，点击弹出面板。侧边圆环和悬停卡片见上文「原型」。macOS 的刘海和液态玻璃（[ui/panel-geometry.md](ui/panel-geometry.md)）不照搬。
- **凭据存储。** Rust 核心的 `SecretStore` 在 Windows 上用 DPAPI（`CryptProtectData`，按当前用户）加密，保留现有的文件格式和「读、改一条、写回」的锁。凭据管理器（`CredWrite` / `CredRead`）单条长度有上限，整段会话 cookie 可能放不下，所以不用。
- **浏览器 cookie。** Windows 上 Chromium 的 cookie 密钥存在 `Local State` 的 `os_crypt.encrypted_key` 里，用 DPAPI 解开后按 AES-GCM 解密 `v10` 记录。但 Chrome 从 127 版起在 Windows 上改用绑定到浏览器本身的加密（`v20`），第三方程序无法正常解开；Edge、Brave 等是否跟进，要逐个实测。浏览器运行时还可能独占锁住 cookie 数据库。Firefox 的 cookie 是明文 SQLite，可以读取。现在 Firefox 和 Chromium 浏览器的 `v10` cookie、`localStorage` 可以读取；`v20` 不去解开，改用粘贴或上文的「网页登录」。哪些浏览器实际读得到，还没有在 Windows 上实测。
- **各服务商的路径。** C 类的 11 个服务商和 A 类的 10 条备用路线，逐个确认 Windows 上的凭据文件、数据库和 CLI 位置，写进各自的 `Docs/providers/*.md`。
- **通知。** 目前使用托盘图标的气泡通知，见上文「原型」；它不需要任何额外的包。如果显示效果不够好，再改用 WinRT toast：Pulse 运行期间只需在 `HKCU\Software\Classes\AppUserModelId` 注册名称和图标，不需要开始菜单快捷方式（[Papercut 的做法](https://github.com/ChangemakerStudios/Papercut-SMTP/blob/98fbbdec866c22af3056a5a1c4abd0a3b9698357/src/Papercut.Desktop/Platform/Windows/WindowsToastNotifier.cs)，Apache-2.0）。
- **开机启动。** 设置里的开关已经完成，见上文「原型」；安装包里有同样的选项，默认不勾选。
- **自动更新。** 已经完成，见上文「检查和安装更新」。没有使用 WinSparkle，也不读 appcast：发布列表来自 GitHub，更新源镜像（[update-mirror.md](update-mirror.md)）目前只服务于 macOS。
- **签名。** Windows 版不做代码签名（2026-12-24 决定）。[SignPath Foundation](https://signpath.org/terms) 免费，但发布者显示为该基金会，还要申请和逐次批准；其他证书要公开个人姓名或付费，新证书最初同样会有警告。安装时 SmartScreen 会提示发布者未知，下载页要写明如何继续安装。
- **CI 与发版。** 外壳的构建和打包见 [windows-packaging.md](windows-packaging.md)；预览版用 `windows-v*` 标签发布，说明写在 `windows/CHANGELOG.md`；正式版与 macOS 共用版本号和 CHANGELOG，发布还没有做。
- **`pulse://` 链接与 `--json`。** 已实现，见下文「链接与开发者集成」。

## 待决定的问题

1. **正式版用什么绘制面板？** 继续使用 WPF，还是改用 Composition 与 Direct2D，等原型运行之后决定。设置窗口已定为 WinUI 3。
2. **首版先做哪些服务商？** 建议先做 A 类里用户最多的若干个，加上 Codex 和 Claude Code（它们在 Windows 上的凭据都是文件，改动可能不大）。需要给出名单，或者从 issue 里统计。
3. **通过什么渠道发布？** GitHub Releases 上的安装包和便携版是最低要求；winget、Scoop、Microsoft Store 各有额外的审核或打包工作。
4. **如何对待已有的社区工作？** issue #98 评论里有一个 Go 移植和准备提交的 PR：是邀请它们改为基于 Rust 核心，还是保持各自独立。
5. **支持级别。** 先发布预览版，问题统一在 [#98](https://github.com/qunqin24/Pulse/issues/98) 反馈，「关于」页有链接。正式版是否与 macOS 同时发版、issue 模板是否加平台字段还没有决定。
