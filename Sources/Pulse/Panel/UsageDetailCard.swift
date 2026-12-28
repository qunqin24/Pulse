// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// Layout constants for the detail bubble, shared with
/// `FloatingPanelController.Layout` and `FloatingUsagePanelView`'s alignment
/// math so the AppKit frame and the SwiftUI content never drift apart.
enum DetailCardLayout {
    static var width: CGFloat { 250 * PanelMetrics.scale }
    static var padding: CGFloat { 18 * PanelMetrics.scale }
    /// The rings' own curve: the outer edge of a ring's stroke, 20pt at standard
    /// size. One circle sets every curve on the panel (the rail's ends are this plus
    /// the band beside a ring, and the card's corners are this), so the shapes read
    /// as one family. It also sits where the card's padding puts it: 18pt round a bar
    /// whose ends are 3pt round.
    static var cornerRadius: CGFloat { (DockLayout.ringDiameter + DockLayout.ringLineWidth) / 2 }

    static var pointerWidth: CGFloat { 20 * PanelMetrics.scale }
    static var pointerHeight: CGFloat { 40 * PanelMetrics.scale }
    /// Gap between the pointer's tip and the dock rail.
    static var horizontalGap: CGFloat { 8 * PanelMetrics.scale }

    static var contentSpacing: CGFloat { 14 * PanelMetrics.scale }
    static var rowInternalSpacing: CGFloat { 7 * PanelMetrics.scale }
    /// Taller segmented, so its ticks read as ticks (`UsageBarStyle`).
    /// The week's split (`ProductShareCardRow`): thinner than Settings', a
    /// little thicker than a limit's continuous bar so it reads as its own kind.
    static var productShareBarHeight: CGFloat { 7 * PanelMetrics.scale }
    static var progressBarHeight: CGFloat {
        (PanelMetrics.usageBarStyle == .segmented ? UsageBar.segmentedHeight : UsageBar.continuousHeight)
            * PanelMetrics.scale
    }
    static var headerHeight: CGFloat { 19 * PanelMetrics.scale }

    // Type scales with everything else. It once did not: the card's *width* followed
    // `PanelMetrics` while fonts were constants, so at Small a 205pt card truncated
    // its own title and at Large a 305pt card looked half empty. The line-height
    // budgets above are scaled, which is what makes these ratios hold.
    static var titleFontSize: CGFloat { 14 * PanelMetrics.scale }
    static var rowFontSize: CGFloat { 11.5 * PanelMetrics.scale }
    static var messageFontSize: CGFloat { 12 * PanelMetrics.scale }
    static var footnoteFontSize: CGFloat { 11 * PanelMetrics.scale }
    static var headerIconSize: CGFloat { 16 * PanelMetrics.scale }
    static var rowTextLineHeight: CGFloat { 14 * PanelMetrics.scale }

    static var rowHeight: CGFloat {
        rowTextLineHeight + rowInternalSpacing + progressBarHeight + rowInternalSpacing + rowTextLineHeight
            // The forecast is a fourth line under every limit, and the panel's frame is
            // worked out from this before SwiftUI lays out. Left out, a top-docked card with
            // five limits ran 84pt past the window and was sliced flat.
            + (PanelMetrics.showsForecast ? rowInternalSpacing + rowTextLineHeight : 0)
            + (PanelMetrics.showsDetailedCard ? rowInternalSpacing + rowTextLineHeight : 0)
    }

    /// Starting guess for the card's height, for the first layout pass only;
    /// `FloatingUsagePanelView` then measures it (`cardHeight`).
    static var estimatedHeight: CGFloat { height(forWindows: 2) }

    /// Room the panel leaves for the tallest card: six limits and a line more (the
    /// stale reading's time, now in the header, once the last row under them). A
    /// longer card keeps this height and scrolls inside it.
    static var maximumHeight: CGFloat { height(forWindows: 6, footnote: true) }

    /// How far a long card's scrolled rows fade under its header. Taken out of
    /// `contentSpacing`, so it must stay smaller than that.
    static var topFade: CGFloat { 8 * PanelMetrics.scale }

    /// The card budget on a display: `maximumHeight`, or less on a screen too
    /// short to leave a quarter of it clear around the card.
    static func screenHeightLimit(in visible: CGRect) -> CGFloat {
        min(max(visible.height, 0) * 0.75, maximumHeight)
    }

    static func height(forWindows count: Int, footnote: Bool = false) -> CGFloat {
        let detailed = PanelMetrics.showsDetailedCard
        return padding * 2
            + headerHeight
            + (detailed ? headerLineSpacing + footnoteHeight : 0)
            + CGFloat(count) * (contentSpacing + rowHeight)
            + (footnote ? contentSpacing + footnoteHeight : 0)
            // Budgeted whether or not this account has a history to show:
            // the frame is one size for every card.
            + (detailed ? contentSpacing + activityHeight : 0)
    }

    static var headerLineSpacing: CGFloat { 4 * PanelMetrics.scale }

    static var activitySpacing: CGFloat { 10 * PanelMetrics.scale }
    static var figureLabelHeight: CGFloat { 13 * PanelMetrics.scale }
    static var figureValueHeight: CGFloat { 17 * PanelMetrics.scale }
    static var figureFontSize: CGFloat { 14 * PanelMetrics.scale }
    static var figuresHeight: CGFloat { unpricedFiguresHeight + 2 * PanelMetrics.scale + figureLabelHeight }
    static var unpricedFiguresHeight: CGFloat { figureLabelHeight + 2 * PanelMetrics.scale + figureValueHeight }
    static var chartHeight: CGFloat { 30 * PanelMetrics.scale }
    static var quotaCurveHeight: CGFloat { 36 * PanelMetrics.scale }

    /// How many of an extension's metrics may draw their series on the card (issue
    /// #80). A trend is a limit row's height, so four beside a few limits would run
    /// past `maximumHeight`; the rest show their figure alone, and Settings draws
    /// every series.
    static var metricTrendLimit: Int { 2 }

    /// The whole activity section: rule, heading, figures, chart, top model, cache
    /// hit rate, the prompt cache's lapse and the line saying whose figures they are.
    /// Each part is drawn at the height named here, so budget and drawing cannot
    /// drift; the last line is drawn only for an account's own or charged figures,
    /// and this Mac's records leave its height unused.
    static var activityHeight: CGFloat {
        1
            + activitySpacing + figureLabelHeight
            + activitySpacing + figuresHeight
            + activitySpacing + chartHeight
            + activitySpacing + rowTextLineHeight
            + activitySpacing + rowTextLineHeight
            // The prompt cache's line, and under it (with several conversations) the name of
            // the one about to lapse. Codex's last step takes the same place.
            + activitySpacing + rowTextLineHeight + promptCacheNameHeight
            + activitySpacing + footnoteHeight
    }

    /// The conversation's name under the prompt cache's line, budgeted always because
    /// the frame is one size for every card.
    static var promptCacheNameHeight: CGFloat { 2 * PanelMetrics.scale + footnoteHeight }

    static var footnoteHeight: CGFloat { 13 * PanelMetrics.scale }
}

/// A card's outline, pointer and surface, around whichever content it holds.
///
/// **One for every ring.** Services and tools have different contents, and with a
/// shell each, going from one kind to the other shrank one card away while
/// another grew beside it; between two services the card itself moves.
struct DetailCardShell<Content: View>: View {
    let edge: PanelEdge
    let pointerCenter: CGFloat
    /// Available height across a rail lying down, pointer included.
    var maxHeight: CGFloat?
    var usesGlass = false
    @ViewBuilder let content: Content

    var body: some View {
        // Stacked, so content on its way out keeps no room.
        ZStack(alignment: .topLeading) { content }
        // Content that has just come in rides with the card. Without it, it is drawn
        // where the card will end up, and the card's edge cuts the title on the way.
        .geometryGroup()
        .padding(edge.pointerSide, pointerLength)
        // **Inside the card, never ahead of it.** Switching between cards of different
        // heights keeps this one view and swaps its rows: the outline grows on the
        // panel's spring but a row the new card adds is laid out at its final place at
        // once, outside a card that has not reached it (the text arriving before the
        // card). Masked to the same outline, the card uncovers it as it grows. The
        // content only: the surface keeps its own edge, where glass draws a rim this
        // would cut.
        .mask { bubble }
        // The card follows the rail's surface: a glass capsule beside a black card reads
        // as two components.
        .background(LiquidBubbleSurface(bubble: bubble, usesGlass: usesGlass))
        .accessibilityElement(children: .contain)
    }

