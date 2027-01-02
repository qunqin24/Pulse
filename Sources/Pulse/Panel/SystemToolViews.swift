// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// What a tool's ring says now. Its own type so the ring, its card and the
/// tests agree on when a figure is a warning.
struct SystemToolFigure: Equatable {
    enum Level: Equatable { case calm, caution, warning }

    var fraction: Double?
    var level: Level = .calm
    var symbol: PulseSymbol

    var text: String { fraction.map { Self.percent($0) } ?? "—" }

    static func percent(_ share: Double) -> String { "\(Int((share * 100).rounded()))%" }

    @MainActor
    init(_ tool: SystemTool, in monitor: SystemMonitor) {
        switch tool {
        case .battery:
            let battery = monitor.battery
            let isOnPower = battery.map { $0.power != .onBattery } ?? false
            self.init(fraction: battery?.charge, level: battery?.isLow == true ? .warning : .calm,
                      symbol: isOnPower ? .batteryCharging : .battery)
        case .cpu:
            let busy = (monitor.cpu ?? 0) >= SystemMonitor.busy
            self.init(fraction: monitor.cpu, level: busy ? .warning : .calm, symbol: .cpu)
        case .gpu:
            let share = monitor.displayedGPUBusy
            let busy = (share ?? 0) >= SystemMonitor.busy
            self.init(fraction: share, level: busy ? .warning : .calm, symbol: .circuitBoard)
        case .memory:
            let level: Level = switch monitor.memory?.pressure {
            case .critical: .warning
            case .high: .caution
            case .normal, nil: .calm
            }
            self.init(fraction: monitor.memory?.fraction(for: monitor.memoryFormula), level: level, symbol: .memoryStick)
        case .network:
            // A speed is a share of nothing, so there is no ring to fill.
            self.init(fraction: nil, level: .calm, symbol: .arrowUpDown)
        }
    }

    init(fraction: Double?, level: Level, symbol: PulseSymbol) {
        self.fraction = fraction
        self.level = level
        self.symbol = symbol
    }

    /// The panel's own ink while all is well: green, amber and red are how much
    /// of a service's limit is gone, and a calm figure here is not that.
    var ink: AnyShapeStyle {
        switch level {
        case .calm: AnyShapeStyle(.primary)
        case .caution: AnyShapeStyle(Color.pulseCaution)
        case .warning: AnyShapeStyle(Color.pulseWarning)
        }
    }
}

/// One tool on the rail: a ring of a service's size and its figure, so the rail
/// steps evenly and everything measured along it still holds.
///
/// Reads the monitor itself, so a new figure redraws this and not the rail.
struct SystemToolItem: View {
    let tool: SystemTool
    let monitor: SystemMonitor
    let isSelected: Bool
    let isInteractive: Bool
    var showsPercentage = true
    var labelBeside = false
    let onEnter: () -> Void

