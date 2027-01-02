// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// Pointer and card state live below the reading builder, so pointer samples
/// reuse the rail entries instead of reconstructing them for every hit test.
struct FloatingUsagePanelContent: View {
    let store: UsageStore
    let settings: AppSettings
    let entries: [RailEntry]
    let placement: PanelPlacement

    /// Which **ring** the card belongs to, not which account: one account
     /// can now own two of them. `RailSlot.id` is the account's own id for
     /// everything that has not been split, so nothing stored before slots
     /// existed stops matching.
     @State private var selectedSlot: String?
    /// The card's real laid-out height. Providers report different numbers of
    /// limits, so the card's height isn't knowable up front — and both the
    /// card's placement and the pointer's aim depend on it.
    @State private var cardHeight: CGFloat = DetailCardLayout.estimatedHeight
    @State private var cardSettled = false
    private static let cardSpring = Animation.spring(response: 0.28, dampingFraction: 0.84)
    @State private var isHovered = false
    /// A moment's grace before hiding, so clipping a corner does not make it flinch.
    @State private var hideAfterDelay: Task<Void, Never>?
    /// The pointer has arrived on a collapsed notch's housing and the rail
    /// opens if it is still there when this finishes (`PanelIntent.notchDwell`).
    @State private var notchDwell: Task<Void, Never>?
    @State private var pointerProbe = PointerProbe()

    /// This Mac's records for the detailed card, read as its cards open.
    @State private var cardLedgers = CardLedgers()
    @State private var monitor = SystemMonitor()