    private var pointerLength: CGFloat {
        edge.isVertical ? DetailCardLayout.pointerWidth
            : min(DetailCardLayout.pointerWidth, max(maxHeight ?? DetailCardLayout.pointerWidth, 0))
    }

    private var bubble: UsageBubbleShape {
        UsageBubbleShape(
            edge: edge,
            pointerCenter: pointerCenter,
            cornerRadius: DetailCardLayout.cornerRadius,
            pointerWidth: pointerLength,
            pointerHeight: DetailCardLayout.pointerHeight
        )
    }
}

struct UsageDetailCard: View {
    struct QuotaCurve: Equatable {
        let window: UsageWindow
        var span: QuotaCurveSpan = .currentWindow
        let series: QuotaHistory.Series
    }

    var usesGlass: Bool = false
    let usage: ProviderUsage
    /// What this account is called: the provider's own name for the first account,
    /// the user's label for the rest. Two subscriptions to one plan are told apart by
    /// nothing else.
    var title: String?
    /// The screen edge the panel is docked against; the pointer goes on the side
    /// facing the rail.
    let edge: PanelEdge
    var showsRemaining: Bool = false
    var showsForecast: Bool = false
    /// Put the allowance in its own unit beside each row's name, where the
    /// provider states one (`UsageWindow.amounts`; Qoder's credits, #88).
    var showsAmounts: Bool = false
    /// Codex's limit reset credits, when its switch is on and it has been
    /// asked. Nil draws no row at all.
    var resetCredits: CodexResetCredits?
    /// What this account's card shows beyond its limits, as chosen in
    /// Settings (`AppSettings.cardParts(for:)`).
    var parts: Set<CardPart> = []
    /// The chosen limit and time-span samples (#138), synced with Settings when
    /// `CardPart.usageCurve` is switched on for this account.
    var quotaCurve: QuotaCurve? = nil
    /// What this Mac's records say about the account, for the detailed card.
    /// Nil draws no section: Token spend is off, or this account keeps no
    /// records here.
    var spend: Spend?
    /// Qoder's last 31 days in credits, from the account's records, for the
    /// detailed card. Nil draws nothing — not asked yet, or not read whole.
    var qoderCredits: QoderCreditDays?
    /// When each live session's prompt cache lapses, where the logs say. The
    /// card names the soonest; Settings lists them all.
    var promptCache: PromptCacheReading?
    /// Codex's last timed model call on this Mac (#126), drawn where Claude
    /// Code's prompt cache goes.
    var lastStep: AgentActivity.Step?
    /// Windows whose current cycle was seen spent off this Mac
    /// (`ElsewhereWatch`), which take no value estimate.
    var usedElsewhere: Set<String> = []
    /// The models each scoped limit draws on, worked out from the whole
    /// reading before a group's ring cut it down (`BudgetEstimator.modelFilters`).
    var valueModels: [String: ModelFilter] = [:]
    /// Where the pointer's tip sits along the side facing the rail, from the card's
    /// top or leading edge. The panel's edges push the card around
    /// (`FloatingUsagePanelView.cardPadding`), so it is placed independently to keep
    /// aiming at the selected ring.
    let pointerCenter: CGFloat

    @Environment(\.usageWarningThreshold) private var warningThreshold

    /// Available screen height, pointer included; without a placement limit the body
    /// must fit the fixed panel's card budget.
    var maxHeight: CGFloat?
    /// The header's and the details' measured heights, for the account they
    /// were measured on. The card is one view across every account, so a
    /// height measured on the last one must not lay out the next.
    @State private var measured = MeasuredHeights()

    /// Off on the panel, where one shell is shared with the tools' cards.
    var drawsSurface = true

    var body: some View {
        if drawsSurface {
            DetailCardShell(edge: edge, pointerCenter: pointerCenter, maxHeight: maxHeight, usesGlass: usesGlass) { content }
        } else {
            content
        }
    }

    private var content: some View {
        bounded
            .accessibilityElement(children: .contain)
            .accessibilityLabel(String.localized("\(title ?? usage.provider.displayName) usage details"))
    }

    private struct MeasuredHeights {
        var account = ""
        var summary: CGFloat?
        var details: CGFloat?
    }

    private struct Measurement: Equatable {
        let account: String
        let height: CGFloat
    }

    private func record(_ measurement: Measurement, summary: Bool) {
        if measured.account != measurement.account {
            measured = MeasuredHeights(account: measurement.account)
        }
        if summary { measured.summary = measurement.height } else { measured.details = measurement.height }
    }

    private var current: MeasuredHeights {
        measured.account == usage.account.id ? measured : MeasuredHeights(account: usage.account.id)
    }

    private var viewport: DetailCardViewport {
        let summary = current.summary ?? (DetailCardLayout.headerHeight
            + (timeLine != nil ? DetailCardLayout.headerLineSpacing + DetailCardLayout.footnoteHeight : 0))
        let rows = CGFloat(max(usage.windows.count, 1))
        let details = current.details
            ?? rows * DetailCardLayout.rowHeight + (rows - 1) * DetailCardLayout.contentSpacing
        return DetailCardViewport(
            limit: DetailCardViewport.bodyLimit(
                maxHeight: maxHeight, fallbackHeight: DetailCardLayout.maximumHeight,
                pointerHeight: edge.isVertical ? 0 : DetailCardLayout.pointerWidth),
            summary: summary,
            details: details,
            spacing: DetailCardLayout.contentSpacing, padding: DetailCardLayout.padding,
            minimumDetailHeight: DetailCardLayout.rowHeight,
            fade: DetailCardLayout.topFade
        )
    }

    private static let scrollTop = "detail-card-top"

    /// Always bounded by the fixed window. Short cards keep their natural height; a
    /// long card keeps its header and scrolls the rest with no scroller, the rows
    /// fading into the card's foot so each keeps the full width. Only an unusually
    /// small placement scrolls the header too.
    ///
    /// **One scroll view across accounts, scrolled back to the top on a new one.**
    /// Giving it the account as identity replaced the whole view inside the card's
    /// spring and the two accounts' rows cross-faded over each other.
    private var bounded: some View {
        let layout = viewport
        return ScrollViewReader { proxy in
            Group {
                if layout.fixesSummary {
                    VStack(alignment: .leading, spacing: layout.stackSpacing) {
                        measuredSummary
                        ScrollView(.vertical) {
                            measuredDetails
                                .padding(.top, layout.topFade)
                                .padding(.bottom, layout.bottomFade)
                                .id(Self.scrollTop)
                        }
                        .scrollIndicators(.never)
                        .defaultScrollAnchor(.top)
                        .scrollBounceBehavior(.basedOnSize)
                        .scrollDisabled(!layout.scrolls)
                        .mask { Self.fadeMask(top: layout.topFade, bottom: layout.bottomFade) }
                        .frame(height: layout.scrollHeight)
                    }
                    .padding([.horizontal, .top], DetailCardLayout.padding)
                    .padding(.bottom, layout.bottomPadding)
                    .frame(width: DetailCardLayout.width, height: layout.height, alignment: .topLeading)
                } else {
                    ScrollView(.vertical) {
                        VStack(alignment: .leading, spacing: DetailCardLayout.contentSpacing) {
                            measuredSummary
                            measuredDetails
                        }
                        .padding(DetailCardLayout.padding)
                        .id(Self.scrollTop)
                    }
                    .scrollIndicators(.never)
                    .defaultScrollAnchor(.top)
                    .scrollBounceBehavior(.basedOnSize)
                    .frame(width: DetailCardLayout.width, height: layout.height)
                }
            }
            .onChange(of: usage.account.id) {
                var transaction = Transaction()
                transaction.disablesAnimations = true
                withTransaction(transaction) { proxy.scrollTo(Self.scrollTop, anchor: .top) }
            }
        }
    }

