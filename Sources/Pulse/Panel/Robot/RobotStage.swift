// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// Where a robot's pictures go: the contents of one layer.
///
/// **Not `@State` and a `Canvas`.** A new frame in SwiftUI's state has it work the
/// ring out again, thirty times a second for each robot; three of them were most of
/// Pulse's processor time (issue #149). A layer handed a finished image asks nothing
/// of SwiftUI, as with `SpinningArc`.
@MainActor
final class RobotStage {
    /// What the figure is to do, read as each half second of frames is asked for.
    private(set) var mood: RobotMood = .idle
    /// What just happened, and until when it shows.
    private(set) var shown: (gesture: RobotGesture, until: TimeInterval)?
    private var gesture: RobotGesture?

    /// Told by whichever comes first, the view's change or the loop it starts over: SwiftUI
    /// promises no order between the two, and a still figure is drawn once, so the loop
    /// drew the mood before (review, 2026-12-29). Told twice, it changes nothing.
    func set(mood: RobotMood, gesture: RobotGesture?, now: TimeInterval = Date.timeIntervalSinceReferenceDate) {
        self.mood = mood
        guard gesture != self.gesture else { return }
        self.gesture = gesture
        if let gesture { shown = (gesture, now + gesture.duration) }
    }

    func state(at now: TimeInterval) -> BotAvatarEngine.State {
        if let shown, shown.gesture == .cheer, now < shown.until { return .done }
        return mood.state
    }

    func isHappy(at now: TimeInterval) -> Bool {
        guard let shown else { return false }
        return now < shown.until
    }

    /// Thirty frames a second while the figure is busy, fifteen for the calm
    /// states, whose motion is a slow breath.
    func interval(at now: TimeInterval) -> TimeInterval {
        switch state(at: now) {
        case .working, .thinking, .done: 1 / 30
        case .idle, .waiting, .blocked: 1 / 15
        }
    }

    /// In a window that is not on the screen, as when the panel is hidden, or has been
    /// since Pulse was opened.
    var isPutAway: Bool { view?.window?.isVisible == false }

    fileprivate weak var view: RobotStageNSView?
    private var picture: CGImage?

    func show(_ picture: CGImage) {
        self.picture = picture
        view?.show(picture)
    }

    fileprivate func attach(_ view: RobotStageNSView) {
        self.view = view
        if let picture { view.show(picture) }
    }
}

struct RobotStageView: NSViewRepresentable {
    let stage: RobotStage

    func makeNSView(context: Context) -> RobotStageNSView {
        let view = RobotStageNSView()
        stage.attach(view)
        return view
    }

    func updateNSView(_ view: RobotStageNSView, context: Context) {}
}

final class RobotStageNSView: NSView {
    private let picture = CALayer()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        picture.contentsGravity = .resize
        // Changed by hand many times a second: never on an animation of its own.
        picture.actions = ["contents": NSNull(), "bounds": NSNull(), "position": NSNull()]
        layer?.addSublayer(picture)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func layout() {
        super.layout()
        picture.frame = bounds
    }

    private(set) var shownPicture: CGImage?

    fileprivate func show(_ image: CGImage) {
        shownPicture = image
        picture.contents = image
    }
}