    var body: some View {
        // The rail is pinned to the trailing edge of a spacer that fills the
        // panel, as an overlay rather than a stack child: overlays keep their
        // ideal size instead of being squeezed by the space available, so the
        // rail stays welded to the screen edge no matter what.
        Color.clear
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(
                // The only thing that closes the card: the pointer moving off
                // the content. Tracking a position rather than enter/exit
                // events means crossing from a ring to the card, or between
                // two rings, never interrupts anything.
                PanelPointerWatcher(onChange: pointerMoved, probe: pointerProbe)
            )
            .overlay(alignment: .topLeading) {
                if let target = notchTarget {
                    Color.clear
                        .frame(width: target.width, height: target.height)
                        .background(PointerEntryReporter(onEnter: armNotch))
                        .allowsHitTesting(false)
                        .offset(x: target.minX, y: target.minY)
                }
            }
            .overlay(alignment: placement.edge.railAlignment) {
                // The card hangs off the rail as an overlay, not beside it in a stack: in a
                // stack the container grows from the rail's width to the full width when the
                // card appears and drags the rail aside every time. Both rail states live in a
                // container pinned to the rail's full size, so collapsing changes nothing in
                // the geometry the card is positioned in; letting it shrink to the sliver moves
                // that coordinate space and brings back the sideways lurch fixed twice before.
                // One view in both states, so the berth visibly grows out of the sliver and
                // back.
                UsageDockView(
                    entries: entries,
                    tools: settings.shownTools,
                    monitor: monitor,
                    selectedSlot: selectedSlot,
                    edge: placement.edge,
                    isDocked: placement.isDocked,
                    isExpanded: isExpanded,
                    notchSize: placement.notch?.size,
                    pull: placement.pull,
                    thinning: placement.thinning,
                    parted: placement.parted,
                    tension: placement.tension,
                    fusion: placement.fusion,
                    motion: placement.motion,
                    alert: alertTint,
                    usesGlass: settings.usesGlass,
                    animatesActivity: settings.animatesRingActivity,
                    onEnter: { select($0.id) },
                    onEnterTool: { select($0.slotID) },
                    onRefresh: store.refresh,
                    onOpen: show
                )
                .fixedSize()
                .overlay(alignment: placement.edge.cardAlignment) {
                    if let index = selectedIndex {
                        DetailCardShell(edge: placement.edge, pointerCenter: pointerCentre(for: index),
                                        maxHeight: placement.cardRoom, usesGlass: settings.usesGlass) {
                            if let selected = selectedUsage {
                                UsageDetailCard(
                                    usage: selected,
                                    title: selectedTitle ?? "",
                                    edge: placement.edge,
                                    showsRemaining: settings.showsRemaining,
                                    showsForecast: settings.cardParts(for: selected.account).contains(.forecast),
                                    showsAmounts: settings.cardParts(for: selected.account).contains(.amounts),
                                    resetCredits: selected.account == AccountKey(.codex) ? store.codexResetCredits : nil,
                                    parts: settings.cardParts(for: selected.account),
                                    quotaCurve: selectedQuotaCurve,
                                    spend: showsSpend(for: selected.account)
                                        ? cardLedgers.spend(for: selected.account.provider) : nil,
                                    qoderCredits: selected.provider == .qoder ? cardLedgers.qoderCredits : nil,
                                    promptCache: showsSpend(for: selected.account)
                                        ? cardLedgers.promptCache[selected.account.provider] : nil,
                                    // `~/.codex` is the first account's.
                                    lastStep: selected.account == AccountKey(.codex) && showsSpend(for: selected.account)
                                        ? store.activity.lastStep[.codex] : nil,
                                    usedElsewhere: Set(selected.windows.filter {
                                        store.usedElsewhere($0, account: selected.account)
                                    }.map(\.id)),
                                    valueModels: BudgetEstimator.modelFilters(for: store.usage(for: selected.account)),
                                    pointerCenter: pointerCentre(for: index),
                                    maxHeight: placement.cardRoom,
                                    drawsSurface: false
                                )
                                .transition(UsageDetailCard.headerTransition)
                            } else if let tool = selectedTool {
                                SystemToolCard(tool: tool, monitor: monitor)
                                    .id(tool)
                                    .transition(UsageDetailCard.headerTransition)
                            }
                        }
                        .fixedSize()
                        .background(
                            GeometryReader { proxy in
                                Color.clear.onChange(of: proxy.size.height, initial: true) { old, height in
                                    // Opening, it is placed at once. Going on to another ring, on
                                    // the same spring: the height comes a step after the ring, and
                                    // set bare it threw the card half the difference in one frame.
                                    // A service's card is laid out by a guess and measures itself
                                    // a moment later; that is still opening.
                                    withAnimation(old == height || !cardSettled ? nil : Self.cardSpring) { cardHeight = height }
                                }
                            }
                        )
                        .onAppear { Task { cardSettled = true } }
                        .onDisappear { cardSettled = false }
                        .padding(alongEdge, cardPadding(for: index))
                        .transition(cardReveal(for: index))
                        .offset(cardOffset)
                    }
                }
                // **Inside the card's animation, before the rail is moved.**
                // `.animation(_:value:)` animates everything animatable in its subtree, so with
                // the offsets below inside it, closing a card sprang the rail's *position* too:
                // on the first frame of a drag the rail chased the pointer on a spring.
                .animation(Self.cardSpring, value: selectedSlot)
                // The berth growing out of the sliver and back. **Here, on the thing that
                // changes size**, not on the container outside, which also holds the offsets:
                // `isExpanded` flips mid-drag (the rail comes off its edge, or the pointer
                // crosses the content), and animating from out there took the rail's *position*
                // with it, so the panel drifted from the pointer.
                .animation(.spring(response: 0.32, dampingFraction: 0.86), value: isExpanded)
                // Moves the rail to where the user dragged it. **After the card is hung off it,
                // never before:** the card aligns to the corner of what it overlays, so padding
                // first anchors it to the *panel's* corner and every card is drawn `railTop` too
                // high, sliced flat against the window's edge. And **outside** the animation
                // above: this tracks a pointer.
                .padding(.top, railTop)
                .padding(.leading, railLeading)
            }
            // The window's own rects are measured from the rail's length, redone only when
            // asked. A reading that splits an account into two rings changes the length with
            // no setting behind it, so it has to ask.
            .onChange(of: entries.count) { placement.railLengthChanged() }
            // Read only where somebody can see it: not folded, not hidden.
            // Changing `systemToolInterval` updates `monitor.interval` in place
            // so the 60 s network history and active card details stay intact.
            .task(id: watchedTools) {
                monitor.interval = settings.systemToolInterval
                monitor.fastOnHover = settings.systemToolFastOnHover
                monitor.smoothGPU = settings.systemToolSmoothGPU
                monitor.memoryFormula = settings.memoryFormula
                monitor.details = settings.systemToolDetails
                monitor.pointedTool = activeCardTool
                await monitor.watch(watchedTools) { pointerProbe.isOnScreen }
            }
            .onChange(of: settings.systemToolInterval, initial: true) { _, interval in
                monitor.interval = interval
            }
            .onChange(of: settings.systemToolFastOnHover, initial: true) { _, fast in
                monitor.fastOnHover = fast
            }
            .onChange(of: settings.systemToolSmoothGPU, initial: true) { _, smooth in
                monitor.smoothGPU = smooth
            }
            .onChange(of: settings.memoryFormula, initial: true) { _, formula in
                monitor.memoryFormula = formula
            }
            .onChange(of: settings.systemToolDetails, initial: true) { _, details in
                monitor.details = details
            }
            .onChange(of: activeCardTool, initial: true) { _, tool in
                monitor.pointedTool = tool
            }
            .task(id: cardWatch) {
                monitor.details = settings.systemToolDetails
                await monitor.watchCard(for: activeCardTool) { pointerProbe.isOnScreen }
            }
            // The window owns the drag, so this is where the content hears of it: how much
            // of the panel can be grabbed depends on whether the rail is drawn out.
            .onChange(of: isExpanded, initial: true) { _, expanded in
                placement.isRailExpanded = expanded
                placement.railOpenedAt = expanded ? Date() : nil
                if expanded { cancelNotchDwell() }
            }
            .onChange(of: selectedSlot) { _, slot in placement.isCardOpen = slot != nil }
            // A card left open under a panel being carried across the screen
            // is noise; the pointer is sweeping the rings, not reading them.
            .onChange(of: placement.isDragging) { _, dragging in
                if dragging { deselect() } else { pointerProbe.reportAgain() }
            }
            // While the menu is up nothing hides (`scheduleHide`); a pointer
            // that stays where it closed the menu must still be asked about.
            .onChange(of: placement.isMenuOpen) { _, open in
                if !open { pointerProbe.reportAgain() }
            }
            // The detailed card's history, read when a card that shows it opens.
            .onChange(of: selectedHistoryKey) {
                syncSelectedHistory()
                // Qoder's month, from its records: asked as its detailed card
                // opens, never on the refresh timer (issue #88).
                syncQoderCredits()
            }
            .onChange(of: settings.isEnabled(AccountKey(.qoder))) {
                if !settings.isEnabled(AccountKey(.qoder)) { cardLedgers.clearQoderCredits() }
            }
            .onChange(of: store.loginRevision(for: AccountKey(.qoder))) {
                // A closed card may still be paging through the old month.
                if selectedUsage?.provider != .qoder { cardLedgers.clearQoderCredits() }
            }
            .onChange(of: isNotchHeld) { _, held in
                if !held && placement.notch != nil { pointerMoved(pointerPoint) }
            }
            .onDisappear {
                hideAfterDelay?.cancel()
                hideAfterDelay = nil
                cancelNotchDwell()
            }
            // Pinned dark on both surfaces, through the *environment* rather than
            // `preferredColorScheme` (a window-wide preference that cannot express "this
            // subtree is dark"). Under clear glass no single text colour survives alone,
            // since it takes on whatever is behind it; white over `PanelGlass.dim` is
            // Apple's answer for the clear variant, and following the system scheme left
            // dark text vanishing over dark windows. The light panel (#74) is the one
            // exception, only on the solid surface: `panelScheme`. On glass the text follows
            // the Transparency slider from white to black (`PanelGlass.ink`) and past
            // `schemeTurns` the scheme follows it. Always an `AnyShapeStyle`, so switching
            // never changes the tree's identity.
            .foregroundStyle(panelInk)
            .environment(\.colorScheme, panelScheme)
            .environment(\.glassTransparency, settings.glassTransparency)
            // Where red begins, for every ring, bar and figure at once.
            .environment(\.usageWarningThreshold, settings.warningThreshold.fraction)
            .environment(\.extensionIcons, settings.extensionIcons)
            .accessibilityElement(children: .contain)
            .accessibilityLabel(String.localized("Pulse floating usage panel"))
            // Strings and layout constants are read through plain functions SwiftUI cannot
            // observe, so rebuild the tree when the language, the size or the top rail's
            // labels change. The last is easy to forget: it changes the rail's *thickness*,
            // and leaving it out draws the rings at one size in a berth built for the other.
            .id("\(settings.language.rawValue)-\(settings.panelSize.rawValue)-\(settings.topRailShowsPercentages)-\(settings.sideRailShowsPercentages)-\(settings.railSpacing.rawValue)-\(settings.labelAboveRing)-\(settings.freeAcrossFiguresBeside)-\(settings.showsWindowClock)-\(settings.showsForecast)-\(settings.detailedCards.isEmpty)-\(settings.usesRoundEnds)-\(settings.usageBarStyle.rawValue)-\(settings.moneyIdentity)")
    }

