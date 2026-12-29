// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// Layout constants for the collapsed dock rail. Shared with
/// `FloatingPanelController.Layout` (which derives its panel sizes from
/// these plus `DetailCardLayout`) so the AppKit panel frame and the SwiftUI
/// content never drift apart.
enum DockLayout {
    static var width: CGFloat { 64 * PanelMetrics.scale }
    /// Measured from the panel's top edge, not the rail body's flat top: the concave
    /// flare takes the first `flareHeight`, so the visible room above the first ring
    /// is `verticalPadding - flareHeight`, and it must never drop below `flareHeight`
    /// or the ring clips against the flare (both styles clear it by 22pt).
    ///
    /// Softened ends carry a **written** 46pt, tuned against the flatter 24 × 38
    /// flare. Round ends **derive** it, so the first ring keeps its place in the end
    /// it is centred in: 54pt at standard size, 16pt longer, which is why this setting
    /// goes through `onLayoutChange?()` like the other rail metrics.
    static var verticalPadding: CGFloat {
        guard PanelMetrics.usesRoundEnds else { return 46 * PanelMetrics.scale }
        return flareHeight + cornerRadius - ringDiameter / 2 + endRingOffset
    }

    /// Room added at each end beyond what would sit the first ring on the centre of
    /// the rounded end: 20pt of black over that ring instead of 12pt beside it. Zero
    /// (concentric) was built first and read cramped; 0, 8 and 12 were compared and
    /// 8 picked. The bottom end gets the same. Zero with softened ends, whose 46pt
    /// padding is written, not derived: no end circle to be concentric with.
    static var endRingOffset: CGFloat {
        PanelMetrics.usesRoundEnds ? 8 * PanelMetrics.scale : 0
    }
    static var horizontalPadding: CGFloat { 10 * PanelMetrics.scale }

    static var ringDiameter: CGFloat { 36 * PanelMetrics.scale }
    static var ringLineWidth: CGFloat { 4 * PanelMetrics.scale }
    /// Gap between a ring and the percent label beneath it. Further with the
    /// time-until-reset arc on: it is drawn 5pt outside the ring's edge
    /// (`UsageRingView.clockGap` + its stroke), and a figure at the usual 6pt sat on
    /// it (issue #73).
    static var ringToTextSpacing: CGFloat { 6 * PanelMetrics.scale + clockReach }

    /// How much further the time-until-reset arc stands out than its ring: 5pt at
    /// standard size while on, nothing while off.
    static var clockReach: CGFloat { PanelMetrics.showsWindowClock ? 5 * PanelMetrics.scale : 0 }
    static var percentFontSize: CGFloat { 13 * PanelMetrics.scale }
    /// Rendered line height of the percent label, and its width at "100%".
    ///
    /// The AppKit frame is worked out from these before SwiftUI lays anything out,
    /// so they are budgets, and a **short** budget is a squeeze, not an
    /// approximation: the height was 15 while the line renders at 15.6–16.0 per unit
    /// of scale, which put ring *i* off from where hit testing looked, 6pt down a
    /// full rail. Measured with the real font (`.system(size:weight:.medium,
    /// design:.rounded)`, `.monospacedDigit()`) at all three sizes and rounded
    /// **up**: 15.6/16.0/15.6 for the height, 36.9/37.0/37.8 for the width. Anything
    /// needing a budget gets it this way, never by eye.
    static var percentTextHeight: CGFloat { 16 * PanelMetrics.scale }
    static var percentTextWidth: CGFloat { 38 * PanelMetrics.scale }
    /// Gap between the ring+label items, along the rail. The only measurement
    /// `RailSpacing` touches: rings keep their size and the rail grows around them.
    static var itemSpacing: CGFloat { 30 * PanelMetrics.scale * PanelMetrics.spacing }

    /// The second ring's geometry, all measured off the first so the two cannot
    /// drift. At standard scale the band between the icon's disc and the ring's inner
    /// edge is six points wide and the activity mark already rides its middle, so
    /// with a second ring the mark moves inward and the disc gives up two points;
    /// nothing outside this circle changes. As thick as the first ring and 1pt inside
    /// it, so the tracks read as one band.
    static var secondRingDiameter: CGFloat { ringDiameter - (ringLineWidth + secondRingGap) * 2 }
    static var secondRingLineWidth: CGFloat { ringLineWidth }
    static var secondRingGap: CGFloat { 1 * PanelMetrics.scale }

    /// Reach of the two convex corners on the rail's inner side.
    ///
    /// **Round ends** (`AppSettings.usesRoundEnds`): half the rail, so each end is a
    /// full half-circle sharing its centre line with the ring nearest it (12pt of
    /// black down both sides at standard size, a little more over it, see
    /// `endRingOffset`). Smoothed (`ContinuousCorner`), as every hand-drawn corner:
    /// at this radius the corner meets the flare with no straight edge, so the
    /// smoothing is drawn in within the corner's own reach.
    ///
    /// **Softened ends** (the default): 26pt as a fourth-order superellipse
    /// (`DockBerthShape.appendCorner`), which reads tighter than its radius, about a
    /// 14pt circular corner. That is the look Pulse shipped with.
    ///
    /// Constrained by `cornerRadius + flareWidth <= width`: corner and flare share the
    /// rail's top and bottom edges. Both styles land on exactly `width`.
    static var cornerRadius: CGFloat {
        PanelMetrics.usesRoundEnds ? width / 2 : 26 * PanelMetrics.scale
    }
    /// How far the concave flare rises above the rail body's flat top edge (and
    /// drops below its bottom edge) on its way to the screen edge. With round ends it
    /// is the end's own circle turned inside out, so the end is one S-curve into the
    /// screen edge rather than a corner and a shoulder. Softened ends keep the
    /// written 24.
    static var flareHeight: CGFloat {
        PanelMetrics.usesRoundEnds ? cornerRadius : 24 * PanelMetrics.scale
    }
    /// How far in from the screen edge the flare starts sweeping. With round ends,
    /// the rest of the rail the corner does not take, so `cornerRadius + flareWidth`
    /// is `width` and the flat top edge has no length (a top rail with labels is
    /// thicker and keeps a short flat run). Softened ends keep the written 38.
    static var flareWidth: CGFloat {
        PanelMetrics.usesRoundEnds ? width - cornerRadius : 38 * PanelMetrics.scale
    }

