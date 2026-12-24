# Windows 打包与 CI

`.github/workflows/windows.yml` 在 `windows-latest` 上编译整个 Windows 版，打成安装包和便携版，再实际安装运行一遍。它用来在没有 Windows 电脑时检查 C# 代码。它**不发布任何版本**：产物只作为这次运行的附件保存 7 天。原型本身见 [windows-shell.md](windows-shell.md)。

**状态（2026-12-24）：** 第一次 CI 就完成了编译和打包，静默安装、`--shots` 和运行中的覆盖更新也通过。安装包 73.6 MB，便携版 110.9 MB，安装后 281.9 MB（其中 .NET 171.2 MB，设置窗口 92.3 MB，此前是 158 MB）。还没有在干净的 Windows 10 上装过。

## 何时运行

- 推送到 `windows/core`，且改动了 `windows/**`、`core/**`、`VERSION` 或工作流本身；
- 向 `main` 提交的、改动了 `windows/**` 的 pull request；
- 手动触发（`workflow_dispatch`，工作流合入默认分支后才能在网页上点）。

## 产物

| 文件 | 内容 |
|---|---|
| `Pulse-Windows-<版本>-x64-Setup.exe` | 安装包 |
| `Pulse-Windows-<版本>-x64-Portable.zip` | 便携版：解压后运行 `Pulse\Pulse.exe`。数据仍在 `%LOCALAPPDATA%\Pulse` |
| `SHA256SUMS.txt` | 上面两个文件的 SHA-256 |

版本号取自根目录的 `VERSION`。两种产物的大小和最大的文件列在这次运行的摘要里。

## 目录结构

用户不需要先安装任何东西（x64，Windows 10 1809 或更高版本）。

```
Pulse\
  Pulse.exe、pulse_shell.dll
  Settings\PulseSettings.exe     设置窗口和它用的 Windows App SDK
  dotnet\                        两个程序共用的 .NET 10
```

- **.NET 只带一份。** 两个程序按依赖框架发布，并用 .NET SDK 的 [`AppHostRelativeDotNet`](https://learn.microsoft.com/dotnet/core/project-sdk/msbuild-props#apphostrelativedotnet)（.NET 9 起）让启动器只在 `dotnet` 文件夹里找运行库，不使用电脑上已装的 .NET。`package.ps1` 从 SDK 自己的安装目录复制 `host\fxr`、`Microsoft.NETCore.App` 和 `Microsoft.WindowsDesktop.App`。相比两个程序各自自带运行库，大约少一份基础运行库。
- 这个设置只在**发布**时生效，且只有传入 `-p:PulsePrivateRuntime=true` 才设置。`dotnet build` 和不带这个属性的 `dotnet publish` 得到的程序仍使用电脑上安装的 .NET。
- **C 运行库静态链接**（`crt-static`），所以 `pulse_shell.dll` 不需要 Visual C++ 可再发行组件；脚本会检查这一点。Windows App SDK 自身的库按微软的 Hybrid CRT 方式编译。是否在干净的 Windows 10 上能直接运行，尚未实测。
- **设置窗口只引用 `Microsoft.WindowsAppSDK.WinUI`**（它带上 Foundation），不引用整个 `Microsoft.WindowsAppSDK`，AI、机器学习、搜索、小组件等库因此不再复制。[单独引用组件包时](https://learn.microsoft.com/windows/apps/windows-app-sdk/stable-channel)还要引用 `Microsoft.Windows.SDK.BuildTools.MSIX`，否则生成不了资源文件。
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

`windows/smoke.ps1` 静默安装，让装好的程序运行 `--demo --shots`，在它运行时覆盖安装一次，最后卸载。以下任一情况都会让任务失败：超时、退出码不为 0、缺少概览、圆环或设置窗口的图片、更新后旧进程还在或没有重新启动、旧文件残留、卸载不干净、用户数据被删。图片、安装日志和 `PulseSettings-error.txt` 作为 `pulse-windows-smoke` 附件上传。

`--shots` 时设置窗口出错，Pulse 以退出码 1 结束。脚本会改动当前用户的 Pulse 安装，只在 CI 或测试机上运行。

## 在 Windows 上本地打包

需要 .NET 10 SDK（`windows/global.json`）、Rust 和 Inno Setup 7。

```powershell
windows\package.ps1 -Step Stage
windows\package.ps1 -Step Pack -Iscc "C:\Program Files\Inno Setup 7\ISCC.exe"
```

结果在 `windows\dist`。CI 把我们自己代码里的警告当作错误（C# 用 `TreatWarningsAsErrors`，Rust 用 `-D warnings`）；NuGet 的安全公告提示除外。

## 尚未做

- **代码签名。** 已决定不做，原因见 [windows-shell.md](windows-shell.md) 的「签名」。以后要改时，工作流里留了两处关闭的步骤：打包前签程序本身，打包后、计算 SHA-256 前签安装包。卸载程序要在 `Pulse.iss` 里用 `SignTool` 设置。未签名的安装包会被 SmartScreen 拦截。
- 发布到 GitHub Releases、自动更新、ARM64 原生版本（ARM64 的 Windows 11 可以模拟运行 x64 版）。