    private static func fadeMask(top: CGFloat, bottom: CGFloat) -> some View {
        VStack(spacing: 0) {
            LinearGradient(colors: [.clear, .black], startPoint: .top, endPoint: .bottom).frame(height: top)
            Color.black
            LinearGradient(colors: [.black, .clear], startPoint: .top, endPoint: .bottom).frame(height: bottom)
        }
    }

    private var measuredSummary: some View {
        header
            .frame(maxWidth: .infinity, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true)
            .background(GeometryReader { proxy in
                Color.clear.onChange(of: Measurement(account: usage.account.id, height: proxy.size.height),
                                     initial: true) { _, measurement in
                    record(measurement, summary: true)
                }
            })
    }

    private var measuredDetails: some View {
        details
            .frame(maxWidth: .infinity, alignment: .leading)
            .fixedSize(horizontal: false, vertical: true)
            .background(GeometryReader { proxy in
                Color.clear.onChange(of: Measurement(account: usage.account.id, height: proxy.size.height),
                                     initial: true) { _, measurement in
                    record(measurement, summary: false)
                }
            })
    }

    private func quotaRow(_ window: UsageWindow) -> some View {
        ProgressMetricRow(
            title: window.name,
            resetDescription: Self.resetText(window),
            progress: showsRemaining ? window.remainingFraction : window.usedFraction,
            accent: window.tint(warningAt: warningThreshold),
            percentageText: window.percentText(remaining: showsRemaining),
            isSpent: UsageTint.isSpent(window),
            showsRemaining: showsRemaining,
            burn: showsForecast ? BurnRate.reading(for: usage, window: window) : nil,
            value: valueText(window),
            amount: showsAmounts || window.amounts?.currency != nil
                ? Self.amountText(window, remaining: showsRemaining) : nil
        )
        .transition(Self.rowTransition)
    }

    private var details: some View {
        VStack(alignment: .leading, spacing: DetailCardLayout.contentSpacing) {
            ForEach(usage.windows) { window in
                quotaRow(window)
            }

            if parts.contains(.usageCurve), let quotaCurve {
                QuotaCurveCardRow(
                    curve: quotaCurve,
                    namesWindow: usage.windows.count > 1,
                    showsRemaining: showsRemaining,
                    warningAt: warningThreshold
                )
                .transition(Self.rowTransition)
            }

            // Under the limits it is a share of, with its own heading, never
            // a percentage on its own (`ProductShare`).
            if parts.contains(.productShare), let share = AccountLiveUsageGroup.visibleShare(of: usage, at: Date()) {
                ProductShareCardRow(share: share)
                    .transition(Self.rowTransition)
            }

            // **A card with only a title reads as a failed load.** Every provider until
            // DeepSeek reported at least one limit, so an empty body meant an unavailable
            // reading. DeepSeek on "balance only" reports money and no limits *by design*,
            // so the money is the whole reading and the card says it.
            // The count Codex reported, or that it reported none, never one Pulse worked
            // out; then when the soonest lapses, to the minute, since that decides whether
            // to spend one now (issue #67).
            if let resetCredits {
                ValueRow(title: String.localized("Limit reset credits"), value: Self.resetCreditsText(resetCredits))
                if let expiry = Self.resetCreditExpiryText(resetCredits) {
                    ValueRow(title: String.localized("Next expiry"), value: expiry)
                }
            }

            // An extension may report limits and money both; the ring draws one, so the
            // card keeps the money in view either way.
            if usage.windows.isEmpty || usage.account.provider == .pulseExtension,
               let balance = usage.creditBalance {
                ValueRow(title: String.localized("Credit balance"), value: balance)
            }

            // An extension's figures that are not limits, in its own words and units (issue
            // #80), with the series under the first few that carry one.
            ForEach(usage.metrics) { metric in
                MetricRow(metric: metric, showsTrend: trendedMetrics.contains(metric.id))
                    .transition(Self.rowTransition)
            }

            // The same rule for the other empty body: a reading that says nothing still has
            // to say *that*.
            if saysNothing {
                Text(ProviderUsage.Unavailability.noLimitsReported.message)
                    .font(.system(size: DetailCardLayout.messageFontSize, weight: .regular, design: .rounded))
                    .foregroundStyle(.primary.opacity(0.55))
                    .fixedSize(horizontal: false, vertical: true)
            }

            if case .unavailable(let reason) = usage.state {
                Text(reason.message)
                    .font(.system(size: DetailCardLayout.messageFontSize, weight: .regular, design: .rounded))
                    .foregroundStyle(.primary.opacity(0.55))
                    .fixedSize(horizontal: false, vertical: true)
            }

            if !parts.isDisjoint(with: CardPart.history), let spend {
                ActivitySection(spend: spend, provider: usage.provider, parts: parts, promptCache: promptCache, lastStep: lastStep)
                    .transition(Self.rowTransition)
            }
            if !parts.isDisjoint(with: [.figures, .chart]), let qoderCredits {
                QoderCreditSection(credits: qoderCredits, parts: parts)
                    .transition(Self.rowTransition)
            }
        }
    }

    /// The soonest available credit's expiry, with the year: a credit can last past
    /// New Year and a misread date gets wasted. Nil when there is none to spend or
    /// Codex gave no date.
    static func resetCreditExpiryText(_ credits: CodexResetCredits) -> String? {
        guard case .available(let count, let expiry?) = credits, count > 0 else { return nil }
        let formatter = DateFormatter()
        formatter.locale = LocalizationSource.locale
        formatter.setLocalizedDateFormatFromTemplate("yMMMdjmm")
        return formatter.string(from: expiry)
    }

    static func resetCreditsText(_ credits: CodexResetCredits) -> String {
        switch credits {
        case .available(let count, _):
            count == 1 ? .localized("1 available") : .localized("\("\(count)") available")
        case .unreported:
            .localized("Not available")
        case .codexMissing:
            .localized("codex not found")
        }
    }

    /// A limit the next card has and this one did not waits for the card to grow,
    /// then settles in; one it loses leaves at once. Arriving with the outline put
    /// the row at its final place on the first frame, so it stood outside a card that
    /// had not reached it or, masked, was wiped on by the edge: a row popping in.
    ///
    /// **Short, because the rail is swept.** Sweeping the rings switches cards every
    /// tenth of a second and each switch restarts this. At 0.14s + 0.22s the card
    /// spent most of a sweep empty; 0.06s + 0.14s still trails the outline and is
    /// done before the next ring.
    private static var rowTransition: AnyTransition {
        .asymmetric(
            insertion: .opacity
                .combined(with: .offset(y: -6))
                .animation(.easeOut(duration: 0.14).delay(0.06)),
            removal: .opacity.animation(.easeOut(duration: 0.06))
        )
    }

    private var trendedMetrics: Set<String> {
        Set(usage.metrics.filter(\.hasTrend).prefix(DetailCardLayout.metricTrendLimit).map(\.id))
    }

    /// Whether the body would otherwise be only the header. An unavailable reading is
    /// excluded: its own message says something better (which route failed, what to
    /// sign in to).
    private var saysNothing: Bool {
        guard usage.windows.isEmpty, usage.creditBalance == nil else { return false }
        if case .unavailable = usage.state { return false }
        return true
    }

    /// The header's second line, the one place the card says how old its figures
    /// are (2026-12-03, the user's call: as a line among the rows it read as part
    /// of whatever was above it). "Updated …" for a live reading where **Update
    /// time** is on; for a stale one "As of …" always, brighter, since Claude
    /// Code's figures refresh only while a session runs and an old reading must
    /// say so whatever the card shows.
    private var timeLine: (text: String, isStale: Bool)? {
        switch usage.state {
        case .live:
            guard parts.contains(.updated), let observed = usage.observedAt else { return nil }
            return (Self.updatedText(observed), false)
        case .stale:
            return (usage.observedAt.map { String.localized("As of \(Self.relative($0))") }
                ?? String.localized("Reading may be out of date"), true)
        case .unavailable:
            return nil
        }
    }

    static func resetDescription(_ window: UsageWindow) -> String { resetText(window) }