    static var itemHeight: CGFloat { ringDiameter + ringToTextSpacing + percentTextHeight }

    static var labelLeads: Bool { PanelMetrics.labelAboveRing }

    /// How far into its item a ring starts: nothing unless the label is above it.
    /// **Everything that locates a ring must add this**, drawing and hit testing
    /// alike, or a click lands on the number.
    static func ringOffsetInItem(on axis: PanelEdge.Axis) -> CGFloat {
        guard labelLeads, showsPercentages(on: axis) else { return 0 }
        return percentTextHeight + ringToTextSpacing
    }

    /// Whether an item carries its percent label. A setting on both axes with
    /// opposite defaults: down a side it costs nothing, across the top it is a second
    /// line under the menu bar.
    static func showsPercentages(on axis: PanelEdge.Axis) -> Bool {
        axis == .vertical
            ? PanelMetrics.sideRailShowsPercentages
            : PanelMetrics.topRailShowsPercentages
    }

    /// The room left at each end of the rail, before the first ring. Less when
    /// floating: docked, the flare carves `flareHeight` out of each end, so subtracting
    /// it keeps the *visible* breathing room the same (off the edge the whole 54pt
    /// would show against a 30pt gap between rings), and seats the end ring in the
    /// capsule's round end where it sits in the docked rail's.
    static func endPadding(docked: Bool) -> CGFloat {
        docked ? verticalPadding : verticalPadding - flareHeight
    }

    /// One item's extent **along** the rail: the ring stacked over its label, and
    /// across the top the **wider of the two**. It used to be the ring alone, on the
    /// premise that the label is narrower; measured, "100%" is *wider* (by 1.5 / 1.0 /
    /// 1.1pt at small / standard / large), so a top rail was a point short per ring,
    /// the stack was squeezed and every label rendered as "10…".
    static func itemLength(on axis: PanelEdge.Axis, docked: Bool = true) -> CGFloat {
        guard showsPercentages(on: axis) else { return ringDiameter }
        if labelsBeside(on: axis, docked: docked) { return ringDiameter + ringToTextSpacing + percentTextWidth }
        return axis == .vertical ? itemHeight : max(ringDiameter, percentTextWidth)
    }

    /// A rail lying across and standing free, with labels on, laid out in one of two
    /// proportions of its own. The top dock's proportion on a free pill (labels
    /// stacked, 10pt above and below, 30pt between rings) read as cramped top to
    /// bottom and scattered side to side. Docked to the top it keeps that proportion.
    static func freeAcrossWithLabels(on axis: PanelEdge.Axis, docked: Bool) -> Bool {
        axis == .horizontal && !docked && showsPercentages(on: .horizontal)
    }

    /// The free lying rail's labels **beside** their rings
    /// (`AppSettings.freeAcrossFiguresBeside`): the upright rail's thickness, longer.
    static func labelsBeside(on axis: PanelEdge.Axis, docked: Bool) -> Bool {
        freeAcrossWithLabels(on: axis, docked: docked) && PanelMetrics.freeAcrossFiguresBeside
    }

    /// The free lying rail's labels **under** their rings, the default: the
    /// rings closer together and more room above and below than the top dock.
    static func labelsStackedFree(on axis: PanelEdge.Axis, docked: Bool) -> Bool {
        freeAcrossWithLabels(on: axis, docked: docked) && !PanelMetrics.freeAcrossFiguresBeside
    }

    /// The gap between items along the rail; tighter on a free lying rail, whose
    /// items already sit apart by their labels' width.
    static func gap(on axis: PanelEdge.Axis, docked: Bool = true) -> CGFloat {
        if labelsBeside(on: axis, docked: docked) { return 18 * PanelMetrics.scale * PanelMetrics.spacing }
        if labelsStackedFree(on: axis, docked: docked) { return 20 * PanelMetrics.scale * PanelMetrics.spacing }
        return itemSpacing
    }

    /// What the line between the services and this Mac's figures adds to the gap it
    /// stands in, so that it is 28pt in all. Nothing where the gap is that wide
    /// already; with figures beside the rings it is 18pt, and the line sat against
    /// the ring after it.
    static func dividerRoom(on axis: PanelEdge.Axis, docked: Bool = true) -> CGFloat {
        max(28 * PanelMetrics.scale - gap(on: axis, docked: docked), 0)
    }

    /// How far before the first of this Mac's figures the middle of the line is.
    ///
    /// **The middle of what is seen, not of the gap.** A figure's line has 2.5pt empty
    /// above and below its digits, and a ring is drawn half its stroke outside its
    /// 36pt, its time arc further still: halfway between the two boxes, the line hung
    /// 3pt nearer the ring under it than the figure over it.
    static func dividerLead(on axis: PanelEdge.Axis, docked: Bool = true) -> CGFloat {
        let half = (gap(on: axis, docked: docked) + dividerRoom(on: axis, docked: docked)) / 2
        // A figure beside its ring rarely fills the width of "100%".
        if labelsBeside(on: axis, docked: docked) { return half + 4 * PanelMetrics.scale }
        let digits = 2.5 * PanelMetrics.scale, ring = -ringLineWidth / 2
        let labelled = axis == .vertical && showsPercentages(on: axis)
        let before = labelled && !labelLeads ? digits : ring - clockReach
        let after = labelled && labelLeads ? digits : ring
        return half + (before - after) / 2
    }

    static func crossPadding(on axis: PanelEdge.Axis, docked: Bool = true) -> CGFloat {
        labelsStackedFree(on: axis, docked: docked) ? 14 * PanelMetrics.scale : horizontalPadding
    }

    /// The rail's extent **across** its run. `width` is deliberately more than a ring
    /// and its padding, so a top rail without labels keeps the same proportion; with
    /// labels there is a second line to make room for. Down a side this is always
    /// `width`, because the berth's flare and corners share it (`cornerRadius +
    /// flareWidth <= width`) and narrowing it would fold the shape in on itself.
    static func thickness(on axis: PanelEdge.Axis, docked: Bool = true) -> CGFloat {
        guard axis == .horizontal, showsPercentages(on: .horizontal),
              !labelsBeside(on: axis, docked: docked) else { return width }
        let insets = crossInsets(on: axis, docked: docked)
        return itemHeight + insets.leading + insets.trailing
    }