    /// Light only for the solid surface, notch included; dark under glass,
    /// for the reasons on `AppSettings.usesLightPanel`. `PanelSurface`
    /// reads its fill off this, and the usage colours deepen with it, so the
    /// surface and everything drawn on it change together.
    private var panelScheme: ColorScheme {
        if settings.usesGlass { return PanelGlass.scheme(transparency: settings.glassTransparency) }
        return settings.usesLightPanel ? .light : .dark
    }

    private var panelInk: AnyShapeStyle {
        guard settings.usesGlass, let ink = PanelGlass.ink(transparency: settings.glassTransparency) else {
            return AnyShapeStyle(.primary)
        }
        return AnyShapeStyle(ink)
    }

    /// Whether the rail is drawn out in full. Hiding is only for the docked panel:
    /// against a screen edge the rail is in the way and a flick at the edge brings it
    /// back, while a pill in the middle of the screen is neither out of the way nor
    /// easy to find again. Derived rather than stored, so switching auto-hide off
    /// takes effect at once.
    private var isExpanded: Bool {
        !settings.autoCollapse || !placement.isDocked || isHovered || isNotchHeld
    }

    private var isNotchHeld: Bool {
        placement.notch != nil && (placement.isPressed || placement.isDragging || placement.isMenuOpen)
    }