    var body: some View {
        if tool == .network {
            NetworkSpeedItem(speed: monitor.network, labelled: showsPercentage, labelBeside: labelBeside)
                .scaleEffect(isSelected ? 1.06 : 1)
                .contentShape(.rect)
                .background {
                    if isInteractive { PointerEntryReporter(onEnter: onEnter) }
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(tool.title)
                .accessibilityValue(NetworkSpeed.spoken(monitor.network))
        } else {
            gauge
        }
    }

    @ViewBuilder
    private var gauge: some View {
        let figure = SystemToolFigure(tool, in: monitor)
        let layout = labelBeside
            ? AnyLayout(HStackLayout(spacing: DockLayout.ringToTextSpacing))
            : AnyLayout(VStackLayout(spacing: DockLayout.ringToTextSpacing))
        layout {
            if DockLayout.labelLeads && !labelBeside { label(figure) }
            ring(figure)
            if !DockLayout.labelLeads || labelBeside { label(figure) }
        }
        .contentShape(.rect)
        .background {
            if isInteractive { PointerEntryReporter(onEnter: onEnter) }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(tool.title)
        .accessibilityValue(figure.fraction == nil ? String.localized("No reading") : figure.text)
    }

    private func ring(_ figure: SystemToolFigure) -> some View {
        ZStack {
            Circle()
                .stroke(Color.primary.opacity(0.18), lineWidth: Self.lineWidth)
            Circle()
                .trim(from: 0, to: min(max(figure.fraction ?? 0, 0), 1))
                .stroke(figure.ink, style: StrokeStyle(lineWidth: Self.lineWidth, lineCap: .round))
                .rotationEffect(.degrees(-90))
                .animation(.easeOut(duration: 0.35), value: figure.fraction)
            SystemToolMark(figure: figure, size: DockLayout.ringDiameter * 0.6)
                .opacity(figure.fraction == nil ? 0.35 : 1)
        }
        .frame(width: DockLayout.ringDiameter, height: DockLayout.ringDiameter)
        .scaleEffect(isSelected ? 1.06 : 1)
    }

    /// Thinner than a service's, which is what the panel is for.
    private static var lineWidth: CGFloat { DockLayout.ringLineWidth * 0.75 }

    @ViewBuilder
    private func label(_ figure: SystemToolFigure) -> some View {
        if showsPercentage {
            let text = Text(verbatim: figure.text)
                .font(.system(size: DockLayout.percentFontSize, weight: .medium, design: .rounded))
                .monospacedDigit()
                .lineLimit(1)
                .minimumScaleFactor(0.6)
                .foregroundStyle(figure.ink)
                .opacity(figure.fraction == nil ? 0.4 : 1)
            if labelBeside {
                text.frame(width: DockLayout.percentTextWidth, alignment: .leading)
            } else {
                text
            }
        }
    }
}

enum NetworkSpeed {
    /// For the rail, where three figures and a letter have to do: "85K", "1.2M".
    /// The kernel counts in kilobytes, so nothing smaller is said.
    static func short(_ speed: Double) -> String {
        var value = max(speed, 0) / 1000, unit = 0
        while value >= 999.5, unit < 2 { value /= 1000; unit += 1 }
        let digits = unit > 0 && value < 9.95 ? 1 : 0
        return value.formatted(.number.precision(.fractionLength(digits)).grouping(.never).locale(LocalizationSource.locale))
            + ["K", "M", "G"][unit]
    }

    static func full(_ speed: Double) -> String {
        let style = ByteCountFormatStyle(style: .decimal, allowedUnits: [.kb, .mb, .gb], spellsOutZero: false,
                                         locale: LocalizationSource.locale)
        return .localized("\(Int64(max(speed, 0)).formatted(style))/s")
    }

    static func spoken(_ speed: NetworkReading?) -> String {
        guard let speed else { return .localized("No reading") }
        return .localized("Download \(full(speed.down)), upload \(full(speed.up))")
    }
}

/// The network's place on the rail: two speeds, in the room a ring and its
/// figure take. **No ring**, which would have to be a share of something.
private struct NetworkSpeedItem: View {
    let speed: NetworkReading?
    let labelled: Bool
    let labelBeside: Bool

    var body: some View {
        if labelled, labelBeside {
            HStack(spacing: DockLayout.ringToTextSpacing) {
                mark(0.6).frame(width: DockLayout.ringDiameter)
                lines(DockLayout.percentTextWidth)
            }
        } else if labelled {
            VStack(spacing: 4 * PanelMetrics.scale) {
                mark(0.5)
                lines(DockLayout.width - DockLayout.horizontalPadding * 2)
            }
        } else {
            lines(DockLayout.ringDiameter).frame(height: DockLayout.ringDiameter)
        }
    }

    private func mark(_ share: CGFloat) -> some View {
        SystemToolMark(figure: .init(fraction: nil, level: .calm, symbol: .arrowUpDown), size: DockLayout.ringDiameter * share)
            .opacity(speed == nil ? 0.35 : 1)
    }

    private func lines(_ width: CGFloat) -> some View {
        VStack(spacing: 0) {
            line("↑", speed?.up)
            line("↓", speed?.down)
        }
        .frame(width: width)
        .opacity(speed == nil ? 0.4 : 1)
    }

    private func line(_ arrow: String, _ speed: Double?) -> some View {
        HStack(spacing: 1) {
            Text(verbatim: arrow).foregroundStyle(.primary.opacity(0.55))
            Text(verbatim: speed.map(NetworkSpeed.short) ?? "—").monospacedDigit()
        }
        .font(.system(size: DockLayout.percentFontSize * 0.9, weight: .medium, design: .rounded))
        .lineLimit(1)
        .minimumScaleFactor(0.6)
        .frame(height: DockLayout.percentTextHeight)
    }
}

/// The last minute, drawn by real elapsed time up to the highest speed in the window.
/// New samples come in at the right.
struct NetworkSpeedCurve: View {
    struct CurvePoint: Equatable {
        /// Normalised horizontal position in `0...1` across the `window`.
        let x: Double
        let value: Double
    }

    let speeds: [NetworkSample]
    var window: TimeInterval = SystemMonitor.speedWindow

    var body: some View {
        let top = Self.highest(speeds, window: window)
        ZStack(alignment: .bottom) {
            Rectangle().fill(Color.primary.opacity(0.18)).frame(height: 1)
            line(\.down, top: top, closed: true).fill(Color.primary.opacity(0.16))
            line(\.up, top: top, closed: false).stroke(Color.primary.opacity(0.45), style: Self.stroke)
            line(\.down, top: top, closed: false).stroke(Color.primary, style: Self.stroke)
        }
        .frame(height: 40 * PanelMetrics.scale)
        .accessibilityHidden(true)
    }

    private static var stroke: StrokeStyle {
        StrokeStyle(lineWidth: 1.5 * PanelMetrics.scale, lineCap: .round, lineJoin: .round)
    }

    static func visiblePoints(
        from speeds: [NetworkSample],
        value: KeyPath<NetworkReading, Double>,
        window: TimeInterval = SystemMonitor.speedWindow
    ) -> [CurvePoint] {
        guard let end = speeds.last?.taken, window > 0 else { return [] }
        let start = end - window
        var points: [CurvePoint] = []
        for index in speeds.indices {
            let sample = speeds[index]
            if sample.taken < start {
                let nextIndex = speeds.index(after: index)
                if nextIndex < speeds.endIndex {
                    let next = speeds[nextIndex]
                    let span = next.taken - sample.taken
                    if next.taken > start, span > 0, span <= window {
                        let fraction = (start - sample.taken) / span
                        let v0 = sample.speed[keyPath: value]
                        let v1 = next.speed[keyPath: value]
                        points.append(CurvePoint(x: 0, value: v0 + (v1 - v0) * fraction))
                    }
                }
                continue
            }
            let x = min(max((sample.taken - start) / window, 0), 1)
            points.append(CurvePoint(x: x, value: sample.speed[keyPath: value]))
        }
        return points
    }

    static func highest(_ speeds: [NetworkSample], window: TimeInterval = SystemMonitor.speedWindow) -> Double {
        let down = visiblePoints(from: speeds, value: \.down, window: window).map(\.value).max() ?? 0
        let up = visiblePoints(from: speeds, value: \.up, window: window).map(\.value).max() ?? 0
        return max(down, up)
    }

    private func line(_ value: KeyPath<NetworkReading, Double>, top: Double, closed: Bool) -> SpeedLine {
        SpeedLine(points: Self.visiblePoints(from: speeds, value: value, window: window), top: top, closed: closed)
    }

    private struct SpeedLine: Shape {
        let points: [CurvePoint]
        let top: Double
        let closed: Bool

        func path(in rect: CGRect) -> Path {
            guard points.count > 1 else { return Path() }
            // An idle line lies flat instead of being blown up to the top.
            let scale = max(top, 10_000)
            let plotted = points.map { point in
                CGPoint(
                    x: rect.minX + rect.width * CGFloat(point.x),
                    y: rect.maxY - 1 - (rect.height - 2) * CGFloat(point.value / scale)
                )
            }
            var path = Path()
            path.addLines(plotted)
            if closed, let first = plotted.first, let last = plotted.last {
                path.addLine(to: CGPoint(x: last.x, y: rect.maxY))
                path.addLine(to: CGPoint(x: first.x, y: rect.maxY))
                path.closeSubpath()
            }
            return path
        }
    }
}

/// The icon in the ink around it. `PulseIcon` takes a colour, and on glass the
/// panel's ink is not one of the scheme's.
private struct SystemToolMark: View {
    let figure: SystemToolFigure
    let size: CGFloat

    var body: some View {
        Rectangle()
            .fill(figure.ink)
            .frame(width: size, height: size)
            .mask { PulseIcon(symbol: figure.symbol, size: size, color: .black) }
            .accessibilityHidden(true)
    }
}

/// The line between the services and the tools, in the middle of the gap the
/// rail already has there, so it takes no length.
struct SystemToolDivider: View {
    static var thickness: CGFloat { 1.5 * PanelMetrics.scale }
    let isVertical: Bool

    var body: some View {
        Capsule()
            .fill(Color.primary.opacity(0.3))
            .frame(width: isVertical ? 24 * PanelMetrics.scale : Self.thickness,
                   height: isVertical ? Self.thickness : 24 * PanelMetrics.scale)
            .accessibilityHidden(true)
    }
}

/// What a tool's card holds: the figure again, and what is behind it. The outline
/// is `DetailCardShell`.
struct SystemToolCard: View {
    let tool: SystemTool
    let monitor: SystemMonitor

    var body: some View {
        let figure = SystemToolFigure(tool, in: monitor)
        VStack(alignment: .leading, spacing: DetailCardLayout.contentSpacing) {
            HStack(spacing: 8) {
                SystemToolMark(figure: figure, size: DetailCardLayout.headerIconSize)
                Text(verbatim: tool.title)
                    .font(.system(size: DetailCardLayout.titleFontSize, weight: .semibold, design: .rounded))
                Spacer(minLength: 0)
                if tool != .network {
                    Text(verbatim: figure.text)
                        .font(.system(size: DetailCardLayout.titleFontSize, weight: .semibold, design: .rounded))
                        .monospacedDigit()
                        .foregroundStyle(figure.ink)
                }
            }
            .lineLimit(1)
            .frame(height: DetailCardLayout.headerHeight)

            if tool == .network { curve } else { bar(figure) }

            if tool == .cpu, monitor.details.contains(.cpuCores) {
                CoreLoadBars(load: monitor.cpuCores)
            }

            let rows = rows
            if !rows.isEmpty {
                VStack(alignment: .leading, spacing: DetailCardLayout.rowInternalSpacing) {
                    ForEach(rows, id: \.title) { ValueRow(title: $0.title, value: $0.value) }
                }
            }

            if tool.listsApps { apps }
            if tool == .battery, !monitor.accessories.isEmpty { accessories }
        }
        .padding(DetailCardLayout.padding)
        .frame(width: DetailCardLayout.width)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(tool.title)
    }

    private func bar(_ figure: SystemToolFigure) -> some View {
        ChargeBar(fraction: figure.fraction ?? 0, ink: figure.ink)
    }

    private var curve: some View {
        VStack(spacing: DetailCardLayout.rowInternalSpacing) {
            NetworkSpeedCurve(speeds: monitor.speeds)
            HStack {
                Text(localized: "Last minute")
                Spacer(minLength: 8)
                if !monitor.speeds.isEmpty {
                    Text(localized: "Highest \(NetworkSpeed.full(NetworkSpeedCurve.highest(monitor.speeds)))")
                }
            }
            .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .medium, design: .rounded))
            .foregroundStyle(.primary.opacity(0.5))
            .lineLimit(1)
            .frame(height: DetailCardLayout.footnoteHeight)
        }
    }

