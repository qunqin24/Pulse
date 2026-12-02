// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

struct UsageRingView: View {
    let provider: Provider
    /// How much of the tightest limit is gone, or nil when there is no
    /// fraction to draw — an empty track then says "nothing known" rather than
    /// "nothing used".
    let usedFraction: Double?
    /// Whether this ring has a reading at all. **Not `usedFraction != nil`**: DeepSeek
    /// reports prepaid credit and no allowance, so on "balance only" there is
    /// deliberately no fraction and the ring shows the money, which is a good reading
    /// that must not be dimmed to 35% as though nothing came back.
    var hasReading: Bool = true
    /// A colour chosen for this account, or nil to colour by how much is gone (the
    /// default, see `RingTint`). A chosen colour is identity, not status, so a
    /// **spent** limit still shows the spent colour.
    var chosenTint: Color?
    /// Whether the provider says this limit is **spent**, which it can say well short
    /// of 100% (Claude Code's locked reason, Codex's group flag, OpenCode's status
    /// other than `ok`). Pass `UsageWindow.isSpent`: reading it off the fraction
    /// showed the spent colour only at 100%, and a chosen colour survived a blocked
    /// limit; a provider can also call a limit at 100% usable.
    var isSpent: Bool = false
    /// Draw the arc as what is **left** rather than what is gone. Only the arc: the
    /// colour still comes from `usedFraction`, so a ring with a sliver left is a
    /// small red arc, not a large one.
    var showsRemaining: Bool = false
    let diameter: CGFloat
    let lineWidth: CGFloat
    /// Whether this provider's CLI is working right now. This drives the white
    /// travelling mark inside the usage ring.
    var isBusy: Bool = false
    /// Whether Pulse is fetching a fresh usage reading. This rotates the
    /// coloured usage arc itself, keeping white reserved for CLI activity.
    var isRefreshing: Bool = false
    /// Whether `isBusy`/`isRefreshing` are allowed to turn anything (see
    /// `AppSettings.animatesRingActivity`). Off, they are tracked but draw nothing:
    /// no travelling mark, no refresh sweep, and the arc stays at full opacity.
    var animatesActivity: Bool = true
    var highlight: Bool = false
    /// How much of the window clock to draw, 0...1, or nil to leave it out. A thin
    /// neutral arc **outside** the usage ring: the inside is taken by the CLI-activity
    /// mark, and a second hue would be a second colour language that could clash
    /// with a colour somebody chose.
    var windowClockFraction: Double?

    /// The next-fullest limit, drawn as a smaller ring inside this one, so the most
    /// important limit stays the outer, bigger, thicker one. Nil for a provider with
    /// a single limit: an empty second ring reads as a limit at zero, or as a fault.
    /// **`let`, not `var`.** An optional `var` defaults to `nil` in the memberwise
    /// initializer, so forgetting it at a call site compiles and draws nothing; that
    /// happened once and the setting did nothing while the build stayed green.
    let secondFraction: Double?
    let secondIsSpent: Bool
    /// An Open Bot Avatar figure in place of the provider's mark, or nil for the mark.
    /// Per account, off by default (`AppSettings.robotAccounts`).
    var robot: RobotCue?
    /// False while the rail is collapsed, which stops the robot's timeline.
    var isLive: Bool = true
    /// The account this ring belongs to, so an extension's own icon is found
    /// for it. Nil draws the provider's bundled mark.
    var account: AccountKey?

    @State private var spinning = false
    @State private var refreshSpinning = false

    @Environment(\.usageWarningThreshold) private var warningThreshold


    private static let centreGap: CGFloat = 4
    /// The icon's share of the dark disc; sizing from the disc keeps the margin
    /// steady when the ring's stroke changes. The whole disc: 0.8 read small beside
    /// the robot, and 0.9 and 1.0 were compared and 1.0 picked. Accepted cost: a busy
    /// ring's activity arc and a second ring both pass close to the glyph.
    private static let iconScale: CGFloat = 1.0
    /// The figure's 0 0 100 100 box against the same disc: **wider than the disc**.
    /// Open Bot Avatar keeps a figure within about 8…92 of its box for turning and
    /// hopping, so the box is drawn larger to read as large as a logo. It may use the
    /// band between the disc and the usage ring because a ring with a figure draws no
    /// activity arc there; with a second ring that band is taken.
    private var robotScale: CGFloat { secondFraction == nil ? 1.35 : 1.1 }

