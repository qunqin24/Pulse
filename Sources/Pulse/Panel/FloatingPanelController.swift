// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

@MainActor
final class FloatingPanelController {
    /// The panel's frame, derived from the SwiftUI layer's own layout
    /// constants (`DockLayout` in UsageDockView.swift, `DetailCardLayout` in
    /// UsageDetailCard.swift) so it can never drift out of sync with what
    /// SwiftUI actually draws. Not `private` because
    /// `FloatingUsagePanelView`'s `#Preview` sizes itself from these too.
    ///
    /// **The content is this size always; it does not grow when the details card
    /// opens.** Widening it moved its left edge and the coordinate space the content
    /// is laid out in, so the rail jumped by the card's width inside the opening
    /// animation and was flung sideways and slid back. The extra width is
    /// transparent, and macOS routes clicks through transparent parts of a
    /// non-opaque window. With no card open the window shows only the rail's part of
    /// it (`FloatingPanel.rest`).
    enum Layout {
        /// The panel's size for a given dock and display housing. It changes when the
        /// axis or screen geometry changes, never while a card opens or the notch
        /// surface expands: growing the window mid-animation moves the rail's coordinate
        /// space. Re-docking happens under the pointer with no card open, and has to
        /// resize.
        ///
        /// **Whole points, always.** AppKit rounds a window's frame, SwiftUI lays the rail
        /// out against the frame it got, and every hit test measures against this. At
        /// 280.44 wide the window came out 281: the rail was drawn flush with the screen
        /// edge, the hit rect stopped 0.56pt short, and a pointer pushed against the edge
        /// was "off the panel": the sliver opened and the sampler shut it, repeatedly.
        /// `capacity` is the ring budget, set by the running app from what is switched
        /// on; a test passes its own.
        static func size(
            for edge: PanelEdge,
            notchSize: CGSize? = nil,
            capacity: Int = PanelMetrics.railCapacity,
            docked: Bool = true,
            cardHeight: CGFloat = DetailCardLayout.maximumHeight
        ) -> CGSize {
            let size = unrounded(for: edge, notchSize: notchSize, capacity: capacity,
                                 docked: docked, cardHeight: max(cardHeight, 0))
            return CGSize(width: size.width.rounded(.up), height: size.height.rounded(.up))
        }

        /// `docked` only moves the lying rail's thickness: free across with figures
        /// under the rings it is thicker than the top dock, which keeps its own budget.
        private static func unrounded(for edge: PanelEdge, notchSize: CGSize?, capacity: Int,
                                      docked: Bool, cardHeight: CGFloat) -> CGSize {
            let reach = DetailCardLayout.width
                + DetailCardLayout.pointerWidth
                + DetailCardLayout.horizontalGap

            switch edge.axis {
            case .vertical:
                return CGSize(
                    width: reach + DockLayout.thickness(on: .vertical),
                    // Tall enough for the rail with every provider on, or the tallest card beside
                    // it: a card taller than the window is sliced flat, which reads as a drawing bug.
                    height: max(DockLayout.maximumLength(on: .vertical, capacity: capacity), cardHeight)
                )
            case .horizontal:
                // At a notch, the housing **and** the fillets either side of it, which sweep
                // out past it into the screen edge; the housing alone left them cut off square
                // when it was the widest thing (a 205pt card against a 221pt housing).
                let notchWidth = notchSize.map { $0.width + NotchBerthShape.filletRadius * 2 } ?? 0
                return CGSize(
                    width: max(DockLayout.maximumLength(on: .horizontal, capacity: capacity), DetailCardLayout.width, notchWidth),
                    height: DockLayout.thickness(on: .horizontal, docked: docked)
                        + (notchSize?.height ?? 0)
                        + DetailCardLayout.horizontalGap
                        + DetailCardLayout.pointerWidth
                        + cardHeight
                )
            }
        }

        /// What the window is cut down to while no card is open: the rail and a margin
        /// round it, in screen coordinates. `rail` is in the full window's top-left
        /// space, `full` the window's frame with nothing cut off.
        ///
        /// The margin is the flare's own width, which is the furthest anything at rest
        /// is drawn from the rail.
        static func restingFrame(rail: CGRect, notchSize: CGSize?, in full: CGRect) -> CGRect {
            let drawn = notchSize.map {
                rail.union(PanelHitArea.notchSurface(rail: rail, notchSize: $0))
            } ?? rail
            let shown = drawn
                .insetBy(dx: -DockLayout.flareWidth, dy: -DockLayout.flareWidth)
                .integral
                .intersection(CGRect(origin: .zero, size: full.size))
            guard !shown.isNull, !shown.isEmpty else { return full }
            return CGRect(x: full.minX + shown.minX, y: full.maxY - shown.maxY,
                          width: shown.width, height: shown.height)
        }

        static var width: CGFloat { size(for: .right).width }
        static var height: CGFloat { size(for: .right).height }
    }

    private let panel: FloatingPanel
    private var hostingView: NSHostingView<FloatingUsagePanelView>?
    /// Written once in `init` and read once in `deinit`, which is nonisolated and
    /// cannot reach a main-actor property.
    nonisolated(unsafe) private var screenObserver: (any NSObjectProtocol)?
    private let store: UsageStore
    private let settings: AppSettings
    private let placement: PanelPlacement
    private let displayFollower = ActiveDisplayFollower()

