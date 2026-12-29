// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
//
// Figures, motion and eyes by Open Bot Avatar
// (https://github.com/DominikScholz/open-bot-avatar, v0.4.0),
// Copyright (c) 2026 Dominik Scholz, MIT License — see THIRD_PARTY_NOTICES.md.
import SwiftUI

/// One of Open Bot Avatar's figures, drawn in a ring in place of the
/// provider's mark. The original's renderer decides every frame
/// (`BotAvatarEngine`); this view only asks for it and paints it.
///
/// `size` is the figure's 0 0 100 100 box. The figure hops, turns and sweeps
/// ribbons past that box, so it is painted into `room` — the whole inside of
/// the ring — and cut to that circle, as an overlay that takes no layout: the
/// ring around it is measured exactly as with a provider mark.
struct RobotMarkView: View {
    let mood: RobotMood
    /// What just happened, shown once as it becomes true.
    let gesture: RobotGesture?
    let size: CGFloat
    /// The circle the figure may be painted in, centred on it.
    var room: CGFloat? = nil
    /// False while the rail is collapsed: the figure is invisible then, and
    /// nothing may animate for nobody.
    let isLive: Bool
    /// The body's colour, or nil for the panel's foreground.
    var ink: RobotInk?
    /// Drawn exactly as picked, rather than adjusted to stand out from the
    /// panel. See `RobotInk.legible(onDark:)`.
    var inkIsChosen = false
    var figure: String = RobotFigures.automatic[0]
    /// Flat, or Open Bot Avatar's fur, drawn with Metal (`FluffyRenderer`).
    /// Where fur cannot be drawn the figure is drawn flat.
    var material: RobotMaterial = .flat
    /// Drawn until the figure's first frame arrives — a moment while the
    /// engine builds a figure it has not drawn before — and for good if the
    /// engine cannot run, so the ring is never left empty.
    var placeholder: AnyView = AnyView(EmptyView())
    /// Moves every figure's clock along by its own amount, so neighbouring
    /// figures do not breathe and blink in step. Seconds.
    var phase: TimeInterval = 0

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var colorScheme
    /// How much fur is drawn depends on the pixels it covers.
    @Environment(\.displayScale) private var displayScale
    /// The figure's animator inside the engine, one per drawing.
    @State private var key = UUID().uuidString
    /// The figure's pictures go here, past SwiftUI.
    @State private var stage = RobotStage()
    /// Whether the first has arrived, which for a figure not drawn before takes
    /// a moment (`BotAvatarEngine`).
    @State private var hasPicture = false

    /// What restarts the frame loop when it changes. Everything the loop reads
    /// that is not read fresh on each pass.
    private struct Inputs: Equatable {
        var figure: String
        /// Nil while the figure moves: the loop reads `RobotStage.mood` then.
        var mood: RobotMood?
        /// The same of the gesture under way.
        var gesture: RobotGesture?
        var live: Bool
        var still: Bool
        var size: CGFloat
        var room: CGFloat
        var colour: String
        var material: RobotMaterial
        var displayScale: CGFloat
    }

    var body: some View {
        let room = max(room ?? size, size)
        let colours = colours
        let moves = isLive && !reduceMotion
        Color.clear
            .frame(width: size, height: size)
            .overlay {
                if !hasPicture { placeholder }
            }
            .overlay {
                RobotStageView(stage: stage)
                    .frame(width: room, height: room)
                    .allowsHitTesting(false)
            }
            .task(id: Inputs(figure: figure, mood: moves ? nil : mood, gesture: moves ? nil : gesture, live: isLive, still: reduceMotion, size: size,
                             room: room, colour: colours.body.hexString, material: material, displayScale: displayScale)) {
                stage.set(mood: mood, gesture: gesture)
                await play(room: room, body: colours.body, eyes: colours.eyes)
            }
            // A figure that moves does not start over for these.
            .onChange(of: mood) { _, new in stage.set(mood: new, gesture: gesture) }
            .onChange(of: gesture) { _, new in stage.set(mood: mood, gesture: new) }
            .onDisappear { BotAvatarEngine.shared.forget(key: key) }
            .accessibilityHidden(true)
    }