    private var centreDiameter: CGFloat {
        // The disc gives up two points a side to the second ring, which needs
        // the band the disc's margin was using. Only when it is actually
        // drawn: a provider with one limit keeps the icon it always had.
        let squeeze = secondFraction == nil ? 0 : Self.secondRingSqueeze * PanelMetrics.scale
        return max(diameter - (lineWidth + Self.centreGap) * 2 - squeeze * 2, 0)
    }

    private static let secondRingSqueeze: CGFloat = 2

    /// The busy arc rides the empty ring between the icon's disc and the usage
    /// ring, not the ring itself: colour on that circle means how much of the limit
    /// is gone, and a white arc over it would cover the answer.
    private var busyDiameter: CGFloat {
        // **The second ring takes this band.** The mark and the ring would be
        // stroked at the same radius otherwise — and the providers that report
        // two limits are exactly the two whose CLIs make this spin. With the
        // ring there the mark rides just outside the disc instead.
        guard secondFraction == nil else {
            return max(centreDiameter + Self.secondRingSqueeze * PanelMetrics.scale, 0)
        }
        return max(diameter - lineWidth * 1.5 - Self.centreGap, 0)
    }

    /// How much of the circle the arc covers. Short enough to read as a
    /// travelling mark rather than as a second progress ring.
    private static let busySweep: CGFloat = 0.22
    private static let busyPeriod: TimeInterval = 1.0

    /// How much of the circle the refresh mark covers, and how long it takes
    /// to go round. Shorter and quicker than the activity mark, so the two
    /// read as different things when a provider happens to be doing both.
    private static let refreshSweep: CGFloat = 0.16
    private static let refreshPeriod: TimeInterval = 0.85

    /// Spread of the glow that marks the ring being pointed at.
    private static let haloRadius: CGFloat = 10

    /// The clock arc's own geometry, measured out from the usage ring's outer
    /// edge. The rail is far wider than a ring — 64pt against 36 at standard
    /// scale — so its width is unchanged; the figures stand further off
    /// while it is on (`DockLayout.ringToTextSpacing`), which is 5pt here.
    private static let clockGap: CGFloat = 3
    private static let clockLineWidth: CGFloat = 2
    private var clockDiameter: CGFloat {
        diameter + lineWidth + (Self.clockGap + Self.clockLineWidth / 2) * 2 * PanelMetrics.scale
    }

    /// The next-fullest limit, as a ring of the same weight just inside the first.
    /// Same colour language: two arcs measuring the same kind of thing must read the
    /// same way; position tells them apart. Same weight and a 1pt gap so the two
    /// tracks read as one band: a thinner inner ring with its own gap drew three or
    /// four grooves of different widths on every ring (2026-11-17).
    @ViewBuilder
    private func secondRing(_ fraction: Double) -> some View {
        let used = min(max(fraction, 0), 1)
        let spent = secondIsSpent
        let shown = showsRemaining && !spent ? 1 - used : used
        let colour = chosenTint.flatMap { spent ? nil : $0 }
            ?? UsageTint.color(for: used, isSpent: spent, warningAt: warningThreshold)

        ZStack {
            Circle()
                .stroke(Color.primary.opacity(0.18), lineWidth: DockLayout.secondRingLineWidth)

            Circle()
                // Full when spent, as for the outer ring: the most urgent state must not have
                // the least ink.
                .trim(from: 0, to: spent ? 1 : max(shown, 0))
                .stroke(
                    colour,
                    style: StrokeStyle(lineWidth: DockLayout.secondRingLineWidth, lineCap: .round)
                )
                .rotationEffect(.degrees(-90))
                .animation(.easeOut(duration: 0.35), value: shown)
        }
        .frame(width: DockLayout.secondRingDiameter, height: DockLayout.secondRingDiameter)
    }

    private var arcColour: Color {
        let spent = isSpent
        let automatic = UsageTint.color(for: usedFraction ?? 0, isSpent: spent, warningAt: warningThreshold)

        // Spent is the one state a chosen colour does not get to hide.
        guard let chosenTint, !spent else { return automatic }
        return chosenTint
    }