    private var notchTarget: CGRect? {
        placement.notch.map {
            PanelIntent.notchHousing(
                rail: CGRect(x: railLeading, y: railTop, width: railSize.width, height: railSize.height),
                notchSize: $0.size
            )
        }
    }

    /// The colour of the sliver when a limit is close enough that hiding the rail
    /// would hide something worth seeing. `dockShowsAlertColor` off means never: a
    /// permanently coloured line on the screen edge is worse than what it warns of.
    private var alertTint: Color? {
        guard settings.dockShowsAlertColor else { return nil }
        let worst = entries.compactMap(\.headline).max { $0.usedFraction < $1.usedFraction }
        guard let worst,
              worst.isExhausted || worst.usedFraction >= settings.warningThreshold.fraction
        else { return nil }
        return worst.tint(warningAt: settings.warningThreshold.fraction)
    }

    /// The rail's size for what is actually being shown. The panel window
    /// stays at its maximum regardless, so this is what the card's placement
    /// and the pointer test have to measure against — not the window.
    private var railSize: CGSize { 
        DockLayout.size(for: entries.count + settings.shownTools.count, divided: isDivided,
                        on: placement.edge.axis, docked: placement.isDocked)
    }
    private var isDivided: Bool { !entries.isEmpty && !settings.shownTools.isEmpty }

    private var alongEdge: Edge.Set { placement.edge.isVertical ? .top : .leading }

    /// The granted window geometry, for both placement and pointer bands; the default
    /// is only for before the controller's first placement.
    private var panelSize: CGSize {
        placement.panelSize ?? FloatingPanelController.Layout.size(
            for: placement.edge, notchSize: placement.notch?.size, docked: placement.isDocked,
            cardHeight: NSScreen.main.map { DetailCardLayout.screenHeightLimit(in: $0.visibleFrame) }
                ?? DetailCardLayout.maximumHeight
        )
    }

    private var railAlong: CGFloat { placement.edge.isVertical ? railTop : railLeading }

    /// Where the rail's top edge sits inside the panel. Not centred: the panel is
    /// taller than the rail and kept inside the visible screen, so near the top or
    /// bottom the rail travels within it for the last stretch. Whoever placed the
    /// window worked this out and left it here.
    private var railTop: CGFloat { placement.railTop }

    /// The same across the panel's other axis, which only a rail lying along the top
    /// uses.
    private var railLeading: CGFloat { placement.railLeading }

    /// Whether the card reads this account's recent usage: some part of it is
    /// shown (`CardPart.history`, or the estimated value, priced from it), for
    /// a provider with a history (`cardHistory`), on the first account — the
    /// one the records belong to. This Mac's records need Token spend on; a
    /// provider's own statistics are asked as its settings pane asks them.
    private func showsSpend(for account: AccountKey) -> Bool {
        guard account.isPrimary, let source = account.provider.cardHistory,
              !settings.cardParts(for: account).isDisjoint(with: CardPart.history.union([.value]))
        else { return false }
        return !source.readsThisMac || settings.readsTokenSpend
    }

    /// A replacement login can arrive while the same card stays open.
    private var selectedHistoryKey: String? {
        guard let selectedSlot, let account = selectedUsage?.account else { return nil }
        return "\(selectedSlot)|\(store.loginRevision(for: account))"
    }

    private func syncSelectedHistory() {
        guard let account = selectedUsage?.account, showsSpend(for: account),
              let source = account.provider.cardHistory else { return }
        cardLedgers.read(account.provider, from: source, settings: settings, store: store)
        if source.readsThisMac { cardLedgers.readPromptCache(account.provider) }
    }

    /// Qoder's month follows the site and session its card shows. With no
    /// session kept, the old account's figures are dropped at once; a changed
    /// source replaces a read still out in `CardLedgers`.
    private func syncQoderCredits() {
        guard let account = selectedUsage?.account, account.provider == .qoder, settings.isEnabled(account),
              !settings.cardParts(for: account).isDisjoint(with: [.figures, .chart]) else { return }
        guard let cookie = APIKeyStore.key(for: .qoder), !cookie.isEmpty else {
            cardLedgers.clearQoderCredits()
            return
        }
        cardLedgers.readQoderCredits(cookie: cookie, site: settings.qoderSite)
    }

    private var selectedUsage: ProviderUsage? {
        entries.first { $0.id == selectedSlot }?.usage
    }

    private var selectedQuotaCurve: UsageDetailCard.QuotaCurve? {
        guard let entry = entries.first(where: { $0.id == selectedSlot }),
              settings.cardParts(for: entry.usage.account).contains(.usageCurve),
              let window = settings.resolvedQuotaCurveWindow(in: entry.usage, fallback: entry.headline)
        else { return nil }
        let span = settings.quotaCurveSpan(for: entry.usage.account)
        let series = store.quotaHistory.series(
            for: entry.usage.account,
            window: window,
            span: span,
            scope: entry.usage.sourceScope,
            requiresScopeMatch: entry.usage.requiresScopeMatch
        )
        return .init(window: window, span: span, series: series)
    }

