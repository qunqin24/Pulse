// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// A short arc of a circle, turning clockwise forever.
///
/// **Core Animation turns it, in the render server.** A SwiftUI
/// `repeatForever` rotation re-evaluates the view graph on every display
/// frame inside this process, for as long as the mark is up. A
/// `CABasicAnimation` on a layer costs the app nothing per frame.
///
/// Stroked on the circle's own outline, half the line outside it, the way
/// SwiftUI's `Circle().stroke` is, so it lies exactly where the arc it
/// replaced did.
struct SpinningArc: NSViewRepresentable {
    /// The arc's length, as a fraction of the circle.
    var sweep: CGFloat
    var lineWidth: CGFloat
    var color: Color
    /// Seconds per turn.
    var period: Double

    @Environment(\.self) private var environment

    func makeNSView(context: Context) -> SpinningArcView {
        SpinningArcView()
    }

    func updateNSView(_ view: SpinningArcView, context: Context) {
        view.configure(sweep: sweep, lineWidth: lineWidth, color: color.resolve(in: environment).cgColor, period: period)
    }
}

final class SpinningArcView: NSView {
    private static let key = "spin"

    private let arc = CAShapeLayer()
    private var sweep: CGFloat = 0
    private var period: Double = 1

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        arc.fillColor = nil
        arc.lineCap = .round
        layer?.addSublayer(arc)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func configure(sweep: CGFloat, lineWidth: CGFloat, color: CGColor, period: Double) {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        arc.lineWidth = lineWidth
        arc.strokeColor = color
        CATransaction.commit()

        let reshape = sweep != self.sweep
        let retime = period != self.period
        self.sweep = sweep
        self.period = period
        if reshape { layoutArc() }
        if retime { arc.removeAnimation(forKey: Self.key) }
        spin()
    }

    override func layout() {
        super.layout()
        layoutArc()
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        spin()
    }

    private func layoutArc() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        arc.frame = bounds
        let radius = min(bounds.width, bounds.height) / 2
        let centre = CGPoint(x: bounds.midX, y: bounds.midY)
        // Layer space is y-up: twelve o'clock is π/2, and clockwise runs down from it.
        let path = CGMutablePath()
        path.addArc(center: centre, radius: radius, startAngle: .pi / 2,
                    endAngle: .pi / 2 - sweep * 2 * .pi, clockwise: true)
        arc.path = path
        CATransaction.commit()
    }

    private func spin() {
        guard window != nil, arc.animation(forKey: Self.key) == nil else { return }
        let turn = CABasicAnimation(keyPath: "transform.rotation.z")
        turn.fromValue = 0
        turn.toValue = -2 * Double.pi
        turn.duration = period
        turn.repeatCount = .infinity
        turn.isRemovedOnCompletion = false
        arc.add(turn, forKey: Self.key)
    }
}