    init(store: UsageStore, settings: AppSettings, placement: PanelPlacement) {
        self.store = store
        self.settings = settings
        self.placement = placement
        placement.snapsToEdges = settings.snapsToEdges
        placement.liquidDocking = settings.liquidDocking

        // The sliver must be reachable without leaving the rail, or hiding and showing
        // chase each other forever. It is geometry, so it is asserted here, where the
        // metrics it depends on are settled.
        assert(
            PanelHitArea.stripIsContainedInRail(),
            "the collapsed sliver escapes the rail's hit area — see PanelHitArea"
        )

        let initialSize = Layout.size(for: placement.edge, docked: placement.isDocked)
        panel = FloatingPanel(
            contentRect: NSRect(
                x: 0,
                y: 0,
                width: initialSize.width,
                height: initialSize.height
            ),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )

        configurePanel()

        let hostingView = NSHostingView(
            rootView: FloatingUsagePanelView(store: store, settings: settings, placement: placement)
        )
        hostingView.sizingOptions = []
        hostingView.frame = NSRect(x: 0, y: 0, width: initialSize.width, height: initialSize.height)
        panel.hold(hostingView)
        self.hostingView = hostingView

        // Choosing an edge in settings only changes the placement; without this the
        // content mirrors while the window stays put, stranding the rail.
        placement.onChange = { [weak self] in
            self?.placePanel()
        }
        placement.onCardChange = { [weak panel] in panel?.cardChanged() }

        // Displays come and go (unplugged monitor, docked laptop, rearranged
        // arrangement) and can leave the panel in a space that no longer exists, so it
        // is re-placed whenever the screens change. Not during a drag, which already
        // moves the window itself.
        screenObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.placement.isDragging else { return }
                // The pointer has not moved, but the display under it may differ from a moment
                // ago, and the panel may have fallen back onto a screen nobody chose.
                self.displayFollower.forgetLastDisplay()
                self.placePanel()
            }
        }

        // Carrying the panel to the pointer's display is the whole feature. Refusing
        // while the panel is held is `move(toDisplay:)`'s rule; returning the refusal
        // keeps the display on offer for the next tick.
        displayFollower.onEnter = { [placement] identifier in
            placement.move(toDisplay: identifier)
        }

        // What the panel can be picked up by. Collapsed there is only the sliver: a
        // press in the sixty points of empty air where the rail *would* be must go to
        // what is behind the panel.
        panel.placement = placement
        // Both capture the two objects they need rather than the controller, which owns
        // the panel they are stored on.
        panel.railFrame = { [settings, store, placement] in
            PanelHitArea.rail(
                edge: placement.edge,
                railSize: Self.shownRailSize(settings, usage: { store.usage(for: $0) }, on: placement.edge.axis, docked: placement.isDocked),
                railTop: placement.railTop,
                railLeading: placement.railLeading
            )
        }
        // The rail's size for a dock it is not on yet, for the drag: crossing onto the
        // other axis turns the rail. Takes the dock it is *landing* on: the rail's ends
        // lose the flare's padding the moment it leaves an edge, and measuring the old
        // state is off by that much on the frame it changes.
        panel.railSize = { [settings, store] axis, docked in
            Self.shownRailSize(settings, usage: { store.usage(for: $0) }, on: axis, docked: docked)
        }
        panel.grabArea = { [settings, store, placement] in
            if placement.notch != nil && !placement.isRailExpanded { return .zero }
            let size = Self.shownRailSize(settings, usage: { store.usage(for: $0) }, on: placement.edge.axis, docked: placement.isDocked)
            if placement.isRailExpanded {
                let rail = PanelHitArea.rail(edge: placement.edge, railSize: size, railTop: placement.railTop, railLeading: placement.railLeading)
                return placement.notch.map { PanelHitArea.notchSurface(rail: rail, notchSize: $0.size) } ?? rail
            }
            return PanelHitArea.strip(edge: placement.edge, railSize: size, railTop: placement.railTop, railLeading: placement.railLeading)
        }
        panel.onClick = { [settings, placement, store] point in
            guard placement.isRailExpanded else { return }
            // The rail draws them in the user's order, so a click is matched against that
            // order (`PanelHitArea.slot`). Slots, not accounts: a split provider draws two
            // rings from one account, so indexing by account count aims at the wrong ring
            // from the split onwards.
            let slots = RailSlot.rail(
                for: settings.shownAccounts,
                isSplit: settings.isSplit,
                groups: { RailSlot.modelGroups(of: store.usage(for: $0)) },
            shown: settings.shownModelGroups(for:)
            )
            guard let slot = PanelHitArea.slot(
                at: point,
                edge: placement.edge,
                slots: slots,
                railTop: placement.railTop,
                railLeading: placement.railLeading,
                docked: placement.isDocked
            ) else { return }
            // The refresh is still the account's: both rings of a split provider come from
            // one reading.
            store.refresh(slot.account)
        }
    }

    deinit {
        if let screenObserver { NotificationCenter.default.removeObserver(screenObserver) }
    }

    var isVisible: Bool { panel.isVisible }

    /// The menu a secondary click on the rail puts up. Supplied from outside (settings,
    /// updates and quitting are not this class's business) and built fresh on each
    /// click so a newly arrived update is on it.
    var contextMenu: (() -> NSMenu)? {
        get { panel.contextMenu }
        set { panel.contextMenu = newValue }
    }

    func show() {
        // **Placed, shown, then placed again**, and the second counts. `placePanel`
        // measures the rail inside the window against the frame the window was
        // *granted*: the panel is taller than a laptop's usable area and AppKit pulls it
        // down. But a window never ordered in is not constrained yet (`setFrame` stores
        // the request and `frame` reads it back), so the offset is measured against a
        // position the window is about to lose; ordering front applies the constraint,
        // which moved it 76pt on this Mac and left the rail drawn 76pt off until
        // something re-placed it. The first call still puts the window roughly right
        // before it is shown, so it does not slide in from the origin.
        placePanel()
        panel.orderFrontRegardless()
        placePanel()
        applyDisplayFollowing()
    }

    func toggle() {
        panel.isVisible ? panel.orderOut(nil) : show()
        applyDisplayFollowing()
    }

    func settingsChanged() {
        if placement.snapsToEdges != settings.snapsToEdges {
            keepFreeRailInPlace(snaps: settings.snapsToEdges)
        }
        placement.snapsToEdges = settings.snapsToEdges
        placement.liquidDocking = settings.liquidDocking
        applyCollectionBehavior()
        applyScreenCapture()
        applyDisplayFollowing()

        if settings.isPanelVisible {
            if !panel.isVisible { show() }
            // Switching a provider off shortens the rail, and the rail's place inside the
            // panel is worked out from its height, so this has to be redone.
            placePanel()
        } else {
            panel.orderOut(nil)
        }
    }

    private func configurePanel() {
        panel.backgroundColor = .clear
        panel.isOpaque = false
        panel.hasShadow = false
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false
        panel.becomesKeyOnlyIfNeeded = true
        panel.applyLevel(for: placement.dock)
        applyCollectionBehavior()
        applyScreenCapture()
    }

    /// Marked not to be captured when the setting asks: the window is sized for the
    /// tallest card and mostly transparent, so a screenshot tool's window selection
    /// finds a frame far larger than the rail.
    ///
    /// **A request, not a guarantee.** Apple says not to rely on `.none`: since
    /// macOS 15.4 ScreenCaptureKit can still include the window. Tools that read the
    /// sharing state skip it, which is what the setting is for, and its wording says
    /// so. `.readOnly` is AppKit's default and lets anything capture it.
    private func applyScreenCapture() {
        panel.sharingType = settings.hidesFromScreenCapture ? .none : .readOnly
    }

    /// Keeps the rail on every ordinary desktop Space while deciding separately
    /// whether it accompanies another app into a full-screen Space.
    /// `.fullScreenAuxiliary` is the explicit opt-in that made the panel appear over
    /// full-screen apps before this setting existed; `.fullScreenNone` is the public
    /// opt-out, so no app inspection, Space polling or Accessibility permission is
    /// needed.
    private func applyCollectionBehavior() {
        panel.collectionBehavior = [
            .canJoinAllSpaces,
            settings.hidesInFullScreen ? .fullScreenNone : .fullScreenAuxiliary,
            .stationary
        ]
    }

    /// Starts or stops watching the pointer's display. Nothing is sampled unless the
    /// panel is on screen and the setting is on.
    private func applyDisplayFollowing() {
        guard settings.isPanelVisible, settings.followsActiveDisplay, panel.isVisible else {
            displayFollower.stop()
            return
        }
        displayFollower.forgetLastDisplay()
        displayFollower.start()
    }

    /// How many rings the rail is actually drawing. **Not `shownAccounts.count`**: a
    /// split provider draws two rings from one account, so counting accounts sizes
    /// every rect one item short, and the shortfall is at the far end, taking the
    /// last ring out of the grab area. The window and the view must agree; the view
    /// uses `entries.count`. Static so the closures storing it on the panel capture
    /// the objects they need rather than the controller; takes the readings as a
    /// function so a test can hand it a split account.
    static func shownSlotCount(
        _ settings: AppSettings,
        usage: (AccountKey) -> ProviderUsage
    ) -> Int {
        RailSlot.rail(
            for: settings.shownAccounts,
            isSplit: settings.isSplit,
            groups: { RailSlot.modelGroups(of: usage($0)) },
            shown: settings.shownModelGroups(for:)
        ).count + settings.shownTools.count
    }

    /// The rail for what is shown, the line before this Mac's figures included. The
    /// view works out the same from its entries.
    static func shownRailSize(
        _ settings: AppSettings,
        usage: (AccountKey) -> ProviderUsage,
        on axis: PanelEdge.Axis,
        docked: Bool
    ) -> CGSize {
        let count = shownSlotCount(settings, usage: usage), tools = settings.shownTools.count
        return DockLayout.size(for: count, divided: tools > 0 && count > tools, on: axis, docked: docked)
    }

    /// Parks the panel where it was last left. The rail's size is passed in because
    /// it changes under the placement (a provider switched off shortens it, a split
    /// account's first reading lengthens it) and the placement works in terms of the
    /// rail, not the window the user has never positioned.
    ///
    /// **Everything that can change the rail's length has to reach here.** Settings
    /// go through `settingsChanged()`; a reading that splits an account arrives
    /// through `PanelPlacement.railLengthChanged()`. Miss one and the window's rects
    /// stay measured against a rail that is no longer that long.
    /// The display the panel was left on, if still attached; otherwise one that
    /// exists.
    private var placementScreen: NSScreen? {
        PanelScreen.screen(withIdentifier: placement.display)
            ?? panel.screen ?? NSScreen.main ?? NSScreen.screens.first
    }

    /// Switching snapping changes the room a free rail's ratios are fractions of
    /// (`PanelPlacement.room`), so the same ratios would put it elsewhere (onto the
    /// Dock, say). They are measured again from where the rail is, kept inside the
    /// new room.
    private func keepFreeRailInPlace(snaps: Bool) {
        guard
            !placement.isDocked,
            panel.isVisible,
            let screen = placementScreen,
            let rail = panel.railFrame?()
        else { return }

        let room = PanelPlacement.room(
            snaps: snaps, dock: placement.dock, visible: screen.visibleFrame, screen: screen.frame
        )
        let origin = CGPoint(
            x: min(max(panel.fullFrame.minX + rail.minX, room.minX), room.maxX - rail.width),
            y: min(max(panel.fullFrame.maxY - rail.maxY, room.minY), room.maxY - rail.height)
        )
        let ratios = PanelPlacement.ratios(forRailAt: origin, in: room, rail: rail.size)
        placement.record(
            dock: placement.dock,
            horizontalRatio: ratios.h,
            verticalRatio: ratios.v,
            display: placement.display,
            rail: rail.size
        )
    }

    private func placePanel() {
        guard let screen = placementScreen else { return }

        let edge = placement.edge
        // The dock, not the edge: a rail standing free in the top half of the
        // screen opens its card downwards too, and has no notch to sit in.
        placement.notch = placement.dock == .edge(.top) ? PanelScreen.notch(of: screen) : nil
        let railSize = Self.shownRailSize(
            settings, usage: { store.usage(for: $0) },
            on: edge.axis,
            docked: placement.isDocked
        )
        placement.adoptRailLength(of: railSize)
        let layout = placement.layout(
            in: placement.room(visible: screen.visibleFrame, screen: screen.frame),
            topEdge: FloatingPanel.topEdge(of: screen),
            bottomEdge: screen.frame.minY,
            panel: Layout.size(for: edge, notchSize: placement.notch?.size, docked: placement.isDocked,
                               cardHeight: DetailCardLayout.screenHeightLimit(in: screen.visibleFrame)),
            rail: railSize
        )

        placement.cardRoom = PanelPlacement.cardRoom(
            edge: edge, railOrigin: layout.railOrigin, rail: railSize, in: screen.visibleFrame
        )
        panel.applyLevel(
            for: placement.dock,
            beyond: PanelPlacement.isBeyond(screen.visibleFrame, railOrigin: layout.railOrigin, rail: railSize)
        )
        panel.setFullFrame(layout.frame)
        placement.setPanelFrame(panel.fullFrame, visible: screen.visibleFrame)
        // **Measured against the frame the window actually got**, not the one asked
        // for: the panel is taller than a laptop's usable screen and AppKit refuses a
        // frame that does not fit, so the two halves of the placement disagreed by
        // whatever it refused and the rail was drawn that far off.
        let offsets = PanelPlacement.offsets(
            forRailTopLeft: layout.railOrigin,
            in: panel.fullFrame,
            rail: railSize
        )
        placement.setRailOffset(top: offsets.top, leading: offsets.leading)
    }
}

