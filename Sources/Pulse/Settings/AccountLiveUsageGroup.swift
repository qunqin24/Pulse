// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// An account's Current usage card: when it was last read, each limit's
/// figure and reset, and, where the provider reports one, how the week splits
/// between its products.
struct AccountLiveUsageGroup: View {
    let account: AccountKey
    let store: UsageStore
    let settings: AppSettings
    /// A reading to draw instead of the store's, for a preview or a rendered
    /// picture; the pane always reads its own.
    var reading: ProviderUsage? = nil

    var body: some View {
        let usage = reading ?? store.usage(for: account)

        return SettingsGroup(String.localized("Current usage")) {
            if !settings.isEnabled(account) {
                SettingsRow(
                    String.localized("Not shown"),
                    subtitle: String.localized("Enable a service in its settings to start monitoring.")
                ) {
                    EmptyView()
                }
            } else {
                // Says how current these figures are, and offers to make them
                // current. The rail has the same on a ring click, but nobody
                // reading a settings pane should have to go and find it there.
                SettingsRow(String.localized("Last read")) {
                    HStack(spacing: 10) {
                        // `Text`'s relative style keeps counting on its own. A
                        // string worked out once said "just now" for the whole
                        // half hour until something else redrew the view.
                        if let observed = usage.observedAt {
                            Text(observed, style: .relative)
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                                // Every other date in the app is pinned to the
                                // language chosen in Settings; this one formats
                                // with the environment's locale, which follows the
                                // system. Without this, an English Pulse on a
                                // Chinese Mac prints "4分钟" beside "Refresh".
                                .environment(\.locale, LocalizationSource.locale)
                        } else {
                            Text(localized: "Not yet")
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                        }

                        Button(String.localized("Refresh")) { store.refresh(account) }
                            // Any pass, not just this account.provider's: during a
                            // background one the press would only queue, with
                            // nothing on screen to say so.
                            .disabled(store.isRefreshing)
                    }
                }

                SettingsRowDivider()

                if usage.windows.isEmpty {
                    SettingsRow(
                        String.localized("No reading"),
                        subtitle: {
                            if case .unavailable(let reason) = usage.state { return reason.message }
                            return nil
                        }()
                    ) {
                        EmptyView()
                    }
                } else {
                    ForEach(Array(usage.windows.enumerated()), id: \.element.id) { index, window in
                        if index > 0 { SettingsRowDivider() }

                        // The panel card's row, at Settings' size: the bar,
                        // then what is left or used and when it resets.
                        SettingsRow(window.name, controlBelow: true) {
                            LimitBarRow(
                                window: window,
                                showsRemaining: settings.showsRemaining,
                                reset: resetText(window),
                                warningAt: settings.warningThreshold.fraction,
                                style: settings.usageBarStyle
                            )
                        }
                    }
                }

                if let share = Self.visibleShare(of: usage, at: Date()) {
                    SettingsRowDivider()
                    ProductShareRow(share: share)
                }

                if let plan = usage.plan {
                    SettingsRowDivider()
                    SettingsRow(String.localized("Plan")) {
                        Text(plan)
                            .font(.system(size: 13))
                            .foregroundStyle(.secondary)
                    }
                }

                if let credit = usage.creditBalance {
                    SettingsRowDivider()
                    SettingsRow(String.localized("Credit balance")) {
                        Text(credit)
                            .font(.system(size: 13))
                            .foregroundStyle(.secondary)
                    }
                }
            }
        }
    }

    /// The split, unless the week it describes is over: once the weekly limit
    /// has reset, last week's shares beside this week's figure would describe
    /// a different week.
    nonisolated static func visibleShare(of usage: ProviderUsage, at now: Date) -> ProductShare? {
        guard let share = usage.productShare else { return nil }
        let week = usage.windows.first { $0.kind == .weekly && $0.scope == nil }
        if let resets = week?.resetsAt, resets <= now { return nil }
        return share
    }

    private func resetText(_ window: UsageWindow) -> String? {
        // **The same rule as `UsageDetailCard.resetText`, and it has to be
        // stated in both places.** `windowSeconds` is sometimes a sort key
        // rather than a measurement, and printing one here put a figure nobody
        // reported under a heading that reads like a reported one — with the
        // panel's own card, an inch away, deliberately saying nothing.
        guard let resets = window.resetsAt else {
            return window.reportsLength ? window.lengthText : nil
        }
        let formatter = DateFormatter()
        formatter.locale = LocalizationSource.locale
        formatter.setLocalizedDateFormatFromTemplate(
            Calendar.current.isDateInToday(resets) ? "jmm" : "MMMdjmm"
        )
        return String.localized("Resets \(formatter.string(from: resets))")
    }
}

/// One limit as the panel's card draws it (`ProgressMetricRow`): the bar in
/// the rail's style and colour, then "88% Left" or "12% Used" — the word
/// follows the figure, as there — and the reset, dimmer, on the right.
private struct LimitBarRow: View {
    let window: UsageWindow
    let showsRemaining: Bool
    let reset: String?
    let warningAt: Double
    let style: UsageBarStyle

    /// Settings' rows are wider and their text larger than the card's, so the
    /// bar is drawn larger too: the card's proportions, not its sizes.
    private static let scale: CGFloat = 1.3