    private var arcFraction: CGFloat {
        // **No reading draws nothing, either way round.** `?? 0` inverted to a full
        // circle, so a provider that had not answered drew a complete *green* ring
        // reading "all fine" (measured: 7,200 of 7,200 sampled points coloured).
        guard let usedFraction else { return 0 }
        let used = min(max(usedFraction, 0), 1)

        // **Spent fills the ring whichever way it counts.** Counting down, nothing left
        // is no arc at all, so the most urgent state had the least ink.
        if isSpent { return 1 }
        return showsRemaining ? 1 - used : used
    }

    var body: some View {
        ZStack {
            Circle()
                .stroke(Color.primary.opacity(0.18), lineWidth: lineWidth)

            usageArc
                .rotationEffect(.degrees(-90))
                // Quietened while a reading is fetched, never moved: the arc starts at twelve
                // o'clock, which is what makes it a gauge, and turning it would take the
                // reading away and put it back with a jump.
                .opacity(isRefreshing && animatesActivity ? 0.3 : 1)

            if isRefreshing && animatesActivity { refreshMark }

            // Dimmed while there is no reading, so the rail shows at a
            // glance which providers it actually has data for. An opacity
            // rather than a dimmer foreground, because the robot may have a
            // colour of its own.
            centreMark
                .opacity(hasReading ? 1 : 0.35)

            if let secondFraction {
                secondRing(secondFraction)
            }

            // **Not with the robot.** It shows the CLI working itself, and
            // the same fact is not drawn twice on one ring.
            if isBusy && animatesActivity && robot == nil {
                Circle()
                    .trim(from: 0, to: Self.busySweep)
                    .stroke(
                        Color.primary,
                        style: StrokeStyle(lineWidth: max(lineWidth * 0.5, 1.5), lineCap: .round)
                    )
                    .frame(width: busyDiameter, height: busyDiameter)
                    .rotationEffect(.degrees(spinning ? 360 : 0))
                    // Core Animation drives this, not a per-frame timeline: Pulse is an
                    // `.accessory` app behind a panel that never becomes key, so a schedule tied to
                    // the app's own frames is a poor bet. The reset on the way out matters: without
                    // it a second appearance sets an already-true value and creates no animation.
                    .animation(
                        .linear(duration: Self.busyPeriod).repeatForever(autoreverses: false),
                        value: spinning
                    )
                    .onAppear { spinning = true }
                    .onDisappear { spinning = false }
                    .transition(.opacity)
            }
        }
        .frame(width: diameter, height: diameter)
        // **An overlay, after the frame, never a child of the stack.** A fixed-size
        // child sets a `ZStack`'s size, and this circle is wider than the ring by
        // design: inside the stack it grew the ring from 36pt to 52pt, which moves every
        // ring centre the hit testing is measured against.
        .overlay { windowClock }
        .animation(.easeOut(duration: 0.2), value: isRefreshing)
        .accessibilityHidden(true)
    }

    @ViewBuilder
    private var centreMark: some View {
        if let robot {
            RobotMarkView(
                mood: RobotMood.resolve(hasReading: hasReading, isSpent: isSpent, isWorking: isBusy, isRefreshing: isRefreshing,
                                        activity: animatesActivity),
                gesture: robot.gesture,
                size: centreDiameter * robotScale,
                // Everything inside the ring, or inside the second ring when
                // it is drawn: the figure's hops and ribbons pass behind it.
                room: secondFraction == nil
                    ? diameter - lineWidth * 2
                    : DockLayout.secondRingDiameter - DockLayout.secondRingLineWidth * 2,
                isLive: isLive,
                ink: robot.ink,
                inkIsChosen: robot.inkIsChosen,
                figure: robot.figure,
                material: robot.material,
                placeholder: AnyView(LobeIconView(provider: provider, account: account,
                                                  size: centreDiameter * Self.iconScale)),
                phase: robot.phase
            )
        } else {
            LobeIconView(
                provider: provider,
                account: account,
                size: centreDiameter * Self.iconScale
            )
        }
    }