    /// The padding either side of the items across the rail.
    ///
    /// **The ring's side gets 10pt more while the time-until-reset arc is on**, when
    /// the rail lies across with figures stacked over or under the rings: the arc
    /// stands 5pt further out, and with figures above the rings at the top dock it
    /// sat 3pt off the rail's bottom edge, under a notch's housing of black (issue
    /// #78). 5pt alone read cramped; 10 was picked by eye. The figures' side is
    /// unchanged (`ringToTextSpacing` allows for the arc), and down a side or with
    /// figures beside or off, the rail is wide enough already.
    static func crossInsets(on axis: PanelEdge.Axis,
                            docked: Bool = true) -> (leading: CGFloat, trailing: CGFloat) {
        let padding = crossPadding(on: axis, docked: docked)
        guard axis == .horizontal, showsPercentages(on: .horizontal),
              !labelsBeside(on: axis, docked: docked) else { return (padding, padding) }
        let extra = PanelMetrics.showsWindowClock ? 10 * PanelMetrics.scale : 0
        return labelLeads ? (padding, padding + extra) : (padding + extra, padding)
    }

    /// Rail length for a number of providers: end padding, the items and the gaps.
    /// Providers can be switched off, so it is not a constant.
    /// `divided`: services and this Mac's figures both, with the line between them.
    static func length(
        for itemCount: Int, divided: Bool = false, on axis: PanelEdge.Axis, docked: Bool = true
    ) -> CGFloat {
        let count = CGFloat(max(itemCount, 1))
        return endPadding(docked: docked) * 2 + itemLength(on: axis, docked: docked) * count
            + gap(on: axis, docked: docked) * (count - 1)
            + (divided ? dividerRoom(on: axis, docked: docked) : 0)
    }

    static func size(
        for itemCount: Int, divided: Bool = false, on axis: PanelEdge.Axis, docked: Bool = true
    ) -> CGSize {
        let along = length(for: itemCount, divided: divided, on: axis, docked: docked)
        let across = thickness(on: axis, docked: docked)
        return axis == .vertical
            ? CGSize(width: across, height: along)
            : CGSize(width: along, height: across)
    }

    /// Where a ring's centre sits **across** the rail. Items are centred in the
    /// rail's thickness and an item's thickness depends on its label, so this is not
    /// half the rail: down a side only the ring is that wide, across the top the
    /// label stacked under it counts.
    static func ringCentreAcross(on axis: PanelEdge.Axis, docked: Bool = true) -> CGFloat {
        if labelsBeside(on: axis, docked: docked) { return thickness(on: axis, docked: docked) / 2 }
        let item = axis == .vertical
            ? ringDiameter
            : (showsPercentages(on: axis) ? itemHeight : ringDiameter)
        guard axis == .horizontal, showsPercentages(on: axis) else {
            return (thickness(on: axis, docked: docked) - item) / 2 + ringDiameter / 2
        }
        return crossInsets(on: axis, docked: docked).leading + ringOffsetInItem(on: axis) + ringDiameter / 2
    }

    static func firstRingAlong(docked: Bool = true, on axis: PanelEdge.Axis = .vertical) -> CGFloat {
        // How far into its item the ring's centre sits, **along the rail**.
        //
        // Down a side the item is the ring stacked over its label, so this is
        // the label's share when it leads plus half a ring. Across the top the
        // stack runs the other way and the ring is simply centred in the
        // item's width — which is *not* half a ring once the item is as wide
        // as the label, and the label is the wider of the two.
        // Beside, the ring leads its item — or follows the label, when the
        // label is set to come first.
        // Beside, the ring leads its item: the setting that put the figure
        // there says *right* of the ring, so "above" does not move it left.
        let intoItem = if labelsBeside(on: axis, docked: docked) {
            ringDiameter / 2
        } else if axis == .vertical {
            ringOffsetInItem(on: axis) + ringDiameter / 2
        } else {
            itemLength(on: axis) / 2
        }
        return endPadding(docked: docked) + intoItem
    }
    static func ringStep(on axis: PanelEdge.Axis, docked: Bool = true) -> CGFloat {
        itemLength(on: axis, docked: docked) + gap(on: axis, docked: docked)
    }

    /// Rail length with every provider switched on, which the panel must leave room
    /// for. Docked is the longer of the two, except lying across, where a free rail
    /// with labels beside the rings is longer: the window may grow, never the rail
    /// outgrow it.
    static func maximumLength(on axis: PanelEdge.Axis, capacity: Int = PanelMetrics.railCapacity) -> CGFloat {
        max(length(for: capacity, divided: true, on: axis, docked: true),
            length(for: capacity, divided: true, on: axis, docked: false))
    }

    static func height(for itemCount: Int) -> CGFloat {
        length(for: itemCount, on: .vertical)
    }

    /// What the rail hides down to when the pointer is elsewhere: a sliver against
    /// the screen edge. Six points is enough to see and, welded to the display's
    /// edge, easy to hit by throwing the pointer at it. The tracking area is wider
    /// than the drawing, so approaching from inside works.
    static var collapsedWidth: CGFloat { 6 * PanelMetrics.scale }
    static var collapsedHeight: CGFloat { 96 * PanelMetrics.scale }
    static var collapsedHitWidth: CGFloat { 20 * PanelMetrics.scale }

    static func collapsedSize(on axis: PanelEdge.Axis) -> CGSize {
        axis == .vertical
            ? CGSize(width: collapsedWidth, height: collapsedHeight)
            : CGSize(width: collapsedHeight, height: collapsedWidth)
    }

    static func collapsedHitSize(on axis: PanelEdge.Axis) -> CGSize {
        axis == .vertical
            ? CGSize(width: collapsedHitWidth, height: collapsedHeight)
            : CGSize(width: collapsedHeight, height: collapsedHitWidth)
    }

