// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// One model's trends over the span the pane shows: output speed, the wait
/// for the first token, cache hit rate and tokens — a line each, by day, or
/// by hour over a day or two (`ModelSpendSummary.trend`).
///
/// **This Mac's records, not the provider's.** Speeds are timed from the
/// request to the end of its reply as the CLIs logged them; the first token is
/// Codex's own measure, or for Claude Code worked out from how long a reply's
/// opening thinking or tool call streamed (`UsageLedgerReader.ReplyClock`). A point with too
/// little behind it is skipped, never drawn as a zero: the line joins its
/// neighbours, and only measured points carry a dot.
struct ModelTrendCharts: View {
    let model: ModelSpendSummary

    var body: some View {
        SettingsGroup(String.localized("Trends")) {
            // Stacks, not a `Grid`: a `Divider` in a grid row is drawn across
            // its cell, a horizontal rule where the column break should be.
            VStack(spacing: 0) {
                HStack(spacing: 0) {
                    card(String.localized("Tokens/s"),
                         figure: model.averageSpeed.map { String.localized("Average \(Self.speed($0))") },
                         values: model.trend.map(\.tokensPerSecond), tint: .orange, format: Self.speed)
                    Divider()
                    card(String.localized("First token"),
                         figure: model.averageFirstToken.map { String.localized("Average \(Self.seconds($0))") },
                         values: model.trend.map(\.firstToken), tint: .purple, format: Self.seconds)
                }
                Divider()
                HStack(spacing: 0) {
                    card(String.localized("Cache hit rate"),
                         figure: model.cacheHitRate.map { String.localized("Average \(Self.percent($0))") },
                         values: model.trend.map(\.cacheHitRate), tint: .teal, format: Self.hoverPercent)
                    Divider()
                    card(String.localized("Usage"),
                         figure: String.localized("\(TokenCount.short(model.tokens)) tokens"),
                         values: model.trend.map { $0.tokens.map(Double.init) }, tint: .blue,
                         fromZero: true, format: Self.tokens)
                }
            }
        }
    }

    private func card(
        _ title: String,
        figure: String?,
        values: [Double?],
        tint: Color,
        fromZero: Bool = false,
        format: @escaping (Double) -> String
    ) -> some View {
        let dates = model.trend.map(\.start)
        let isHourly = model.trendIsHourly
        return VStack(alignment: .leading, spacing: 8) {
            Text(title)
                .font(.system(size: 13, weight: .semibold))
            Text(verbatim: figure ?? " ")
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .monospacedDigit()

            if values.contains(where: { $0 != nil }) {
                TrendLine(
                    values: values,
                    dates: dates,
                    isHourly: isHourly,
                    tint: tint,
                    fromZero: fromZero,
                    format: format
                )
                .frame(height: 90)
            } else {
                Text(localized: "Not enough data in this span.")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 90)
            }

            HStack {
                Text(verbatim: model.trend.first.map { label($0.start) } ?? "")
                Spacer(minLength: 0)
                Text(verbatim: model.trend.last.map { label($0.start) } ?? "")
            }
            .font(.system(size: 10))
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity, alignment: .topLeading)
    }

    private func label(_ date: Date) -> String {
        model.trendIsHourly
            ? date.formatted(.dateTime.hour().minute().locale(LocalizationSource.locale))
            : date.formatted(.dateTime.month(.abbreviated).day().locale(LocalizationSource.locale))
    }

    static func hoverTitle(_ date: Date, isHourly: Bool) -> String {
        guard isHourly else { return SpendFormat.chartDate(date) }
        let formatter = DateFormatter()
        formatter.locale = LocalizationSource.locale
        formatter.setLocalizedDateFormatFromTemplate("MMMdjmm")
        return formatter.string(from: date)
    }

    static func speed(_ value: Double) -> String { "\(TokenCount.speed(value)) tok/s" }
    static func seconds(_ value: TimeInterval) -> String {
        String.localized("\(value.formatted(.number.precision(.fractionLength(1)).locale(LocalizationSource.locale))) s")
    }
    static func percent(_ value: Double) -> String {
        value.formatted(.percent.precision(.fractionLength(0)).locale(LocalizationSource.locale))
    }
    static func hoverPercent(_ value: Double) -> String {
        value.formatted(.percent.precision(.fractionLength(0...1)).locale(LocalizationSource.locale))
    }
    static func tokens(_ value: Double) -> String {
        // The chart widens Int counts to Double. The largest Int rounds up
        // to 2^63, with the same abbreviated label but no exact Int conversion.
        if value == Double(Int.max) { return ChartTooltipCard.tokensText(Int.max) }
        guard let count = Int(exactly: value.rounded()), count >= 0 else { return "—" }
        return ChartTooltipCard.tokensText(count)
    }
}