    @ViewBuilder
    private var windowClock: some View {
        if let windowClockFraction {
            ZStack {
                // Its own faint track, so an arc a tenth of the way round
                // still reads as a proportion of something rather than as a
                // stray tick.
                Circle()
                    .stroke(Color.primary.opacity(0.16), lineWidth: Self.clockLineWidth * PanelMetrics.scale)

                Circle()
                    .trim(from: 0, to: windowClockFraction)
                    .stroke(
                        Color.primary.opacity(0.7),
                        style: StrokeStyle(lineWidth: Self.clockLineWidth * PanelMetrics.scale, lineCap: .round)
                    )
                    .rotationEffect(.degrees(-90))
                    // Never animated from one reading to the next, but a reset jumps between the two
                    // ends and should not look like a glitch.
                    .animation(.easeOut(duration: 0.35), value: windowClockFraction)
            }
            .frame(width: clockDiameter, height: clockDiameter)
        }
    }

    /// The mark that says a fresh reading is being fetched: a short segment of the
    /// ring, in the usage colour, travelling the whole circle over the track and the
    /// arc alike. Spinning the usage arc itself made the feedback depend on the
    /// number: at 0% there is no arc to see, and at 95% a rotated arc looks still.
    /// Not white, which the CLI-activity mark has.
    private var refreshMark: some View {
        Circle()
            .trim(from: 0, to: Self.refreshSweep)
            .stroke(
                arcColour,
                style: StrokeStyle(lineWidth: lineWidth, lineCap: .round)
            )
            .rotationEffect(.degrees(-90 + (refreshSpinning ? 360 : 0)))
            // Core Animation drives it, with the same reset on the way out as the
            // activity mark.
            .animation(
                .linear(duration: Self.refreshPeriod).repeatForever(autoreverses: false),
                value: refreshSpinning
            )
            .onAppear { refreshSpinning = true }
            .onDisappear { refreshSpinning = false }
            .transition(.opacity)
    }

    private var usageArc: some View {
        Circle()
            // Never let a full ring mean "over limit": clamp the arc, and let
            // the number next to it carry any overage.
            .trim(from: 0, to: arcFraction)
            .stroke(
                arcColour,
                style: StrokeStyle(lineWidth: lineWidth, lineCap: .round)
            )
            // The pointed-at halo belongs to the *arc*, not the whole ring view: on the
            // whole view it is drawn behind the icon, whose antialiased edges let it
            // through (measured: a green cast of +16 over neutral on a 35% ring).
            .shadow(
                color: arcColour.opacity(highlight ? 0.42 : 0),
                radius: Self.haloRadius
            )
            .mask { haloMask }
            // A new reading slides into place rather than cutting: if the figure moved,
            // the movement is the answer to a manual refresh.
            .animation(.spring(response: 0.5, dampingFraction: 0.85), value: arcFraction)
    }

    /// Keeps the halo out of the ring's centre. The glow is a shadow cast by the
    /// arc, so it spreads inwards onto the provider's mark; this masks that half out
    /// at the radius where the ring's clearing begins. An opaque disc did this on
    /// the black panel, but on Liquid Glass it has to follow the material's
    /// appearance and over a light backdrop is a white coin behind the mark.
    private var haloMask: some View {
        ZStack {
            // Wide enough that the outward blur is never clipped — a mask is
            // not bounded by the view it is applied to.
            Circle()
                .fill(Color.white)
                .frame(
                    width: diameter + Self.haloRadius * 4,
                    height: diameter + Self.haloRadius * 4
                )

            Circle()
                .fill(Color.white)
                .frame(width: centreDiameter, height: centreDiameter)
                .blendMode(.destinationOut)
        }
        .compositingGroup()
    }
}

struct LobeIconView: View {
    let resource: String
    /// Whose mark this is. An extension account with an icon of its own is
    /// drawn with that instead of `resource`; see `ExtensionIcons`.
    let account: AccountKey?
    let size: CGFloat
    @Environment(\.extensionIcons) private var extensionIcons

    init(provider: Provider, size: CGFloat) {
        self.init(provider: provider, account: nil, size: size)
    }

    /// An account's mark: the provider's, or an extension's own icon.
    init(account: AccountKey, size: CGFloat) {
        self.init(provider: account.provider, account: account, size: size)
    }

    init(provider: Provider, account: AccountKey?, size: CGFloat) {
        self.resource = provider.iconResource
        self.account = account
        self.size = size
    }

    /// For a mark that belongs to an agent rather than to a provider. See
    /// `LobeIconStore`.
    init(resource: String, size: CGFloat) {
        self.resource = resource
        self.account = nil
        self.size = size
    }

