import AppKit
import SwiftUI
import Testing
@testable import Pulse

/// What the chooser checks by itself, what it does after the first choice, and when the status line is asked about.
@MainActor
@Suite("Provider setup")
struct ProviderSetupTests {
    @Test("A service that wants a key, a session or a sign-in first is not one that is ready")
    func needsSetup() {
        for provider: Provider in [.claudeCode, .codex, .antigravity, .cursor, .openCodeGo] { #expect(!provider.needsSetupInSettings, "\(provider)") }
        for provider: Provider in [.zai, .deepSeek, .qoder, .copilot, .sub2api] { #expect(provider.needsSetupInSettings, "\(provider)") }
        for provider in Provider.builtIn {
            guard let profile = provider.profile else { continue }
            switch profile.credential {
            case .localLogin, .apiKey(optional: true): #expect(!provider.needsSetupInSettings, "\(provider)")
            case .keyAndAddress, .browserStorage: #expect(provider.needsSetupInSettings, "\(provider)")
            case .apiKey(optional: false), .sessionCookie:
                #expect(provider.needsSetupInSettings == !(profile.asksItsApp || profile.sourceOptions.contains(.savedLogin)), "\(provider)")
            }
        }
    }

    @Test("The window stays after a first choice made in it while there is a panel to point to")
    func staysToSayWhere() {
        /// Whether it stays after choosing, and how often it has said it closed.
        func chosen(isInitial: Bool, isPanelVisible: Bool, _ choice: Set<Provider>) -> (stays: Bool, closings: Int) {
            let settings = AppSettings(isPanelVisible: isPanelVisible, enabledAccounts: [])
            var closings = 0
            let setup = ProviderSetupWindowController(
                settings: settings, placement: PanelPlacement(), providers: [.codex], isInitial: isInitial
            ) { closings += 1 }
            setup.choose(choice)
            #expect(settings.isEnabled(AccountKey(.codex)) == !choice.isEmpty)
            let result = (setup.saysWhere, closings)
            setup.close()
            #expect(!setup.saysWhere && closings >= 1)
            return result
        }
        #expect(chosen(isInitial: true, isPanelVisible: true, [.codex]) == (true, 0))
        #expect(chosen(isInitial: true, isPanelVisible: false, [.codex]) == (false, 1))
        #expect(chosen(isInitial: false, isPanelVisible: true, [.codex]) == (false, 1))
        #expect(chosen(isInitial: true, isPanelVisible: true, []) == (false, 0))
    }

    @Test("The status line is asked about only after an expired login that nothing live made up for")
    func asksAfterFailure() {
        let account = AccountKey(.claudeCode)
        func usage(_ state: ProviderUsage.State, tried: ProviderUsage.Unavailability? = nil) -> ProviderUsage {
            var usage = ProviderUsage(account: account, windows: [], observedAt: nil, state: state, plan: nil, creditBalance: nil)
            if let tried { usage.attempts = [.init(route: .endpoint, state: .unavailable(tried))] }
            return usage
        }
        #expect(StatusLineHook.loginHadExpired(usage(.unavailable(.claudeLoginExpired))))
        #expect(StatusLineHook.loginHadExpired(usage(.stale, tried: .claudeLoginExpired)))
        #expect(!StatusLineHook.loginHadExpired(usage(.live, tried: .claudeLoginExpired)))
        #expect(!StatusLineHook.loginHadExpired(usage(.unavailable(.loading))))
        #expect(!StatusLineHook.loginHadExpired(usage(.unavailable(.claudeSignInRequired), tried: .claudeSignInRequired)))
        #expect(!StatusLineHook.loginHadExpired(usage(.unavailable(.unreachable))))
    }
}

/// The chooser and the page after it, drawn for a look:
///
///     PULSE_PROVIDER_SETUP_PREVIEW=/tmp/setup swift test --filter ProviderSetupRenderTests
@MainActor
@Suite("Provider setup render", .serialized)
struct ProviderSetupRenderTests {
    @Test(.enabled(if: ProcessInfo.processInfo.environment["PULSE_PROVIDER_SETUP_PREVIEW"] != nil))
    func render() throws {
        let folder = URL(fileURLWithPath: try #require(ProcessInfo.processInfo.environment["PULSE_PROVIDER_SETUP_PREVIEW"]))
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { LocalizationSource.use(.system) }
        let settings = AppSettings(enabledAccounts: [])
        settings.detectedProviders = [.claudeCode, .codex, .cursor, .augment, .factory]
        let order = settings.detectedProviders.sorted { $0.displayName < $1.displayName } + [.zai, .grok]
        func draw(_ view: some View, _ name: String) throws {
            let hosting = NSHostingView(rootView: view)
            let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 700, height: 620), styleMask: [.titled], backing: .buffered, defer: false)
            window.contentView = hosting
            window.setContentSize(NSSize(width: 700, height: 620))
            hosting.layoutSubtreeIfNeeded()
            let bitmap = try #require(hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds))
            hosting.cacheDisplay(in: hosting.bounds, to: bitmap)
            try #require(bitmap.representation(using: .png, properties: [:])).write(to: folder.appending(path: name + ".png"))
        }
        for (language, name) in [(AppLanguage.chineseSimplified, "zh-Hans"), (.english, "en"), (.russian, "ru")] {
            LocalizationSource.use(language)
            try draw(ProviderSetupView(settings: settings, providers: order, isInitial: true, placement: PanelPlacement(), finish: { _ in }, dismiss: {}), "chooser-\(name)")
            try draw(ProviderSetupPlaceView(edge: .right, isDocked: true, dismiss: {}), "place-\(name)")
        }
        try draw(ProviderSetupPlaceView(edge: .top, isDocked: false, dismiss: {}), "place-top")
    }
}