    /// The tallest the rail gets with what is switched on now. The window is kept at
    /// this height while a reading changes the rail (a split account's second ring is
    /// budgeted) and resized only when a setting changes. See
    /// `AppSettings.railSlotCount`.
    static var maximumHeight: CGFloat { height(for: PanelMetrics.railCapacity) }
}

/// A provider's place in the rail: what it reports, and the one window its
/// ring shows. The ring's window is resolved by the caller because the choice
/// is a setting, and the rail shouldn't have to know about settings.
struct RailEntry: Identifiable, Equatable {
    let usage: ProviderUsage
    let headline: UsageWindow?
    /// Whether this provider's CLI is working now (shown as a turning mark).
    var isRunning: Bool = false
    var isRefreshing: Bool = false
    var tint: Color?
    /// An unsplit account's slot keeps the account's own id, so nothing stored
    /// before slots existed stops matching.
    var slot: RailSlot
    /// The account's label, and the model group after it where an account has
    /// been split into one ring per group.
    var title: String
    /// How much of the headline window's clock to draw, or nil to leave the outer
    /// arc off (setting off, or the window does not report enough).
    var windowClock: Double?
    /// What to draw in the ring when there is no percentage. DeepSeek reports
    /// prepaid credit and no allowance, so on "balance only" there is no fraction
    /// but there *is* a figure, and an em dash beside a good balance reads as a
    /// failed provider. Nil elsewhere, where nothing known means nothing known.
    var figure: String?
    var second: UsageWindow?
    /// Show what is left rather than what is gone, figure and arc together.
    /// Carried on the entry because the item is built from it and does not see
    /// settings.
    var showsRemaining: Bool = false
    /// The robot in place of the provider's mark, or nil for the mark.
    var robot: RobotCue?

    var id: String { slot.id }
}

/// The rail, in whatever state it is in: full, collapsed to a sliver, or between.
/// The two states used to be separate views swapped by a transition, which made
/// the sliver read as *disappearing* while a rail *appeared*. It is one berth
/// whose size and outline animate, with the rings fading in once it is open
/// enough to hold them.
struct UsageDockView: View {
    let entries: [RailEntry]
    /// Figures about this Mac, after the services (`SystemTool`).
    var tools: [SystemTool] = []
    var monitor: SystemMonitor?
    let selectedSlot: String?
    let edge: PanelEdge
    /// Fused to a screen edge, or free. Only the silhouette changes: docked it
    /// flares into the edge, floating it closes into a capsule.
    var isDocked: Bool = true
    var isExpanded: Bool = true
    var notchSize: CGSize?
    var pull: CGFloat = 0
    var thinning: CGFloat = 0
    var parted: CGFloat = 0
    /// How hard the hand is pulling, 0 to 1, which thins the neck as well as
    /// how far the rail has got: on a quick pull the rail trails the hand.
    var tension: CGFloat = 0
    var fusion: CGFloat = 0
    var motion: CGVector = .zero
    /// Colours the sliver when a limit is close enough that hiding the rail
    /// would be hiding something worth seeing.
    var alert: Color?
    var usesGlass: Bool = false
    var animatesActivity: Bool = true
    /// Called as the pointer arrives on a provider's ring. The details flyout
    /// follows the pointer rather than a click, so this is what drives
    /// selection. Leaving is handled by `PanelPointerWatcher`, not here.
    let onEnter: (RailEntry) -> Void
    /// The accessibility/default action for a provider ring. Physical clicks
    /// are resolved by `FloatingPanel`, which owns mouse input ahead of SwiftUI.
    var onEnterTool: (SystemTool) -> Void = { _ in }
    var onRefresh: (AccountKey) -> Void = { _ in }
    /// Called as the pointer arrives on the collapsed sliver.
    var onOpen: () -> Void = {}

    private var railSize: CGSize { 
        DockLayout.size(for: entries.count + tools.count, divided: isDivided, on: edge.axis, docked: isDocked)
    }
    private var isDivided: Bool { !entries.isEmpty && !tools.isEmpty }

    private var shownPull: CGFloat { isDocked && isExpanded ? max(pull, 0) : 0 }

    /// How much a throw at `motion` stretches the surface: up to 14% at
    /// 2600pt a second along the way it is going, and 35% of that thinner
    /// across. The figures are codenotch's, which the user liked.
    private var stretch: (scale: CGSize, anchor: UnitPoint) {
        // **Docked, only along the edge.** Stretched across it, the neck and
        // its foot were pushed off the edge they are joined to.
        let motion = isDocked
            ? (edge.isVertical ? CGVector(dx: 0, dy: motion.dy) : CGVector(dx: motion.dx, dy: 0))
            : motion
        let speed = hypot(motion.dx, motion.dy)
        let amount = min(speed / 2600, 1) * 0.14
        guard amount > 0.001 else { return (CGSize(width: 1, height: 1), .center) }
        if abs(motion.dx) >= abs(motion.dy) {
            return (CGSize(width: 1 + amount, height: 1 - 0.35 * amount), motion.dx > 0 ? .trailing : .leading)
        }
        return (CGSize(width: 1 - 0.35 * amount, height: 1 + amount), motion.dy > 0 ? .top : .bottom)
    }

    private var pullOffset: CGSize {
        let p = shownPull
        return switch edge {
        case .right: CGSize(width: -p, height: 0)
        case .left: CGSize(width: p, height: 0)
        case .top: CGSize(width: 0, height: p)
        case .bottom: CGSize(width: 0, height: -p)
        }
    }
    private var currentSize: CGSize {
        isExpanded ? railSize : DockLayout.collapsedSize(on: edge.axis)
    }