    private var rows: [(title: String, value: String)] {
        switch tool {
        case .battery: Self.batteryRows(monitor.battery)
        case .cpu: Self.cpuRows(cores: monitor.details.contains(.cpuCores) ? monitor.cpuCores : nil,
                                showsCores: monitor.details.contains(.cpuCores),
                                thermalState: monitor.details.contains(.cpuCores) ? monitor.thermalState : nil)
        case .gpu: Self.gpuRows(monitor.gpu,
                                breakdown: monitor.details.contains(.gpuBreakdown) ? monitor.gpuBreakdown : nil,
                                showsBreakdown: monitor.details.contains(.gpuBreakdown))
        case .memory: Self.memoryRows(monitor.memory,
                                      formula: monitor.memoryFormula,
                                      showsBreakdown: monitor.details.contains(.memoryBreakdown),
                                      swapUsed: monitor.memorySwap)
        case .network: Self.networkRows(monitor.network)
        }
    }

    static func batteryRows(_ battery: BatteryReading?) -> [(title: String, value: String)] {
        guard let battery else { return [(.localized("Power"), .localized("No reading"))] }
        let power: String = switch battery.power {
        case .onBattery: .localized("On battery")
        case .charging: .localized("Charging")
        case .full: .localized("Fully charged")
        case .pluggedIn: .localized("Plugged in, not charging")
        }
        var rows = [(title: String.localized("Power"), value: power)]
        if let left = battery.secondsLeft {
            rows.append((battery.power == .charging ? .localized("Time until full") : .localized("Time remaining"),
                         PromptCacheLapse.duration(left)))
        }
        return rows
    }

