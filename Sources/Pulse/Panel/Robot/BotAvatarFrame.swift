// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
//
// Frames of Open Bot Avatar (https://github.com/DominikScholz/open-bot-avatar,
// v0.4.0), Copyright (c) 2026 Dominik Scholz, MIT License — see
// THIRD_PARTY_NOTICES.md. The fluffy compositing follows its `dom/paint.js`.
import SwiftUI

/// One frame of a figure, as `liveFrame` lists it: shapes back to front in a
/// 0 0 100 100 box, each with its own matrix, all under `root`.
struct BotAvatarFrame: @unchecked Sendable {
    enum Shape: @unchecked Sendable {
        /// A cross-section of the body: filled in the body's colour.
        case slice(CGPath, evenOdd: Bool, CGAffineTransform)
        /// A piece of `thinking`'s dots or `blocked`'s exclamation mark, in
        /// place of the body: filled in the body's colour, or in fluffy drawn
        /// as a pompom (`sprite`) once one is rendered.
        case mark(CGPath, evenOdd: Bool, box: CGRect, CGAffineTransform, sprite: FluffyImage?)
        /// An eye at rest: a pill in the eye colour.
        case pill(CGRect, radius: CGFloat, CGAffineTransform)
        /// A happy eye: an arc stroked with round ends.
        case arc(CGPath, width: CGFloat, CGAffineTransform)
        /// Any other eye, and every eye on its way between two looks.
        case eye(CGPath, CGAffineTransform)
        /// A piece of a ribbon, filled with its ribbon's gradient.
        case ribbon(CGPath, CGAffineTransform, CGGradient, start: CGPoint, end: CGPoint)
    }

    /// The body as one surface, for the fluffy renderer: the view's rotation,
    /// how much of its size the body keeps as it gives way to a mark, and both
    /// eyes, including one `shapes` leaves out because its spot faces away.
    struct Surface: Sendable {
        var view: FluffyView
        var scale: Double
        var eyes: [FluffyEye]
    }

    let root: CGAffineTransform
    var shapes: [Shape]
    /// Only when the frame was asked for in fluffy.
    let surface: Surface?
    /// The fluffy coat, drawn in place of the body's slices and eyes.
    var coat: FluffyImage?
    /// Fluffy, but the figure's mesh is still being built: the coat is not
    /// in this frame yet.
    var isFluffyPending = false

    var hasBody: Bool {
        shapes.contains { if case .slice = $0 { true } else { false } }
    }

    /// The outline of a cross-section, which the glue sends once and names by number after.
    struct Outline {
        let path: CGPath
        let evenOdd: Bool
        let box: CGRect

        init?(_ entry: [String: Any]) {
            guard let data = entry["d"] as? String else { return nil }
            let box = entry["box"] as? [String: Any] ?? [:]
            let value = { (key: String) in CGFloat((box[key] as? NSNumber)?.doubleValue ?? 0) }
            path = SVGPathData.cgPath(data)
            evenOdd = entry["evenOdd"] as? Bool ?? false
            self.box = CGRect(x: value("x"), y: value("y"), width: value("w"), height: value("h"))
        }
    }