/// A smooth line through the points that have a value, at their place along
/// the span. A point with none is skipped and the line joins its neighbours,
/// with a dot at every measured point so a joined stretch is not taken for
/// measured; a lone point is a dot alone.
///
/// **Scaled to the figures' own range**, padded a little, so a speed that
/// moves between 80 and 110 tok/s reads as moving — from zero it was a flat
/// line pressed against the top. `fromZero` keeps zero at the bottom, for the
/// tokens, where a quiet day is a real zero.
struct TrendLine: View {
    let values: [Double?]
    let dates: [Date]
    let isHourly: Bool
    let tint: Color
    var fromZero = false
    let format: (Double) -> String

    var body: some View {
        GeometryReader { proxy in
            let placed = Self.placedPoints(values: values, in: proxy.size, fromZero: fromZero)
            let points = placed.map(\.location)

            ZStack {
                Self.smooth(points)
                    .stroke(tint, style: StrokeStyle(lineWidth: 2, lineCap: .round, lineJoin: .round))
                if points.count < 40 {
                    ForEach(Array(points.enumerated()), id: \.offset) { _, point in
                        Circle().fill(tint).frame(width: 5, height: 5).position(point)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .overlay {
                ChartHoverOverlay(samples: placed.compactMap { entry in
                    guard dates.indices.contains(entry.index) else { return nil }
                    return ChartHoverOverlay.Sample(
                        x: entry.location.x,
                        y: entry.location.y,
                        title: ModelTrendCharts.hoverTitle(dates[entry.index], isHourly: isHourly),
                        value: format(entry.value),
                        tint: tint
                    )
                })
            }
        }
    }

    struct PlacedPoint: Equatable {
        let index: Int
        let value: Double
        let location: CGPoint
    }

    static func placedPoints(values: [Double?], in size: CGSize, fromZero: Bool) -> [PlacedPoint] {
        let measured = values.enumerated().compactMap { index, value in value.map { (index, $0) } }
        let range = Self.range(measured.map(\.1), fromZero: fromZero)
        let span = range.upperBound - range.lowerBound
        return measured.map { index, value in
            let point = CGPoint(
                x: values.count > 1 ? size.width * CGFloat(index) / CGFloat(values.count - 1) : size.width / 2,
                y: span > 0 ? size.height * (1 - CGFloat((value - range.lowerBound) / span)) : size.height / 2
            )
            return PlacedPoint(index: index, value: value, location: point)
        }
    }

    /// The figures' span with a tenth of it either side, or a band around a
    /// single value; zero at the bottom when asked.
    static func range(_ values: [Double], fromZero: Bool) -> ClosedRange<Double> {
        let low = values.min() ?? 0
        let high = values.max() ?? 1
        if fromZero { return 0...max(high * 1.1, .leastNonzeroMagnitude) }
        let pad = high > low ? (high - low) * 0.1 : max(abs(high) * 0.1, 0.01)
        return (low - pad)...(high + pad)
    }

    /// A monotone cubic through every point (Fritsch–Carlson): the curve
    /// passes through each measured figure and never rises or dips beyond
    /// its two neighbours, so it adds no peak the data does not have. A
    /// curve through the midpoints, tried first, missed the points it was
    /// drawn from and flattened every peak.
    static func smooth(_ points: [CGPoint]) -> Path {
        Path { path in
            guard let first = points.first else { return }
            path.move(to: first)
            let count = points.count
            guard count > 2 else {
                points.dropFirst().forEach { path.addLine(to: $0) }
                return
            }
            let slopes = (0..<(count - 1)).map { index -> CGFloat in
                let dx = points[index + 1].x - points[index].x
                return dx == 0 ? 0 : (points[index + 1].y - points[index].y) / dx
            }
            var tangents = [CGFloat](repeating: 0, count: count)
            tangents[0] = slopes[0]
            tangents[count - 1] = slopes[count - 2]
            for index in 1..<(count - 1) {
                tangents[index] = slopes[index - 1] * slopes[index] <= 0 ? 0 : (slopes[index - 1] + slopes[index]) / 2
            }
            for index in 0..<(count - 1) where slopes[index] == 0 {
                tangents[index] = 0
                tangents[index + 1] = 0
            }
            for index in 0..<(count - 1) where slopes[index] != 0 {
                let a = tangents[index] / slopes[index]
                let b = tangents[index + 1] / slopes[index]
                let length = a * a + b * b
                if length > 9 {
                    let scale = 3 / length.squareRoot()
                    tangents[index] = scale * a * slopes[index]
                    tangents[index + 1] = scale * b * slopes[index]
                }
            }
            for index in 0..<(count - 1) {
                let start = points[index], end = points[index + 1]
                let third = (end.x - start.x) / 3
                path.addCurve(
                    to: end,
                    control1: CGPoint(x: start.x + third, y: start.y + tangents[index] * third),
                    control2: CGPoint(x: end.x - third, y: end.y - tangents[index + 1] * third)
                )
            }
        }
    }
}