    static func networkRows(_ speed: NetworkReading?) -> [(title: String, value: String)] {
        [(.localized("Download"), speed.map { NetworkSpeed.full($0.down) } ?? "—"),
         (.localized("Upload"), speed.map { NetworkSpeed.full($0.up) } ?? "—")]
    }

    static func cpuRows(
        cores: CPUCoreLoad?,
        showsCores: Bool = false,
        thermalState: ProcessInfo.ThermalState?
    ) -> [(title: String, value: String)] {
        var rows: [(title: String, value: String)] = []
        if let cores, !cores.cores.isEmpty {
            rows.append((.localized("Peak core"), SystemToolFigure.percent(cores.peak)))
        } else if showsCores {
            rows.append((.localized("Peak core"), "—"))
        }
        if let thermalState {
            let state: String? = switch thermalState {
            case .nominal: .localized("Normal")
            case .fair: .localized("Fair")
            case .serious: .localized("Serious")
            case .critical: .localized("Critical")
            @unknown default: nil
            }
            if let state {
                rows.append((.localized("Thermal state"), state))
            }
        }
        return rows
    }

    static func gpuRows(
        _ gpu: GPUReading?,
        breakdown: GPUBreakdown? = nil,
        showsBreakdown: Bool = false
    ) -> [(title: String, value: String)] {
        var rows: [(title: String, value: String)] = []
        if let memory = gpu?.memory {
            rows.append((.localized("Memory in use"), Self.bytes(memory)))
        }
        if showsBreakdown {
            if let renderer = breakdown?.renderer {
                rows.append((.localized("Renderer"), SystemToolFigure.percent(renderer)))
            }
            if let tiler = breakdown?.tiler {
                rows.append((.localized("Tiler"), SystemToolFigure.percent(tiler)))
            }
        }
        return rows
    }

