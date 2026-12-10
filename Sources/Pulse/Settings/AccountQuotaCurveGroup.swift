// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// Interactive quota-usage curve for one account in Settings (#138): picks any
/// reported limit window, switches between the active cycle, 24 hours and
/// 7 days, and reads out each observed sample on hover.
struct AccountQuotaCurveGroup: View {
    let account: AccountKey
    let store: UsageStore
    let settings: AppSettings
    /// Optional override for previews and tests; the pane reads `store`.
    var reading: ProviderUsage? = nil

    var body: some View {
        let usage = reading ?? store.usage(for: account)
        let span = settings.quotaCurveSpan(for: account)
        if settings.isEnabled(account), !usage.windows.isEmpty,
           let window = settings.resolvedQuotaCurveWindow(in: usage) {
            let series = store.quotaHistory.series(
                for: account,
                window: window,
                span: span,
                scope: usage.sourceScope,
                requiresScopeMatch: usage.requiresScopeMatch
            )

            VStack(alignment: .leading, spacing: 8) {
                HStack(alignment: .firstTextBaseline, spacing: 12) {
                    Text(localized: "Usage curve")
                        .font(.system(size: 13, weight: .semibold))
                        .foregroundStyle(.primary)
                        .padding(.leading, 4)

                    Spacer(minLength: 8)

                    Picker("", selection: spanBinding) {
                        ForEach(QuotaCurveSpan.allCases) { option in
                            Text(option.title).tag(option)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                    .accessibilityLabel(String.localized("Usage curve"))
                }

                SettingsGroup {
                    if usage.windows.count > 1 {
                        SettingsRow(String.localized("Limit")) {
                            Picker("", selection: windowBinding(current: window.id)) {
                                ForEach(usage.windows) { item in
                                    Text(verbatim: item.name).tag(item.id)
                                }
                            }
                            .pickerStyle(.menu)
                            .labelsHidden()
                            .accessibilityLabel(String.localized("Limit"))
                            .frame(maxWidth: SettingsLayout.controlWidth, alignment: .trailing)
                        }
                        SettingsRowDivider()
                    }

                    QuotaCurveDetailChart(
                        window: window,
                        namesWindow: usage.windows.count == 1,
                        series: series,
                        span: span,
                        showsRemaining: settings.showsRemaining,
                        warningAt: settings.warningThreshold.fraction
                    )
                    .padding(.horizontal, 14)
                    .padding(.vertical, 13)
                }
            }
        }
    }

    private var spanBinding: Binding<QuotaCurveSpan> {
        Binding(
            get: { settings.quotaCurveSpan(for: account) },
            set: { settings.setQuotaCurveSpan($0, for: account) }
        )
    }

    private func windowBinding(current: String) -> Binding<String> {
        Binding(
            get: { current },
            set: { settings.setQuotaCurveWindow($0, for: account) }
        )
    }
}

private struct QuotaCurveDetailChart: View {
    let window: UsageWindow
    let namesWindow: Bool
    let series: QuotaHistory.Series
    let span: QuotaCurveSpan
    let showsRemaining: Bool
    let warningAt: Double

    private static let plotHeight: CGFloat = 132
    private static let lineWidth: CGFloat = 1.75
    private static let yAxisWidth: CGFloat = 34
    private static let yAxisGap: CGFloat = 8
    private static let gridSteps: [Double] = [0, 0.25, 0.5, 0.75, 1]

    private var currentFigure: String {
        let percent = window.percentText(remaining: showsRemaining)
        return showsRemaining ? .localized("\(percent) Left") : .localized("\(percent) Used")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            summaryHeader

            if series.isDrawable, let domain = series.domain {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(alignment: .top, spacing: Self.yAxisGap) {
                        yAxisLabels

                        GeometryReader { proxy in
                            let plot = QuotaCurvePlot(
                                series: series,
                                showsRemaining: showsRemaining,
                                accent: window.tint(warningAt: warningAt),
                                lineWidth: Self.lineWidth,
                                gridSteps: Self.gridSteps,
                                gridOpacity: 0.12
                            )
                            plot
                                .overlay {
                                    ChartHoverOverlay(
                                        samples: hoverSamples(
                                            in: domain,
                                            size: proxy.size,
                                            inset: plot.inset
                                        )
                                    )
                                }
                        }
                        .frame(height: Self.plotHeight)
                    }

                    xAxisLabels(for: domain)
                        .padding(.leading, Self.yAxisWidth + Self.yAxisGap)
                }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(window.name)
                .accessibilityValue(QuotaCurvePlot.accessibilitySummary(of: series, showsRemaining: showsRemaining))
            } else {
                Text(localized: "At least two readings are needed to draw a curve.")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 72, alignment: .center)
            }
        }
    }

    private var summaryHeader: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            if namesWindow {
                Text(verbatim: window.name)
                    .font(.system(size: 13))
                    .foregroundStyle(.primary)
                    .lineLimit(1)
            } else if series.segments.count == 1, let first = series.first, series.isDrawable {
                let startPercent = first.percentText(remaining: showsRemaining)
                let startLabel = showsRemaining
                    ? String.localized("Started at \(startPercent) left")
                    : String.localized("Started at \(startPercent) used")
                Text(verbatim: startLabel)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }

            Spacer(minLength: 8)

            Text(verbatim: currentFigure)
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(UsageTint.isSpent(window) ? Color.pulseExhausted : .primary)
                .monospacedDigit()
        }
    }

    private var yAxisLabels: some View {
        let inset = QuotaCurvePlot.inset(for: Self.lineWidth)
        let inner = max(Self.plotHeight - inset * 2, 1)
        return ZStack(alignment: .topTrailing) {
            ForEach([100, 75, 50, 25, 0], id: \.self) { tick in
                let ratio = CGFloat(tick) / 100
                let y = inset + inner * (1 - ratio)
                Text(verbatim: "\(tick)%")
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                    .frame(width: Self.yAxisWidth, alignment: .trailing)
                    .position(x: Self.yAxisWidth / 2, y: y)
            }
        }
        .frame(width: Self.yAxisWidth, height: Self.plotHeight)
        .accessibilityHidden(true)
    }

    private func xAxisLabels(for domain: ClosedRange<Date>) -> some View {
        let ticks = Self.xTicks(for: domain, span: span)
        return HStack(spacing: 0) {
            ForEach(Array(ticks.enumerated()), id: \.offset) { index, date in
                if index > 0 { Spacer(minLength: 6) }
                Text(verbatim: QuotaCurvePlot.axisTime(date, span: span))
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
                    .lineLimit(1)
            }
        }
        .accessibilityHidden(true)
    }

    private func hoverSamples(
        in domain: ClosedRange<Date>,
        size: CGSize,
        inset: CGFloat
    ) -> [ChartHoverOverlay.Sample] {
        let accent = window.tint(warningAt: warningAt)
        return series.points.compactMap { point in
            guard let location = QuotaCurvePlot.location(
                of: point,
                in: domain,
                size: size,
                inset: inset,
                showsRemaining: showsRemaining
            ) else { return nil }
            return ChartHoverOverlay.Sample(
                location: location,
                quota: point,
                remaining: showsRemaining,
                tint: accent
            )
        }
    }

    private static func xTicks(for domain: ClosedRange<Date>, span: QuotaCurveSpan) -> [Date] {
        let total = domain.upperBound.timeIntervalSince(domain.lowerBound)
        guard total > 0 else { return [domain.lowerBound] }
        let count: Int = switch span {
        case .currentWindow:
            total >= 2 * 3_600 ? 4 : 2
        case .day, .week:
            4
        }
        guard count > 1 else { return [domain.lowerBound, domain.upperBound] }
        return (0..<count).map { step in
            domain.lowerBound.addingTimeInterval(total * Double(step) / Double(count - 1))
        }
    }
}

#Preview("Account quota curve") {
    let settings = AppSettings()
    let store = UsageStore(settings: settings)
    AccountQuotaCurveGroup(
        account: AccountKey(.claudeCode),
        store: store,
        settings: settings,
        reading: ProviderUsage(
            account: AccountKey(.claudeCode),
            windows: [
                UsageWindow(id: "fiveHour", kind: .fiveHour, scope: nil, usedFraction: 0.58, windowSeconds: 18_000, resetsAt: Date().addingTimeInterval(3_600)),
                UsageWindow(id: "weekly", kind: .weekly, scope: nil, usedFraction: 0.24, windowSeconds: 604_800, resetsAt: Date().addingTimeInterval(86_400)),
            ],
            observedAt: Date(),
            state: .live,
            plan: "Max",
            creditBalance: nil
        )
    )
    .padding(20)
    .frame(width: 600)
}