    /// The card's heading. A split account's rings each name their group, so
    /// two cards of one provider are told apart.
    private var selectedTitle: String? {
        entries.first { $0.id == selectedSlot }?.title
    }

    private var selectedIndex: Int? {
        guard let selectedSlot else { return nil }
        return entries.firstIndex { $0.id == selectedSlot }
            ?? settings.shownTools.firstIndex { $0.slotID == selectedSlot }.map { entries.count + $0 }
    }

    private var selectedTool: SystemTool? {
        settings.shownTools.first { $0.slotID == selectedSlot }
    }

    /// Starts card-only detail and memory-app readings when the open card or its
    /// own detail toggle changes.
    private struct CardWatch: Equatable {
        let tool: SystemTool?
        let readsDetails: Bool
    }

    private var activeCardTool: SystemTool? {
        guard let selectedTool, watchedTools.contains(selectedTool) else { return nil }
        return selectedTool
    }

    private var cardWatch: CardWatch {
        let readsDetails = switch activeCardTool {
        case .cpu: settings.systemToolDetails.contains(.cpuCores)
        case .gpu: settings.systemToolDetails.contains(.gpuBreakdown)
        case .memory: settings.systemToolDetails.contains(.memoryBreakdown)
        case .battery, .network, nil: false
        }
        return CardWatch(tool: activeCardTool, readsDetails: readsDetails)
    }

    private var watchedTools: [SystemTool] {
        settings.isPanelVisible && isExpanded ? settings.shownTools : []
    }

    /// Where a ring's centre sits **along** the rail, in the space the rail and card
    /// share: from the first-ring offset, one item plus one gap each time, and past
    /// the line before this Mac's figures the room it takes.
    private func ringCentre(for index: Int) -> CGFloat {
        DockLayout.firstRingAlong(docked: placement.isDocked, on: placement.edge.axis)
            + CGFloat(index) * DockLayout.ringStep(on: placement.edge.axis, docked: placement.isDocked)
            + (isDivided && index >= entries.count
                ? DockLayout.dividerRoom(on: placement.edge.axis, docked: placement.isDocked) : 0)
    }

    private var cardAlong: CGFloat {
        placement.edge.isVertical ? cardHeight : DetailCardLayout.width
    }

    /// Clamp in the visible part of the actual panel, retaining its origin
    /// when the window extends above or beside the owning display.
    private func cardAnchor(for index: Int) -> DetailCardAnchor {
        let bounds = placement.cardPlacementBounds ?? CGRect(origin: .zero, size: panelSize)
        return DetailCardAnchor(
            ring: railAlong + ringCentre(for: index), length: cardAlong,
            lowerBound: placement.edge.isVertical ? bounds.minY : bounds.minX,
            upperBound: placement.edge.isVertical ? bounds.maxY : bounds.maxX,
            panelLength: placement.edge.isVertical ? panelSize.height : panelSize.width
        )
    }

    private func cardPadding(for index: Int) -> CGFloat {
        cardAnchor(for: index).origin - railAlong
    }

    @State private var pointerPoint: CGPoint?

    /// Only the base avoids the corners; the tip stays aligned with the ring.
    private func pointerCentre(for index: Int) -> CGFloat {
        cardAnchor(for: index).pointer
    }

    /// How far the card sits clear of the rail: beside it, its width plus pointer plus
    /// gap; below it, the rail's thickness plus the gap (the pointer is inside the
    /// card's frame there). **Computed, not `static let`**: that is worked out once
    /// per process, so changing the panel's size left the card offset by the old
    /// width (61pt short at Large, parking the card on the rail). Every constant
    /// derived from `PanelMetrics` must be computed on each read.
    private var cardOffset: CGSize {
        switch placement.edge.axis {
        case .vertical:
            let inset = DetailCardLayout.width
                + DetailCardLayout.pointerWidth
                + DetailCardLayout.horizontalGap
            return CGSize(width: inset * placement.edge.cardDirection, height: 0)
        case .horizontal:
            let bottom = placement.notch.map {
                PanelHitArea.notchSurface(rail: CGRect(origin: .zero, size: railSize), notchSize: $0.size).maxY
            } ?? railSize.height
            // Above a free rail in the lower half: the card is bottom-aligned
            // to the rail (`cardAlignment`), so it is lifted by the same.
            return CGSize(width: 0, height: (bottom + DetailCardLayout.horizontalGap) * placement.edge.cardDirection)
        }
    }