    static func memoryRows(
        _ memory: MemoryReading?,
        formula: MemoryFormula = .default,
        showsBreakdown: Bool = false,
        swapUsed: UInt64? = nil
    ) -> [(title: String, value: String)] {
        guard let memory else { return [] }
        let pressure: String = switch memory.pressure {
        case .normal: .localized("Normal")
        case .high: .localized("High")
        case .critical: .localized("Critical")
        }
        var rows: [(title: String, value: String)] = [
            (.localized("In use"), "\(bytes(memory.used(for: formula))) / \(bytes(memory.total))"),
            (.localized("Memory pressure"), pressure),
        ]
        if showsBreakdown, memory.hasBreakdown {
            rows.append((.localized("App memory"), bytes(memory.app)))
            rows.append((.localized("Wired"), bytes(memory.wired)))
            rows.append((.localized("Compressed"), bytes(memory.compressed)))
            rows.append((.localized("Cached files"), bytes(memory.cached)))
            if let swapUsed, swapUsed > 0 {
                rows.append((.localized("Swap"), bytes(swapUsed)))
            }
        }
        return rows
    }

    static func bytes(_ count: UInt64) -> String {
        Int64(clamping: count).formatted(.byteCount(style: .memory).locale(LocalizationSource.locale))
    }

    private var accessories: some View {
        VStack(alignment: .leading, spacing: DetailCardLayout.rowInternalSpacing) {
            Self.caption(.localized("Connected devices"))
            // Further apart than a name and its bar.
            VStack(alignment: .leading, spacing: 10 * PanelMetrics.scale) {
                ForEach(Array(monitor.accessories.enumerated()), id: \.offset) { _, device in
                    AccessoryRow(device: device)
                }
            }
        }
    }

