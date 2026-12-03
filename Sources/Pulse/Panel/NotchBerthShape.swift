// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// An extension of the camera housing, flush with the physical screen top.
/// The rings keep their layout below the housing; only the surface grows.
///
/// Like the top rail it replaces, the body's sides sweep **out** into the
/// screen's top edge through a concave fillet, so the surface grows out of the
/// edge instead of having square top corners. `DockBerthShape` draws the same
/// curve for a rail that is not on a notch.
struct NotchBerthShape: Shape {
    var notchSize: CGSize
    var openness: CGFloat = 1
    /// How far the rail is drawn below the housing while it is pulled away
    /// or drawn back: it hangs from the housing like a drop (`DropletTether`).
    var pull: CGFloat = 0
    /// Extra thinning of that neck while the rail is being drawn back.
    var thinning: CGFloat = 0
    /// The neck's two pieces drawing back after it has parted, 0 to 1.
    var parted: CGFloat = 0

    /// The 0.55 circular-arc approximation `DockBerthShape` also uses, so the
    /// two curves differ in size only.
    private static let fillet: CGFloat = 0.55

    /// How far each fillet sweeps along and down from the screen's top edge:
    /// the housing's own fillet, so the surface continues the notch. Apple
    /// publishes no figure; notch apps use 6pt (boring.notch, DynamicNotchKit),
    /// which on a 14-inch MacBook Pro read a touch less round than the housing,
    /// and 8 or 10 rounder, so 6.5 was picked by eye against the hardware. Not
    /// scaled with `PanelMetrics`: the hardware does not change size.
    static var filletRadius: CGFloat { 6.5 }

    var animatableData: AnimatablePair<CGFloat, AnimatablePair<CGFloat, CGFloat>> {
        get { AnimatablePair(openness, AnimatablePair(pull, thinning)) }
        set {
            openness = newValue.first
            pull = newValue.second.first
            thinning = newValue.second.second
        }
    }

    /// `rect` is the body **plus** `DockLayout.flareWidth` on each side for the
    /// fillets; `PanelHitArea.notchSurface` stays the body alone, so the grab
    /// area never claims more than the rail draws.
    func path(in rect: CGRect) -> Path {
        let progress = min(max(openness, 0), 1)
        guard progress > 0 else { return Path() }
        if progress >= 1, pull > 0.01 { return tethered(in: rect) }

        let flareWidth = Self.filletRadius * progress
        let flareHeight = min(Self.filletRadius * progress, rect.height)
        // The frame still leaves `DockLayout.flareWidth` either side; the
        // smaller fillet simply does not use all of it.
        let body = rect.insetBy(dx: DockLayout.flareWidth, dy: 0)

        let width = notchSize.width + (body.width - notchSize.width) * progress
        let height = notchSize.height + (body.height - notchSize.height) * progress
        let minX = rect.midX - width / 2
        let maxX = rect.midX + width / 2
        let top = rect.minY
        let bottom = top + height

        // The bottom corners cannot take more than the surface has left below
        // the fillets, or the two curves cross and the outline folds.
        let radius = min(DockLayout.cornerRadius, width / 2, max(height - flareHeight, 0))
        let k = Self.fillet

        var path = Path()

        path.move(to: CGPoint(x: minX - flareWidth, y: top))

        // Horizontal at the screen edge, vertical at the body: both joins
        // tangent-continuous.
        path.addCurve(
            to: CGPoint(x: minX, y: top + flareHeight),
            control1: CGPoint(x: minX - flareWidth * (1 - k), y: top),
            control2: CGPoint(x: minX, y: top + flareHeight * (1 - k))
        )

        // Smoothed (`ContinuousCorner`), within the straight side below the
        // fillet and half the bottom.
        let budget = min(max(height - flareHeight, 0), width / 2)
        ContinuousCorner.append(
            to: &path, corner: CGPoint(x: minX, y: bottom),
            incoming: CGVector(dx: 0, dy: 1), outgoing: CGVector(dx: 1, dy: 0),
            radius: radius, budget: budget
        )
        ContinuousCorner.append(
            to: &path, corner: CGPoint(x: maxX, y: bottom),
            incoming: CGVector(dx: 1, dy: 0), outgoing: CGVector(dx: 0, dy: -1),
            radius: radius, budget: budget
        )

        path.addLine(to: CGPoint(x: maxX, y: top + flareHeight))

        path.addCurve(
            to: CGPoint(x: maxX + flareWidth, y: top),
            control1: CGPoint(x: maxX, y: top + flareHeight * (1 - k)),
            control2: CGPoint(x: maxX + flareWidth * (1 - k), y: top)
        )

        path.closeSubpath()
        return path
    }