    var body: some View {
        // Laid out at full size whatever it is drawing, so nothing around it
        // moves as it opens and closes.
        ZStack(alignment: edge.stackAlignment) {
            berth
                // A quick throw draws the surface out behind the rings, the
                // front staying with the hand, and thins it a little.
                .scaleEffect(stretch.scale, anchor: stretch.anchor)

            rings
                // Carried with the body as it is pulled off the edge. Never
                // past the edge: a spring settling back overshoots below zero.
                .offset(pullOffset)
                // Still in the tree while collapsed, so nothing moves as it
                // opens; but nothing in it may animate for nobody.
                .opacity(isExpanded ? 1 : 0)
                // Its own timing, overriding the spring the shape rides on:
                // the contents appear once the berth has opened enough to hold
                // them, and are gone before it closes. Without the delay they
                // fade up over a shape that is still a sliver, which is the
                // giveaway that these were ever two separate things.
                .animation(
                    .easeOut(duration: isExpanded ? 0.18 : 0.10)
                        .delay(isExpanded ? 0.12 : 0),
                    value: isExpanded
                )
        }
        .frame(width: railSize.width, height: railSize.height)
        .allowsHitTesting(notchSize == nil || isExpanded)
        .accessibilityHidden(notchSize != nil && !isExpanded)
        // No drag handle lives here: a press reaches a view inside `NSHostingView` only
        // if SwiftUI claims it first, so the berth (`PanelSurface`) is hit-testable to
        // claim the empty black between the rings. A shape laid over a handle to claim
        // them once swallowed the press and nothing could be dragged. The window takes
        // its own mouse events (`FloatingPanel`, before any SwiftUI hit testing).
        .accessibilityElement(children: .contain)
        .accessibilityLabel(String.localized("Provider usage selector"))
    }

    @ViewBuilder
    private var berth: some View {
        if let notchSize {
            let surface = PanelHitArea.notchSurface(rail: CGRect(origin: .zero, size: railSize), notchSize: notchSize)
            PanelSurface(
                shape: NotchBerthShape(notchSize: notchSize, openness: isExpanded ? 1 : 0,
                                       pull: shownPull, thinning: max(thinning, tension), parted: parted),
                usesGlass: usesGlass,
                screenEdge: .top
            )
            .overlay {
                // The hardware housing replaces the ordinary collapsed
                // sliver. Keep its one useful signal as a thin line directly
                // under the housing; expanded rings already carry the colour.
                if !isExpanded, let alert {
                    NotchAlertShape(notchSize: notchSize)
                        .fill(alert)
                        .allowsHitTesting(false)
                        .accessibilityHidden(true)
                }
            }
            // Wider than the surface by the room the fillets sweep into at
            // the screen edge; the shape insets that back off for the body.
            .frame(width: surface.width + DockLayout.flareWidth * 2, height: surface.height)
            .offset(y: surface.minY)
            .frame(width: railSize.width, height: railSize.height, alignment: .top)
        } else {
            ordinaryBerth
        }
    }

    private var ordinaryBerth: some View {
        let shape = DockBerthShape(edge: edge, isDocked: isDocked, openness: isExpanded ? 1 : 0,
                                   pull: shownPull, thinning: max(thinning, tension), parted: parted, fusion: fusion)

        return PanelSurface(
            shape: shape,
            usesGlass: usesGlass,
            // Only the sliver carries the alert colour: expanded, the rings
            // already say which limit is where.
            tint: isExpanded ? nil : alert,
            screenEdge: isDocked ? edge.screenSide : []
        )
            .frame(width: currentSize.width, height: currentSize.height)
            .overlay(alignment: edge.stackAlignment) {
                // Only while collapsed, and only over the sliver: a tracking
                // area on the full band would open the panel from sixty points
                // of empty air.
                if !isExpanded {
                    let hit = DockLayout.collapsedHitSize(on: edge.axis)
                    Color.clear
                        .frame(width: hit.width, height: hit.height)
                        .contentShape(.rect)
                        .background(PointerEntryReporter(onEnter: onOpen))
                        .accessibilityElement()
                        .accessibilityLabel(String.localized("Show usage panel"))
                }
            }
    }

    private var rings: some View {
        // One set of views whichever way the rail runs (`AnyLayout`), so re-docking from
        // a side to the top carries the rings round instead of rebuilding them.
        let spacing = DockLayout.gap(on: edge.axis, docked: isDocked)
        let stack = edge.isVertical
            ? AnyLayout(VStackLayout(spacing: spacing))
            : AnyLayout(HStackLayout(spacing: spacing))

        return stack {
            ForEach(entries) { entry in
                UsageDockItem(
                    entry: entry,
                    isSelected: selectedSlot == entry.slot.id,
                    isInteractive: isExpanded,
                    showsPercentage: DockLayout.showsPercentages(on: edge.axis),
                    labelBeside: DockLayout.labelsBeside(on: edge.axis, docked: isDocked),
                    animatesActivity: animatesActivity,
                    onEnter: { onEnter(entry) },
                    onRefresh: { onRefresh(entry.slot.account) }
                )
                // **Every item takes exactly the length it was budgeted.** `DockLayout` sizes the
                // rail before SwiftUI lays out, and hit testing steps along it in those units; an
                // item at its natural size shifts every later ring and the error accumulates
                // (12.6pt at eleven rings, from a label narrower than its budget).
                .frame(
                    width: edge.isVertical ? nil : DockLayout.itemLength(on: .horizontal, docked: isDocked),
                    height: edge.isVertical ? DockLayout.itemLength(on: .vertical) : nil
                )
            }
            if let monitor {
                ForEach(tools) { tool in
                    SystemToolItem(
                        tool: tool, monitor: monitor,
                        isSelected: selectedSlot == tool.slotID,
                        isInteractive: isExpanded,
                        showsPercentage: DockLayout.showsPercentages(on: edge.axis),
                        labelBeside: DockLayout.labelsBeside(on: edge.axis, docked: isDocked),
                        onEnter: { onEnterTool(tool) }
                    )
                    .frame(
                        width: edge.isVertical ? nil : DockLayout.itemLength(on: .horizontal, docked: isDocked),
                        height: edge.isVertical ? DockLayout.itemLength(on: .vertical) : nil
                    )
                    .overlay(alignment: edge.isVertical ? .top : .leading) {
                        if tool == tools.first, isDivided {
                            // From the line's near edge, where the overlay puts it, to its middle.
                            let lead = DockLayout.dividerLead(on: edge.axis, docked: isDocked)
                                + SystemToolDivider.thickness / 2
                            SystemToolDivider(isVertical: edge.isVertical)
                                .offset(x: edge.isVertical ? 0 : -lead, y: edge.isVertical ? -lead : 0)
                        }
                    }
                    .padding(
                        edge.isVertical ? .top : .leading,
                        tool == tools.first && isDivided ? DockLayout.dividerRoom(on: edge.axis, docked: isDocked) : 0
                    )
                }
            }
        }
        // End padding follows the run: the flare needs it at the rail's ends whichever
        // way it lies.
        .padding(edge.isVertical ? .vertical : .horizontal, DockLayout.endPadding(docked: isDocked))
        .padding(edge.isVertical ? .leading : .top, DockLayout.crossInsets(on: edge.axis, docked: isDocked).leading)
        .padding(edge.isVertical ? .trailing : .bottom, DockLayout.crossInsets(on: edge.axis, docked: isDocked).trailing)
        .frame(width: railSize.width, height: railSize.height)
    }
}

