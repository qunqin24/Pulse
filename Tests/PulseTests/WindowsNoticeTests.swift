import AppKit
import SwiftUI
import Testing
@testable import Pulse

/// The one-time card about Pulse for Windows. See `Docs/update-message.md`.
@Suite("Windows notice", .serialized)
struct WindowsNoticeTests {
    @Test("Somebody who used Pulse before sees it once; a fresh install never does")
    func once() {
        let (fresh, freshCleanup) = TestDefaults.make("WindowsNotice-fresh")
        defer { freshCleanup() }
        WindowsNotice.noteLaunch(current: "1.24.0", defaults: fresh)
        // Settings restored on that first launch mark it as run.
        fresh.set(true, forKey: ProviderSelection.hasRunKey)
        WindowsNotice.noteLaunch(current: "1.25.0", defaults: fresh)
        #expect(!WindowsNotice.isDue(current: "1.25.0", defaults: fresh))

        let (used, usedCleanup) = TestDefaults.make("WindowsNotice-used")
        defer { usedCleanup() }
        used.set(true, forKey: ProviderSelection.hasRunKey)
        WindowsNotice.noteLaunch(current: "1.24.0", defaults: used)
        #expect(WindowsNotice.isDue(current: "1.24.0", defaults: used))
        // Not shown on that launch, so it still waits.
        WindowsNotice.noteLaunch(current: "1.24.0", defaults: used)
        #expect(WindowsNotice.isDue(current: "1.24.0", defaults: used))
        WindowsNotice.markSeen(defaults: used)
        WindowsNotice.noteLaunch(current: "1.24.1", defaults: used)
        #expect(!WindowsNotice.isDue(current: "1.24.1", defaults: used))
    }

    @Test("A build without a version records and shows nothing")
    func outsideABundle() {
        let (defaults, cleanup) = TestDefaults.make("WindowsNotice-bare")
        defer { cleanup() }
        defaults.set(true, forKey: ProviderSelection.hasRunKey)
        WindowsNotice.noteLaunch(current: nil, defaults: defaults)
        #expect(defaults.object(forKey: WindowsNotice.key) == nil)
        #expect(!WindowsNotice.isDue(current: nil, defaults: defaults))
    }

    /// The window does not grow with the words, so the longest must fit it.
    @MainActor @Test("The card fits its window in every language")
    func fits() {
        defer { LocalizationSource.use(.system) }
        for language in AppLanguage.allCases {
            LocalizationSource.use(language)
            let card = NSHostingView(rootView: WindowsNoticeView(close: {}, open: {}).card)
            let height = card.fittingSize.height
            #expect(height > 300 && height <= WindowsNoticeView.canvas.height - 2 * WindowsNoticeView.margin,
                    "\(language): \(height)")
        }
    }

    /// Where a press lands, not that the window follows it: that is the
    /// window server's part, tried by hand.
    @MainActor @Test("The card is dragged by its picture and words, not by its buttons")
    func drags() throws {
        _ = NSApplication.shared
        let window = WindowsNoticeWindowController(open: { _ in }).window
        defer { window.close() }
        window.alphaValue = 0
        window.setFrameOrigin(WindowCapture.offscreen)
        window.orderFrontRegardless()
        let content = try #require(window.contentView)
        content.layoutSubtreeIfNeeded()
        let height = NSHostingView(rootView: WindowsNoticeView(close: {}, open: {}).card).fittingSize.height
        let left = WindowsNoticeView.margin, top = (WindowsNoticeView.canvas.height - height) / 2
        let bottom = top + height
        func area(_ x: CGFloat, _ y: CGFloat) -> Bool {
            let point = NSPoint(x: left + x, y: content.isFlipped ? y : content.bounds.height - y)
            return content.hitTest(content.convert(point, to: content.superview)) is NoticeDragArea.Area
        }
        #expect(area(220, top + 120), "the poster")
        #expect(area(60, top + 295), "the title")
        #expect(area(10, top + 150), "the edge")
        #expect(area(220, bottom - 38), "between the buttons")
        #expect(!area(110, bottom - 38), "the download button")
        #expect(!area(330, bottom - 38), "the copy button")
        #expect(!area(5, top + 5), "the cross")
    }

    @MainActor @Test("There is a poster in every language")
    func posters() {
        for language in UpdateMessage.languages {
            #expect(WindowsPoster.image(in: language)?.isValid == true, "\(language)")
        }
    }

    /// `PULSE_WINDOWS_NOTICE_SHOT=<folder>` writes a picture for each language,
    /// over a light and a dark backdrop. Nothing here checks a pixel.
    @MainActor @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_WINDOWS_NOTICE_SHOT"] != nil))
    func render() async throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_WINDOWS_NOTICE_SHOT"]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { LocalizationSource.use(.system) }
        _ = NSApplication.shared
        for (language, light) in AppLanguage.allCases.filter({ $0 != .system }).flatMap({ [($0, true), ($0, false)] }) {
            LocalizationSource.use(language)
            let window = WindowCapture.ActiveWindow(
                contentRect: NSRect(origin: WindowCapture.offscreen, size: WindowsNoticeView.canvas),
                styleMask: [.borderless], backing: .buffered, defer: false
            )
            window.isReleasedWhenClosed = false
            window.contentView = NSHostingView(rootView: WindowsNoticeView(close: {}, open: {}).background {
                ZStack {
                    LinearGradient(colors: light ? [.white, Color(white: 0.9), .cyan] : [.black, .indigo, .pink],
                                   startPoint: .topLeading, endPoint: .bottomTrailing)
                    VStack(alignment: .leading, spacing: 6) {
                        ForEach(0..<34, id: \.self) { line in
                            Text(verbatim: "let backdrop = text(\(line)) // what a busy editor looks like behind the glass")
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundStyle(light ? Color.black : .white)
                        }
                    }
                }
            })
            window.setFrameOrigin(WindowCapture.offscreen)
            window.orderFrontRegardless()
            try await Task.sleep(for: .seconds(1.8))
            let image = try #require(WindowCapture.image(of: window), "the window could not be read back")
            try #require(NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]))
                .write(to: folder.appendingPathComponent("notice-\(language.rawValue)-\(light ? "light" : "dark").png"))
            window.close()
        }
    }
}