    /// What a limit is worth on the detailed card: "Estimated value $220 · $101 used".
    /// The settings pane's `BudgetEstimate` from the ledger the card holds, so only
    /// where it carries money and quarter-hours (this Mac's records, never a
    /// provider's own statistics). Nil where the estimator withholds it, and for a
    /// provider that states what its limits are worth (`estimatesValue`).
    private func valueText(_ window: UsageWindow) -> String? {
        guard parts.contains(.value), Self.estimatesValue(for: usage.provider),
              case .ledger(let ledger) = spend,
              !usedElsewhere.contains(window.id),
              let estimate = BudgetEstimator.estimate(for: window, ledger: ledger, observedAt: usage.observedAt,
                                                      models: valueModels[window.id])
        else { return nil }
        return .localized("Estimated value \(BudgetEstimator.approximate(estimate.full)) · \(BudgetEstimator.approximate(estimate.spent)) used")
    }

    /// Whether a limit's worth is something to estimate at all. **Not for OpenCode
    /// Go**: its plan states every limit in money (the console's meters count
    /// micro-cents), so dividing this Mac's spend by a percentage would put a guess
    /// beside a published figure. **Nor for DeepSeek**, whose ring is a balance: money
    /// already, not a limit to price.
    nonisolated static func estimatesValue(for provider: Provider) -> Bool {
        provider != .openCodeGo && provider != .deepSeek
    }

    static func updatedText(_ date: Date, now: Date = Date()) -> String {
        if now.timeIntervalSince(date) < 60 { return .localized("Updated just now") }
        let formatter = RelativeDateTimeFormatter()
        formatter.locale = LocalizationSource.locale
        formatter.unitsStyle = .short
        return .localized("Updated \(formatter.localizedString(for: date, relativeTo: now))")
    }

    private static func resetText(_ window: UsageWindow) -> String {
        // **Whichever happens first.** Credits lapsing before a reset hands the allowance
        // back are the thing to know; after it, the reset is.
        if let expiry = window.nextExpiry, window.resetsAt.map({ expiry.at < $0 }) ?? true {
            return expiryText(expiry)
        }

        // **The fallback may only state a length the provider stated.** `windowSeconds` is
        // sometimes a sort key, not a measurement (Cursor's billing cycle stored as a
        // flat 30 days, Kimi's rolling weekly allowance, Grok Bot's week); printing one
        // would put an unreported figure on the card. Nothing is said instead.
        guard let resets = window.resetsAt else {
            return window.reportsLength ? window.lengthText : ""
        }

        let formatter = DateFormatter()
        formatter.locale = LocalizationSource.locale
        formatter.setLocalizedDateFormatFromTemplate(
            Calendar.current.isDateInToday(resets) ? "jmm" : "MMMdjmm"
        )
        return String.localized("Resets \(formatter.string(from: resets))")
    }

    /// "其中 86 积分 10月18日 到期": the date alone unless it is today, since a pack ends
    /// at whatever minute it was granted, which is noise a week out.
    private static func expiryText(_ expiry: UsageWindow.Expiry) -> String {
        let formatter = DateFormatter()
        formatter.locale = LocalizationSource.locale
        formatter.setLocalizedDateFormatFromTemplate(
            Calendar.current.isDateInToday(expiry.at) ? "jmm" : "MMMd"
        )
        let date = formatter.string(from: expiry.at)
        // **Several days of lots are said as several.** Naming the soonest alone said 100
        // of 400 had a deadline when all four had (issue #76): the line gives everything
        // that lapses, from the first day, and in how many lots. **Everything the row has
        // left needs no amount**: the bar already says it and the line must fit beside
        // the percentage. "Of which" only where it is part of the row.
        if expiry.coversRemainder == true {
            if let lots = expiry.lots {
                return String.localized("All expire from \(date), in \(String(lots)) lots")
            }
            return String.localized("All expire \(date)")
        }
        if let total = expiry.totalAmount {
            return String.localized("From \(date): \(expiryAmount(total)) credits expire in turn")
        }
        return String.localized("\(date): \(expiryAmount(expiry.amount)) credits expire")
    }

    /// "5,843 / 6,000": what is left of the allowance, or what is gone, out of all of
    /// it, the same way round as the percentage under it. Nil where the provider
    /// stated no remainder and the row counts what is left.
    nonisolated static func amountText(_ window: UsageWindow, remaining: Bool) -> String? {
        guard let amounts = window.amounts, amounts.limit > 0,
              let figure = remaining ? amounts.remaining : amounts.used
        else { return nil }
        if let currency = amounts.currency {
            return "\(Money.reported(max(figure, 0), code: currency)) / \(Money.reported(amounts.limit, code: currency))"
        }
        return "\(creditAmount(max(figure, 0))) / \(creditAmount(amounts.limit))"
    }

    nonisolated static func creditAmount(_ amount: Double) -> String {
        formattedCredits(amount, abbreviateAt: 1_000_000)
    }

    /// StepFun counts in Credits of which a plan holds billions: "1,599,913,834" does
    /// not fit the slot, and the scale is the point.
    private static func expiryAmount(_ amount: Double) -> String {
        formattedCredits(amount, abbreviateAt: 10_000)
    }

    private nonisolated static func formattedCredits(_ amount: Double, abbreviateAt threshold: Double) -> String {
        guard amount.isFinite else { return "—" }
        if amount >= threshold {
            guard let count = Int(exactly: amount.rounded(.towardZero)) else { return "—" }
            return TokenCount.short(count)
        }
        return amount.formatted(.number.precision(.fractionLength(0...1)).locale(LocalizationSource.locale))
    }

    /// In the language chosen in Settings, as every other date here: without
    /// it an English card read "As of 3分钟前" on a Chinese Mac. Short, as the
    /// live reading's "Updated …" in the same line.
    private static func relative(_ date: Date) -> String {
        let formatter = RelativeDateTimeFormatter()
        formatter.locale = LocalizationSource.locale
        formatter.unitsStyle = .short
        return formatter.localizedString(for: date, relativeTo: Date())
    }

    private var header: some View {
        // Another account's header replaces this one rather than cross-fading: two titles
        // of different lengths overdrawn for the fade read as a smudge. Stacked so the
        // outgoing one keeps no room in the row.
        ZStack(alignment: .leading) {
            VStack(alignment: .leading, spacing: DetailCardLayout.headerLineSpacing) {
                HStack(spacing: 8) {
                    LobeIconView(account: usage.account, size: DetailCardLayout.headerIconSize)
                        .foregroundStyle(.primary)

                    Text(localized: "\(title ?? usage.provider.displayName) Usage")
                        // One line, always: the card's height is worked out from `DetailCardLayout`
                        // before SwiftUI lays out, so a wrapped header would make the card taller than
                        // the window budgeted and get it sliced off.
                        .lineLimit(1)
                        .font(.system(size: DetailCardLayout.titleFontSize, weight: .semibold, design: .rounded))
                        .foregroundStyle(.primary)
                        .layoutPriority(1)

                    if parts.contains(.plan), let plan = usage.plan, !plan.isEmpty {
                        Spacer(minLength: 0)
                        Text(verbatim: plan)
                            .lineLimit(1)
                            .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .medium, design: .rounded))
                            .foregroundStyle(.primary.opacity(0.5))
                    }
                }

                if let timeLine {
                    Text(verbatim: timeLine.text)
                        .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .regular, design: .rounded))
                        .foregroundStyle(.primary.opacity(timeLine.isStale ? 0.65 : 0.4))
                        .lineLimit(1)
                        .padding(.leading, DetailCardLayout.headerIconSize + 8)
                }
            }
            .id("\(usage.id)|\(title ?? "")")
            .transition(Self.headerTransition)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    /// The old one gone almost at once, the new one in straight away. Waiting left the
    /// header blank for most of a sweep (see `rowTransition`); the few hundredths of
    /// overlap are not the two-titles smudge of a plain cross-fade.
    static var headerTransition: AnyTransition {
        .asymmetric(
            insertion: .opacity.animation(.easeOut(duration: 0.1)),
            removal: .opacity.animation(.easeOut(duration: 0.06))
        )
    }
}

extension UsageDetailCard {
    enum Spend: Equatable {
        case reading
        case empty
        case failed
        case signedOut
        case ledger(UsageLedger)
    }
}