    /// `slices` holds seven numbers for each cross-section, in the order `object` lists
    /// them: its outline, then its matrix.
    init?(_ object: [String: Any], slices: [Double], outlines: [Int: Outline]) {
        guard let root = Self.matrix(object["root"]), let list = object["shapes"] as? [Any] else { return nil }
        self.root = root
        var at = 0
        shapes = list.compactMap { entry in
            guard let shape = entry as? [String: Any] else {
                // A cross-section: 1 for a mark's, 0 for the body's.
                guard at + 7 <= slices.count else { return nil }
                defer { at += 7 }
                guard let outline = outlines[Int(slices[at])] else { return nil }
                let matrix = CGAffineTransform(a: slices[at + 1], b: slices[at + 2], c: slices[at + 3],
                                               d: slices[at + 4], tx: slices[at + 5], ty: slices[at + 6])
                return (entry as? NSNumber)?.intValue == 1
                    ? .mark(outline.path, evenOdd: outline.evenOdd, box: outline.box, matrix, sprite: nil)
                    : .slice(outline.path, evenOdd: outline.evenOdd, matrix)
            }
            guard let matrix = Self.matrix(shape["matrix"]) else { return nil }
            switch shape["kind"] as? String {
            case "eye":
                guard let mark = shape["mark"] as? [String: Any] else { return nil }
                switch Self.eyeMark(mark) {
                case let .pill(rect, radius): return .pill(rect, radius: radius, matrix)
                case let .arc(data, width): return .arc(SVGPathData.cgPath(data), width: width, matrix)
                case let .path(data): return .eye(SVGPathData.cgPath(data), matrix)
                case nil: return nil
                }
            case "ribbon":
                guard
                    let data = shape["d"] as? String,
                    let gradient = shape["gradient"] as? [String: Any],
                    let stops = gradient["stops"] as? [String]
                else { return nil }
                let point = { (x: String, y: String) in
                    CGPoint(x: (gradient[x] as? NSNumber)?.doubleValue ?? 0, y: (gradient[y] as? NSNumber)?.doubleValue ?? 0)
                }
                let colours = stops.compactMap { RobotInk(hex: $0)?.cgColor }
                guard
                    let ramp = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB),
                                          colors: (colours.count == 1 ? colours + colours : colours) as CFArray, locations: nil)
                else { return nil }
                return .ribbon(SVGPathData.cgPath(data), matrix, ramp,
                               start: point("x1", "y1"), end: point("x2", "y2"))
            default:
                return nil
            }
        }
        surface = Self.surface(object["surface"], sockets: object["sockets"])
    }

    private static func number(_ value: Any?) -> Double? {
        (value as? NSNumber)?.doubleValue
    }

    private static func eyeMark(_ mark: [String: Any]) -> FluffyTextures.EyeMark? {
        switch mark["shape"] as? String {
        case "pill":
            let value = { (key: String) in CGFloat(number(mark[key]) ?? 0) }
            return .pill(CGRect(x: value("x"), y: value("y"), width: value("width"), height: value("height")),
                         radius: value("radius"))
        case "arc":
            guard let data = mark["d"] as? String else { return nil }
            return .arc(data, width: CGFloat(number(mark["strokeWidth"]) ?? 1))
        case "path":
            guard let data = mark["d"] as? String else { return nil }
            return .path(data)
        default:
            return nil
        }
    }

    /// `surface`, with the sockets the glue measured with the original's own
    /// `socketRegion`, `exposedHeight` and `socketKey`.
    private static func surface(_ value: Any?, sockets: Any?) -> Surface? {
        guard
            let surface = value as? [String: Any],
            let view = surface["view"] as? [String: Any],
            let sockets = sockets as? [[String: Any]],
            let scale = number(surface["scale"])
        else { return nil }
        let basis = { (key: String) in number(view[key]) ?? 0 }
        let eyes = zip(surface["eyes"] as? [[String: Any]] ?? [], sockets).compactMap { eye, socket -> FluffyEye? in
            guard
                let markObject = eye["mark"] as? [String: Any], let mark = eyeMark(markObject),
                let key = socket["key"] as? String
            else { return nil }
            let value = { (key: String) in number(socket[key]) ?? 0 }
            return FluffyEye(
                mark: mark,
                region: .init(cx: value("cx"), cy: value("cy"), w: value("w"), h: value("h"), span: value("span"),
                              exposed: value("exposed")),
                key: key, dx: number(eye["dx"]) ?? 0, dy: number(eye["dy"]) ?? 0
            )
        }
        return Surface(view: FluffyView(cY: basis("cY"), sY: basis("sY"), cP: basis("cP"), sP: basis("sP"),
                                        facing: basis("facing")),
                       scale: scale, eyes: eyes)
    }

    private static func matrix(_ value: Any?) -> CGAffineTransform? {
        guard let numbers = value as? [NSNumber], numbers.count == 6 else { return nil }
        let v = numbers.map { CGFloat($0.doubleValue) }
        return CGAffineTransform(a: v[0], b: v[1], c: v[2], d: v[3], tx: v[4], ty: v[5])
    }

    /// The frame as a picture `room` points square, cut to the circle it may be painted
    /// in, with the figure's 0 0 100 100 box laid over `size` points in its middle.
    func picture(size: CGFloat, room: CGFloat, scale: CGFloat, body: RobotInk, eyes: RobotInk) -> CGImage? {
        let pixels = Int((room * scale).rounded(.up))
        guard
            pixels > 0,
            let space = CGColorSpace(name: CGColorSpace.sRGB),
            let context = CGContext(data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0,
                                    space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return nil }
        context.interpolationQuality = .high
        // The original's y runs down.
        context.translateBy(x: 0, y: CGFloat(pixels))
        context.scaleBy(x: CGFloat(pixels) / room, y: -CGFloat(pixels) / room)
        context.addEllipse(in: CGRect(x: 0, y: 0, width: room, height: room))
        context.clip()
        paint(in: context, box: CGRect(x: (room - size) / 2, y: (room - size) / 2, width: size, height: size),
              body: body.cgColor, eyes: eyes.cgColor)
        return context.makeImage()
    }

    /// Paints the frame with the figure's 0 0 100 100 box laid over `box`.
    ///
    /// With a coat, as the original's `paintCanvas` does: the coat takes the
    /// place of the first of the body's slices, under the root's motion and
    /// shrunk with the body, and the other slices and the eyes are not drawn;
    /// ribbons and marks go where they always go.
    private func paint(in context: CGContext, box: CGRect, body: CGColor, eyes: CGColor) {
        context.translateBy(x: box.minX, y: box.minY)
        context.scaleBy(x: box.width / 100, y: box.height / 100)
        context.concatenate(root)
        var coatPainted = false
        for shape in shapes {
            context.saveGState()
            defer { context.restoreGState() }
            switch shape {
            case let .slice(path, evenOdd, matrix):
                if let coat {
                    guard !coatPainted else { continue }
                    coatPainted = true
                    Self.paint(coat.image, at: CGPoint(x: coat.cx, y: coat.cy),
                               radius: coat.radius * (surface?.scale ?? 1), in: context)
                    continue
                }
                context.concatenate(matrix)
                Self.fill(path, evenOdd: evenOdd, body, in: context)
            case let .mark(path, evenOdd, box, matrix, sprite):
                context.concatenate(matrix)
                if let sprite {
                    Self.paint(sprite.image, at: .zero, radius: sprite.radius * box.width / 24, in: context)
                } else {
                    Self.fill(path, evenOdd: evenOdd, body, in: context)
                }
            case let .pill(rect, radius, matrix):
                if coat != nil { continue }
                context.concatenate(matrix)
                let corner = min(radius, rect.width / 2, rect.height / 2)
                Self.fill(CGPath(roundedRect: rect, cornerWidth: corner, cornerHeight: corner, transform: nil),
                          evenOdd: false, eyes, in: context)
            case let .arc(path, width, matrix):
                if coat != nil { continue }
                context.concatenate(matrix)
                context.setStrokeColor(eyes)
                context.setLineWidth(width)
                context.setLineCap(.round)
                context.setLineJoin(.round)
                context.addPath(path)
                context.strokePath()
            case let .eye(path, matrix):
                if coat != nil { continue }
                context.concatenate(matrix)
                Self.fill(path, evenOdd: false, eyes, in: context)
            case let .ribbon(path, matrix, gradient, start, end):
                context.concatenate(matrix)
                context.addPath(path)
                context.clip()
                context.drawLinearGradient(gradient, start: start, end: end,
                                           options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
            }
        }
    }

    private static func fill(_ path: CGPath, evenOdd: Bool, _ colour: CGColor, in context: CGContext) {
        context.setFillColor(colour)
        context.addPath(path)
        context.fillPath(using: evenOdd ? .evenOdd : .winding)
    }

    /// An image stands the other way up from everything else here.
    private static func paint(_ image: CGImage, at centre: CGPoint, radius: CGFloat, in context: CGContext) {
        context.translateBy(x: centre.x, y: centre.y)
        context.scaleBy(x: 1, y: -1)
        context.draw(image, in: CGRect(x: -radius, y: -radius, width: 2 * radius, height: 2 * radius))
    }
}

/// A finished frame, ready for a layer.
struct RobotPicture: @unchecked Sendable {
    /// Nil where the figure could not be painted.
    let image: CGImage?
    let isFluffyPending: Bool
}
