import AppKit
import SwiftUI
@testable import Pulse

/// Pictures of a real window, for the screenshot suites that need what only
/// the window server draws: a title bar and sidebar, or Liquid Glass, which
/// `cacheDisplay` and `ImageRenderer` both leave out.
///
/// The window goes on screen far outside every display and is read back by its
/// number, which needs no screen-recording grant for the process's own window
/// and shows nothing to the person running the tests.
@MainActor
enum WindowCapture {
    /// The language of the pictures: English, or the one `PULSE_SHOTS_LANGUAGE`
    /// names (`chineseSimplified`), for pictures used outside the README.
    static var language: AppLanguage {
        ProcessInfo.processInfo.environment["PULSE_SHOTS_LANGUAGE"].flatMap { AppLanguage(rawValue: $0) } ?? .english
    }

    /// A window drawn as the active one — coloured traffic lights, a sidebar at
    /// full strength, glass that is clear rather than frosted — without making
    /// the test runner the active app.
    final class ActiveWindow: NSWindow {
        override var isKeyWindow: Bool { true }
        override var isMainWindow: Bool { true }
        /// Always drawn at 2×, whatever display is attached; see `image(of:)`.
        override var backingScaleFactor: CGFloat { WindowCapture.scale }
        /// Where it is put, and not pulled back onto a display as macOS does with a
        /// titled window: it would turn up on the screen of whoever runs the tests.
        override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
        @objc(_hasActiveAppearance) func hasActiveAppearance() -> Bool { true }
        @objc(_hasActiveAppearanceIgnoringKeyFocus) func hasActiveAppearanceIgnoringKeyFocus() -> Bool { true }
    }

    static let offscreen = NSPoint(x: -12_000, y: -12_000)

    static let scale: CGFloat = 2

    /// Just this window, without its shadow, at 2×.
    ///
    /// The window server reads a window back at the display's own scale, so on
    /// a 1× display the picture comes out at half size. There the window's
    /// layers, which `ActiveWindow` has already drawn at 2×, are enlarged and
    /// moved past the window a piece at a time, and the pieces are put together.
    /// Only the middle of the window is read for each piece: its rounded
    /// corners cut off the edges.
    static func image(of window: NSWindow) -> CGImage? {
        guard let whole = capture(window) else { return nil }
        let size = window.frame.size
        let wide = Int(size.width * scale), high = Int(size.height * scale)
        guard whole.width < wide, var root = window.contentView?.superview?.layer else { return whole }
        while let parent = root.superlayer { root = parent }

        guard let context = CGContext(data: nil, width: wide, height: high, bitsPerComponent: 8, bytesPerRow: 0,
                                      space: whole.colorSpace ?? CGColorSpace(name: CGColorSpace.sRGB)!,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        // The corners, which the pieces leave square, from the plain readback.
        // Drawn now: the readback follows the window until something draws it.
        if window.styleMask.contains(.titled) {
            context.interpolationQuality = .high
            context.draw(whole, in: CGRect(x: 0, y: 0, width: wide, height: high))
            context.setBlendMode(.sourceAtop)
        }
        // Pieces in points of the window, and so in pixels of a 1× readback.
        let piece = CGSize(width: floor(size.width / 2), height: floor(size.height / 2))
        let inset = CGPoint(x: floor(size.width / 4), y: floor(size.height / 4))
        func move(_ transform: CATransform3D) {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            root.sublayerTransform = transform
            CATransaction.commit()
            CATransaction.flush()
            RunLoop.current.run(until: Date().addingTimeInterval(0.12))
        }
        defer { move(CATransform3DIdentity) }
        for y in stride(from: 0, to: CGFloat(high), by: piece.height) {
            for x in stride(from: 0, to: CGFloat(wide), by: piece.width) {
                // Bottom-left origin, as the layers and the bitmap both have it.
                move(CATransform3DScale(CATransform3DMakeTranslation(inset.x - x, inset.y - y, 0), scale, scale, 1))
                let crop = CGRect(x: inset.x, y: size.height - inset.y - piece.height,
                                  width: piece.width, height: piece.height)
                guard let part = capture(window)?.cropping(to: crop) else { return nil }
                context.draw(part, in: CGRect(origin: CGPoint(x: x, y: y), size: piece))
            }
        }
        return context.makeImage()
    }

    /// `CGWindowListCreateImage`, looked up at run time: it is deprecated in
    /// the SDK, and a warning is a failure here, but it is still the one call
    /// that reads back the process's own window without a grant.
    private static func capture(_ window: NSWindow) -> CGImage? {
        typealias Create = @convention(c) (CGRect, UInt32, UInt32, UInt32) -> Unmanaged<CGImage>?
        guard let symbol = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "CGWindowListCreateImage") else { return nil }
        let create = unsafeBitCast(symbol, to: Create.self)
        let includingWindow: UInt32 = 1 << 3
        let ignoreFraming: UInt32 = 1 << 0, bestResolution: UInt32 = 1 << 3
        return create(.null, includingWindow, UInt32(window.windowNumber), ignoreFraming | bestResolution)?.takeRetainedValue()
    }

    /// Writes a borderless, transparent window holding `view` at its own size.
    static func write<V: View>(_ view: V, to url: URL) throws {
        _ = NSApplication.shared
        let host = NSHostingView(rootView: view)
        let size = host.fittingSize
        let window = ActiveWindow(contentRect: CGRect(origin: offscreen, size: size), styleMask: .borderless,
                                  backing: .buffered, defer: false)
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = false
        // Closed below while its ordering-in animation may still be running:
        // released with the window, that animation crashed the next picture.
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.contentView = host
        window.setFrameOrigin(offscreen)
        window.orderFrontRegardless()
        defer { window.close() }
        RunLoop.current.run(until: Date().addingTimeInterval(1.5))
        guard let image = image(of: window),
              let data = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]) else {
            throw CocoaError(.fileWriteUnknown)
        }
        try data.write(to: url)
    }
}
