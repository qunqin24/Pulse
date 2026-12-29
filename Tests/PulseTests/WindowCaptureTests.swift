// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import Testing
@testable import Pulse

/// The tests' windows reach the real screen, and are not to be seen on it.
@MainActor
@Suite("Test windows")
struct WindowCaptureTests {
    /// macOS moves a titled window onto a display as it is shown: the settings window of
    /// `PageDeckTests` turned up in the corner of the screen at every run.
    @Test("A titled window stays off every display once shown")
    func offscreen() {
        _ = NSApplication.shared
        let window = WindowCapture.ActiveWindow(
            contentRect: NSRect(origin: WindowCapture.offscreen, size: CGSize(width: 300, height: 200)),
            styleMask: [.titled, .closable, .resizable, .fullSizeContentView], backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.alphaValue = 0
        window.setFrameOrigin(WindowCapture.offscreen)
        window.orderFrontRegardless()
        defer { window.close() }
        #expect(window.frame.origin == WindowCapture.offscreen)
        window.setContentSize(CGSize(width: 320, height: 220))
        #expect(!NSScreen.screens.contains { $0.frame.intersects(window.frame) })
    }

    @Test("A borderless one stays there by itself")
    func borderless() {
        _ = NSApplication.shared
        for window in [NSWindow(contentRect: NSRect(origin: WindowCapture.offscreen, size: CGSize(width: 40, height: 40)),
                                styleMask: .borderless, backing: .buffered, defer: false),
                       NSPanel(contentRect: NSRect(origin: WindowCapture.offscreen, size: CGSize(width: 540, height: 960)),
                               styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)] {
            window.isReleasedWhenClosed = false
            window.alphaValue = 0
            window.orderFrontRegardless()
            #expect(window.frame.origin == WindowCapture.offscreen)
            window.close()
        }
    }
}