/// The panel, which also owns dragging itself around.
///
/// The drag used to be an `NSViewRepresentable` in the SwiftUI tree, which was
/// the wrong place: a press reaches a view inside `NSHostingView` only if SwiftUI
/// claims the point, and once the berth became a non-hit-testable `PanelSurface`
/// (Liquid Glass) nothing claimed the empty black between the rings; a shape over
/// the handle swallowed the press instead of passing it down. `sendEvent` sees
/// every event before SwiftUI's hit testing and before Liquid Glass's own
/// interactivity.
///
/// What is dragged is the **rail**, not the window: the window is far wider than
/// the rail and the rail's side of it flips at the middle of the screen, so moving
/// the window would throw the rail sideways there.
private final class FloatingPanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    /// **What makes the glass Liquid Glass rather than a frosted blur.** A private
    /// AppKit question, answered here so the panel's glass always renders active.
    /// macOS 26 draws glass in an inactive window as a flat blur with no lensing, and
    /// this panel is almost always inactive: it cannot become key, and once Pulse has
    /// been active (Settings, a menu) every window it owns is inactive after another
    /// app takes over. Measured on 26.7 over busy text: SwiftUI or AppKit glass,
    /// `.clear` or `.regular`, any size, with `appearsActive` / `controlActiveState`
    /// forced, re-ordered or rebuilt after deactivation, all frosted; returning
    /// `true` here was refracted in every case, `canBecomeKey` still `false`. Chosen
    /// over making the panel key-eligible, which works until the app is first
    /// deactivated and risks focus. Private, so it may stop being asked: the glass is
    /// then frosted again and nothing else breaks.
    @objc(_hasActiveAppearanceIgnoringKeyFocus)
    private func hasActiveAppearanceIgnoringKeyFocus() -> Bool { true }

    /// What can be taken hold of, in the panel's top-left coordinates: the rail when
    /// drawn out, its sliver when not. Supplied by the controller, which knows how
    /// many providers are on.
    var grabArea: (() -> CGRect)?
    ///
    /// Separate from `grabArea` on purpose: collapsed, what is grabbed is the
    /// sliver, but what is *placed* is still the rail — the stored position is
    /// the rail's, and handing the placement a 20pt sliver where it expects a
    /// 64pt rail would throw the panel across the screen on the first drag.
    var railFrame: (() -> CGRect)?
    /// The rail's size on a given axis, docked or not, which the drag needs
    /// for a dock the panel has not reached yet.
    var railSize: ((PanelEdge.Axis, Bool) -> CGSize)?

    /// Where a top-docked rail's top edge belongs: the display's physical top, less
    /// whatever a notch takes out of it. Not `visibleFrame.maxY` (under the menu
    /// bar): a rail a menu bar's height below the edge does not look docked.
    static func topEdge(of screen: NSScreen) -> CGFloat {
        let notch = screen.safeAreaInsets.top
        guard notch > 0 else { return screen.frame.maxY }

        // With a notch there is a row of screen either side, but the rail is wider than
        // either and centred would be mostly behind the notch. So it stops at the
        // notch's own line, also where the menu bar ends. The lower of the two numbers,
        // since only one of them is the notch's.
        return min(screen.frame.maxY - notch, screen.visibleFrame.maxY)
    }

    /// Above the menu bar while docked to the top, and only then. `.floating` sits
    /// *below* the menu bar's level, so a panel at the display's edge would be drawn
    /// over by it; `.statusBar` is one step above and the level the menu bar's own
    /// extras use, high enough to reach the edge without covering system alerts.
    ///
    /// `beyond`: a free rail over the menu bar or the Dock (snapping off,
    /// `PanelPlacement.isBeyond`) is raised the same way, or it is drawn underneath.
    func applyLevel(for dock: PanelDock, beyond: Bool = false) {
        // Docked to the bottom it sits level with the Dock, beside it, and
        // must not slip under it where the two meet.
        level = dock.edge == .top || dock.edge == .bottom || beyond ? .statusBar : .floating
    }
    var onClick: ((CGPoint) -> Void)?
    var contextMenu: (() -> NSMenu)?
    var placement: PanelPlacement?

    /// Where on the rail the pointer took hold, so the panel does not jump to centre
    /// under the pointer when the drag starts. Nil when no drag is in progress.
    private var grab: CGSize?
    private var pressedAt: CGPoint?
    private var pressBegan: Date?
    private var didDrag = false

    override func sendEvent(_ event: NSEvent) {
        switch event.type {
        // Before the drag: a control-click *is* a right click on macOS, and
        // taking it as a press would start carrying the panel instead.
        case .rightMouseDown where showMenu(event): return
        case .leftMouseDown where event.modifierFlags.contains(.control) && showMenu(event): return
        case .leftMouseDown where begin(event): return
        case .leftMouseDragged where carry(): return
        case .leftMouseUp where finish(): return
        default: super.sendEvent(event)
        }
    }

    /// Puts the panel's menu up, if the click landed on something to grab. Uses the
    /// same geometry as the drag, including the sliver: the rail is six points most of
    /// the time, and a menu reachable only by hovering first is one more thing to
    /// know. Taken here, not through `.contextMenu`: this is a non-key accessory
    /// panel and SwiftUI's input handling is unreliable on it. See Docs/ui/input.md.
    private func showMenu(_ event: NSEvent) -> Bool {
        guard
            let area = grabArea?(),
            let menu = contextMenu?(),
            let view = contentView,
            area.contains(local(event))
        else { return false }

        // `popUp` runs its own tracking loop, so the flag is cleared once the menu has
        // closed, which is the span the rail must stay drawn out for.
        placement?.isMenuOpen = true
        menu.popUp(positioning: nil, at: view.convert(event.locationInWindow, from: nil), in: view)
        placement?.isMenuOpen = false
        return true
    }

    private func begin(_ event: NSEvent) -> Bool {
        let location = local(event)
        guard
            let area = grabArea?(),
            let rail = railFrame?(),
            area.contains(location)
        else { return false }

        // Measured against the rail even when the sliver is what was grabbed, so the
        // pointer keeps its hold on the rail. Screen coordinates run bottom-up: the
        // rail's bottom edge is the window's top minus its distance from the window's top.
        showWhole()
        var origin = CGPoint(x: fullFrame.minX + rail.minX, y: fullFrame.maxY - rail.maxY)
        if let placement, case .edge(let edge) = placement.dock, placement.pull > 0 {
            origin = Self.moved(origin, into: edge, by: placement.pull)
        }
        let pointer = NSEvent.mouseLocation
        grab = CGSize(width: pointer.x - origin.x, height: pointer.y - origin.y)
        pressedAt = location
        pressBegan = Date()
        didDrag = false
        // From here the grab offset is fixed, so nothing may move the panel until the
        // button comes up: a re-place now is a jump on the first frame.
        placement?.isPressed = true
        return true
    }

    private func carry() -> Bool {
        guard
            let grab,
            let placement,
            let railFrame = railFrame?()
        else { return false }

        let pointer = NSEvent.mouseLocation

        // **The screen the pointer is on, not the one the window is on.** The rail is
        // clamped to the usable area every frame, so measuring against the window's own
        // screen pinned the panel to one display: a drag towards a second monitor was put
        // back every frame.
        guard let screen = PanelScreen.containing(pointer) ?? self.screen ?? NSScreen.main
        else { return false }

        let visible = screen.visibleFrame
        // Where the rail may go: the usable area, or the whole screen with snapping off
        // (`PanelPlacement.room`). Not asked of the placement, whose dock is still the one
        // being left: a docked rail picked up with snapping off is free from frame one.
        let room = placement.snapsToEdges ? visible : screen.frame
        let rail = railFrame.size

        if !didDrag {
            didDrag = true
            placement.isDragging = true
        }

        let wanted = CGPoint(
            x: min(max(pointer.x - grab.width, room.minX), room.maxX - rail.width),
            y: min(max(pointer.y - grab.height, room.minY), room.maxY - rail.height)
        )

        // Where it lands is `PanelPlacement.dragDock`'s to say. The rail's bottom is the
        // pointer's, not `wanted`'s: kept on screen, `wanted` never goes below the Dock,
        // and a rail docked beside it does.
        var dock = PanelPlacement.dragDock(
            pointer: pointer,
            rail: CGRect(origin: CGPoint(x: wanted.x, y: pointer.y - grab.height), size: rail),
            screen: screen.frame,
            visible: visible,
            current: placement.dock,
            axis: placement.edge.axis,
            snaps: placement.snapsToEdges
        )

        // **A docked rail is pulled off, not dropped off** (`DropletTether`): it holds
        // its edge until the pointer has carried it `breakDistance` away, on a stretching
        // neck. Another edge still wins at once: the pointer thrown at the top or a side
        // is a deliberate move.
        let previous = placement.dock
        let topEdge = Self.topEdge(of: screen)
        var pulled: CGFloat?
        var parting = false
        let liquid = placement.liquidDocking
        if liquid, case .edge(let held) = previous, placement.snapsToEdges {
            let elsewhere = if case .edge(let next) = dock { next != held } else { false }
            let distance = PanelPlacement.distance(
                from: held,
                railOrigin: CGPoint(x: pointer.x - grab.width, y: pointer.y - grab.height),
                rail: rail, screen: screen.frame, visible: visible,
                topEdge: topEdge, notch: placement.notch
            )
            // **Letting go keeps the window where the dock put it** for `partingDuration`, so
            // the parted neck's pieces can draw back while the rail follows the hand inside
            // it. Cut short if the rail would leave the window.
            let inside = distance < Self.room(inside: held, rail: rail, notch: placement.notch, visible: visible) - 2
            let now = CACurrentMediaTime()
            if !elsewhere {
                if let since = partingSince {
                    if now - since < DropletTether.partingDuration && inside {
                        dock = previous
                        pulled = max(distance, 0)
                        parting = true
                    }
                } else if distance < DropletTether.breakDistance {
                    dock = previous
                    pulled = max(distance, 0)
                } else if inside {
                    partingSince = now
                    dock = previous
                    pulled = max(distance, 0)
                    parting = true
                }
            }
        }
        if !parting {
            partingSince = nil
            placement.parted = 0
        }
        // The neck thins with how hard the hand pulls, not only how far the trailing rail
        // has got, so a quick pull does not part a thick neck in one frame.
        let lead: CGFloat = 20
        placement.tension = pulled.map {
            min(max(($0 - lead) / (DropletTether.breakDistance - lead), 0), 1)
        } ?? 0
        if liquid, case .floating = previous, dock.isDocked {
            placement.thinning = DropletTether.attachThinning
        }
        if liquid, previous.isDocked, !dock.isDocked {
            placement.fusion = 1
        }

        // The rail turns as it crosses onto the other axis, so everything from here is
        // measured in the orientation it is about to be in; the old one throws the panel
        // across the screen on the frame the axis changes. `placement.edge` is a frame
        // behind until `record` below, so it is not asked which way the rail runs:
        // sizing for the axis being left while the content has redrawn on the new one
        // slices 52pt off the rail and puts the hit rect a hundred points from it. The
        // axis comes from the dock being landed on; the edge (only where the card opens)
        // from the placement once recorded.
        let landingAxis: PanelEdge.Axis = switch dock {
        case .edge(let edge): edge.axis
        case .floating(let axis): axis
        }
        let landingRail = railSize?(landingAxis, dock.isDocked) ?? rail
        let landingNotch = dock == .edge(.top) ? PanelScreen.notch(of: screen) : nil

        // Under the pointer, in the new orientation: carrying the old grab offset across
        // a quarter turn would put the rail where the hand never asked. A turn is a
        // change of **axis**, not inferred from the rail's size: the ends lose the
        // flare's padding when the rail floats (48pt shorter), which made every dock↔float
        // transition re-centre under the pointer for a frame and snap back. The grab is
        // re-measured whenever a turn happens, or the next frame would undo it.
        let turned = landingAxis != placement.edge.axis

        let origin: CGPoint
        if turned {
            origin = CGPoint(x: pointer.x - landingRail.width / 2, y: pointer.y - landingRail.height / 2)
            self.grab = CGSize(width: landingRail.width / 2, height: landingRail.height / 2)
        } else if landingRail != rail {
            // Same axis, different length: the ends lose the flare's padding as the rail
            // comes off an edge, 48pt shorter floating. Half goes from each end, so the
            // **rings do not move** as long as the rail's centre stays put; holding the grab
            // offset instead pins the far end and slides every ring 48pt through the hand.
            let shrink = CGSize(
                width: (rail.width - landingRail.width) / 2,
                height: (rail.height - landingRail.height) / 2
            )
            let recentred = CGSize(width: grab.width - shrink.width, height: grab.height - shrink.height)
            self.grab = recentred
            origin = CGPoint(
                x: min(max(pointer.x - recentred.width, room.minX), room.maxX - landingRail.width),
                y: min(max(pointer.y - recentred.height, room.minY), room.maxY - landingRail.height)
            )
            follow?.x += shrink.width
            follow?.y += shrink.height
        } else {
            origin = wanted
        }

        // Where the rail is to be drawn. Docked: where the dock holds it, moved in by the
        // pull; free: where the pointer puts it. The window follows by the spring, a
        // frame at a time (`step`).
        let held = restingOrigin(
            dock: dock, origin: origin, rail: landingRail, notch: landingNotch,
            room: room, screen: screen
        )
        var goal = held
        if case .edge(let edge) = dock, let pulled {
            goal = Self.moved(held, into: edge, by: parting ? pulled : DropletTether.displayPull(for: pulled))
        }
        target = FollowTarget(
            dock: dock, goal: goal, rest: held, rail: landingRail, notch: landingNotch,
            room: room, screen: screen
        )
        settling = false
        guard liquid else {
            follow = nil
            velocity = .zero
            if let target { place(at: goal, on: target, persist: true) }
            self.target = nil
            return true
        }
        if turned || follow == nil {
            follow = goal
            velocity = .zero
        }
        startFollowing()
        return true
    }

    /// Where the follow spring is carrying the rail, and on what: the rail's drawn
    /// bottom-left in screen coordinates, and where the dock holds it with nothing
    /// pulling (where it settles when the button comes up).
    private struct FollowTarget {
        var dock: PanelDock
        var goal: CGPoint
        var rest: CGPoint
        var rail: CGSize
        var notch: CGRect?
        var room: CGRect
        var screen: NSScreen
    }

    private var target: FollowTarget?
    private var follow: CGPoint?
    private var velocity = CGVector.zero
    private var settling = false
    private var link: CADisplayLink?
    private var lastTick: CFTimeInterval?
    private var partingSince: CFTimeInterval?

    private static func room(inside edge: PanelEdge, rail: CGSize, notch: CGRect?, visible: CGRect) -> CGFloat {
        let panel = FloatingPanelController.Layout.size(
            for: edge, notchSize: notch?.size, docked: true,
            cardHeight: DetailCardLayout.screenHeightLimit(in: visible)
        )
        return edge.isVertical
            ? panel.width - rail.width
            : panel.height - rail.height - (notch?.height ?? 0)
    }

    private func standFree() {
        partingSince = nil
        guard let placement else { return }
        placement.parted = 0
        guard let target, let at = follow, case .edge(let edge) = target.dock else { return }
        let axis = edge.axis
        let free = railSize?(axis, false) ?? target.rail
        let shrink = CGSize(width: (target.rail.width - free.width) / 2, height: (target.rail.height - free.height) / 2)
        let origin = CGPoint(x: at.x + shrink.width, y: at.y + shrink.height)
        let room = placement.snapsToEdges ? target.screen.visibleFrame : target.screen.frame
        let margin = placement.sideMargin(for: axis)
        let goal = CGPoint(
            x: min(max(origin.x, room.minX + margin), room.maxX - free.width - margin),
            y: min(max(origin.y, room.minY), room.maxY - free.height)
        )
        follow = origin
        if let grab { self.grab = CGSize(width: grab.width - shrink.width, height: grab.height - shrink.height) }
        self.target = FollowTarget(
            dock: .floating(axis), goal: goal, rest: goal, rail: free, notch: nil,
            room: room, screen: target.screen
        )
        placement.fusion = 1
    }

    /// **The rail follows the hand on a spring, not under it.** A drag event only moves
    /// the goal; each display frame `step` carries it there, so it trails a quick
    /// throw and arrives without a jolt. Joining an edge, letting go and settling back
    /// are the same spring aiming elsewhere. Driven by the screen's display link, not
    /// a timer, which drifts out of step with what is drawn (codenotch's finding; the
    /// spring figures are theirs: 0.2s response and 0.84 damping while carried, 0.3
    /// and 0.74 settling).
    private func startFollowing() {
        guard link == nil, let screen = target?.screen ?? self.screen ?? NSScreen.main else { return }
        let link = screen.displayLink(target: self, selector: #selector(step(_:)))
        link.add(to: .main, forMode: .common)
        self.link = link
        lastTick = nil
    }

    private func stopFollowing() {
        link?.invalidate()
        link = nil
        lastTick = nil
    }

    @objc private func step(_ link: CADisplayLink) {
        guard var target, var at = follow, let placement else { stopFollowing(); return }
        let now = link.targetTimestamp
        let dt = min(max(now - (lastTick ?? now - 1.0 / 60), 0), 1.0 / 30)
        lastTick = now

        let axis: PanelEdge.Axis = switch target.dock {
        case .edge(let edge): edge.axis
        case .floating(let axis): axis
        }
        if let current = railSize?(axis, target.dock.isDocked), current != target.rail {
            target.rail = current
            self.target = target
        }

        let goal = settling ? target.rest : target.goal
        let (response, damping): (CGFloat, CGFloat) = settling ? (0.3, 0.74) : (0.2, 0.84)
        let omega = 2 * CGFloat.pi / response
        let half = CGFloat(dt) / 2
        for _ in 0..<2 {
            velocity.dx += (-omega * omega * (at.x - goal.x) - 2 * damping * omega * velocity.dx) * half
            velocity.dy += (-omega * omega * (at.y - goal.y) - 2 * damping * omega * velocity.dy) * half
            at.x += velocity.dx * half
            at.y += velocity.dy * half
        }
        follow = at
        place(at: at, on: target)

        if let since = partingSince {
            let progress = min(CGFloat((now - since) / DropletTether.partingDuration), 1)
            placement.parted = 1 - (1 - progress) * (1 - progress)
            if progress >= 1 {
                if grab == nil || !carry() { standFree() }
                return
            }
        }

        placement.thinning *= exp(-CGFloat(dt) / 0.22)
        placement.fusion *= exp(-CGFloat(dt) / 0.14)
        if placement.thinning < 0.005 { placement.thinning = 0 }
        if placement.fusion < 0.005 { placement.fusion = 0 }
        placement.motion = velocity

        let still = hypot(at.x - goal.x, at.y - goal.y) < 0.3 && hypot(velocity.dx, velocity.dy) < 6
        if settling && still && partingSince == nil && placement.thinning == 0 && placement.fusion == 0 {
            stopFollowing()
            follow = nil
            velocity = .zero
            settling = false
            placement.motion = .zero
            placement.tension = 0
            place(at: target.rest, on: target, persist: true)
            placement.pull = 0
            self.target = nil
        }
    }

    /// Puts the window where a rail drawn at `origin` (bottom-left, screen
    /// coordinates) belongs on `target`'s dock. `persist`: written to disk as well,
    /// which the follow does only when it stops, not on each frame.
    private func place(at origin: CGPoint, on target: FollowTarget, persist: Bool = false) {
        guard let placement else { return }
        let visible = target.screen.visibleFrame
        let ratios = PanelPlacement.ratios(forRailAt: origin, in: target.room, rail: target.rail)
        placement.record(
            dock: target.dock,
            horizontalRatio: ratios.h,
            verticalRatio: ratios.v,
            display: PanelScreen.identifier(of: target.screen),
            rail: target.rail,
            persist: persist
        )

        placement.notch = target.notch
        let panelSize = FloatingPanelController.Layout.size(
            for: placement.edge, notchSize: target.notch?.size, docked: target.dock.isDocked,
            cardHeight: DetailCardLayout.screenHeightLimit(in: visible)
        )

        let layout = placement.layout(
            in: target.room,
            topEdge: Self.topEdge(of: target.screen),
            bottomEdge: target.screen.frame.minY,
            panel: panelSize,
            rail: target.rail
        )
        placement.cardRoom = PanelPlacement.cardRoom(
            edge: placement.edge, railOrigin: layout.railOrigin, rail: target.rail, in: visible
        )
        applyLevel(
            for: target.dock,
            beyond: PanelPlacement.isBeyond(visible, railOrigin: layout.railOrigin, rail: target.rail)
        )
        setFullFrame(layout.frame)
        placement.setPanelFrame(fullFrame, visible: visible)
        // Same rule as `placePanel`: the frame is a request, so the rail is measured
        // against what the window was given, or it slides out from under the pointer.
        let offsets = PanelPlacement.offsets(
            forRailTopLeft: layout.railOrigin,
            in: fullFrame,
            rail: target.rail
        )
        placement.setRailOffset(top: offsets.top, leading: offsets.leading)

        if case .edge(let edge) = target.dock {
            let held = CGPoint(x: layout.railOrigin.x, y: layout.railOrigin.y - target.rail.height)
            placement.pull = max(Self.inward(from: held, to: origin, on: edge), 0)
        } else {
            placement.pull = 0
        }
    }

    private func restingOrigin(
        dock: PanelDock, origin: CGPoint, rail: CGSize, notch: CGRect?, room: CGRect, screen: NSScreen
    ) -> CGPoint {
        guard let placement, dock.isDocked else { return origin }
        let ratios = PanelPlacement.ratios(forRailAt: origin, in: room, rail: rail)
        placement.record(
            dock: dock, horizontalRatio: ratios.h, verticalRatio: ratios.v,
            display: PanelScreen.identifier(of: screen), rail: rail, persist: false
        )
        placement.notch = notch
        let layout = placement.layout(
            in: room,
            topEdge: Self.topEdge(of: screen),
            bottomEdge: screen.frame.minY,
            panel: FloatingPanelController.Layout.size(
                for: placement.edge, notchSize: notch?.size, docked: true,
                cardHeight: DetailCardLayout.screenHeightLimit(in: screen.visibleFrame)
            ),
            rail: rail
        )
        return CGPoint(x: layout.railOrigin.x, y: layout.railOrigin.y - rail.height)
    }

    private static func moved(_ point: CGPoint, into edge: PanelEdge, by distance: CGFloat) -> CGPoint {
        switch edge {
        case .right: CGPoint(x: point.x - distance, y: point.y)
        case .left: CGPoint(x: point.x + distance, y: point.y)
        case .top: CGPoint(x: point.x, y: point.y - distance)
        case .bottom: CGPoint(x: point.x, y: point.y + distance)
        }
    }

    private static func inward(from held: CGPoint, to point: CGPoint, on edge: PanelEdge) -> CGFloat {
        switch edge {
        case .right: held.x - point.x
        case .left: point.x - held.x
        case .top: held.y - point.y
        case .bottom: point.y - held.y
        }
    }

    private func finish() -> Bool {
        guard grab != nil else { return false }
        // A press that began before the rings had been out for `ringClickGuard` was
        // aimed at what was under the pointer before they appeared: it can still carry
        // the panel but is not a click on a ring.
        let aimed = pressBegan.map {
            PanelIntent.acceptsRingClick(pressedAt: $0, railOpenedAt: placement?.railOpenedAt)
        } ?? false
        let click = didDrag || !aimed ? nil : pressedAt
        grab = nil
        pressedAt = nil
        pressBegan = nil
        // The spring carries on to where the rail was left: back onto its edge if pulled
        // short of the break; if let go mid-parting, it stays where drawn and stands free
        // once the pieces have drawn back.
        if didDrag, target != nil {
            if partingSince != nil, let goal = target?.goal { target?.rest = goal }
            placement?.tension = 0
            settling = true
            startFollowing()
        }
        didDrag = false
        placement?.isDragging = false
        placement?.isPressed = false
        restSoon()
        if let click { onClick?(click) }
        return true
    }

    /// In the full window's top-left space, whatever of it is showing.
    private func local(_ event: NSEvent) -> CGPoint {
        CGPoint(
            x: frame.minX + event.locationInWindow.x - fullFrame.minX,
            y: fullFrame.maxY - (frame.minY + event.locationInWindow.y)
        )
    }

    // MARK: - Cut down to the rail at rest

    /// The window's frame with the card's room in it: what everything here is measured
    /// against. `frame` is smaller while the window is cut down to the rail.
    private(set) var fullFrame: NSRect = .zero
    private var content: NSView?
    private var resting: DispatchWorkItem?
    private var isCutting = false

    /// Longer than the card takes to go and the rail to fold.
    private static let restDelay: TimeInterval = 0.6

    /// Puts the panel's content in a plain view of its own, so that it can stay its full
    /// size, where it is on the screen, while the window shows only part of it.
    func hold(_ view: NSView) {
        let holder = NSView(frame: view.frame)
        holder.wantsLayer = true
        view.autoresizingMask = []
        holder.addSubview(view)
        contentView = holder
        content = view
        fullFrame = frame
    }

    /// Asks for the whole window at `rect`. What was granted is in `fullFrame`.
    func setFullFrame(_ rect: NSRect) {
        setFrame(rect, display: true)
        fullFrame = frame
        content?.frame = NSRect(origin: .zero, size: fullFrame.size)
        restSoon()
    }

    /// Before a card is drawn, and after it has gone.
    func cardChanged() {
        if placement?.isCardOpen == true { showWhole() } else { restSoon() }
    }

    private func showWhole() {
        resting?.cancel()
        resting = nil
        cut(to: fullFrame)
    }

    /// **At rest the window is no bigger than the rail.** With Liquid Glass anywhere in
    /// it, macOS takes the whole window, its empty part too, to cover what is under it,
    /// and the App Store's and Apple Pay's sheets then ask for neither Touch ID nor a
    /// password (issue #148). Only the window's frame counts for that.
    private func restSoon() {
        resting?.cancel()
        let work = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated { self?.rest() }
        }
        resting = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.restDelay, execute: work)
    }

    private func rest() {
        resting = nil
        guard isVisible, let placement, let rail = railFrame?(),
              !placement.isCardOpen, !placement.isPressed, !placement.isDragging,
              target == nil, link == nil
        else { return }
        cut(to: FloatingPanelController.Layout.restingFrame(
            rail: rail, notchSize: placement.notch?.size, in: fullFrame
        ))
    }

    /// Shows `rect` of the full window. The content keeps its size and its place on the
    /// screen, so nothing in it is laid out again.
    private func cut(to rect: NSRect) {
        guard rect != frame else { return }
        isCutting = true
        setFrame(rect, display: false)
        isCutting = false
        content?.setFrameOrigin(NSPoint(x: fullFrame.minX - frame.minX, y: fullFrame.minY - frame.minY))
    }

    /// The full frame has been granted already, and a part of it needs no moving.
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
        isCutting ? frameRect : super.constrainFrameRect(frameRect, to: screen)
    }
}
