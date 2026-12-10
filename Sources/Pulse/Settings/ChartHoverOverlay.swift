// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// Immediate inspection for the Settings charts. The whole plot is a target,
/// including the space above a short bar and the gaps between bars.
///
/// This belongs to the activating Settings window, not the non-key rail panel.
/// The caller supplies the actual bar centres so capped and uncapped bars pick
/// the same datum they draw, without a second copy of their spacing rules.
struct ChartHoverOverlay: View {
    struct Sample: Equatable {
        let x: CGFloat
        var y: CGFloat? = nil
        private enum Readout: Equatable {
            case text(String, String)
            case quota(QuotaHistory.Point, remaining: Bool)
        }

        private let readout: Readout
        var tint: Color? = nil

        @MainActor var labels: (title: String, value: String) {
            switch readout {
            case let .text(title, value):
                return (title, value)
            case let .quota(point, remaining):
                let percent = point.percentText(remaining: remaining)
                let value = remaining
                    ? String.localized("\(percent) Left")
                    : String.localized("\(percent) Used")
                return (QuotaCurvePlot.timeText(point.at), value)
            }
        }

        init(x: CGFloat, y: CGFloat? = nil, title: String, value: String, tint: Color? = nil) {
            self.x = x
            self.y = y
            self.tint = tint
            readout = .text(title, value)
        }

        init(location: CGPoint, quota: QuotaHistory.Point, remaining: Bool, tint: Color) {
            x = location.x
            y = location.y
            self.tint = tint
            readout = .quota(quota, remaining: remaining)
        }

        init(x: CGFloat, title: String, tokens: Int) {
            self.init(x: x, title: title, value: ChartTooltipCard.tokensText(tokens))
        }
    }

    let samples: [Sample]
    @State private var hoveredIndex: Int?

    var body: some View {
        GeometryReader { proxy in
            ZStack(alignment: .topLeading) {
                Color.clear

                if let index = hoveredIndex, samples.indices.contains(index) {
                    let sample = samples[index]

                    Group {
                        Rectangle()
                            .fill(.secondary.opacity(0.35))
                            .frame(width: 1)
                            .offset(x: sample.x - 0.5)

                        if let y = sample.y {
                            Circle()
                                .fill(sample.tint ?? .accentColor)
                                .frame(width: 8, height: 8)
                                .overlay {
                                    Circle().strokeBorder(.background, lineWidth: 1.5)
                                }
                                .position(x: sample.x, y: y)
                        } else {
                            Circle()
                                .fill(sample.tint.map(AnyShapeStyle.init) ?? AnyShapeStyle(.tint))
                                .frame(width: 4, height: 4)
                                .position(x: sample.x, y: max(proxy.size.height - 2, 2))
                        }

                        TooltipPlacement(anchorX: sample.x) {
                            let labels = sample.labels
                            ChartTooltipCard(title: labels.title, value: labels.value)
                        }
                    }
                    // A tooltip must not become a new hover target under the
                    // pointer, or interfere with scrolling the containing pane.
                    .allowsHitTesting(false)
                }
            }
            .frame(width: proxy.size.width, height: proxy.size.height)
            .contentShape(.rect)
            .onContinuousHover { phase in
                let index: Int?
                switch phase {
                case .active(let location):
                    index = selection(at: location, in: proxy.size)
                case .ended:
                    index = nil
                }
                // Moving within a column need not redraw or move its tooltip.
                if hoveredIndex != index { hoveredIndex = index }
            }
        }
        .accessibilityHidden(true)
        .onChange(of: samples) { _, _ in hoveredIndex = nil }
        .onDisappear { hoveredIndex = nil }
    }

    private func selection(at point: CGPoint, in size: CGSize) -> Int? {
        guard size.width > 0, size.height > 0,
              point.x >= 0, point.x <= size.width,
              point.y >= 0, point.y <= size.height else { return nil }
        return samples.indices.min {
            abs(samples[$0].x - point.x) < abs(samples[$1].x - point.x)
        }
    }

    /// Fit the label beside the selected column, flip at the right edge, and
    /// clamp inside the plot. A Layout measures the real localized text rather
    /// than guessing a width or writing measurement back into view state.
    /// Keeping it inside the plot also avoids the Settings card's clipping.
    private struct TooltipPlacement: Layout {
        let anchorX: CGFloat

        func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
            proposal.replacingUnspecifiedDimensions()
        }

        func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
            guard let tooltip = subviews.first else { return }
            let size = tooltip.sizeThatFits(ProposedViewSize(width: bounds.width, height: nil))
            let gap: CGFloat = 10
            let preferredX = anchorX + gap + size.width <= bounds.width
                ? anchorX + gap
                : anchorX - gap - size.width
            let x = min(max(preferredX, 0), max(bounds.width - size.width, 0))
            tooltip.place(
                at: CGPoint(x: bounds.minX + x, y: bounds.minY),
                anchor: .topLeading,
                proposal: ProposedViewSize(size)
            )
        }
    }
}

/// The read-out card every Settings chart shows: a caption (the date, hour or
/// week) over a figure — a token count, or an extension's metric. Shared so
/// the activity grid, which positions its own card beside a cell, reads
/// exactly like the bar charts' hover.
struct ChartTooltipCard: View {
    let title: String
    let value: String

    init(title: String, value: String) {
        self.title = title
        self.value = value
    }

    init(title: String, tokens: Int) {
        self.init(title: title, value: Self.tokensText(tokens))
    }

    nonisolated static func tokensText(_ tokens: Int) -> String {
        String.localized("\(TokenCount.short(tokens)) tokens")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title)
                .font(.system(size: 10))
                .foregroundStyle(.secondary)
            Text(verbatim: value)
                .font(.system(size: 12, weight: .semibold))
                .monospacedDigit()
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(.regularMaterial, in: .rect(cornerRadius: 6))
        .overlay {
            RoundedRectangle(cornerRadius: 6)
                .strokeBorder(.separator.opacity(0.6), lineWidth: 0.5)
        }
        .shadow(color: .black.opacity(0.12), radius: 3, y: 1)
    }
}