    private static func caption(_ title: String) -> some View {
        Text(verbatim: title)
            .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .medium, design: .rounded))
            .foregroundStyle(.primary.opacity(0.5))
            .frame(height: DetailCardLayout.footnoteHeight)
    }

    /// The room for a full list from the start, so the card does not grow
    /// under the pointer as the names come in. Empty until then: that is only in
    /// the first half second of an open rail, in which a word would only flash.
    private var apps: some View {
        VStack(alignment: .leading, spacing: DetailCardLayout.rowInternalSpacing) {
            Self.caption(.localized("Using the most"))
            if let apps = monitor.apps(for: tool) {
                ForEach(apps) { app in
                    HStack(spacing: 6) {
                        AppMark(app: app.app, isWindowServer: app.name == "WindowServer")
                        ValueRow(title: app.name, value: tool == .memory ? Self.bytes(UInt64(app.amount))
                            : SystemToolFigure.percent(app.amount))
                    }
                    .frame(height: DetailCardLayout.rowTextLineHeight)
                }
            }
        }
        .frame(height: DetailCardLayout.footnoteHeight + CGFloat(SystemMonitor.shownApps)
            * (DetailCardLayout.rowTextLineHeight + DetailCardLayout.rowInternalSpacing), alignment: .top)
    }
}

/// Compact per-core load bars for the CPU card when core details are enabled.
/// Reserves its height before the first two-snapshot reading arrives so the card
/// does not jump under the pointer.
private struct CoreLoadBars: View {
    let load: CPUCoreLoad?

    var body: some View {
        VStack(alignment: .leading, spacing: DetailCardLayout.rowInternalSpacing) {
            HStack {
                Text(localized: "Cores")
                Spacer(minLength: 8)
                Text(verbatim: summary)
                    .monospacedDigit()
            }
            .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .medium, design: .rounded))
            .foregroundStyle(.primary.opacity(0.5))
            .lineLimit(1)
            .frame(height: DetailCardLayout.footnoteHeight)

            HStack(alignment: .bottom, spacing: 2) {
                if let load, !load.cores.isEmpty {
                    ForEach(Array(load.cores.enumerated()), id: \.offset) { _, share in
                        let clamped = min(max(share, 0), 1)
                        RoundedRectangle(cornerRadius: 1.5, style: .continuous)
                            .fill(Color.primary.opacity(0.16))
                            .overlay(alignment: .bottom) {
                                GeometryReader { proxy in
                                    RoundedRectangle(cornerRadius: 1.5, style: .continuous)
                                        .fill(clamped >= SystemMonitor.busy ? Color.pulseWarning : Color.primary)
                                        .frame(height: max(proxy.size.height * clamped, clamped > 0.01 ? 2 : 0))
                                        .frame(maxHeight: .infinity, alignment: .bottom)
                                        .animation(.easeOut(duration: 0.3), value: clamped)
                                }
                            }
                            .frame(maxWidth: .infinity)
                    }
                } else {
                    RoundedRectangle(cornerRadius: 1.5, style: .continuous)
                        .fill(Color.primary.opacity(0.12))
                        .frame(maxWidth: .infinity)
                }
            }
            .frame(height: 22 * PanelMetrics.scale)
            .accessibilityHidden(true)
        }
    }

    private var summary: String {
        guard let load, !load.cores.isEmpty else { return "—" }
        if let p = load.performanceCores, let e = load.efficiencyCores {
            return "\(p)P + \(e)E"
        }
        return "\(load.cores.count)"
    }
}