/// Qoder's place for the activity section (issue #88): today, 7 days and 31 days
/// in credits (used, and deducted under it) and the month day by day. The
/// account's own records, so editor and CLI alike. Drawn in `ActivitySection`'s
/// rows at its heights, so it fits the budget every card already keeps.
///
/// The two parts follow their own switches independently: figures, chart, both,
/// or neither. The heading and the source line frame whichever are on, and the
/// `activityHeight` budget stays the one every detailed card already keeps.
struct QoderCreditSection: View {
    let credits: QoderCreditDays
    let parts: Set<CardPart>

    private var showsFigures: Bool { parts.contains(.figures) }
    private var showsChart: Bool { parts.contains(.chart) }

    var body: some View {
        if showsFigures || showsChart {
            VStack(alignment: .leading, spacing: DetailCardLayout.activitySpacing) {
                Rectangle()
                    .fill(Color.primary.opacity(0.12))
                    .frame(height: 1)

                Text(localized: "Whole account")
                    .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .medium, design: .rounded))
                    .foregroundStyle(.primary.opacity(0.5))
                    .frame(height: DetailCardLayout.figureLabelHeight)

                if showsFigures {
                    HStack(alignment: .top, spacing: 8) {
                        figure(String.localized("Today"), credits.total(overLast: 1))
                        figure(String.localized("7 days"), credits.total(overLast: 7))
                        figure(String.localized("31 days"), credits.total(overLast: QoderCreditDays.span))
                    }
                    .frame(height: DetailCardLayout.figuresHeight, alignment: .top)
                }

                if showsChart {
                    DaysChart(
                        days: credits.days.map {
                            LedgerDay(date: $0.date, tokens: Int(($0.used * 100).rounded()), cost: 0,
                                      unpricedTokens: 0, models: [:])
                        },
                        slots: QoderCreditDays.span,
                        label: String.localized("Credits used per day")
                    )
                    .frame(height: DetailCardLayout.chartHeight)
                }

                Text(localized: "From Qoder's usage records, in credits.")
                    .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .regular, design: .rounded))
                    .foregroundStyle(.primary.opacity(0.4))
                    .lineLimit(1)
                    .minimumScaleFactor(0.85)
                    .frame(height: DetailCardLayout.footnoteHeight)
            }
        }
    }

    private func figure(_ label: String, _ total: (used: Double, charged: Double)) -> some View {
        VStack(alignment: .leading, spacing: 2 * PanelMetrics.scale) {
            Text(verbatim: label)
                .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .regular, design: .rounded))
                .foregroundStyle(.primary.opacity(0.45))
                .frame(height: DetailCardLayout.figureLabelHeight)
            Text(verbatim: UsageDetailCard.creditAmount(total.used))
                .font(.system(size: DetailCardLayout.figureFontSize, weight: .semibold, design: .rounded).monospacedDigit())
                .foregroundStyle(.primary)
                .frame(height: DetailCardLayout.figureValueHeight)
            Text(String.localized("Charged \(UsageDetailCard.creditAmount(total.charged))"))
                .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .regular, design: .rounded).monospacedDigit())
                .foregroundStyle(.primary.opacity(0.45))
                .frame(height: DetailCardLayout.figureLabelHeight)
        }
        .lineLimit(1)
        .minimumScaleFactor(0.8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(String.localized("\(UsageDetailCard.creditAmount(total.used)) credits used, \(UsageDetailCard.creditAmount(total.charged)) charged"))
    }
}

/// The detailed card's last section: the account's recent usage, from this Mac's
/// records at the Token spend pane's prices, or, for Z.ai and Zhipu, the
/// provider's statistics for the whole account, or, for OpenCode Go, its console's
/// log of every request priced as charged.
///
/// **Tokens lead, money follows.** The tokens are counted; the money is those
/// counts at API prices, which a subscription does not pay, so it is the smaller,
/// dimmer line, marked approximate. A provider's own statistics carry no money; its
/// own log carries what it charged, shown as it is.
private struct ActivitySection: View {
    let spend: UsageDetailCard.Spend
    let provider: Provider
    var parts: Set<CardPart> = CardPart.history
    var promptCache: PromptCacheReading?
    var lastStep: AgentActivity.Step?

    /// The provider's figures rather than this Mac's: headed and footed as such. Read
    /// off the ledger once there is one, since OpenCode Go's source depends on whether
    /// a console session is kept.
    private var isAccountWide: Bool {
        if case .ledger(let ledger) = spend {
            return ledger.origin == .providerStatistics || ledger.origin == .providerLogs
        }
        return provider.cardHistory == .accountStatistics || provider.cardHistory == .accountLogs
    }

    private var currency: String? {
        if case .ledger(let ledger) = spend { return ledger.currency }
        return nil
    }

    private var isCharged: Bool {
        if case .ledger(let ledger) = spend { return ledger.origin == .providerLogs }
        return false
    }

    private static let span = 31

    var body: some View {
        VStack(alignment: .leading, spacing: DetailCardLayout.activitySpacing) {
            Rectangle()
                .fill(Color.primary.opacity(0.12))
                .frame(height: 1)

            Text(isAccountWide ? String.localized("Whole account") : String.localized("On this Mac"))
                .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .medium, design: .rounded))
                .foregroundStyle(.primary.opacity(0.5))
                .frame(height: DetailCardLayout.figureLabelHeight)

            switch spend {
            case .reading:
                message(isAccountWide
                    ? String.localized("Reading the account's records…")
                    : String.localized("Reading local records…"))
            case .empty:
                message(String.localized("No history yet"))
            case .failed:
                message(String.localized("Couldn't read the history."))
            case .signedOut:
                message(String.localized("The console session has expired. Read it again in Settings."))
            case .ledger(let ledger):
                let month = ledger.total(overLast: Self.span)
                if parts.contains(.figures) { figures(ledger, month: month) }
                if parts.contains(.chart) {
                    DaysChart(days: ledger.recent(Self.span), slots: Self.span)
                        .frame(height: DetailCardLayout.chartHeight)
                }
                if parts.contains(.topModel) { topModel(ledger) }
                if parts.contains(.cacheHitRate) { cacheHitRate(ledger) }
                if let promptCache, parts.contains(.promptCache) {
                    PromptCacheRow(reading: promptCache)
                } else if let lastStep, parts.contains(.lastStep) {
                    LastStepRow(step: lastStep)
                }
                // Only where the figures are not this Mac's own: those carry no line saying the
                // money is an estimate (the Token spend pane says so).
                if (isCharged || isAccountWide), !parts.isDisjoint(with: [.figures, .chart, .topModel]) {
                    Text(isCharged
                        ? String.localized("Costs as \(provider.displayName) charged them, for the whole account.")
                        : String.localized("From \(provider.displayName), for the whole account."))
                        .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .regular, design: .rounded))
                        .foregroundStyle(.primary.opacity(0.4))
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .frame(height: DetailCardLayout.footnoteHeight)
                }
            }
        }
    }

    private func message(_ text: String) -> some View {
        Text(verbatim: text)
            .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
            .foregroundStyle(.primary.opacity(0.45))
            .frame(height: DetailCardLayout.rowTextLineHeight)
    }

    /// No money line where there is no money anywhere (a provider's own statistics,
    /// or nothing priced), not a blank band; one priced column keeps the line on all
    /// three, level.
    private static func hasMoneyLine(_ month: (tokens: Int, cost: Double, unpriced: Int),
                                     isAccountWide: Bool, isCharged: Bool) -> Bool {
        (isCharged || !isAccountWide) && month.cost > 0
    }

    private func figures(_ ledger: UsageLedger, month: (tokens: Int, cost: Double, unpriced: Int)) -> some View {
        let today = ledger.today
        let week = ledger.total(overLast: 7)
        let priced = Self.hasMoneyLine(month, isAccountWide: isAccountWide, isCharged: isCharged)
        return HStack(alignment: .top, spacing: 8) {
            figure(String.localized("Today"), tokens: today?.tokens ?? 0, cost: today?.cost ?? 0,
                   unpriced: today?.unpricedTokens ?? 0, priced: priced)
            figure(String.localized("7 days"), tokens: week.tokens, cost: week.cost, unpriced: week.unpriced, priced: priced)
            figure(String.localized("31 days"), tokens: month.tokens, cost: month.cost, unpriced: month.unpriced, priced: priced)
        }
        .frame(height: priced ? DetailCardLayout.figuresHeight : DetailCardLayout.unpricedFiguresHeight, alignment: .top)
    }

    /// **No money line for work nobody priced.** A day on a model with no published
    /// price costs something; "$0.00" would say nothing. **A `*` where only part was
    /// priced** (#90), as the Token spend pane marks it: a model with no published
    /// price is left out of the money, and an unmarked "$0.04" under 740M tokens read
    /// as the cost of all of them.
    private func figure(_ label: String, tokens: Int, cost: Double, unpriced: Int, priced: Bool) -> some View {
        VStack(alignment: .leading, spacing: 2 * PanelMetrics.scale) {
            Text(verbatim: label)
                .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .regular, design: .rounded))
                .foregroundStyle(.primary.opacity(0.45))
                .frame(height: DetailCardLayout.figureLabelHeight)
            Text(verbatim: TokenCount.short(tokens))
                .font(.system(size: DetailCardLayout.figureFontSize, weight: .semibold, design: .rounded).monospacedDigit())
                .foregroundStyle(.primary)
                .frame(height: DetailCardLayout.figureValueHeight)
            if priced {
                Text(verbatim: cost > 0
                    ? AccountUsageCard.money(cost, currency: currency, isCharged: isCharged) + (unpriced > 0 ? "*" : "")
                    : " ")
                    .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .regular, design: .rounded).monospacedDigit())
                    .foregroundStyle(.primary.opacity(0.45))
                    .frame(height: DetailCardLayout.figureLabelHeight)
            }
        }
        .lineLimit(1)
        .minimumScaleFactor(0.8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
        .accessibilityValue(String.localized("\(TokenCount.short(tokens)) tokens"))
    }

    /// Over the same month as the top model. Absent, not "0%", where the records do
    /// not sort every token into its kind (a provider's own statistics never do).
    @ViewBuilder
    private func cacheHitRate(_ ledger: UsageLedger) -> some View {
        if let rate = ledger.cacheHitRate(overLast: Self.span) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(localized: "Cache hit rate")
                    .foregroundStyle(.primary.opacity(0.45))
                Spacer(minLength: 0)
                Text(verbatim: "\(Int((rate * 100).rounded()))%")
                    .foregroundStyle(.primary.opacity(0.9))
                    .monospacedDigit()
            }
            .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
            .lineLimit(1)
            .frame(height: DetailCardLayout.rowTextLineHeight)
        }
    }

    @ViewBuilder
    private func topModel(_ ledger: UsageLedger) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(localized: "Top model")
                .foregroundStyle(.primary.opacity(0.45))
            Spacer(minLength: 0)
            if let top = ledger.topModel(overLast: Self.span) {
                Text(verbatim: "\(top.name) · \(Int((top.share * 100).rounded()))%")
                    .foregroundStyle(.primary.opacity(0.9))
                    .truncationMode(.middle)
            } else {
                Text(verbatim: "—")
                    .foregroundStyle(.primary.opacity(0.45))
            }
        }
        .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
        .lineLimit(1)
        .frame(height: DetailCardLayout.rowTextLineHeight)
    }
}

