// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// Draws a quota-percentage series over `[0%, 100%]`, broken across cycle
/// resets so a turned-over limit never draws a false diagonal between cycles.
///
/// Shared by the floating detail card (static, scaled by `PanelMetrics`) and
/// the Settings pane (interactive, paired with `ChartHoverOverlay`).
struct QuotaCurvePlot: View {
    let series: QuotaHistory.Series
    let showsRemaining: Bool
    let accent: Color
    var lineWidth: CGFloat = 1.5
    var gridSteps: [Double] = [0, 0.5, 1]
    var gridOpacity: Double = 0.12

    /// Room around the plot so stroke caps and endpoint dots are never clipped.
    static func inset(for lineWidth: CGFloat) -> CGFloat {
        max(lineWidth * 2.2, 3)
    }

    var inset: CGFloat { Self.inset(for: lineWidth) }

    var body: some View {
        Canvas { context, size in
            let plotWidth = max(size.width - inset * 2, 1)
            let plotHeight = max(size.height - inset * 2, 1)

            for step in gridSteps {
                let clamped = min(max(step, 0), 1)
                let y = inset + plotHeight * CGFloat(1 - clamped)
                var rule = Path()
                rule.move(to: CGPoint(x: inset, y: y))
                rule.addLine(to: CGPoint(x: inset + plotWidth, y: y))
                context.stroke(
                    rule,
                    with: .color(.primary.opacity(gridOpacity)),
                    style: StrokeStyle(lineWidth: 0.75, dash: step == 0 ? [] : [3, 3])
                )
            }

            guard let domain = series.domain, domain.upperBound > domain.lowerBound else { return }
            let baselineY = inset + plotHeight

            for segment in series.segments {
                let locations = segment.compactMap {
                    Self.location(
                        of: $0,
                        in: domain,
                        size: size,
                        inset: inset,
                        showsRemaining: showsRemaining
                    )
                }
                guard !locations.isEmpty else { continue }

                if locations.count >= 2, let first = locations.first, let last = locations.last {
                    var area = Path()
                    area.move(to: CGPoint(x: first.x, y: baselineY))
                    for point in locations {
                        area.addLine(to: point)
                    }
                    area.addLine(to: CGPoint(x: last.x, y: baselineY))
                    area.closeSubpath()

                    context.fill(
                        area,
                        with: .linearGradient(
                            Gradient(colors: [accent.opacity(0.22), accent.opacity(0.03)]),
                            startPoint: CGPoint(x: first.x, y: inset),
                            endPoint: CGPoint(x: first.x, y: baselineY)
                        )
                    )

                    var stroke = Path()
                    stroke.addLines(locations)
                    context.stroke(
                        stroke,
                        with: .color(accent),
                        style: StrokeStyle(lineWidth: lineWidth, lineCap: .round, lineJoin: .round)
                    )
                } else if let lone = locations.first {
                    let dot = lineWidth * 2.0
                    let rect = CGRect(x: lone.x - dot / 2, y: lone.y - dot / 2, width: dot, height: dot)
                    context.fill(Path(ellipseIn: rect), with: .color(accent.opacity(0.85)))
                }
            }

            if let latest = series.latest,
               let end = Self.location(
                   of: latest,
                   in: domain,
                   size: size,
                   inset: inset,
                   showsRemaining: showsRemaining
               ) {
                let diameter = lineWidth * 2.6
                let rect = CGRect(x: end.x - diameter / 2, y: end.y - diameter / 2, width: diameter, height: diameter)
                context.fill(Path(ellipseIn: rect), with: .color(accent))
            }
        }
    }

    static func location(
        of point: QuotaHistory.Point,
        in domain: ClosedRange<Date>,
        size: CGSize,
        inset: CGFloat,
        showsRemaining: Bool
    ) -> CGPoint? {
        let span = domain.upperBound.timeIntervalSince(domain.lowerBound)
        guard span > 0, size.width > 0, size.height > 0 else { return nil }
        let width = max(size.width - inset * 2, 1)
        let height = max(size.height - inset * 2, 1)
        let xProgress = min(max(point.at.timeIntervalSince(domain.lowerBound) / span, 0), 1)
        let yProgress = point.displayFraction(remaining: showsRemaining)
        return CGPoint(
            x: inset + width * CGFloat(xProgress),
            y: inset + height * CGFloat(1 - yProgress)
        )
    }

    static func timeText(_ date: Date) -> String {
        let formatter = DateFormatter()
        formatter.locale = LocalizationSource.locale
        formatter.setLocalizedDateFormatFromTemplate(
            Calendar.current.isDateInToday(date) ? "jmm" : "MMMdjmm"
        )
        return formatter.string(from: date)
    }

    static func axisTime(_ date: Date, span: QuotaCurveSpan) -> String {
        let formatter = DateFormatter()
        formatter.locale = LocalizationSource.locale
        switch span {
        case .currentWindow, .day:
            formatter.setLocalizedDateFormatFromTemplate(
                Calendar.current.isDateInToday(date) ? "jmm" : "MMMdjmm"
            )
        case .week:
            formatter.setLocalizedDateFormatFromTemplate("MMMd")
        }
        return formatter.string(from: date)
    }

    static func accessibilitySummary(of series: QuotaHistory.Series, showsRemaining: Bool) -> String {
        guard let activeSegment = series.segments.last,
              let first = activeSegment.first,
              let last = activeSegment.last else {
            return String.localized("Waiting for another reading…")
        }
        let endFigure = last.percentText(remaining: showsRemaining)
        guard activeSegment.count >= 2, last.at > first.at else {
            return showsRemaining
                ? .localized("\(endFigure) Left")
                : .localized("\(endFigure) Used")
        }
        let startFigure = first.percentText(remaining: showsRemaining)
        return showsRemaining
            ? .localized("From \(startFigure) left to \(endFigure) left.")
            : .localized("From \(startFigure) used to \(endFigure) used.")
    }
}