    /// Plays the figure until the view goes or how it is drawn changes, half a second of
    /// frames at a time (`BotAvatarEngine.pictures`), the next ones made while the last
    /// are shown. What it is doing is read afresh for each, so a change of mood runs on
    /// from the frame on screen. One frame and no more while collapsed or under Reduce
    /// Motion: the original holds still then too.
    private func play(room: CGFloat, body: RobotInk, eyes: RobotInk) async {
        let still = !isLive || reduceMotion
        var stretch = make(from: 0, frames: 1, room: room, body: body, eyes: eyes)
        while !Task.isCancelled {
            // Nothing moves on a panel that has been put away; back, it starts from now.
            if stage.isPutAway, hasPicture, !still {
                try? await Task.sleep(for: .seconds(Self.stretchLength))
                if !stage.isPutAway { stretch = make(from: 0, frames: 1, room: room, body: body, eyes: eyes) }
                continue
            }
            let pictures = await stretch.pictures.value
            var next: Stretch?
            for (index, picture) in pictures.enumerated() {
                await sleep(until: stretch.time(of: index))
                guard !Task.isCancelled else { return }
                // A fluffy figure whose fur is still being built keeps what is
                // shown — the provider's mark at first — rather than flashing flat.
                if let image = picture.image, !(picture.isFluffyPending && !hasPicture) {
                    stage.show(image)
                    if !hasPicture { hasPicture = true }
                }
                if next == nil, !still, !picture.isFluffyPending,
                   stretch.time(of: pictures.count - index) - stretch.start <= Self.headStart {
                    next = make(from: stretch.time(of: pictures.count), frames: nil, room: room, body: body, eyes: eyes)
                }
            }
            if let next, pictures.last?.isFluffyPending != true {
                stretch = next
                continue
            }
            if pictures.last?.isFluffyPending == true || pictures.isEmpty {
                try? await Task.sleep(for: .seconds(0.1))
            } else {
                // A still frame of a cheer or a nod has to give way to the
                // mood's own once the gesture is over, or it stays.
                let now = Date.timeIntervalSinceReferenceDate
                guard let until = stage.shown?.until, until > now else { return }
                try? await Task.sleep(for: .seconds(until - now + 0.05))
            }
            stretch = make(from: 0, frames: 1, room: room, body: body, eyes: eyes)
        }
    }

    /// How much is made at once, and how long before it is due, in seconds. A change of
    /// mood shows within the two together.
    private static let stretchLength: TimeInterval = 0.5
    private static let headStart: TimeInterval = 0.2

    /// Frames being made, and when each is due on the clock since the Mac started.
    private struct Stretch {
        let start: TimeInterval
        let beat: TimeInterval
        let pictures: Task<[RobotPicture], Never>

        func time(of index: Int) -> TimeInterval { start + Double(index) * beat }
    }

    /// Asks for `frames` frames, or a stretch of them, the first due at `due` or now.
    private func make(from due: TimeInterval, frames: Int?, room: CGFloat, body: RobotInk, eyes: RobotInk) -> Stretch {
        let clock = ProcessInfo.processInfo.systemUptime
        let ahead = Date.timeIntervalSinceReferenceDate - clock
        let beat = stage.interval(at: max(due, clock) + ahead)
        // Every robot changes on the same beats, so that several change in one go and
        // the screen is put together once for all of them.
        let start = frames == nil ? (max(due, clock) / beat - 0.001).rounded(.up) * beat : clock
        let moments = (0..<(frames ?? Int((Self.stretchLength / beat).rounded()))).map { index in
            let at = start + Double(index) * beat
            return BotAvatarEngine.Moment(state: stage.state(at: at + ahead), happy: stage.isHappy(at: at + ahead),
                                          time: at + phase, now: at + ahead)
        }
        let (key, figure, size, material) = (key, figure, size, material)
        let (reduceMotion, displayScale) = (reduceMotion, displayScale)
        return Stretch(start: start, beat: beat, pictures: Task {
            await BotAvatarEngine.shared.pictures(
                key: key, figure: figure, moments: moments, reducedMotion: reduceMotion, size: size, room: room,
                body: body, eyes: eyes, material: material, pixelScale: displayScale
            )
        })
    }

    private func sleep(until due: TimeInterval) async {
        let left = due - ProcessInfo.processInfo.systemUptime
        if left > 0 { try? await Task.sleep(for: .seconds(left)) }
    }

    /// The body in the robot's colour, legible on this panel; the eyes in
    /// near-black, or near-white on a body too dark for them.
    private var colours: (body: RobotInk, eyes: RobotInk) {
        let ink = ink.map { inkIsChosen ? $0 : $0.legible(onDark: colorScheme == .dark) }
            ?? (colorScheme == .dark ? RobotInk(red: 0.92, green: 0.92, blue: 0.92) : RobotInk(red: 0.15, green: 0.15, blue: 0.15))
        let eyes = ink.luminance < 0.18 ? RobotInk(red: 0.94, green: 0.94, blue: 0.94) : RobotInk(rgb: 0x151515)
        return (ink, eyes)
    }
}

#Preview("Figures") {
    HStack(spacing: 16) {
        ForEach(Array([RobotMood.idle, .working, .refreshing, .spent, .asleep].enumerated()), id: \.offset) { index, mood in
            RobotMarkView(mood: mood, gesture: nil, size: 40, room: 52, isLive: true,
                          ink: RobotInk(red: 0.26, green: 0.52, blue: 0.96), figure: RobotFigures.automatic[index])
        }
    }
    .padding()
    .background(.black)
}
