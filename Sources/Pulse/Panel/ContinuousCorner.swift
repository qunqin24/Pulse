// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// A rounded corner whose curvature eases in from the straight edges instead of
/// jumping to `1/radius` where a circular arc starts, for outlines drawn by hand
/// (`.continuous` covers only SwiftUI's own rounded rectangles). Every corner the
/// panel draws as an arc goes through this (2026-12-03, the user's call).
///
/// The construction is the one design tools call corner smoothing: a shorter
/// circular arc in the middle and a cubic on either side that takes the
/// curvature from zero up to the arc's. At `smoothing` 0.6, the value said to
/// match Apple's own, the corner reaches `1.6 × radius` along each edge. Where
/// the edges are shorter than that (`budget`), the smoothing is kept and the
/// cubics are drawn in tighter, so a half-circle end still eases into its sides.
/// Adapted from figma-squircle (MIT).
enum ContinuousCorner {
    static let smoothing: CGFloat = 0.6

    /// Appends the corner at `corner`, arriving along `incoming` (a unit vector
    /// pointing into the corner) and leaving along `outgoing` (a unit vector
    /// pointing away from it); the two must be perpendicular. The path must
    /// already be on the incoming edge at least `budget` before the corner, and
    /// ends `min(1.6 × radius, budget)` along the outgoing edge. `budget` is how
    /// far the corner may reach along either edge.
    static func append(
        to path: inout Path,
        corner: CGPoint,
        incoming u: CGVector,
        outgoing v: CGVector,
        radius: CGFloat,
        budget: CGFloat
    ) {
        guard radius > 0.01, budget > 0.01 else {
            path.addLine(to: corner)
            return
        }
        let r = min(radius, budget)
        let s = smoothing
        var p = (1 + s) * r

        let arcMeasure = (CGFloat.pi / 2) * (1 - s)
        let arc = sin(arcMeasure / 2) * r * 2.squareRoot()
        let alpha = (CGFloat.pi / 2 - arcMeasure) / 2
        let p3ToP4 = r * tan(alpha / 2)
        let beta = (CGFloat.pi / 4) * s
        let c = p3ToP4 * cos(beta)
        let d = c * tan(beta)
        var b = (p - arc - c - d) / 3
        var a = 2 * b
        if p > budget {
            // Keep the smoothing, draw the transitions in tighter.
            let room = max(budget - d - arc - c, 0)
            let minimumA = room / 6
            b = min(b, room - minimumA)
            a = room - b
            p = budget
        }

        // Local coordinates: x along the incoming edge from where the corner
        // starts, y along the outgoing edge.
        let start = CGPoint(x: corner.x - u.dx * p, y: corner.y - u.dy * p)
        func point(_ x: CGFloat, _ y: CGFloat) -> CGPoint {
            CGPoint(x: start.x + u.dx * x + v.dx * y, y: start.y + u.dy * x + v.dy * y)
        }

        path.addLine(to: start)
        let firstEnd = (x: a + b + c, y: d)
        path.addCurve(to: point(firstEnd.x, firstEnd.y), control1: point(a, 0), control2: point(a + b, 0))

        // The arc, sampled: its centre is `r` in from where the first cubic ends,
        // square to that cubic's last direction (c, d).
        let length = (c * c + d * d).squareRoot()
        let normal = length > 0.0001 ? (x: -d / length, y: c / length) : (x: 0, y: 1)
        let centre = (x: firstEnd.x + normal.x * r, y: firstEnd.y + normal.y * r)
        let from = atan2(firstEnd.y - centre.y, firstEnd.x - centre.x)
        let secondStart = (x: p - d, y: arc + d)
        var to = atan2(secondStart.y - centre.y, secondStart.x - centre.x)
        if to < from { to += 2 * .pi }
        let steps = 12
        for step in 1...steps {
            let angle = from + (to - from) * CGFloat(step) / CGFloat(steps)
            path.addLine(to: point(centre.x + cos(angle) * r, centre.y + sin(angle) * r))
        }

        path.addCurve(
            to: point(p, arc + d + c + a + b),
            control1: point(p, arc + d + c),
            control2: point(p, arc + d + c + b)
        )
    }
}