    /// How the card comes and goes: it grows out of the side the rail is on, like a
    /// system popover from its arrow. Sliding in from the trailing edge reads as
    /// leaping out of the display's edge, because that edge *is* the screen's.
    ///
    /// **The anchor is in the padded box's space, not the card's.** A transition
    /// applies to the whole inserted or removed view, which is the card *plus* the
    /// gap holding it beside its ring. Scaling that box about its centre drags the
    /// card along the rail by a fraction of the gap (28 points for a gap of 466,
    /// nothing for the first ring, whose gap is negative): "every card but the first
    /// slides up". So the along-axis anchor is the card's own centre in that box's
    /// unit space.
    private func cardReveal(for index: Int) -> AnyTransition {
        let gap = cardPadding(for: index)
        let box = gap + cardAlong
        let along = box > 0 ? min(max((gap + cardAlong / 2) / box, 0), 1) : 0.5
        let across = placement.edge.cardRevealOrigin
        let anchor = placement.edge.isVertical
            ? UnitPoint(x: across, y: along)
            : UnitPoint(x: along, y: across)

        return .modifier(
            active: CardReveal(progress: 0, anchor: anchor, axis: placement.edge.axis, direction: placement.edge.cardDirection),
            identity: CardReveal(progress: 1, anchor: anchor, axis: placement.edge.axis, direction: placement.edge.cardDirection)
        )
    }

    /// Opens a provider's details when the pointer arrives on its ring. An enter that
    /// arrives after the pointer has gone (behind a busy main thread) opens nothing:
    /// the pointer is read **now**. Refusing to open closes nothing, so this cannot
    /// start the open/close loop the enter-only rule prevents. A card that does open
    /// asks the sampler for a fresh report (`PointerProbe.reportAgain`).
    private func select(_ slot: String) {
        guard !placement.isDragging, selectedSlot != slot else { return }
        guard let point = pointerProbe.current(), isOverContent(point) else { return }
        // First, so that the window has the card's room before there is a card.
        placement.isCardOpen = true
        selectedSlot = slot
        pointerProbe.reportAgain()

        // Opening a card is the clearest sign these numbers are being read,
        // which is what the automatic refresh interval paces itself against.
        store.noteLooked()
    }

    /// Draws the rail out. Only called from a tracking area's *enter*, which keeps
    /// this from looping: a view appearing under a stationary pointer can fire a
    /// spurious exit, never a spurious entry.
    private func show() {
        hideAfterDelay?.cancel()
        hideAfterDelay = nil
        guard !isHovered else { return }
        isHovered = true
        // The same late enter can draw the rail out after the pointer left.
        pointerProbe.reportAgain()
    }

    /// The pointer arrived on a collapsed notch's housing: open if it is still there
    /// after `PanelIntent.notchDwell`. Armed by the housing's tracking area and by the
    /// sampler alike, so a pointer already there when the area was installed counts.
    /// Checked against the pointer **now**, not the last sample. A pointer that is
    /// gone leaves the rail as it was: nothing here closes anything.
    private func armNotch() {
        guard placement.notch != nil, !isExpanded, notchDwell == nil else { return }
        notchDwell = Task { @MainActor in
            try? await Task.sleep(for: PanelIntent.notchDwell)
            guard !Task.isCancelled else { return }
            notchDwell = nil
            guard let point = pointerProbe.current(), notchTarget?.contains(point) == true else { return }
            show()
        }
    }

    private func cancelNotchDwell() {
        notchDwell?.cancel()
        notchDwell = nil
    }

    private func pointerMoved(_ point: CGPoint?) {
        // Kept whatever it is over, so a mark whose eyes follow the pointer follows it
        // across the gaps between rings. `nil` is the pointer leaving the panel.
        if pointerPoint != point { pointerPoint = point }

        // Collapsed at a notch, the housing is not content yet: being there only starts
        // the wait (`armNotch`), and leaving calls it off.
        if placement.notch != nil, !isExpanded {
            if let point, notchTarget?.contains(point) == true { armNotch() } else { cancelNotchDwell() }
        }

        if let point, isOverContent(point) {
            hideAfterDelay?.cancel()
            hideAfterDelay = nil

            // The pointer on the panel is what "hovered" means, however it got there. The
            // sliver's tracking area cannot be the only way in: a floating panel has no
            // sliver, so dragging it to a screen edge docked it with `isHovered` still false
            // and it snapped shut in the hand holding it. This cannot restart the open/close
            // loop: hiding happens only when this same test says the pointer is off the panel.
            if !isHovered { isHovered = true }
            return
        }

        deselect()
        scheduleHide()
    }