private struct UsageDockItem: View {
    let entry: RailEntry
    let isSelected: Bool
    /// False while the rail is collapsed: the rings are still in the tree, invisible,
    /// and one with a live tracking area would open a card for a provider nobody
    /// can see.
    let isInteractive: Bool
    /// False for a rail lying across the top with the labels switched off,
    /// which is the default there — see `AppSettings.topRailShowsPercentages`.
    var showsPercentage: Bool = true
    var labelBeside: Bool = false
    var animatesActivity: Bool = true
    let onEnter: () -> Void
    let onRefresh: () -> Void

    private var usage: ProviderUsage { entry.usage }
    private var headline: UsageWindow? { entry.headline }

    var body: some View {
        // The label goes above or below on a setting. `ringOffsetInItem` is the same
        // swap as a number and hit testing runs on it: they must not disagree.
        let layout = labelBeside
            ? AnyLayout(HStackLayout(spacing: DockLayout.ringToTextSpacing))
            : AnyLayout(VStackLayout(spacing: DockLayout.ringToTextSpacing))
        layout {
            if DockLayout.labelLeads && !labelBeside { sizedLabel }

            ring

            // Beside, always after the ring: the switch that put it there
            // says *right* of the ring (issue #73).
            if !DockLayout.labelLeads || labelBeside { sizedLabel }
        }
        .contentShape(.rect)
        .background {
            if isInteractive { PointerEntryReporter(onEnter: onEnter) }
        }
        .accessibilityElement(children: .ignore)
        // The entry's title, not the provider's name: a split provider draws
        // two rings from one login, and named by the provider alone VoiceOver
        // reads out the same thing twice.
        .accessibilityLabel(String.localized("\(entry.title) usage"))
        .accessibilityValue(accessibilityValue)
        .accessibilityHint(String.localized("Activate to refresh usage."))
        .accessibilityAddTraits(.isButton)
        .accessibilityAction(named: Text(String.localized("Refresh usage")), onRefresh)
    }

    /// Lifted out of `body`: type-checking the initializer inline exceeded the
    /// compiler's budget.
    private var ring: some View {
        UsageRingView(
            provider: usage.provider,
            usedFraction: headline?.usedFraction,
            hasReading: headline != nil || entry.figure != nil,
            chosenTint: entry.tint,
            isSpent: UsageTint.isSpent(headline),
            showsRemaining: entry.showsRemaining,
            diameter: DockLayout.ringDiameter,
            lineWidth: DockLayout.ringLineWidth,
            isBusy: entry.isRunning,
            isRefreshing: entry.isRefreshing,
            animatesActivity: animatesActivity,
            highlight: isSelected,
            windowClockFraction: entry.windowClock,
            secondFraction: entry.second?.usedFraction,
            secondIsSpent: UsageTint.isSpent(entry.second),
            robot: entry.robot,
            isLive: isInteractive,
            account: usage.account
        )
        .scaleEffect(isSelected ? 1.06 : 1)
    }

    /// Beside its ring the label takes exactly its budgeted width, held
    /// against the ring, so a short "0%" does not slide the ring along —
    /// the hit testing steps in budgeted units (`DockLayout.firstRingAlong`).
    @ViewBuilder
    private var sizedLabel: some View {
        if labelBeside {
            percentLabel.frame(width: DockLayout.percentTextWidth, alignment: .leading)
        } else {
            percentLabel
        }
    }

    /// An em dash rather than 0% when nothing is known: a zero reads as "used
    /// nothing" or, flipped, "nothing left".
    @ViewBuilder
    private var percentLabel: some View {
        if showsPercentage {
            Text(headline?.percentText(remaining: entry.showsRemaining) ?? entry.figure ?? "—")
                .font(.system(size: DockLayout.percentFontSize, weight: .medium, design: .rounded))
                // Money's length is unbounded ("¥9.40" fits where "$1,234.56" does not), so it
                // shrinks to fit rather than being cut off.
                .lineLimit(1)
                .minimumScaleFactor(0.6)
                // A spent limit colours the figure too. At ring size a fourth
                // hue on the stroke alone would read as the third.
                .foregroundStyle(
                    UsageTint.isSpent(headline)
                        ? Color.pulseExhausted
                        : .primary.opacity(headline == nil && entry.figure == nil ? 0.4 : 1)
                )
                .monospacedDigit()
                .opacity(entry.isRefreshing ? 0.4 : 1)
                .animation(.easeOut(duration: 0.2), value: entry.isRefreshing)
                .contentTransition(.numericText())
                .animation(
                    .spring(response: 0.5, dampingFraction: 0.85),
                    value: headline?.percentText(remaining: entry.showsRemaining) ?? entry.figure
                )
        }
    }

    private var accessibilityValue: String {
        let reading = headline.map { window in
            entry.showsRemaining
                ? String.localized("\(window.percentText(remaining: true)) left, \(window.name)")
                : String.localized("\(window.percentText) used, \(window.name)")
        } ?? String.localized("No reading")
        return entry.isRefreshing
            ? "\(reading). \(String.localized("Refreshing…"))"
            : reading
    }
}