    /// The rail hanging `pull` below the housing on a neck that thins as it
    /// is pulled. The foot stays on the screen's top edge with the housing's
    /// own fillets, narrowing to the housing; the waist is kept below the
    /// housing, where it can be seen.
    private func tethered(in rect: CGRect) -> Path {
        let bodyWidth = rect.width - DockLayout.flareWidth * 2
        let thickness = max(rect.height - notchSize.height, 0)
        let fillet = Self.filletRadius
        let length = bodyWidth + fillet * 2
        let gap = notchSize.height + pull

        let bridge = DropletTether.bridge(.init(
            bodyWidth: thickness,
            gap: gap,
            pull: pull,
            centre: length / 2,
            contact: bodyWidth / 2,
            flareAlong: fillet,
            flareIn: fillet,
            flareGives: 0,
            flareShrinks: 0,
            joinHalf: thickness * 0.45,
            footHalf: notchSize.width / 2,
            waistClearance: notchSize.height,
            thinning: thinning,
            mergesFoot: false,
            parted: parted
        ))

        let far = min(DockLayout.cornerRadius, bodyWidth / 2, thickness)
        let near = max(min(far, bodyWidth / 2 - bridge.joinHalf), 0)
        let w = thickness
        let top = fillet
        let bottom = length - fillet

        // Smoothed corners (`ContinuousCorner`): each reaches at most half across
        // the drop, and along its length no further than the middle, or than the
        // neck on the near side. Started mid-edge, so no corner runs past the start.
        let nearBudget = min(w / 2, (bottom - top) / 2 - bridge.joinHalf)
        let farBudget = min(w / 2, (bottom - top) / 2)
        var body = Path()
        body.move(to: CGPoint(x: w / 2, y: top))
        ContinuousCorner.append(to: &body, corner: CGPoint(x: w, y: top),
                                incoming: CGVector(dx: 1, dy: 0), outgoing: CGVector(dx: 0, dy: 1),
                                radius: near, budget: nearBudget)
        ContinuousCorner.append(to: &body, corner: CGPoint(x: w, y: bottom),
                                incoming: CGVector(dx: 0, dy: 1), outgoing: CGVector(dx: -1, dy: 0),
                                radius: near, budget: nearBudget)
        ContinuousCorner.append(to: &body, corner: CGPoint(x: 0, y: bottom),
                                incoming: CGVector(dx: -1, dy: 0), outgoing: CGVector(dx: 0, dy: -1),
                                radius: far, budget: farBudget)
        ContinuousCorner.append(to: &body, corner: CGPoint(x: 0, y: top),
                                incoming: CGVector(dx: 0, dy: -1), outgoing: CGVector(dx: 1, dy: 0),
                                radius: far, budget: farBudget)
        body.closeSubpath()

        // Drawn facing right, then turned a quarter: the edge at `x = w + gap`
        // onto the screen's top, centred on the frame.
        let place = CGAffineTransform(a: 0, b: -1, c: 1, d: 0,
                                      tx: rect.midX - length / 2, ty: rect.minY + w + gap)
        return body.union(bridge.path).applying(place)
    }
}
