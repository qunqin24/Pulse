import Foundation
import Testing
@testable import Pulse

/// `CoreStarts`: a core that ends the app at every launch must not keep doing so.
@MainActor @Suite("Rust core starts", .serialized)
struct CoreStartsTests {
    private func launch(_ defaults: UserDefaults) -> AppSettings {
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [], defaults: defaults)
        settings.activateCore()
        return settings
    }

    @Test("Two starts without a refresh turn the core off on the third, and it stays off")
    func givesUp() {
        let (defaults, cleanup) = TestDefaults.make("CoreStarts-fails")
        let before = RustMode.enabled
        defer { RustMode.enabled = before; cleanup() }
        defaults.set(true, forKey: AppSettings.Key.usesRustCore)
        #expect(launch(defaults).usesRustCore)
        #expect(launch(defaults).usesRustCore)
        #expect(!launch(defaults).usesRustCore)
        #expect(!RustMode.enabled)
        #expect(!launch(defaults).usesRustCore)
    }

    @Test("A refresh that came back starts the count again, and so does turning the core on by hand")
    func startsAgain() {
        let (defaults, cleanup) = TestDefaults.make("CoreStarts-works")
        let before = RustMode.enabled
        defer { RustMode.enabled = before; cleanup() }
        defaults.set(true, forKey: AppSettings.Key.usesRustCore)
        for _ in 0..<5 {
            let settings = launch(defaults)
            #expect(settings.usesRustCore)
            settings.coreFinishedPass()
        }
        _ = launch(defaults)
        let settings = launch(defaults)
        settings.usesRustCore = false
        #expect(defaults.object(forKey: AppSettings.Key.rustCoreStarts) == nil)
        settings.usesRustCore = true
        #expect(launch(defaults).usesRustCore)
    }

    @Test("With the core off nothing is counted")
    func off() {
        let (defaults, cleanup) = TestDefaults.make("CoreStarts-off")
        let before = RustMode.enabled
        defer { RustMode.enabled = before; cleanup() }
        for _ in 0..<4 { _ = launch(defaults) }
        #expect(defaults.object(forKey: AppSettings.Key.rustCoreStarts) == nil)
    }
}