/// A vertical "berth" for the collapsed rail, like a Dynamic Island or a browser
/// tab's flared root: the rail grows out of the screen's right edge. The right
/// edge is flush for the full height, the body is inset by `flareHeight` top and
/// bottom, and each end sweeps out through a concave fillet tangent to both the
/// body and the edge. The flare lives inside the bounding rect, so
/// `DockLayout.verticalPadding` must stay >= `flareHeight` or content above the
/// body's flat top is clipped.
struct DockBerthShape: Shape {
    /// Which screen edge the rail is flush against. Drawn once facing right, then
    /// mirrored (left) or turned a quarter (top): the outline has no asymmetric
    /// detail, so transforming the path is exact and avoids a second copy.
    var edge: PanelEdge = .right
    /// Off the edge there is nothing to fuse with, so the flare gives way to a
    /// capsule; an edge-hugging silhouette mid-desktop reads as a rendering fault.
    var isDocked: Bool = true

    /// How far open the berth is: 0 is the collapsed sliver, 1 the full rail. The
    /// sliver is this shape with flare and corners wound down (corner radius equal to
    /// the whole width), so the two animate as one object.
    var openness: CGFloat = 1

    /// How far a docked rail is drawn off its edge while pulled away or drawn on; the
    /// gap is the liquid neck (`DropletTether`), drawn outside the frame.
    var pull: CGFloat = 0
    /// Standing free, how much it still has the docked rail's corners: 1 as it lets
    /// go, easing to 0 (capsule), so the outline rounds off over frames.
    var thinning: CGFloat = 0
    var parted: CGFloat = 0
    var fusion: CGFloat = 0

    /// Lets the outline itself interpolate instead of fading one shape into another.
    var animatableData: AnimatablePair<CGFloat, AnimatablePair<CGFloat, CGFloat>> {
        get { AnimatablePair(openness, AnimatablePair(pull, thinning)) }
        set {
            openness = newValue.first
            pull = newValue.second.first
            thinning = newValue.second.second
        }
    }

    private var flareHeight: CGFloat { DockLayout.flareHeight * openness }
    private var flareWidth: CGFloat { DockLayout.flareWidth * openness }
    private var cornerRadius: CGFloat {
        DockLayout.collapsedWidth
            + (DockLayout.cornerRadius - DockLayout.collapsedWidth) * openness
    }

    func path(in rect: CGRect) -> Path {
        guard isDocked else { return floating(in: rect) }
        let pulled = pull * min(max(openness, 0), 1)
        if pulled > 0.01 { return tethered(in: rect, pull: pulled) }

        switch edge {
        case .right:
            return facingRight(in: rect)

        case .left:
            return facingRight(in: rect).applying(
                CGAffineTransform(translationX: rect.width, y: 0).scaledBy(x: -1, y: 1)
            )

        case .bottom:
            let canonical = CGRect(x: 0, y: 0, width: rect.height, height: rect.width)
            return facingRight(in: canonical).applying(
                CGAffineTransform(a: 0, b: 1, c: -1, d: 0, tx: rect.width, ty: 0)
            )

        case .top:
            let canonical = CGRect(x: 0, y: 0, width: rect.height, height: rect.width)
            return facingRight(in: canonical).applying(
                CGAffineTransform(a: 0, b: -1, c: 1, d: 0, tx: 0, ty: rect.height)
            )
        }
    }

    /// A true capsule, with SwiftUI's continuous ends (2026-12-03). Not the rail's own
    /// fourth-order superellipse: at this width the two corners of an end meet with no
    /// straight edge between them, and that reads as a flattened lozenge; Apple's
    /// continuous capsule stays round. With `AppSettings.usesRoundEnds` on, the docked
    /// rail's ends match it, less the flare.
    private func floating(in rect: CGRect) -> Path {
        let capsule = min(rect.width, rect.height) / 2
        let docked = min(DockLayout.cornerRadius, capsule)
        let radius = capsule + (docked - capsule) * min(max(fusion, 0), 1)
        return Path(
            roundedRect: rect,
            cornerSize: CGSize(width: radius, height: radius),
            style: .continuous
        )
    }

    private func facingRight(in rect: CGRect) -> Path {
        let w = rect.width
        let h = rect.height
        let f = min(flareHeight, h / 2)
        let r = max(min(cornerRadius, min(w, (h - f * 2) / 2)), 0)
        // The flare must leave room for that corner: if `flareWidth + r`
        // exceeded the width, the body's flat top edge would run backwards
        // and the path would fold in on itself.
        let fw = max(min(flareWidth, w - r), 0)

        var path = Path()

        path.move(to: CGPoint(x: r, y: f))
        path.addLine(to: CGPoint(x: w - fw, y: f))

        // Concave fillet sweeping up into the screen edge: a turn whose
        // curvature eases in and out, so neither end reads as a corner
        // (`DropletTether.fluidTurn`).
        path.addLines([CGPoint(x: w - fw, y: f)] + DropletTether.fluidTurn(
            from: CGPoint(x: w - fw, y: f), along: CGVector(dx: 1, dy: 0),
            to: CGPoint(x: w, y: 0), then: CGVector(dx: 0, dy: -1)
        ))

        path.addLine(to: CGPoint(x: w, y: h))

        for point in DropletTether.fluidTurn(
            from: CGPoint(x: w, y: h), along: CGVector(dx: 0, dy: -1),
            to: CGPoint(x: w - fw, y: h - f), then: CGVector(dx: -1, dy: 0)
        ) {
            path.addLine(to: point)
        }

        path.addLine(to: CGPoint(x: r, y: h - f))

        appendFarEnd(to: &path, width: w, height: h, flare: f, radius: r)

        path.closeSubpath()
        return path
    }

