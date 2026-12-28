# Windows 打包与 CI

`.github/workflows/windows.yml` 在 `windows-latest` 上编译整个 Windows 版，打成安装包和便携版，再实际安装运行一遍。它用来在没有 Windows 电脑时检查 C# 代码。平时**不发布任何版本**，产物只作为这次运行的附件保存 7 天；只有推送 `windows-v` 开头的标签时才生成发布草稿，见下文「发布预览版」。原型本身见 [windows-shell.md](windows-shell.md)。

**状态（2026-12-24）：** 第一次 CI 就完成了编译和打包，静默安装、`--shots` 和运行中的覆盖更新也通过。安装包 73.6 MB，便携版 110.9 MB，安装后 281.9 MB（其中 .NET 171.2 MB，设置窗口 92.3 MB，此前是 158 MB）。还没有在干净的 Windows 10 上装过。

## 何时运行

- 推送到 `windows/core`，且改动了 `windows/**`、`core/**`、`VERSION` 或工作流本身；
- 推送 `windows-v*` 标签（发布预览版）；
- 向 `main` 提交的、改动了 `windows/**` 的 pull request；
- 手动触发（`workflow_dispatch`，工作流合入默认分支后才能在网页上点）。

## 产物

| 文件 | 内容 |
|---|---|
| `Pulse-Windows-<版本>-x64-Setup.exe` | 安装包 |
| `Pulse-Windows-<版本>-x64-Portable.zip` | 便携版：解压后运行 `Pulse\Pulse.exe`。数据仍在 `%LOCALAPPDATA%\Pulse` |
| `SHA256SUMS.txt` | 上面两个文件的 SHA-256 |

发布预览版时，版本号取自标签。其他构建使用 `VERSION` 加上 `-build.<运行编号>`，排在同号正式版之前，因此从附件安装的测试版也能收到之后的预览版。本机运行 `package.ps1` 时默认用 `VERSION`，可以用 `-Version` 指定；两个步骤要一致。安装包的文件版本只写数字部分。两种产物的大小和最大的文件列在这次运行的摘要里。

## 目录结构

用户不需要先安装任何东西（x64，Windows 10 1809 或更高版本）。

```
Pulse\
  Pulse.exe、pulse_shell.dll
  Settings\PulseSettings.exe     设置窗口和它用的 Windows App SDK
  dotnet\                        两个程序共用的 .NET 10
  LICENSE.txt、THIRD_PARTY_*     许可证
```