    private func scheduleHide() {
        guard isHovered, hideAfterDelay == nil else { return }

        hideAfterDelay = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(320))
            guard !Task.isCancelled else { return }
            hideAfterDelay = nil
            // Never mid-drag (the pointer is far from the panel by design) nor while the
            // panel's own menu is up (the pointer is on the menu). Both re-arm:
            // `hideAfterDelay` is already nil here, and the end of either asks the sampler
            // to report again, since a pointer that has not moved is otherwise never
            // reported twice.
            guard !placement.isDragging, !placement.isMenuOpen, !isNotchHeld else { return }
            isHovered = false
        }
    }

    /// Whether a point in the panel is on something the panel draws. The window is
    /// always full size (`FloatingPanelController.Layout`), so asking whether the
    /// pointer is inside it would hold the card open across a large blank area.
    private func isOverContent(_ point: CGPoint) -> Bool {
        let edge = placement.edge

        // Collapsed, only the sliver's own target counts; the rail's full extent would
        // hold the panel open across sixty points of empty space.
        if !isExpanded {
            if placement.notch != nil { return false }
            return PanelHitArea
                .strip(edge: edge, railSize: railSize, railTop: railTop, railLeading: railLeading)
                .contains(point)
        }

        // Open, the housing holds the rail as the rest of its surface does.
        if notchTarget?.contains(point) == true { return true }
        let rail = PanelHitArea.rail(edge: edge, railSize: railSize, railTop: railTop, railLeading: railLeading)
        if let notch = placement.notch {
            let surface = PanelHitArea.notchSurface(rail: rail, notchSize: notch.size)
            if NotchBerthShape(notchSize: notch.size)
                .path(in: surface.insetBy(dx: -DockLayout.flareWidth, dy: 0)).contains(point) { return true }
        } else if rail.contains(point) {
            // Not at a notch: there the rail's ends reach past the drawn
            // surface (`notchSurface`), and empty air must not hold it open.
            return true
        }

        guard let index = selectedIndex else { return false }

        // Runs the full extent of the panel across the card, so the gap crossed between
        // rail and card is covered; the slack along it keeps the card's edge from being
        // a trip wire.
        let panel = panelSize
        let start = railAlong + cardPadding(for: index) - PanelHitArea.slack
        let length = cardAlong + PanelHitArea.slack * 2

        let band = edge.isVertical
            ? CGRect(x: 0, y: start, width: panel.width, height: length)
            : CGRect(x: start, y: 0, width: length, height: panel.height)
        return band.contains(point)
    }

    private func deselect() {
        guard selectedSlot != nil else { return }
        selectedSlot = nil
    }
}

/// The two areas the pointer test asks about, kept together because their
/// relationship makes the show/hide cycle safe. **The sliver's target must sit
/// entirely inside the rail's.** Hiding happens only when the pointer is outside
/// the *rail*, so a sliver sticking out would hide the rail and immediately show
/// it again: the open/close loop fixed twice before. `stripIsContainedInRail()`
/// asserts the containment for every rail length and edge, on every debug launch
/// from `FloatingPanelController`.
enum PanelHitArea {
    /// Forgiveness around the edges before the pointer counts as gone. Lives here
    /// because the view is `@MainActor` and these are plain geometry called from
    /// anywhere: reaching across is a warning under Swift 5 and an error under
    /// Swift 6, which broke in Xcode while `swift build` stayed happy.
    static let slack: CGFloat = 8

    /// The surface extends up to the physical screen top and is at least as wide as
    /// the housing, even with one ring. No padding is added under the rail: the
    /// housing is the screen's own bezel, and matching it would mean 38pt of black
    /// under a 36pt ring. The body alone: `NotchBerthShape` sweeps
    /// `DockLayout.flareWidth` further out at the screen edge and the grab area
    /// deliberately does not follow it.
    ///
    /// **As long as the free rail, not the docked one.** A docked rail's ends carry
    /// the room its flares sweep into (`DockLayout.endPadding`) and the notch's
    /// fillets are drawn *outside* this body, so the docked length spent that room
    /// twice: a notch rail visibly wider than the same rings standing free.
    static func notchSurface(rail: CGRect, notchSize: CGSize) -> CGRect {
        let flareRoom = DockLayout.endPadding(docked: true) - DockLayout.endPadding(docked: false)
        let width = max(rail.width - flareRoom * 2, notchSize.width)
        return CGRect(x: rail.midX - width / 2, y: rail.minY - notchSize.height,
                      width: width, height: rail.height + notchSize.height)
    }

    static func rail(edge: PanelEdge, railSize: CGSize, railTop: CGFloat, railLeading: CGFloat) -> CGRect {
        let panel = FloatingPanelController.Layout.size(for: edge)
        let x: CGFloat = switch edge {
        case .left: 0
        case .top, .bottom: railLeading
        case .right: panel.width - railSize.width
        }

        return CGRect(x: x, y: railTop, width: railSize.width, height: railSize.height)
    }

