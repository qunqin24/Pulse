# Utilities: battery, CPU and memory on the rail

Settings → **Utilities** puts up to three rings about this Mac after the services' rings. All off by default (`AppSettings.systemTools`, `settings.systemTools`); a Mac without a battery is not offered that one (`SystemTool.isAvailable`).

**The rail**

- A tool takes exactly one ring's length (`SystemToolItem`), so `DockLayout`'s steps, the card's placement and the hit tests hold as they are. Every count of the rail's rings includes them: `AppSettings.railSlotCount` (the window's budget), `FloatingPanelController.shownSlotCount`, `UsageDockView.railSize` and `FloatingUsagePanelContent.railSize`. Miss one and the rail's far end cannot be grabbed.
- The line before the first one is drawn in the gap that is already there and takes no length.
- A click on one does nothing (`PanelHitArea.slot` knows only services); a press there drags the panel like the rest of the rail.
- The folded sliver's alert colour stays about services only.

**Colour.** The panel's own ink, not green: green, amber and red say how much of a service's limit is gone. Battery: red at 20% or less, on battery only. CPU: red at 90%. **Memory by the kernel's pressure level** (`kern.memorystatus_vm_pressure_level`; amber for high, red for critical), never by share, since macOS keeps most of the memory in use on purpose.

**Where the figures are from** (`SystemProbe`; public calls, no permission asked):

- Battery: `IOPSCopyPowerSourcesInfo`, the internal battery only. The time left is macOS's, and left out while it is still working it out.
- CPU: `HOST_CPU_LOAD_INFO`, busy over all ticks between two samples 3 s apart.
- Memory: `HOST_VM_INFO64`, app + wired + compressed, as Activity Monitor's "Memory Used"; cached files are not counted.
- The apps on a card: `proc_pid_rusage`, summed by the outermost `.app` a program lies in, so a browser's helpers count as the browser. Shares are of the whole processor, as the ring's figure is. Names and icons are those of the running apps, not read from their files; a command has a terminal symbol instead (`AppMark`): for an app in Documents macOS would ask for access. The system refuses other users' processes, so `WindowServer` and `kernel_task` are never listed and the list need not add up to the figure.

**The cards.** A service's card and a tool's are two contents in **one shell** (`DetailCardShell`), so from any ring to any other the card moves and grows, and only what is in it changes, on `UsageDetailCard.headerTransition`. With a shell each (2026-12-28) one card shrank away while another grew, and after a quick sweep the new one hung beside the wrong ring: SwiftUI takes a view that is still fading out up again without reporting its height. Two things keep the move smooth, between services as well: the contents are a `geometryGroup`, so new ones ride with the card and are not cut by its edge; and a change of height while a card is open is set on the card's own spring, since it arrives a step after the ring does and otherwise threw the card in one frame. The apps are kept with the tool they are for, or bytes were drawn as shares for a moment.

**Rosetta.** The Intel build under Rosetta gets wrong page sizes and processor times; an Intel Mac does not.

**When.** `SystemMonitor.watch` runs only while the rail is drawn out, and reads nothing while the window cannot be seen (`PointerProbe.isOnScreen`: covered, another Space, a sleeping display); the process list only while a CPU or memory card is open. Nothing is written, logged or sent. The monitor is read by each ring and card themselves, so a new figure does not redraw the rail.

`SystemToolsTests`; `PULSE_UTILITIES_SHOT=<folder> swift test --filter SystemToolsTests` writes pictures. Not on Windows yet.
