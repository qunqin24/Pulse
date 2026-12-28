# Utilities: battery, CPU, GPU, memory and network speed on the rail

Settings → **Utilities** puts up to five figures about this Mac after the services' rings. All off by default (`AppSettings.systemTools`, `settings.systemTools`); a Mac without a battery is not offered that one, nor the GPU where the driver gives no figure (`SystemTool.isAvailable`).

**The rail**

- A tool takes exactly one ring's length (`SystemToolItem`), so `DockLayout`'s steps, the card's placement and the hit tests hold as they are. Every count of the rail's rings includes them: `AppSettings.railSlotCount` (the window's budget), `FloatingPanelController.shownSlotCount`, `UsageDockView.railSize` and `FloatingUsagePanelContent.railSize`. Miss one and the rail's far end cannot be grabbed.
- The line before the first one is drawn in the gap that is already there and takes no length.
- **Network speed has no ring** (`NetworkSpeedItem`): a speed is a share of nothing, and a ring would have to make one up. It has two figures, up and down, in the same room.
- A click on one does nothing (`PanelHitArea.slot` knows only services); a press there drags the panel like the rest of the rail.
- The folded sliver's alert colour stays about services only.

**Colour.** The panel's own ink, not green: green, amber and red say how much of a service's limit is gone. Battery: red at 20% or less, on battery only. CPU and GPU: red at 90%. Network speed: never coloured. **Memory by the kernel's pressure level** (`kern.memorystatus_vm_pressure_level`; amber for high, red for critical), never by share, since macOS keeps most of the memory in use on purpose.

**Where the figures are from** (`SystemProbe`; public calls, no permission asked):

- Battery: `IOPSCopyPowerSourcesInfo`, the internal battery only. The time left is macOS's, and left out while it is still working it out.
- CPU: `HOST_CPU_LOAD_INFO`, busy over all ticks between two samples.
- GPU: `Device Utilization %` in the driver's `PerformanceStatistics` (`IOAccelerator`; `GPU Activity(%)` on some AMD drivers), and `In use system memory` for the card. The same fields as [Stats](https://github.com/exelban/stats) reads; with two processors, the busier one. The registry is public, these names are not documented, so a Mac without them is offered no ring. Checked on an M5 on 2026-12-28 with a known load: 22 to 32% idle, 85 to 99% full, about 77% at half duty, and back down after.
- Network: `NET_RT_IFLIST2`, the `en…` interfaces only: a VPN's traffic goes out through one of them too and would count twice. Transfers inside the local network count. **The counters are 32 bits whatever their type says** (macOS cuts them for everybody except its own tools, and rounds to 1 KB), so they wrap every 4 GB (`NetworkTraffic`). A counter that went back has wrapped or was set back, as on replugging an adapter; the two look alike, so that one sample is left out.
- Memory: `HOST_VM_INFO64`, app + wired + compressed, as Activity Monitor's "Memory Used"; cached files are not counted.
- The apps on a card: `proc_pid_rusage`, summed by the outermost `.app` a program lies in, so a browser's helpers count as the browser. Shares are of the whole processor, as the ring's figure is. Names and icons are those of the running apps, not read from their files (an icon may be, under `/Applications` and `/System`); a command has a terminal symbol instead (`AppMark`): for an app in Documents macOS would ask for access. The system refuses other users' processes, so `WindowServer` and `kernel_task` are never listed and the list need not add up to the figure.

**The cards.** A service's card and a tool's are two contents in **one shell** (`DetailCardShell`), so from any ring to any other the card moves and grows, and only what is in it changes, on `UsageDetailCard.headerTransition`. With a shell each (2026-12-28) one card shrank away while another grew, and after a quick sweep the new one hung beside the wrong ring: SwiftUI takes a view that is still fading out up again without reporting its height. Two things keep the move smooth, between services as well: the contents are a `geometryGroup`, so new ones ride with the card and are not cut by its edge; and a change of height while a card is open is set on the card's own spring, since it arrives a step after the ring does and otherwise threw the card in one frame. Not while it is opening (`cardSettled`): a service's card measures itself a moment after it appears, and would slide up into place. The apps are kept with the tool they are for, or bytes were drawn as shares for a moment.

**Rosetta.** The Intel build under Rosetta gets wrong page sizes and processor times; an Intel Mac does not.

**How often.** `AppSettings.systemToolInterval` (`settings.systemToolInterval`): 1, 2, 3, 5 or 10 s, 3 by default. The network's curve holds one minute at any of them. It is kept in memory, and starts over when the rail folds or the panel is out of sight, since a line across the gap would be made up.

**When.** `SystemMonitor.watch` runs only while the rail is drawn out, and reads nothing while the window cannot be seen (`PointerProbe.isOnScreen`: covered, another Space, a sleeping display); the process list only while a CPU or memory card is open. Nothing is written, logged or sent. The monitor is read by each ring and card themselves, so a new figure does not redraw the rail.

`SystemToolsTests`; `PULSE_UTILITIES_SHOT=<folder> swift test --filter SystemToolsTests` writes pictures. Not on Windows yet.