    /// The body's two corners away from the edge and the side between them,
    /// from the bottom edge round to the top one.
    private func appendFarEnd(to path: inout Path, width w: CGFloat, height h: CGFloat, flare f: CGFloat, radius r: CGFloat) {
        // Round ends are smoothed corners (`ContinuousCorner`), reaching no further
        // than `r` along the rail's edge, where the flare ends, nor past the middle of
        // the end. Softened ends sample a superellipse, the shape Pulse shipped with.
        if PanelMetrics.usesRoundEnds {
            let budget = min(r, (h - f * 2) / 2)
            ContinuousCorner.append(
                to: &path, corner: CGPoint(x: 0, y: h - f),
                incoming: CGVector(dx: -1, dy: 0), outgoing: CGVector(dx: 0, dy: -1),
                radius: r, budget: budget
            )
            ContinuousCorner.append(
                to: &path, corner: CGPoint(x: 0, y: f),
                incoming: CGVector(dx: 0, dy: -1), outgoing: CGVector(dx: 1, dy: 0),
                radius: r, budget: budget
            )
        } else {
            appendCorner(
                to: &path,
                center: CGPoint(x: r, y: h - f - r),
                radius: r,
                from: CGVector(dx: 0, dy: 1),
                to: CGVector(dx: -1, dy: 0)
            )

            path.addLine(to: CGPoint(x: 0, y: f + r))

            appendCorner(
                to: &path,
                center: CGPoint(x: r, y: f + r),
                radius: r,
                from: CGVector(dx: -1, dy: 0),
                to: CGVector(dx: 0, dy: -1)
            )
        }
    }

    /// The rail drawn `pull` off its edge, joined to it by the neck.
    ///
    /// Built facing right, like `facingRight`, in a frame `pull` wider: the
    /// body keeps its place at the left and the edge moves out. Each dock
    /// then turns it into place, with the body moved `pull` into the panel
    /// and the edge where the frame's edge always was.
    private func tethered(in rect: CGRect, pull: CGFloat) -> Path {
        let vertical = edge.isVertical
        let w = vertical ? rect.width : rect.height
        let h = vertical ? rect.height : rect.width
        let f = min(flareHeight, h / 2)
        let r = max(min(cornerRadius, min(w, (h - f * 2) / 2)), 0)
        let fw = max(min(flareWidth, w - r), 0)

        let bridge = DropletTether.bridge(.init(
            bodyWidth: w,
            gap: pull,
            pull: pull,
            centre: h / 2,
            contact: (h - f * 2) / 2,
            flareAlong: f,
            flareIn: fw,
            // A broad foot on the edge narrowing to a waist, like the drop
            // that hangs from the notch.
            joinHalf: w * 0.45,
            // Never most of a short rail's length, which read as a slab.
            footHalf: min(w * 0.9, (h - f * 2) / 2 * 0.4),
            thinning: thinning,
            parted: parted
        ))

        // The corners on the edge side round off only where the neck has
        // drawn away from them.
        let rr = max(min(r, (h - f * 2) / 2 - bridge.joinHalf), 0)
        // Smoothed (`ContinuousCorner`), reaching no further than the far corner
        // along the rail's edge nor into the neck along the screen side.
        let nearBudget = min(w - r, (h - f * 2) / 2 - bridge.joinHalf)
        var body = Path()
        body.move(to: CGPoint(x: r, y: f))
        ContinuousCorner.append(
            to: &body, corner: CGPoint(x: w, y: f),
            incoming: CGVector(dx: 1, dy: 0), outgoing: CGVector(dx: 0, dy: 1),
            radius: rr, budget: nearBudget
        )
        ContinuousCorner.append(
            to: &body, corner: CGPoint(x: w, y: h - f),
            incoming: CGVector(dx: 0, dy: 1), outgoing: CGVector(dx: -1, dy: 0),
            radius: rr, budget: nearBudget
        )
        body.addLine(to: CGPoint(x: r, y: h - f))
        appendFarEnd(to: &body, width: w, height: h, flare: f, radius: r)
        body.closeSubpath()

        let canonical = body.union(bridge.path)
        let reach = w + pull
        let place: CGAffineTransform = switch edge {
        case .right: CGAffineTransform(translationX: rect.minX - pull, y: rect.minY)
        case .left: CGAffineTransform(a: -1, b: 0, c: 0, d: 1, tx: rect.minX + reach, ty: rect.minY)
        case .top: CGAffineTransform(a: 0, b: -1, c: 1, d: 0, tx: rect.minX, ty: rect.minY + reach)
        case .bottom: CGAffineTransform(a: 0, b: 1, c: -1, d: 0, tx: rect.minX + rect.width, ty: rect.minY - pull)
        }
        return canonical.applying(place)
    }

    /// Appends a quarter of a superellipse, the continuously curved "squircle" corner
    /// macOS uses, instead of a circular arc: an arc jumps from zero curvature to
    /// `1/radius` where the corner starts, which reads as the edge being sliced off.
    /// `.continuous` covers plain rounded rectangles, but this outline is drawn by
    /// hand. Only reached while `AppSettings.usesRoundEnds` is off. `from` and `to`
    /// are unit directions from `center` to the corner's start and end; they must be
    /// perpendicular and axis-aligned.
    private func appendCorner(
        to path: inout Path,
        center: CGPoint,
        radius: CGFloat,
        from start: CGVector,
        to end: CGVector
    ) {
        guard radius > 0 else { return }

        for step in 1...Self.cornerSampleCount {
            let t = CGFloat(step) / CGFloat(Self.cornerSampleCount) * (.pi / 2)
            let along = pow(cos(t), 2 / Self.squircleExponent)
            let across = pow(sin(t), 2 / Self.squircleExponent)

            path.addLine(to: CGPoint(
                x: center.x + radius * (start.dx * along + end.dx * across),
                y: center.y + radius * (start.dy * along + end.dy * across)
            ))
        }
    }

    /// Superellipse exponent. 2 would be a plain circle; 4 lands close to the
    /// squircle Apple uses, keeping the corner full while easing it into the
    /// straight edges.
    private static let squircleExponent: CGFloat = 4
    private static let cornerSampleCount = 48
}

#Preview("Dock") {
    UsageDockView(
        entries: Provider.builtIn.map {
            RailEntry(
                usage: .unavailable($0, reason: .loading),
                headline: nil,
                slot: RailSlot(AccountKey($0)),
                title: $0.displayName
            )
        },
        selectedSlot: RailSlot(AccountKey(.claudeCode)).id,
        edge: .right,
        onEnter: { _ in }
    )
    .frame(height: DockLayout.maximumHeight + 80)
    .padding()
    .background(.gray)
}

private extension PanelEdge {
    /// The side of a docked rail's own frame that lies on the screen's edge.
    var screenSide: Edge.Set {
        switch self {
        case .left: .leading
        case .right: .trailing
        case .top: .top
        case .bottom: .bottom
        }
    }
}
