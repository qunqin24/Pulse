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
        case .memory:
            let level: Level = switch monitor.memory?.pressure {
            case .critical: .warning
            case .high: .caution
            case .normal, nil: .calm
            }
            self.init(fraction: monitor.memory?.fraction, level: level, symbol: .memoryStick)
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
    let isVertical: Bool

    var body: some View {
        Capsule()
            .fill(Color.primary.opacity(0.3))
            .frame(width: (isVertical ? 24 : 1.5) * PanelMetrics.scale, height: (isVertical ? 1.5 : 24) * PanelMetrics.scale)
            .accessibilityHidden(true)
    }
}

/// How high each kind of card was last laid out, a service's and a tool's.
///
/// **Kept apart.** Coming back to a card that is still fading out, SwiftUI takes
/// the leaving view up again and does not report its height a second time. With
/// one height for both, a tool's short card was placed by the service's tall one
/// and hung by the rail's top, away from its ring (2026-12-28).
struct CardHeights: Equatable {
    enum Kind { case account, tool }

    private var measured: [Kind: CGFloat] = [:]

    subscript(kind: Kind) -> CGFloat {
        get { measured[kind] ?? DetailCardLayout.estimatedHeight }
        set { measured[kind] = newValue }
    }
}

extension View {
    func measured(as kind: CardHeights.Kind, in heights: Binding<CardHeights>) -> some View {
        background(
            GeometryReader { proxy in
                Color.clear.onChange(of: proxy.size.height, initial: true) { _, height in
                    heights.wrappedValue[kind] = height
                }
            }
        )
    }
}

/// A tool's card: the figure again, and what is behind it.
struct SystemToolCard: View {
    let tool: SystemTool
    let monitor: SystemMonitor
    let edge: PanelEdge
    var usesGlass = false
    let pointerCenter: CGFloat

    var body: some View {
        let figure = SystemToolFigure(tool, in: monitor)
        VStack(alignment: .leading, spacing: DetailCardLayout.contentSpacing) {
            HStack(spacing: 8) {
                SystemToolMark(figure: figure, size: DetailCardLayout.headerIconSize)
                Text(verbatim: tool.title)
                    .font(.system(size: DetailCardLayout.titleFontSize, weight: .semibold, design: .rounded))
                Spacer(minLength: 0)
                Text(verbatim: figure.text)
                    .font(.system(size: DetailCardLayout.titleFontSize, weight: .semibold, design: .rounded))
                    .monospacedDigit()
                    .foregroundStyle(figure.ink)
            }
            .lineLimit(1)
            .frame(height: DetailCardLayout.headerHeight)

            Capsule(style: .continuous)
                .fill(Color.primary.opacity(0.18))
                .overlay(alignment: .leading) {
                    GeometryReader { proxy in
                        Capsule(style: .continuous)
                            .fill(figure.ink)
                            .frame(width: proxy.size.width * min(max(figure.fraction ?? 0, 0), 1))
                            .animation(.easeOut(duration: 0.35), value: figure.fraction)
                    }
                }
                .frame(height: UsageBar.continuousHeight * PanelMetrics.scale)

            let rows = rows
            if !rows.isEmpty {
                VStack(alignment: .leading, spacing: DetailCardLayout.rowInternalSpacing) {
                    ForEach(rows, id: \.title) { ValueRow(title: $0.title, value: $0.value) }
                }
            }

            if tool != .battery { apps }
        }
        .padding(DetailCardLayout.padding)
        .frame(width: DetailCardLayout.width)
        .padding(edge.pointerSide, DetailCardLayout.pointerWidth)
        .mask { bubble }
        .background(LiquidBubbleSurface(bubble: bubble, usesGlass: usesGlass))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(tool.title)
    }

    private var rows: [(title: String, value: String)] {
        switch tool {
        case .battery: Self.batteryRows(monitor.battery)
        case .cpu: []
        case .memory: Self.memoryRows(monitor.memory)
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

    static func memoryRows(_ memory: MemoryReading?) -> [(title: String, value: String)] {
        guard let memory else { return [] }
        let pressure: String = switch memory.pressure {
        case .normal: .localized("Normal")
        case .high: .localized("High")
        case .critical: .localized("Critical")
        }
        return [
            (.localized("In use"), "\(bytes(memory.used)) / \(bytes(memory.total))"),
            (.localized("Memory pressure"), pressure),
        ]
    }

    static func bytes(_ count: UInt64) -> String {
        Int64(clamping: count).formatted(.byteCount(style: .memory).locale(LocalizationSource.locale))
    }

    /// The room for a full list from the start, so the card does not grow
    /// under the pointer as the names come in.
    private var apps: some View {
        VStack(alignment: .leading, spacing: DetailCardLayout.rowInternalSpacing) {
            Text(localized: "Using the most")
                .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .medium, design: .rounded))
                .foregroundStyle(.primary.opacity(0.5))
                .frame(height: DetailCardLayout.footnoteHeight)
            if let apps = monitor.apps(for: tool) {
                ForEach(apps) { app in
                    ValueRow(title: app.name, value: tool == .cpu ? SystemToolFigure.percent(app.amount)
                        : Self.bytes(UInt64(app.amount)))
                        .frame(height: DetailCardLayout.rowTextLineHeight)
                }
            } else {
                Text(localized: "Reading…")
                    .font(.system(size: DetailCardLayout.rowFontSize, design: .rounded))
                    .foregroundStyle(.primary.opacity(0.5))
            }
        }
        .frame(height: DetailCardLayout.footnoteHeight + CGFloat(SystemMonitor.shownApps)
            * (DetailCardLayout.rowTextLineHeight + DetailCardLayout.rowInternalSpacing), alignment: .top)
    }

    private var bubble: UsageBubbleShape {
        UsageBubbleShape(edge: edge, pointerCenter: pointerCenter, cornerRadius: DetailCardLayout.cornerRadius,
                         pointerWidth: DetailCardLayout.pointerWidth, pointerHeight: DetailCardLayout.pointerHeight)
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
            SystemToolCard(tool: tool, monitor: monitor, edge: .right, pointerCenter: 60)
        }
    }
    .padding(40)
    .background(.gray)
}
