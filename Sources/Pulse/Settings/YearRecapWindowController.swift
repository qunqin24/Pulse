// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI
import WebKit

/// The window that plays the year in review. One at a time; closing it ends the page, its sound and the figures it was given.
///
/// It opens at once and shows how far the reading of the records has come (`RecapStatusView`), as the recap window does;
/// the page takes its place when the year has been worked out, and the records are let go of then.
@MainActor
final class YearRecapWindowController: NSObject, NSWindowDelegate, WKNavigationDelegate, WKUIDelegate, WKScriptMessageHandlerWithReply {
    private static let shape = NSSize(width: 9, height: 16)

    private let settings: AppSettings
    private let dock: DockPresence
    private let model: RecapWindowModel
    private var window: NSWindow?
    private var year = 0

    init(settings: AppSettings, dock: DockPresence, model: RecapWindowModel? = nil) {
        self.settings = settings
        self.dock = dock
        self.model = model ?? RecapWindowModel(settings: settings)
    }

    /// Plays a year, or brings it forward where it is already playing.
    func open(year: Int) {
        if let window, self.year == year { front(window); return }
        window?.close()
        self.year = year
        model.begin(on: .year(year))
        let window = makeWindow()
        // `contentView`, not a hosting controller, which would size the window to what it shows.
        window.contentView = NSHostingView(rootView: YearRecapWaitingView(model: model, settings: settings) { [weak self] story in
            self?.play(story)
        })
        window.center()
        front(window)
    }

    /// The page in place of the wait. False when it could not be given its year, and the window is as it was.
    @discardableResult
    func play(_ story: YearStory, language: String = YearRecapPage.language()) -> Bool {
        guard let script = try? YearRecapPage.script(story: story, language: language, kept: settings.yearRecapLine(for: story.year)) else { return false }
        year = story.year
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.setURLSchemeHandler(YearRecapFiles(), forURLScheme: YearRecapPage.scheme)
        configuration.mediaTypesRequiringUserActionForPlayback = []
        configuration.userContentController.addUserScript(WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        // The controller holds its handler strongly; `windowWillClose` lets go of it.
        configuration.userContentController.addScriptMessageHandler(self, contentWorld: .page, name: "yearRecap")
        let page = WKWebView(frame: .zero, configuration: configuration)
        page.navigationDelegate = self
        page.uiDelegate = self
        page.underPageBackgroundColor = .black

        let waiting = window
        let window = waiting ?? makeWindow()
        window.contentView = page
        model.windowDidClose()
        page.load(URLRequest(url: YearRecapPage.start))
        if waiting == nil { window.center(); front(window) }
        window.makeFirstResponder(page)
        return true
    }

    private func makeWindow() -> NSWindow {
        let room = (NSScreen.main ?? NSScreen.screens.first)?.visibleFrame.height ?? 900
        let height = min(960, max(568, room - 80)).rounded()
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: (height * Self.shape.width / Self.shape.height).rounded(), height: height),
            styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.title = .localized("Year in Review")
        window.backgroundColor = .black
        // The pages are dark at both ends, and so is the wait for them.
        window.appearance = NSAppearance(named: .darkAqua)
        window.contentAspectRatio = Self.shape
        window.contentMinSize = NSSize(width: 324, height: 576)
        window.delegate = self
        self.window = window
        dock.track(window)
        return window
    }

    private func front(_ window: NSWindow) {
        window.makeKeyAndOrderFront(nil)
        dock.apply()
        NSApp.activate(ignoringOtherApps: true)
    }

    func windowWillClose(_ notification: Notification) {
        guard let closing = notification.object as? NSWindow, closing === window else { return }
        if let page = closing.contentView as? WKWebView {
            page.stopLoading()
            page.configuration.userContentController.removeAllScriptMessageHandlers()
            page.configuration.userContentController.removeAllUserScripts()
        }
        // The page goes with its view, and its sound with the page.
        closing.contentView = nil
        window = nil
        model.windowDidClose()
        dock.apply(closing: closing)
    }

    // MARK: Links

    /// Only the page's own files load in the window. A link goes to the system, and only from a click.
    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard let url = action.request.url else { return .cancel }
        if url.scheme == YearRecapPage.scheme { return action.targetFrame == nil ? .cancel : .allow }
        if action.navigationType == .linkActivated, YearRecapPage.opens(url) { NSWorkspace.shared.open(url) }
        return .cancel
    }

    // MARK: What the page asks for

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) async -> (Any?, String?) {
        guard message.frameInfo.isMainFrame, let body = message.body as? [String: Any], let act = body["act"] as? String else { return (nil, "unknown") }
        switch act {
        case "image":
            guard let text = body["picture"] as? String, let picture = Data(base64Encoded: text) else { return (false, nil) }
            return (Self.copy(picture), nil)
        case "keep":
            guard let line = body["line"] as? String else { return (nil, "unknown") }
            settings.keepYearRecapLine(line, for: year)
            return (true, nil)
        default:
            return (nil, "unknown")
        }
    }

    /// Whether the picture is on the clipboard: as PNG, and as TIFF for what reads only that, like the recap cards (`RecapExport.copy`).
    static func copy(_ picture: Data, to pasteboard: NSPasteboard = .general) -> Bool {
        guard let bitmap = NSBitmapImageRep(data: picture) else { return false }
        pasteboard.clearContents()
        guard pasteboard.setData(picture, forType: .png) else { return false }
        if let tiff = bitmap.tiffRepresentation { pasteboard.setData(tiff, forType: .tiff) }
        return true
    }
}

/// The wait for the records, and the hand-over once the year has been worked out.
private struct YearRecapWaitingView: View {
    let model: RecapWindowModel
    let settings: AppSettings
    let play: (YearStory) -> Void
    /// The records are there, and no year could be made of them.
    @State private var failed = false

    var body: some View {
        RecapStatusView(model: model, turnOnReading: { settings.readsTokenSpend = true }) { _ in
            if failed {
                RecapStatusView<EmptyView>(model: model, turnOnReading: {}) { _ in EmptyView() }
                    .message(symbol: .triangleAlert, title: String.localized("The records could not be read."), detail: nil, action: nil)
            } else {
                ProgressView().controlSize(.small).task {
                    let story = await model.yearStory()
                    guard !Task.isCancelled else { return }
                    if let story { play(story) } else { failed = true }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(RecapColor.ink)
        .onChange(of: settings.readsTokenSpend) { model.start() }
    }
}