/// The prompt cache that lapses soonest: "Prompt cache (1 hr) · 38 min left" for
/// one conversation, "At least 18 min left" for Codex (thirty minutes is OpenAI's
/// guaranteed floor, not a known end). For several, "Prompt cache · 3 chats ·
/// Soonest in 10 min" with **the conversation's name under it**: a countdown
/// without a name cannot be acted on. "Expired" once none is alive: the next
/// message writes its context to the cache again at the higher rate.
///
/// **The soonest, not the latest**: the one about to lapse is worth a message now.
/// Ticks every half minute so a card left open does not hold a stale countdown;
/// gone once the last session is a day old.
private struct PromptCacheRow: View {
    let reading: PromptCacheReading

    var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { context in
            let now = context.date
            let live = reading.alive(at: now)
            let lapsed = reading.lastLapsed ?? reading.live.map(\.lapse).max { $0.expiresAt < $1.expiresAt }
            if let urgent = live.first {
                let soonest = urgent.lapse
                VStack(alignment: .leading, spacing: 2 * PanelMetrics.scale) {
                    row(
                        live.count == 1
                            ? String.localized("Prompt cache (\(Self.duration(soonest.lifetime)))")
                            : String.localized("Prompt cache · \("\(live.count)") chats"),
                        Self.timeLeft(soonest, now: now, several: live.count > 1),
                        lapsed: false
                    )
                    if live.count > 1 {
                        Text(verbatim: urgent.displayName)
                            .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .regular, design: .rounded))
                            .foregroundStyle(.primary.opacity(0.45))
                            .lineLimit(1)
                            .truncationMode(.tail)
                            .frame(height: DetailCardLayout.footnoteHeight, alignment: .leading)
                    }
                }
            } else if let lapsed, now.timeIntervalSince(lapsed.expiresAt) < PromptCacheLapse.staleAfter {
                row(String.localized("Prompt cache (\(Self.duration(lapsed.lifetime)))"),
                    String.localized("Expired"),
                    lapsed: true)
            }
        }
    }

    private func row(_ label: String, _ value: String, lapsed: Bool) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(verbatim: label)
                .foregroundStyle(.primary.opacity(0.45))
            Spacer(minLength: 0)
            Text(verbatim: value)
                .foregroundStyle(.primary.opacity(lapsed ? 0.45 : 0.9))
                .monospacedDigit()
        }
        .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
        .lineLimit(1)
        .frame(height: DetailCardLayout.rowTextLineHeight)
    }

    private static func duration(_ seconds: TimeInterval) -> String { PromptCacheLapse.duration(seconds) }

    private static func timeLeft(_ lapse: PromptCacheLapse, now: Date, several: Bool) -> String {
        let left = duration(lapse.expiresAt.timeIntervalSince(now))
        return several ? .localized("Soonest in \(left)") : .localized("\(left) left")
    }
}

/// "≈ 68 tok/s · 12 sec. ago": Codex's last timed model call (#126). The time is
/// the point: one that stops moving while the ring turns is a Codex that stopped
/// answering, so it ticks on its own and an hour-old step is not drawn.
private struct LastStepRow: View {
    let step: AgentActivity.Step

    var body: some View {
        TimelineView(.periodic(from: .now, by: 5)) { context in
            let elapsed = context.date.timeIntervalSince(step.finishedAt)
            if elapsed < AgentActivity.Step.staleAfter {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(localized: "Last step's speed")
                        .foregroundStyle(.primary.opacity(0.45))
                    Spacer(minLength: 0)
                    Text(verbatim: Self.value(step, elapsed: elapsed))
                        .foregroundStyle(.primary.opacity(0.9))
                        .monospacedDigit()
                }
                .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
                .lineLimit(1)
                .frame(height: DetailCardLayout.rowTextLineHeight)
            }
        }
    }

    static func value(_ step: AgentActivity.Step, elapsed: TimeInterval) -> String {
        let formatter = RelativeDateTimeFormatter()
        formatter.locale = LocalizationSource.locale
        formatter.unitsStyle = .short
        let ago = formatter.localizedString(fromTimeInterval: -max(1, elapsed))
        let speed = TokenCount.speed(step.tokensPerSecond)
        return .localized("≈ \(speed) tok/s · \(ago)")
    }
}

/// A month of days as bars, today's lit. Static: the card is on a panel that never
/// becomes key, where a hover readout would not fire. **Bars are sized for the
/// whole span, not for the days on record**: a ledger starting today has one day,
/// its one bar took the full width, and the stub rule below (never shorter than it
/// is wide) made it a disc as wide as the card over the rows under the chart.
private struct DaysChart: View {
    let days: [LedgerDay]
    let slots: Int
    var label = String.localized("Tokens per day")