    var body: some View {
        Group {
            if let image = account.flatMap({ extensionIcons?.image(for: $0) })
                ?? LobeIconStore.image(named: resource) {
                Image(nsImage: image)
                    .resizable()
                    .renderingMode(image.isTemplate ? .template : .original)
                    .scaledToFit()
            } else {
                Image(systemName: "questionmark")
                    .resizable()
                    .scaledToFit()
                    .opacity(0.5)
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// Loads the bundled Lobe Icons (https://github.com/lobehub/lobe-icons) once and
/// keeps them by resource name. Extension icons are kept per account in
/// `ExtensionIcons`.
///
/// The SVGs declare `width="1em"`, which `NSImage` reads as a 1x1 pt intrinsic
/// size, so each image is given an explicit generous size. They are template
/// images: the artwork is a solid `currentColor` fill and only its alpha matters
/// once `LobeIconView` tints it.
///
/// Not `private` so `AgentIconTests` can ask whether a named mark loads (a test's
/// `Bundle.module` is the test target's). Do not tidy it back.
@MainActor
enum LobeIconStore {
    /// Comfortably above any size the app draws these at, so scaling only
    /// ever goes downwards.
    private static let renderSize = NSSize(width: 256, height: 256)

    /// Keyed by **resource name**, not by `Provider`: the spend pane draws clients
    /// that are not providers, and keying by file name lets an agent carry its own
    /// mark without being promoted to a provider. Loaded on demand, since most
    /// installs only need a handful.
    private static var images: [String: NSImage] = [:]

    static func image(named name: String) -> NSImage? {
        if let cached = images[name] { return cached }
        guard
            let url = Bundle.module.url(forResource: name, withExtension: "svg"),
            let image = NSImage(contentsOf: url)
        else {
            return nil
        }
        image.size = renderSize
        image.isTemplate = true
        images[name] = image
        return image
    }

    static func image(for provider: Provider) -> NSImage? {
        image(named: provider.iconResource)
    }
}

/// Each extension account's own icon, decoded once when the extensions folder is
/// scanned, not while drawing. Keyed by account, so `LobeIconView(account:)`
/// finds it through `\.extensionIcons`, set at the root of the panel, settings
/// window and menu. Observable, so a rescan that changes an icon redraws every
/// place it appears. One per `AppSettings`.
@Observable
final class ExtensionIcons {
    private struct Entry {
        let data: Data
        let image: NSImage
    }

    private var entries: [AccountKey: Entry] = [:]

    func image(for account: AccountKey) -> NSImage? {
        guard account.provider == .pulseExtension else { return nil }
        return entries[account]?.image
    }

    /// Called with each scan. An icon whose bytes did not change keeps its
    /// image; one that did is decoded again, even at the same path.
    func update(from extensions: [PulseExtension]) {
        var next: [AccountKey: Entry] = [:]
        for found in extensions {
            guard let data = found.iconData else { continue }
            if let kept = entries[found.account], kept.data == data {
                next[found.account] = kept
                continue
            }
            guard let image = NSImage(data: data), image.isValid else { continue }
            // PNGs are app artwork: treating their opaque interiors as a
            // template would erase details such as a black glyph on white.
            image.isTemplate = false
            next[found.account] = Entry(data: data, image: image)
        }
        // Assigned only on a change, so an unchanged rescan redraws nothing.
        let changed = next.count != entries.count
            || next.contains { entries[$0.key]?.image !== $0.value.image }
        if changed { entries = next }
    }
}

private struct ExtensionIconsKey: EnvironmentKey {
    static var defaultValue: ExtensionIcons? { nil }
}

extension EnvironmentValues {
    /// The extension icons `LobeIconView(account:)` draws from. Nil, as in a
    /// preview, draws every account with its provider's mark.
    var extensionIcons: ExtensionIcons? {
        get { self[ExtensionIconsKey.self] }
        set { self[ExtensionIconsKey.self] = newValue }
    }
}

#Preview("Usage rings") {
    HStack(spacing: 20) {
        ForEach(Provider.builtIn) { provider in
            UsageRingView(
                provider: provider,
                usedFraction: 0.42,
                diameter: 68,
                lineWidth: 6,
                secondFraction: 0.18,
                secondIsSpent: false
            )
        }
    }
    .padding()
    .background(.black)
}