    /// The provider ring under a point in the panel's top-left coordinate
    /// space. Only the circle is clickable: the label and the empty berth keep
    /// their existing meaning as drag surface.
    static func slot(
        at point: CGPoint,
        edge: PanelEdge,
        slots: [RailSlot],
        railTop: CGFloat,
        railLeading: CGFloat,
        docked: Bool
    ) -> RailSlot? {
        let size = DockLayout.size(for: slots.count, on: edge.axis, docked: docked)
        let rail = rail(edge: edge, railSize: size, railTop: railTop, railLeading: railLeading)
        guard rail.contains(point) else { return nil }

        // Includes the selected ring's 1.06 scale and a small amount of pointer
        // forgiveness without reaching the percentage label beneath it.
        let radius = DockLayout.ringDiameter / 2 * 1.08
        let across = DockLayout.ringCentreAcross(on: edge.axis, docked: docked)

        for (index, slot) in slots.enumerated() {
            let along = DockLayout.firstRingAlong(docked: docked, on: edge.axis)
                + CGFloat(index) * DockLayout.ringStep(on: edge.axis, docked: docked)
            let centre = edge.isVertical
                ? CGPoint(x: rail.minX + across, y: rail.minY + along)
                : CGPoint(x: rail.minX + along, y: rail.minY + across)

            let dx = point.x - centre.x
            let dy = point.y - centre.y
            if dx * dx + dy * dy <= radius * radius { return slot }
        }

        return nil
    }

    static func strip(edge: PanelEdge, railSize: CGSize, railTop: CGFloat, railLeading: CGFloat) -> CGRect {
        let rail = rail(edge: edge, railSize: railSize, railTop: railTop, railLeading: railLeading)
        let hit = DockLayout.collapsedHitSize(on: edge.axis)

        // Centred along the rail's band, hard against the screen edge across it, with
        // the card's band forgiveness along the run so the sliver isn't a trip wire.
        switch edge {
        case .left:
            return CGRect(x: rail.minX, y: rail.midY - hit.height / 2, width: hit.width, height: hit.height)
                .insetBy(dx: 0, dy: -slack)
        case .right:
            return CGRect(x: rail.maxX - hit.width, y: rail.midY - hit.height / 2, width: hit.width, height: hit.height)
                .insetBy(dx: 0, dy: -slack)
        case .top:
            return CGRect(x: rail.midX - hit.width / 2, y: rail.minY, width: hit.width, height: hit.height)
                .insetBy(dx: -slack, dy: 0)
        // Docked to the bottom: the sliver lies along the screen's bottom
        // edge, the rail's own lower edge.
        case .bottom:
            return CGRect(x: rail.midX - hit.width / 2, y: rail.maxY - hit.height, width: hit.width, height: hit.height)
                .insetBy(dx: -slack, dy: 0)
        }
    }

    /// Whether the sliver is reachable without leaving the rail's area, for every
    /// rail length the app can produce. Measured against the metrics in force (panel
    /// size, ring spacing and label flags all change while the app runs), so it is
    /// worth its cost on every launch. The bound is the rail's **capacity**, not the
    /// number of providers: a second Codex login makes it longer than
    /// `Provider.allCases` describes.
    static func stripIsContainedInRail() -> Bool {
        for edge in [PanelEdge.left, .right, .top] {
            for count in 1...max(PanelMetrics.railCapacity, 1) {
                let size = DockLayout.size(for: count, on: edge.axis, docked: true)
                let panel = FloatingPanelController.Layout.size(for: edge)
                let travel = edge.isVertical
                    ? max(panel.height - size.height, 0)
                    : max(panel.width - size.width, 0)

                for offset in stride(from: 0.0, through: travel, by: 1) {
                    let top = edge.isVertical ? offset : 0
                    let leading = edge.isVertical ? 0 : offset
                    guard rail(edge: edge, railSize: size, railTop: top, railLeading: leading)
                        .contains(strip(edge: edge, railSize: size, railTop: top, railLeading: leading))
                    else { return false }
                }
            }
        }
        return true
    }
}

/// Drives `FloatingUsagePanelView.cardReveal`. Kept restrained: the panel is a few
/// hundred points wide, so a large scale or long slide reads as flailing.
private struct CardReveal: ViewModifier {
    /// 0 while the card is absent, 1 once it is fully present.
    let progress: Double
    let anchor: UnitPoint
    /// Which axis the card unfolds across, and which way along it.
    let axis: PanelEdge.Axis
    let direction: CGFloat

    func body(content: Content) -> some View {
        let slide = (1 - progress) * 10 * direction
        return content
            .scaleEffect(0.88 + 0.12 * progress, anchor: anchor)
            .offset(
                x: axis == .vertical ? slide : 0,
                y: axis == .vertical ? 0 : slide
            )
            .opacity(progress)
    }
}

#Preview("Floating panel") {
    FloatingUsagePanelView(store: UsageStore(settings: AppSettings()), settings: AppSettings(), placement: PanelPlacement())
        .frame(
            width: FloatingPanelController.Layout.width,
            height: FloatingPanelController.Layout.height
        )
        .background(Color.gray.opacity(0.2))
}