    var body: some View {
        GeometryReader { proxy in
            let peak = max(days.map(\.tokens).max() ?? 1, 1)
            let count = max(days.count, slots, 1)
            let spacing = max(proxy.size.width / CGFloat(count) * 0.3, 1.5)
            let width = max((proxy.size.width - spacing * CGFloat(count - 1)) / CGFloat(count), 1)

            HStack(alignment: .bottom, spacing: spacing) {
                ForEach(days) { day in
                    let isToday = Calendar.current.isDateInToday(day.date)
                    Capsule(style: .continuous)
                        .fill(Color.primary.opacity(isToday ? 0.9 : (day.tokens > 0 ? 0.32 : 0.12)))
                        // A day with any work keeps a visible stub, so a quiet
                        // day reads as quiet rather than as missing.
                        .frame(
                            width: width,
                            height: day.tokens > 0
                                ? min(max(proxy.size.height * CGFloat(day.tokens) / CGFloat(peak), width), proxy.size.height)
                                : min(width, 2)
                        )
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(label)
    }
}

/// A figure with no percentage behind it, for a provider that reports one.
///
/// No bar: there is nothing to fill it with. A bar drawn at zero beside a real
/// balance would read as an empty account, which is the opposite of what a
/// healthy balance means.
///
/// No explanatory line under it either. It said that the provider reports no
/// limit to measure the figure against, which is true and is also the one
/// thing the card has already made obvious by having nothing else on it.
/// Claude Code's split of the week at the card's size: the heading, the bar
/// Settings draws (`ProductShareBar`) and the legend, in the card's type.
private struct ProductShareCardRow: View {
    let share: ProductShare

    var body: some View {
        VStack(alignment: .leading, spacing: DetailCardLayout.rowInternalSpacing) {
            Text(String.localized("Share of this week's usage"))
                .foregroundStyle(.primary)
                .lineLimit(1)
            ProductShareBar(rows: share.rows)
                .frame(height: DetailCardLayout.productShareBarHeight)
            // As many products a line as fit, then the next line: two of
            // Claude's names already fill the card, but four go two a line
            // rather than four down.
            LegendFlow(spacing: 10 * PanelMetrics.scale, lineSpacing: 3 * PanelMetrics.scale) {
                ForEach(Array(share.rows.enumerated()), id: \.offset) { index, row in entry(index, row) }
            }
        }
        .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(String.localized("Share of this week's usage"))
        .accessibilityValue(share.rows.map { "\($0.name) \(ProductShareRow.percent($0.percent))" }.joined(separator: ", "))
    }

    /// By position: nothing stops two products sharing a name.
    private func entry(_ index: Int, _ row: ProductShare.Row) -> some View {
        HStack(spacing: 4 * PanelMetrics.scale) {
            RoundedRectangle(cornerRadius: 2, style: .continuous)
                .fill(ProductShareInk.color(index))
                .frame(width: 7 * PanelMetrics.scale, height: 7 * PanelMetrics.scale)
            Text(verbatim: row.name)
                .foregroundStyle(.primary.opacity(0.9))
                .lineLimit(1)
            Text(verbatim: ProductShareRow.percent(row.percent))
                .foregroundStyle(.primary.opacity(0.45))
                .monospacedDigit()
        }
        .fixedSize()
    }
}

/// Lays its children out left to right at their own size, starting a new
/// line when the next would not fit. Four products fit two a line this way,
/// where a two-column grid, sized by its widest entry in each column, did
/// not.
private struct LegendFlow: Layout {
    let spacing: CGFloat
    let lineSpacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let frames = place(subviews, width: proposal.width ?? .infinity)
        let width = frames.map(\.maxX).max() ?? 0
        let height = frames.map(\.maxY).max() ?? 0
        return CGSize(width: proposal.width.map { min($0, width) } ?? width, height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (subview, frame) in zip(subviews, place(subviews, width: bounds.width)) {
            subview.place(at: CGPoint(x: bounds.minX + frame.minX, y: bounds.minY + frame.minY),
                          proposal: ProposedViewSize(frame.size))
        }
    }

    private func place(_ subviews: Subviews, width: CGFloat) -> [CGRect] {
        var frames: [CGRect] = []
        var x: CGFloat = 0
        var y: CGFloat = 0
        var lineHeight: CGFloat = 0
        for subview in subviews {
            let size = subview.sizeThatFits(.unspecified)
            if x > 0, x + size.width > width {
                x = 0
                y += lineHeight + lineSpacing
                lineHeight = 0
            }
            frames.append(CGRect(origin: CGPoint(x: x, y: y), size: size))
            x += size.width + spacing
            lineHeight = max(lineHeight, size.height)
        }
        return frames
    }
}

struct ValueRow: View {
    let title: String
    let value: String

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(title)
                .foregroundStyle(.primary)
                .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))

            Spacer(minLength: 0)

            Text(value)
                .font(.system(size: DetailCardLayout.rowFontSize, weight: .medium, design: .rounded))
                .foregroundStyle(.primary.opacity(0.9))
                .lineLimit(1)
                .layoutPriority(1)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(value)
    }
}

/// The account's chosen limit and span (#138), drawn statically at the card's
/// scale; Settings carries the pickers and per-point hover readout.
private struct QuotaCurveCardRow: View {
    let curve: UsageDetailCard.QuotaCurve
    let namesWindow: Bool
    let showsRemaining: Bool
    let warningAt: Double

    var body: some View {
        VStack(alignment: .leading, spacing: DetailCardLayout.rowInternalSpacing) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(localized: "Usage curve")
                    .foregroundStyle(.primary)
                    .fixedSize()
                if namesWindow {
                    Spacer(minLength: 0)
                    Text(verbatim: curve.window.name)
                        .foregroundStyle(.primary.opacity(0.45))
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
            }
            .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))

            if curve.series.isDrawable,
               let domain = curve.series.domain {
                QuotaCurvePlot(
                    series: curve.series,
                    showsRemaining: showsRemaining,
                    accent: curve.window.tint(warningAt: warningAt),
                    lineWidth: 1.5 * PanelMetrics.scale,
                    gridSteps: [0, 0.5, 1],
                    gridOpacity: 0.14
                )
                .frame(height: DetailCardLayout.quotaCurveHeight)

                HStack {
                    Text(verbatim: QuotaCurvePlot.axisTime(domain.lowerBound, span: curve.span))
                    Spacer(minLength: 8)
                    Text(verbatim: QuotaCurvePlot.axisTime(domain.upperBound, span: curve.span))
                }
                .font(.system(size: DetailCardLayout.footnoteFontSize, weight: .regular, design: .rounded))
                .foregroundStyle(.primary.opacity(0.45))
                .monospacedDigit()
                .frame(height: DetailCardLayout.footnoteHeight)
            } else {
                Text(localized: "Waiting for another reading…")
                    .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
                    .foregroundStyle(.primary.opacity(0.45))
                    .lineLimit(1)
                    .frame(height: DetailCardLayout.rowTextLineHeight, alignment: .leading)
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(
            namesWindow
                ? "\(String.localized("Usage curve")), \(curve.window.name)"
                : String.localized("Usage curve")
        )
        .accessibilityValue(QuotaCurvePlot.accessibilitySummary(of: curve.series, showsRemaining: showsRemaining))
    }
}

private struct MetricRow: View {
    let metric: UsageMetric
    let showsTrend: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: DetailCardLayout.rowInternalSpacing) {
            ValueRow(title: metric.label, value: metric.valueText)
            if showsTrend {
                MetricTrendLine(points: metric.history)
                    .frame(height: DetailCardLayout.chartHeight)
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel(metric.label)
                    .accessibilityValue(MetricTrendLine.summary(of: metric))
            }
        }
    }
}

/// A metric's series as a line, placed by time and scaled between its own
/// lowest and highest point, with the newest point marked.
///
/// **Static, like the days chart above it** — the panel never becomes key, so
/// a hover readout would not fire. Settings draws the same series with one.
/// **Placed by time, not by index**, so a gap in the program's points reads as
/// a gap rather than being closed up into an even line it never reported.
/// **One colour whichever way it moves**: lower is better for a first token's
/// time and worse for an output rate, and only the program knows which this is.
struct MetricTrendLine: View {
    let points: [UsageMetric.Point]
    var lineWidth: CGFloat = 1.5 * PanelMetrics.scale
    var colour: Color = .primary.opacity(0.75)

    /// Room round the plot so the line's ends and the newest point's mark are not cut.
    var inset: CGFloat { lineWidth * 2 }

    var body: some View {
        Canvas { context, size in
            guard let path = Self.path(points, in: size, inset: inset) else { return }
            context.stroke(path, with: .color(colour), style: StrokeStyle(lineWidth: lineWidth, lineCap: .round, lineJoin: .round))
            if let last = Self.location(of: points.count - 1, in: points, size: size, inset: inset) {
                let dot = lineWidth * 2.4
                context.fill(Path(ellipseIn: CGRect(x: last.x - dot / 2, y: last.y - dot / 2, width: dot, height: dot)),
                             with: .color(colour))
            }
        }
    }