- **.NET 只带一份。** 两个程序按依赖框架发布，并用 .NET SDK 的 [`AppHostRelativeDotNet`](https://learn.microsoft.com/dotnet/core/project-sdk/msbuild-props#apphostrelativedotnet)（.NET 9 起）让启动器只在 `dotnet` 文件夹里找运行库，不使用电脑上已装的 .NET。`package.ps1` 从 SDK 自己的安装目录复制 `host\fxr`、`Microsoft.NETCore.App` 和 `Microsoft.WindowsDesktop.App`。相比两个程序各自自带运行库，大约少一份基础运行库。
- 这个设置只在**发布**时生效，且只有传入 `-p:PulsePrivateRuntime=true` 才设置。`dotnet build` 和不带这个属性的 `dotnet publish` 得到的程序仍使用电脑上安装的 .NET。
- **C 运行库静态链接**（`crt-static`），所以 `pulse_shell.dll` 不需要 Visual C++ 可再发行组件；脚本会检查这一点。Windows App SDK 自身的库按微软的 Hybrid CRT 方式编译。是否在干净的 Windows 10 上能直接运行，尚未实测。
- **设置窗口只引用 `Microsoft.WindowsAppSDK.WinUI`**（它带上 Foundation），不引用整个 `Microsoft.WindowsAppSDK`，AI、机器学习、搜索、小组件等库因此不再复制。[单独引用组件包时](https://learn.microsoft.com/windows/apps/windows-app-sdk/stable-channel)还要引用 `Microsoft.Windows.SDK.BuildTools.MSIX`，否则生成不了资源文件。
- **许可证随程序一起发布。** `package.ps1` 复制 `LICENSE` 和 `THIRD_PARTY_NOTICES.md`，并运行 `Scripts/library-licences.py windows` 生成 `THIRD_PARTY_LICENSES.txt`：`pulse_shell.dll` 链接的 Rust 库和设置窗口的 NuGet 包，文字取自这次构建实际使用的包，因此升级依赖后不用手工维护。某个库没有附带许可证文字时构建失败，需要在脚本里说明它的来源。.NET 自己的许可证在 `dotnet` 文件夹。
- **.NET 的安全更新要靠重新发版。** 自带的运行库不随 Windows 更新；构建时使用 SDK 中最新的 10.x，所以微软发布 .NET 安全更新后要重新发布一次 Pulse。
- WinUI 自带的界面文字只保留英、简中、繁中、日、韩、俄六个语言文件夹，其他语言回落到英文。影响的只是系统控件自带的少量文字，Pulse 自己的文字来自核心。

## 安装包

`windows/installer/Pulse.iss`，用 Inno Setup 7 编译。托管镜像只带 Inno Setup 6，其中没有官方的简体和繁体中文，所以工作流从 [jrsoftware/issrc 的发布页](https://github.com/jrsoftware/issrc/releases)下载固定版本并核对 SHA-256。升级时同时改 `INNO_VERSION` 和 `INNO_SHA256`。

- 按用户安装到 `%LOCALAPPDATA%\Programs\Pulse`，不需要管理员权限；安装位置不能更改。
- 添加开始菜单项。「登录时启动」默认不勾选，写入的 `Run` 值与 `windows/PulseSettings/Login.cs` 相同；已经开启时不再询问，更新时也不会重新开启。
- 更新时关闭这个文件夹里正在运行的 Pulse 和设置窗口（其他位置的同名程序不受影响）：先用命名事件 `Local\Pulse.Windows.Quit` 通知 Pulse 自己退出，最多等 8 秒，仍在运行才强制结束，因为强制结束会在托盘里留下残影；然后删除旧版本的 `Settings`、`dotnet` 和根目录的 DLL、JSON，装完后再启动。互斥体名称与 `Program.cs` 相同。
- 卸载时删除程序和指向它的 `Run` 值。`%LOCALAPPDATA%\Pulse` 默认保留；只有在卸载过程中勾选「同时删除 Pulse 的数据」才删除，静默卸载从不删除。
- 配图在 `windows/installer/art`：`side.svg` 是欢迎页和完成页左侧的图，用应用图标的配色；右上角是应用图标。改动后在 Mac 上运行 `Scripts/windows-installer-art.sh`，重新生成 100%、150%、200%、250% 四种缩放的 PNG。界面跟随系统的浅色或深色。显示欢迎页，省去只重复已选内容的「准备安装」页，点击次数不变。
- 安装界面有应用的六种语言。Inno Setup 自带的文字用它的官方翻译；上面几句自定义文字写在脚本里。

## 冒烟测试

`windows/smoke.ps1` 静默安装，让装好的程序运行 `--demo --shots`，在它运行时覆盖安装一次，最后卸载。以下任一情况都会让任务失败：超时、退出码不为 0、缺少概览、圆环或设置窗口的图片、更新后旧进程还在或没有重新启动、旧文件残留、缺少许可证文件、卸载不干净、用户数据被删。图片、安装日志、`Pulse-error.txt` 和 `PulseSettings-error.txt` 作为 `pulse-windows-smoke` 附件上传。

之后 `windows/measure.ps1` 测量圆环静置时的处理器占用，按线程列在这次运行的摘要里：示例数据原样、没有机器人、每个圆环一个机器人（纯色和毛绒）。它不判断对错，只供比较；没有显卡的机器全部由处理器绘制，数字比普通电脑高。

`--shots` 时设置窗口出错，Pulse 以退出码 1 结束。脚本会改动当前用户的 Pulse 安装，只在 CI 或测试机上运行。

## 在 Windows 上本地打包

需要 .NET 10 SDK（`windows/global.json`）、Rust、Python 3 和 Inno Setup 7。

```powershell
windows\package.ps1 -Step Stage
windows\package.ps1 -Step Pack -Iscc "C:\Program Files\Inno Setup 7\ISCC.exe"
```

结果在 `windows\dist`。CI 把我们自己代码里的警告当作错误（C# 用 `TreatWarningsAsErrors`，Rust 用 `-D warnings`）；NuGet 的安全公告提示除外。

## 自动更新

安装好的 Pulse 可以自己下载并运行新版本的安装包。检查可以自动进行；下载和安装默认要点击，用户开启「自动安装」后，定时检查发现的版本自动下载，Pulse 空闲时安装（规则见 [windows-shell.md](windows-shell.md) 的「检查和安装更新」）。两种方式使用同样的校验。代码在 `core/crates/pulse-shell/src/updates.rs` 和 `update_install.rs`。

### 信任什么

安装包没有代码签名，所以唯一的依据是一个 Ed25519 签名，密钥与 Mac 的 Sparkle 更新相同：公钥 `Scripts/sparkle-public-key.txt` 编译进程序，私钥是 CI 的 `SPARKLE_PRIVATE_KEY`。发布里与安装包并列一个 `Pulse-Windows-<版本>-x64-Setup.exe.ed25519`（base64）。

签名的对象不是文件本身，而是下面这段文字（每行以换行结束）：

```
Pulse for Windows update
version <版本>
file Pulse-Windows-<版本>-x64-Setup.exe
size <字节数>
sha256 <小写十六进制>
```

- **版本绑定在签名里。** Pulse 用它打算安装的版本号和实际收到的文件重建这段文字。旧版本的安装包和签名即使被改名、放进更新的发布里，也通不过校验；Pulse 也只接受比自己新的版本号。因此有签名的内容不能变成降级。能控制发布列表的人最多让 Pulse 停在某个比当前新、但不是最新的正式签名版本上，或者完全看不到更新。
- **与 Mac 的签名互不通用。** Sparkle 签的是压缩包的原始字节。第一行把 Windows 的签名对象与任何压缩包区分开。

### 下载和运行

- 只走 HTTPS，使用设置里的代理。起点必须是 `github.com/qunqin24/Pulse/releases/download/`，重定向只跟随到 `objects.githubusercontent.com` 和 `release-assets.githubusercontent.com`，最多三次。修改代理设置会中止正在进行的下载。
- 签名文件不超过 256 字节；安装包大小取自发布列表，不超过 300 MB，实际长度必须一致。
- 写入数据文件夹的 `Updates`（`%LOCALAPPDATA%\Pulse\Updates`），先写临时文件，写完、落盘、校验通过后才改名。取消或失败时临时文件自动删除。
- 运行前重新打开安装包（只允许其他程序读取，不能改写、改名或删除），重新校验，保持打开直到安装程序启动。
- 运行参数是 `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-`。安装包按上文关闭正在运行的 Pulse，装完再启动它。
- 启动时和发现另一个版本时清空 `Updates`。安装程序仍在运行时删不掉它自己，下一次启动再删。
- **只有安装包装出来的那一份能自动更新**：程序位于 `%LOCALAPPDATA%\Programs\Pulse` 且旁边有 `unins000.exe`。便携版和其他位置只打开发布页。

### 签名文件

安装包旁边的 `.ed25519` 由 `Scripts/windows-update-sign.py` 生成，只需要 Python 3，不下载任何东西；文件名与版本不符、或私钥与公钥不配对时失败。以后如果给安装包加代码签名，必须先做代码签名，再做这一步。替换安装包时，签名文件要一起替换。

## 发布预览版

预览版使用自己的标签 `windows-v<版本>`，例如 `windows-v1.24.0-preview.1`。Mac 的发布工作流只响应 `v*`，所以两者互不触发。预览版在 GitHub 上标为预发布，不会成为 “Latest”，也不写入 Sparkle 的更新源，Mac 用户不会收到它。

1. 在 `windows/CHANGELOG.md` 顶部写这个版本的说明，格式与 `CHANGELOG.md` 相同，中英文都要有。它与 Mac 的更新日志分开，因为后者会进入每台 Mac 的更新窗口。
2. 检查：`python3 Scripts/windows-release.py check <版本>`，用 `notes` 代替 `check` 可以看到整个发布页。版本必须形如 `1.24.0-preview.1`，数字部分大于 `VERSION`：同号的正式版一旦发布，预览版就比它旧了。
3. 推送标签：`git tag windows-v<版本> && git push origin windows-v<版本>`。工作流编译、打包、实际安装运行，全部通过后核对 SHA-256、签名，并生成一个**草稿**。草稿只有仓库成员能看到，已安装的 Pulse 也不会收到。
4. 从草稿下载安装包试过之后再公开：`gh release edit windows-v<版本> --draft=false`。从这一刻起，已安装的预览版会收到更新。

草稿可以重做：重新运行工作流会替换它。已经公开的版本不再改动，工作流会拒绝；有问题时发布下一个预览版。

正式版以后与 Mac 共用版本号和 `v*` 标签，那部分还没有做。预览版会收到正式版，正式版不会收到预览版。

## 尚未做

- **代码签名。** 已决定不做，原因见 [windows-shell.md](windows-shell.md) 的「签名」。以后要改时，工作流里留了两处关闭的步骤：打包前签程序本身，打包后、计算 SHA-256 前签安装包。卸载程序要在 `Pulse.iss` 里用 `SignTool` 设置。未签名的安装包会被 SmartScreen 拦截。
- 正式版的发布（与 Mac 同一个 `v*` 标签）、ARM64 原生版本（ARM64 的 Windows 11 可以模拟运行 x64 版）。