    private var figure: String {
        let percent = window.percentText(remaining: showsRemaining)
        return showsRemaining ? .localized("\(percent) Left") : .localized("\(percent) Used")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            UsageBar(
                fraction: showsRemaining ? window.remainingFraction : window.usedFraction,
                accent: window.tint(warningAt: warningAt),
                track: Color.primary.opacity(0.12),
                style: style,
                scale: Self.scale
            )
            .frame(height: (style == .segmented ? UsageBar.segmentedHeight : UsageBar.continuousHeight) * Self.scale)

            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(verbatim: figure)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(UsageTint.isSpent(window) ? Color.pulseExhausted : .primary)
                    .monospacedDigit()
                    .fixedSize()
                Spacer(minLength: 0)
                if let reset {
                    Text(verbatim: reset)
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(window.name)
        .accessibilityValue([figure, reset].compactMap { $0 }.joined(separator: ". "))
    }
}

/// "Share of this week's usage", what it is, and the split drawn as one bar
/// cut into the products, with a legend under it (2026-12-03, the user's
/// call; it was text alone before).
///
/// **It must not read as a limit.** A limit's bar is a fraction of a track
/// in the usage colours; this one is the whole week, every segment in a
/// product colour that is never green, amber or red, under a heading that
/// names the week. Each segment is its share of the full
/// width; shares that add up to less than 100 (a product past the fourth is
/// left out) leave the rest as bare track rather than stretching the others.
struct ProductShareRow: View {
    let share: ProductShare

    var body: some View {
        SettingsRow(
            String.localized("Share of this week's usage"),
            subtitle: String.localized("As Anthropic reports it. Together the shares make up the whole week."),
            controlBelow: true
        ) {
            VStack(alignment: .leading, spacing: 10) {
                ProductShareBar(rows: share.rows)
                    .frame(height: ProductShareBar.height)
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 18) { legend }
                    VStack(alignment: .leading, spacing: 5) { legend }
                }
            }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel(String.localized("Share of this week's usage"))
            .accessibilityValue(share.rows.map { "\($0.name) \(Self.percent($0.percent))" }.joined(separator: ", "))
        }
    }

    /// By position: nothing stops two products sharing a name.
    private var legend: some View {
        ForEach(Array(share.rows.enumerated()), id: \.offset) { index, row in
            HStack(spacing: 6) {
                RoundedRectangle(cornerRadius: 2, style: .continuous)
                    .fill(ProductShareInk.color(index))
                    .frame(width: 9, height: 9)
                Text(verbatim: row.name)
                    .font(.system(size: 12))
                    .lineLimit(1)
                Text(verbatim: Self.percent(row.percent))
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .monospacedDigit()
            }
            .fixedSize()
        }
    }

    /// Whole percentages, as the provider reports them; a share too small to
    /// round to one is "<1%", never a 0% it did not report.
    static func percent(_ value: Double) -> String {
        let rounded = Int(value.rounded())
        return rounded == 0 ? "<1%" : "\(rounded)%"
    }
}

/// The split as one bar: a segment per product, in legend order, with a 2pt
/// gap between segments so neighbours stay apart without relying on colour.
struct ProductShareBar: View {
    let rows: [ProductShare.Row]

    static let height: CGFloat = 10
    private static let gap: CGFloat = 2
    /// A share too small to see still gets a sliver, so the legend's entry
    /// has something in the bar to match.
    private static let minimumSegment: CGFloat = 3

    var body: some View {
        GeometryReader { proxy in
            let widths = Self.widths(rows.map(\.percent), in: proxy.size.width)
            ZStack(alignment: .leading) {
                Capsule(style: .continuous).fill(Color.primary.opacity(0.08))
                HStack(spacing: Self.gap) {
                    ForEach(Array(widths.enumerated()), id: \.offset) { index, width in
                        RoundedRectangle(cornerRadius: 3, style: .continuous)
                            .fill(ProductShareInk.color(index))
                            .frame(width: width)
                    }
                }
            }
        }
    }

    /// Each share's part of `width`, less the gaps. Shares that add up to
    /// more than 100 (rounding) are scaled down to fit; less than 100 leaves
    /// the rest as track.
    static func widths(_ percents: [Double], in width: CGFloat) -> [CGFloat] {
        let usable = max(width - gap * CGFloat(max(percents.count - 1, 0)), 0)
        let whole = max(percents.reduce(0, +), 100)
        return percents.map { max(usable * CGFloat($0 / whole), minimumSegment) }
    }
}

/// The products' colours in the split, in legend order: blue, pink, violet,
/// cyan, each with a twin for the dark appearance. **None is green, amber or
/// red**: those say how much of a limit is used (`UsageTint`), and a share is
/// not that. Checked with a colour-vision validator (2026-12-03): neighbours
/// stay apart for colour-blind readers (ΔE ≥ 12) in both appearances. The two
/// lightest are under 3:1 on a white row, which the named legend relieves.
enum ProductShareInk {
    private static let pairs: [(light: UInt32, dark: UInt32)] = [
        (0x2370CD, 0x338CED), (0xEC8BBF, 0xDC659F), (0x7B52D6, 0x8D66E8), (0x45AFD3, 0x3AA8CC),
    ]

    static func color(_ index: Int) -> Color {
        let pair = pairs[index % pairs.count]
        return Color(nsColor: NSColor(name: nil) { appearance in
            let value = appearance.bestMatch(from: [.aqua, .darkAqua]) == .aqua ? pair.light : pair.dark
            return NSColor(
                srgbRed: CGFloat((value >> 16) & 0xFF) / 255,
                green: CGFloat((value >> 8) & 0xFF) / 255,
                blue: CGFloat(value & 0xFF) / 255,
                alpha: 1
            )
        })
    }
}
