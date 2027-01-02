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

    @Test("The core is on until it is turned off, and a choice to turn it off is kept")
    func defaultsToOn() {
        let (defaults, cleanup) = TestDefaults.make("CoreStarts-default")
        let before = RustMode.enabled
        defer { RustMode.enabled = before; cleanup() }
        let settings = launch(defaults)
        #expect(settings.usesRustCore)
        #expect(RustMode.enabled)
        #expect(AppSettings.storedRustCore(in: defaults))
        settings.usesRustCore = false
        #expect(!RustMode.enabled)
        #expect(!launch(defaults).usesRustCore)
        #expect(!AppSettings.storedRustCore(in: defaults))
    }

    @Test("Three starts that did not last turn the core off on the fourth, and it stays off")
    func givesUp() {
        let (defaults, cleanup) = TestDefaults.make("CoreStarts-fails")
        let before = RustMode.enabled
        defer { RustMode.enabled = before; cleanup() }
        for _ in 0..<3 { #expect(launch(defaults).usesRustCore) }
        #expect(!launch(defaults).usesRustCore)
        #expect(!RustMode.enabled)
        #expect(!launch(defaults).usesRustCore)
    }

    @Test("A start that lasted starts the count again, and so does turning the core on by hand")
    func startsAgain() {
        let (defaults, cleanup) = TestDefaults.make("CoreStarts-works")
        let before = RustMode.enabled
        defer { RustMode.enabled = before; cleanup() }
        for _ in 0..<5 {
            let settings = launch(defaults)
            #expect(settings.usesRustCore)
            settings.coreSettled()
        }
        for _ in 0..<2 { _ = launch(defaults) }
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
        defaults.set(false, forKey: AppSettings.Key.usesRustCore)
        for _ in 0..<4 { _ = launch(defaults) }
        #expect(defaults.object(forKey: AppSettings.Key.rustCoreStarts) == nil)
    }
}
