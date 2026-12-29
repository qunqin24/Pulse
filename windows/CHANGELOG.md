# Pulse for Windows: previews

What each preview of the Windows app brought, in the grammar of [CHANGELOG.md](../CHANGELOG.md). Add the
entry before tagging; see [Docs/windows-packaging.md](../Docs/windows-packaging.md).

## 1.25.0-preview.1

**中文**

**圆环旁显示这台电脑的状态**

- **实用工具。** 电池、CPU、GPU、内存和网速可以显示在服务商圆环之后，在「设置 → 实用工具」中开启。
- **设备电量。** 电池卡片显示已连接蓝牙设备的电量，只列出向 Windows 报告电量的设备。
- **omp pass。** 新增服务商，卡片上可查看 Oh My Pi 记录的用量历史。[#147](https://github.com/qunqin24/Pulse/issues/147)

**English**

**This PC's figures beside the rings**

- **Utilities.** Battery, CPU, GPU, memory and network speed can be shown after the providers' rings; turn them on in Settings → Utilities.
- **Device charge.** The battery card shows the charge of connected Bluetooth devices that report it to Windows.
- **omp pass.** A new provider, with the usage history Oh My Pi recorded on its card. [#147](https://github.com/qunqin24/Pulse/issues/147)

## 1.24.0-preview.1

**中文**

**第一个 Windows 预览版**

- **屏幕边缘的用量圆环。** 每个账号一个圆环，指针停在上面显示各项限额和重置时间；可以拖到屏幕任意一侧，也可以自动收起。
- **任务栏通知区域的面板。** 点击 Pulse 图标查看全部额度，右键打开菜单；看不到图标时，点击任务栏上的「^」。
- **八十五个服务商。** 首次打开时选择要监控的服务商，之后可在设置中更改。[支持的服务商](https://qunqin24.github.io/Pulse/zh/docs/setup/)
- **Token 消耗和用量报告。** 统计本机 agent 记录的 token，并生成日报、周报、月报、年报和 2026 年度回顾。
- **用量提醒。** 额度接近上限、用完或重置时通知，在「设置 → 通知」中开启。
- **自动更新。** 有新版本时提示，也可在「设置 → 关于」中开启「自动安装」。

**已知限制**

- **各服务商还没有在 Windows 上用真实账号逐一验证。** 读不到用量时，请在 [#98](https://github.com/qunqin24/Pulse/issues/98) 中说明服务商和「连接诊断」中的提示，不要附上密钥或 Cookie。
- **Chrome 等浏览器的登录信息可能无法直接读取。** 可以改用 Pulse 自己的登录窗口，或手动粘贴。

**English**

**The first Windows preview**

- **Usage rings at the edge of the screen.** One ring for each account; point at it to see every limit and reset time, drag it to any side of the screen, or let it tuck itself away.
- **A panel in the notification area.** Select the Pulse icon to see every limit, or right-click it for the menu; if it is not on the taskbar, look under **^**.
- **Eighty-five providers.** Choose the ones to monitor when Pulse first opens, and change them later in Settings. [Supported services](https://qunqin24.github.io/Pulse/docs/setup/)
- **Token spend and recaps.** Counts the tokens your agents recorded on this PC, with daily, weekly, monthly and yearly recaps and the 2026 Year in Review.
- **Usage alerts.** A notification when a limit is close, used up or reset; turn them on in Settings → Notifications.
- **Updates.** Pulse says when a new version is out, and **Install automatically** in Settings → About installs it for you.

**Known limits**

- **Providers have not yet been checked one by one on Windows with real accounts.** If usage can't be read, name the provider and what Connection diagnostics says in [#98](https://github.com/qunqin24/Pulse/issues/98), without keys or cookies.
- **The sign-ins of Chrome and similar browsers may not be readable.** Use Pulse's own sign-in window instead, or paste the session by hand.