    static func location(of index: Int, in points: [UsageMetric.Point], size: CGSize, inset: CGFloat) -> CGPoint? {
        guard points.indices.contains(index), let first = points.first, let last = points.last else { return nil }
        let span = last.at.timeIntervalSince(first.at)
        guard span > 0 else { return nil }
        let values = points.map(\.value)
        let low = values.min() ?? 0
        let high = values.max() ?? 0
        let width = max(size.width - inset * 2, 1)
        let height = max(size.height - inset * 2, 1)
        let point = points[index]
        let x = inset + width * CGFloat(point.at.timeIntervalSince(first.at) / span)
        let y = high > low
            ? inset + height * CGFloat(1 - (point.value - low) / (high - low))
            : size.height / 2
        return CGPoint(x: x, y: y)
    }

    private static func path(_ points: [UsageMetric.Point], in size: CGSize, inset: CGFloat) -> Path? {
        let locations = points.indices.compactMap { location(of: $0, in: points, size: size, inset: inset) }
        guard locations.count >= 2 else { return nil }
        var path = Path()
        path.addLines(locations)
        return path
    }

    static func summary(of metric: UsageMetric) -> String {
        let values = metric.history.map(\.value)
        guard let low = values.min(), let high = values.max() else { return metric.valueText }
        return .localized("\(metric.valueText). Lowest \(metric.text(for: low)), highest \(metric.text(for: high)).")
    }
}

private struct ProgressMetricRow: View {
    let title: String
    let resetDescription: String
    let progress: Double
    let accent: Color
    let percentageText: String
    let isSpent: Bool
    let showsRemaining: Bool
    var burn: BurnRate.Reading?
    var value: String?
    /// The allowance in its own unit, "5,843 / 6,000", beside the name. The line is
    /// the name's either way, so the row's height does not change.
    var amount: String?

    private var figureLabel: String {
        showsRemaining
            ? .localized("\(percentageText) Left")
            : .localized("\(percentageText) Used")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: DetailCardLayout.rowInternalSpacing) {
            // The name gets the row to itself. Sharing the line with the reset time falls
            // apart once a limit is scoped ("5-hour limit · Claude and GPT" next to "Resets
            // 9月6日 18:14" does not fit 250pt) and it was the *name* that got cut.
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(title)
                    .foregroundStyle(.primary)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .layoutPriority(1)

                if let amount {
                    Spacer(minLength: 0)
                    // Dim, like the reset line. **The figure outranks the name** (#123): a cut name
                    // still says which limit this is, a cut "5,843 / 6,…" says a wrong number. Above
                    // a million it is abbreviated (`creditAmount`) to leave the name its room.
                    Text(verbatim: amount)
                        .foregroundStyle(.primary.opacity(0.45))
                        .monospacedDigit()
                        .lineLimit(1)
                        .minimumScaleFactor(0.8)
                        .layoutPriority(2)
                }
            }
            .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))

            ProgressView(value: progress)
                .progressViewStyle(PulseProgressStyle(accent: accent))

            HStack(alignment: .firstTextBaseline, spacing: 8) {
                // **The word has to follow the figure.** `percentageText` is what is *left* when
                // the setting is on, and this said "Used" regardless ("12% Used" on the card
                // while the rail said "12% left"). Built outside the call, not as a ternary:
                // `Scripts/localization-keys.py` reads a conditional there as the bare tail,
                // "Left", which matched an unrelated key and let a missing one through.
                Text(figureLabel)
                    .font(.system(size: DetailCardLayout.rowFontSize, weight: .medium, design: .rounded))
                    .foregroundStyle(isSpent ? Color.pulseExhausted : .primary.opacity(0.9))
                    // **The figure keeps its line.** The reset line took the room first, and a long
                    // one (Russian's "Сброс 9 нояб., 00:00", an expiry in lots) folded "Осталось 58%"
                    // onto two lines, a row taller than the card is budgeted for. The reset line gives
                    // way instead.
                    .fixedSize()
                    // Swapped outright: a cross-fade drew two figures over each other, and a numeric
                    // roll left the digits blank mid-turn for most of a sweep, since every switch
                    // restarts it.
                    .contentTransition(.identity)

                Spacer(minLength: 0)

                Text(resetDescription)
                    .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
                    .foregroundStyle(.primary.opacity(0.45))
                    .lineLimit(1)
                    // Smaller before it is cut short.
                    .minimumScaleFactor(0.8)
                    .layoutPriority(1)
            }

            if let value {
                Text(verbatim: value)
                    .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
                    .foregroundStyle(.primary.opacity(0.45))
                    .lineLimit(1)
                    .minimumScaleFactor(0.85)
            }

            burnLine
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(title)
        .accessibilityValue(
            (showsRemaining
                ? String.localized("\(percentageText) left. \(resetDescription)")
                : String.localized("\(percentageText) used. \(resetDescription)"))
                + (amount.map { " \($0)" } ?? "")
        )
    }
}

extension ProgressMetricRow {
    /// How fast it is going and, only when the evidence carries it, when it runs out.
    /// One line, dimmer than the figures above because it is the one thing the
    /// provider did not say, though both halves are figures it *did* say, subtracted.
    /// It is absent far more often than present by design: a rate is measurable only
    /// while a limit is moving, and the prediction is offered only when it lands
    /// before the reset.
    @ViewBuilder
    var burnLine: some View {
        if let burn, !isSpent {
            Group {
                if let seconds = burn.timeToExhaustion {
                    Text(localized: "Runs out in \(BurnRate.approximate(seconds))")
                        .foregroundStyle(Color.pulseWarning.opacity(0.9))
                } else if burn.exhaustsBeforeReset {
                    // **The verdict without the time.** Beyond the horizon the hours are not worth
                    // stating but the answer still is; this was silent once, showing the good news
                    // and hiding the bad (a weekly window's exhaustion is nearly always further out
                    // than two hours, so most warnings).
                    Text(localized: "Won't last the window")
                        .foregroundStyle(Color.pulseWarning.opacity(0.9))
                } else {
                    Text(localized: "Expected to last the window")
                        .foregroundStyle(.primary.opacity(0.45))
                }
            }
            .font(.system(size: DetailCardLayout.rowFontSize, weight: .regular, design: .rounded))
            .lineLimit(1)
        }
    }
}

private struct PulseProgressStyle: ProgressViewStyle {
    let accent: Color

    func makeBody(configuration: Configuration) -> some View {
        UsageBar(
            fraction: configuration.fractionCompleted ?? 0,
            accent: accent,
            track: Color.primary.opacity(0.17),
            style: PanelMetrics.usageBarStyle,
            scale: PanelMetrics.scale
        )
        .frame(height: DetailCardLayout.progressBarHeight)
    }
}


/// The card's surface. Solid, the outline filled in one go. Glass, the body and
/// tail as **two pieces of glass the system fuses**: drawn as one outline, the
/// tail was thin enough to be all rim and refracted sharply and lighter than the
/// blurred body, like a crystal stuck onto the card. In a `GlassEffectContainer`
/// they join with one continuous surface and a smooth neck. Only the surface: the
/// content is masked to the whole outline. The spacing is what the pieces fuse
/// across; the tail already overlaps, so it only has to be small (40 rippled the
/// body's edge beside the tail).
struct LiquidBubbleSurface: View {
    let bubble: UsageBubbleShape
    let usesGlass: Bool

    var body: some View {
        if #available(macOS 26, *), usesGlass {
            GlassEffectContainer(spacing: 12 * PanelMetrics.scale) {
                ZStack {
                    PanelSurface(shape: bubble.only(.body), usesGlass: true)
                    PanelSurface(shape: bubble.only(.tail), usesGlass: true)
                }
            }
        } else {
            PanelSurface(shape: bubble, usesGlass: usesGlass)
        }
    }
}
#Preview("Detail card") {
    UsageDetailCard(
        usage: .unavailable(.claudeCode, reason: .loading),
        edge: .right,
        pointerCenter: DetailCardLayout.estimatedHeight / 2
    )
    .padding(40)
    .background(.gray)
}