/// A share of a whole, as wide as it is given.
private struct ChargeBar: View {
    let fraction: Double
    let ink: AnyShapeStyle

    var body: some View {
        Capsule(style: .continuous)
            .fill(Color.primary.opacity(0.18))
            .overlay(alignment: .leading) {
                GeometryReader { proxy in
                    Capsule(style: .continuous)
                        .fill(ink)
                        .frame(width: proxy.size.width * min(max(fraction, 0), 1))
                        .animation(.easeOut(duration: 0.35), value: fraction)
                }
            }
            .frame(height: UsageBar.continuousHeight * PanelMetrics.scale)
    }
}

/// A device's name and charge over a bar of it. Earphones have a bar for each side
/// in the same line, with the figure at its end, and only the case beside the name.
struct AccessoryRow: View {
    let device: AccessoryBattery

    var body: some View {
        VStack(alignment: .leading, spacing: Self.barSpacing) {
            HStack(spacing: 6) {
                Image(systemName: Self.symbol(device.category)).resizable().scaledToFit().padding(1)
                    .foregroundStyle(.primary.opacity(0.6))
                    .frame(width: Self.markSize, height: Self.markSize)
                Text(verbatim: device.name)
                    .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
                    .truncationMode(.middle)
                Spacer(minLength: 8)
                if device.isCharging {
                    Image(systemName: "bolt.fill")
                        .font(.system(size: DetailCardLayout.footnoteFontSize))
                        .foregroundStyle(.primary.opacity(0.6))
                }
                Group {
                    if let caseCharge = device.caseCharge {
                        Text(verbatim: Self.parts([caseCharge]))
                            .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .medium, design: .rounded))
                            .foregroundStyle(.primary.opacity(0.5))
                    }
                    if let own = device.ownCharge { figure(own, isLow: device.isLow) }
                }
                .monospacedDigit()
                .layoutPriority(1)
            }
            .frame(height: DetailCardLayout.rowTextLineHeight)
            if device.sides.isEmpty {
                ChargeBar(fraction: device.charge, ink: ink(isLow: device.isLow))
                    .padding(.leading, Self.markSize + 6)
            } else {
                HStack(spacing: 10 * PanelMetrics.scale) {
                    ForEach(device.sides, id: \.part) { side($0) }
                }
                .frame(height: DetailCardLayout.rowTextLineHeight)
                .padding(.leading, Self.markSize + 6)
            }
        }
        .lineLimit(1)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(device.name)
        .accessibilityValue(Self.spoken(device))
    }

    /// Every figure the row shows, in words.
    static func spoken(_ device: AccessoryBattery) -> String {
        ([device.ownCharge.map(SystemToolFigure.percent), device.parts.isEmpty ? nil : parts(device.parts),
          device.isCharging ? .localized("Charging") : nil] as [String?]).compactMap { $0 }.joined(separator: ", ")
    }

    /// L and R as on the earphones themselves, whatever the language.
    private func side(_ side: AccessoryBattery.PartCharge) -> some View {
        HStack(spacing: 4 * PanelMetrics.scale) {
            Text(verbatim: side.part == .left ? "L" : "R")
                .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .medium, design: .rounded))
                .foregroundStyle(.primary.opacity(0.5))
            ChargeBar(fraction: side.charge, ink: ink(isLow: side.isLow))
            // The width of the longest figure, so that both bars are as long.
            figure(1, isLow: false, size: DetailCardLayout.footnoteFontSize).hidden()
                .overlay(alignment: .trailing) { figure(side.charge, isLow: side.isLow, size: DetailCardLayout.footnoteFontSize) }
        }
        .frame(maxWidth: .infinity)
    }

    private func figure(_ charge: Double, isLow: Bool, size: CGFloat = DetailCardLayout.rowFontSize) -> some View {
        Text(verbatim: SystemToolFigure.percent(charge))
            .font(.system(size: size, weight: .medium, design: .rounded))
            .monospacedDigit()
            .foregroundStyle(ink(isLow: isLow))
            .fixedSize()
    }

    private func ink(isLow: Bool) -> AnyShapeStyle {
        isLow ? AnyShapeStyle(Color.pulseWarning) : AnyShapeStyle(.primary.opacity(0.9))
    }

    private static var barSpacing: CGFloat { 4 * PanelMetrics.scale }
    private static var markSize: CGFloat { DetailCardLayout.rowTextLineHeight }

    static func parts(_ parts: [AccessoryBattery.PartCharge]) -> String {
        parts.map { part in
            let charge = SystemToolFigure.percent(part.charge)
            return switch part.part {
            case .left: String.localized("Left \(charge)")
            case .right: String.localized("Right \(charge)")
            case .case: String.localized("Case \(charge)")
            }
        }
        .joined(separator: " · ")
    }

    static func symbol(_ category: String) -> String {
        let category = category.lowercased()
        let known = [("mouse", "computermouse"), ("keyboard", "keyboard"), ("trackpad", "rectangle.and.hand.point.up.left"),
                     ("head", "headphones"), ("ear", "headphones"), ("speaker", "hifispeaker"), ("game", "gamecontroller"),
                     ("pencil", "pencil"), ("watch", "applewatch"), ("phone", "iphone")]
        return known.first { category.contains($0.0) }?.1 ?? "dot.radiowaves.left.and.right"
    }
}

