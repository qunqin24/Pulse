// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import SwiftUI

/// The details card's outline: rounded body and pointer as one path.
///
/// As two separate views, switching providers animated the card's height and
/// the pointer's target out of step and the tail came away from the card
/// mid-transition. One shape cannot fall out of sync.
struct UsageBubbleShape: Shape {
    /// The side facing the rail, where the pointer leaves from.
    let edge: PanelEdge
    /// Centre of the pointer along the side it leaves from: measured down from
    /// the shape's top edge for a card beside the rail, and in from its
    /// leading edge for one hanging below it.
    var pointerCenter: CGFloat
    let cornerRadius: CGFloat
    let pointerWidth: CGFloat
    let pointerHeight: CGFloat
    /// Which of the outline to draw. Glass draws the body and the tail as two
    /// shapes and lets the system fuse them — see `LiquidBubbleSurface`.
    var part: Part = .whole

    enum Part { case whole, body, tail }

    func only(_ part: Part) -> UsageBubbleShape {
        var copy = self
        copy.part = part
        return copy
    }

    var animatableData: CGFloat {
        get { pointerCenter }
        set { pointerCenter = newValue }
    }

    func path(in rect: CGRect) -> Path {
        // A card above or below the rail is the sideways silhouette given a
        // quarter turn. A rotation keeps the winding body and tail share;
        // mirroring reversed the tail and punched a gap (the left edge once).
        guard edge.isVertical else {
            let canonical = CGRect(x: 0, y: 0, width: rect.height, height: rect.width)
            return facingSideways(in: canonical).applying(
                CGAffineTransform(a: 0, b: -1, c: 1, d: 0, tx: 0, ty: rect.height)
            )
        }

        return facingSideways(in: rect)
    }

    /// Whether the tail leaves from the leading side of the sideways drawing.
    /// A card above the rail is turned the same quarter turn as one below it,
    /// so its tail, which must end up underneath, is the leading one.
    private var tailLeads: Bool { edge == .left || edge == .bottom }

    private func facingSideways(in rect: CGRect) -> Path {
        let body = CGRect(
            x: tailLeads ? pointerWidth : 0,
            y: 0,
            width: max(rect.width - pointerWidth, 0),
            height: rect.height
        )

        if part == .tail { return pointerPath(in: rect, body: body) }

        var path = Path(
            roundedRect: body,
            cornerSize: CGSize(width: cornerRadius, height: cornerRadius),
            style: .continuous
        )
        if part == .whole { path.addPath(pointerPath(in: rect, body: body)) }
        return path
    }

    /// The tail, as a subpath overlapping the body's edge so the two read as a
    /// single silhouette once filled.
    private func pointerPath(in rect: CGRect, body: CGRect) -> Path {
        let radius = min(cornerRadius, rect.height / 2)
        let half = min(pointerHeight / 2, max(rect.height / 2 - radius, 0))
        // Keep the base off the corners; the tip leans towards the ring by up
        // to half the base. Clamping the tip with the base made end rings point
        // beside the arrow; an unbounded lean drew a thin sliver, which glass
        // refracts as all rim.
        let ring = min(max(pointerCenter, 0), rect.height)
        let inset = radius + half
        let centre = min(max(ring, inset), max(rect.height - inset, inset))
        let tip = min(max(ring, centre - half), centre + half)

        let baseX = tailLeads ? body.minX : body.maxX
        let tipX = tailLeads ? rect.minX : rect.maxX
        let reach = tipX - baseX

        // Wind the tail the same way as the body's rounded rectangle: under the
        // non-zero fill rule opposite windings cancel where they overlap.
        let sweep = tailLeads ? -half : half

        // Control points as fractions of `reach` along and `sweep` across.
        // Round ends (`AppSettings.usesRoundEnds`): the first point sits on the
        // card's edge, so the flank leaves along it like the rail's flare; the
        // flanks meet at about 50°, sharp enough to aim at a ring. Softened
        // ends keep the older creased tail the rest of that style matches.
        let (nearAlong, nearAcross, farAlong, farAcross): (CGFloat, CGFloat, CGFloat, CGFloat) =
            PanelMetrics.usesRoundEnds ? (0, 0.5, 0.55, 0.22) : (0.24, 0.44, 0.55, 0.24)

        var path = Path()
        path.move(to: CGPoint(x: baseX, y: centre - sweep))
        path.addCurve(
            to: CGPoint(x: tipX, y: tip),
            control1: CGPoint(x: baseX + reach * nearAlong, y: centre - sweep * nearAcross),
            control2: CGPoint(x: baseX + reach * farAlong,
                              y: min(max(tip - sweep * farAcross, 0), rect.height))
        )
        path.addCurve(
            to: CGPoint(x: baseX, y: centre + sweep),
            control1: CGPoint(x: baseX + reach * farAlong,
                              y: min(max(tip + sweep * farAcross, 0), rect.height)),
            control2: CGPoint(x: baseX + reach * nearAlong, y: centre + sweep * nearAcross)
        )
        // Bite back into the body so the fill covers the join without a seam.
        path.addLine(to: CGPoint(x: baseX - reach * 0.08, y: centre + sweep))
        path.addLine(to: CGPoint(x: baseX - reach * 0.08, y: centre - sweep))
        path.closeSubpath()
        return path
    }
}