/// An app's own icon; a command has none and gets a terminal, so the names line up.
/// WindowServer, which draws every app's windows, is no command and gets a window.
private struct AppMark: View {
    let app: String?
    let isWindowServer: Bool

    var body: some View {
        Group {
            if let app {
                Image(nsImage: Self.icon(of: app)).resizable()
            } else {
                Image(systemName: isWindowServer ? "macwindow" : "terminal").resizable().scaledToFit().padding(1)
                    .foregroundStyle(.primary.opacity(0.6))
            }
        }
        .frame(width: DetailCardLayout.rowTextLineHeight, height: DetailCardLayout.rowTextLineHeight)
        .accessibilityHidden(true)
    }

    private static let icons = NSCache<NSString, NSImage>()

    /// From the running app, like its name (`SystemProbe.processes`), and from its
    /// file only where reading one never makes macOS ask. Kept, since the list is
    /// drawn again with every reading.
    private static func icon(of app: String) -> NSImage {
        if let known = icons.object(forKey: app as NSString) { return known }
        let running = NSWorkspace.shared.runningApplications.first { $0.bundleURL?.path == app }?.icon
        let isOpenToAll = app.hasPrefix("/Applications/") || app.hasPrefix("/System/")
        guard let icon = running ?? (isOpenToAll ? NSWorkspace.shared.icon(forFile: app) : nil) else {
            return NSWorkspace.shared.icon(for: .applicationBundle)
        }
        icons.setObject(icon, forKey: app as NSString)
        return icon
    }
}

extension PanelEdge {
    /// The side of a card its pointer is on.
    var pointerSide: Edge.Set {
        switch self {
        case .left: .leading
        case .right: .trailing
        case .top: .top
        case .bottom: .bottom
        }
    }
}

#Preview("Utilities") {
    let monitor = SystemMonitor()
    monitor.battery = .init(charge: 0.82, power: .charging, secondsLeft: 2400)
    monitor.cpu = 0.34
    monitor.memory = .init(used: 18 << 30, total: 32 << 30, pressure: .normal)
    monitor.show([.init(name: "Xcode", amount: 0.18), .init(name: "Safari", amount: 0.07)], for: .cpu)
    return HStack(alignment: .top, spacing: 24) {
        ForEach(SystemTool.allCases) { tool in
            DetailCardShell(edge: .right, pointerCenter: 60) { SystemToolCard(tool: tool, monitor: monitor) }
        }
    }
    .padding(40)
    .background(.gray)
}
