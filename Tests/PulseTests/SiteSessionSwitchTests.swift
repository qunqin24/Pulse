import Foundation
import Testing
@testable import Pulse

/// Qoder and StepFun keep one session across their two sites, so the site may
/// only move after the old session is gone. These cases use a scratch key
/// store, defaults suite and cache: no real credential, browser data or
/// network.
@Suite("Site session switch")
@MainActor
struct SiteSessionSwitchTests {
    private final class Counter {
        var changes = 0
    }

    private struct Fixture {
        let settings: AppSettings
        let navigation: SettingsNavigation
        let model: ProviderCredentialModel
        let keys: URL
        let cleanup: () -> Void
    }

    private func makeFixture() throws -> Fixture {
        let (defaults, cleanDefaults) = TestDefaults.make("siteSession")
        let keys = FileManager.default.temporaryDirectory
            .appending(path: "PulseTests.keys.\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: keys, withIntermediateDirectories: true)
        let cache = FileManager.default.temporaryDirectory
            .appending(path: "PulseTests.siteSession.\(UUID().uuidString).json")
        let settings = AppSettings(enabledAccounts: [Provider.qoder.rawValue, Provider.stepFun.rawValue], defaults: defaults)
        let store = UsageStore(settings: settings, cache: UsageCache(file: cache))
        let navigation = SettingsNavigation()
        navigation.pane = .account(AccountKey(.qoder))
        let history = AccountHistoryModel(store: store, settings: settings, navigation: navigation)
        let model = ProviderCredentialModel(
            store: store, settings: settings, navigation: navigation, history: history, keyDirectory: keys
        )
        return Fixture(settings: settings, navigation: navigation, model: model, keys: keys) {
            try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: keys.path)
            try? FileManager.default.removeItem(at: keys)
            try? FileManager.default.removeItem(at: cache)
            cleanDefaults()
        }
    }

    private func makeReadOnly(_ folder: URL) throws {
        try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: folder.path)
    }

    @Test("Qoder clears the old session before moving the site and refreshes once")
    func qoderSuccess() throws {
        let fixture = try makeFixture()
        defer { fixture.cleanup() }
        let account = AccountKey(.qoder)
        let counter = Counter()
        fixture.settings.onChange = { _ in counter.changes += 1 }

        #expect(APIKeyStore.setKey("sid=old", for: .qoder, in: fixture.keys))
        fixture.model.seed(for: account)
        #expect(fixture.model.apiKey == "sid=old")

        #expect(fixture.model.switchQoderSite(to: .china, for: account))
        #expect(fixture.settings.qoderSite == .china)
        #expect(APIKeyStore.key(for: .qoder, in: fixture.keys) == nil)
        #expect(fixture.model.apiKey.isEmpty)
        #expect(fixture.model.savedKey.isEmpty)
        #expect(fixture.model.sessionMessage == nil)
        #expect(counter.changes == 1)
    }

    @Test("Qoder keeps the old site and sends no refresh when the session cannot be cleared")
    func qoderFailure() throws {
        let fixture = try makeFixture()
        defer { fixture.cleanup() }
        let account = AccountKey(.qoder)
        let counter = Counter()
        fixture.settings.onChange = { _ in counter.changes += 1 }

        #expect(APIKeyStore.setKey("sid=old", for: .qoder, in: fixture.keys))
        fixture.model.seed(for: account)
        try makeReadOnly(fixture.keys)

        #expect(!fixture.model.switchQoderSite(to: .china, for: account))
        #expect(fixture.settings.qoderSite == .international)
        #expect(APIKeyStore.key(for: .qoder, in: fixture.keys) == "sid=old")
        #expect(fixture.model.apiKey == "sid=old")
        #expect(fixture.model.savedKey == "sid=old")
        #expect(fixture.model.sessionMessage == String.localized("Couldn't save the login on this Mac."))
        #expect(counter.changes == 0)
    }

    @Test("StepFun clears the old session before moving the site and refreshes once")
    func stepFunSuccess() throws {
        let fixture = try makeFixture()
        defer { fixture.cleanup() }
        let account = AccountKey(.stepFun)
        let counter = Counter()
        fixture.settings.onChange = { _ in counter.changes += 1 }

        #expect(APIKeyStore.setKey("Oasis-Token=old", for: .stepFun, in: fixture.keys))
        fixture.model.seed(for: account)
        #expect(fixture.model.apiKey == "Oasis-Token=old")

        #expect(fixture.model.switchStepFunSite(to: .international, for: account))
        #expect(fixture.settings.stepFunSite == .international)
        #expect(APIKeyStore.key(for: .stepFun, in: fixture.keys) == nil)
        #expect(fixture.model.apiKey.isEmpty)
        #expect(fixture.model.savedKey.isEmpty)
        #expect(fixture.model.sessionMessage == nil)
        #expect(counter.changes == 1)
    }

    @Test("StepFun keeps the old site and sends no refresh when the session cannot be cleared")
    func stepFunFailure() throws {
        let fixture = try makeFixture()
        defer { fixture.cleanup() }
        let account = AccountKey(.stepFun)
        let counter = Counter()
        fixture.settings.onChange = { _ in counter.changes += 1 }

        #expect(APIKeyStore.setKey("Oasis-Token=old", for: .stepFun, in: fixture.keys))
        fixture.model.seed(for: account)
        try makeReadOnly(fixture.keys)

        #expect(!fixture.model.switchStepFunSite(to: .international, for: account))
        #expect(fixture.settings.stepFunSite == .china)
        #expect(APIKeyStore.key(for: .stepFun, in: fixture.keys) == "Oasis-Token=old")
        #expect(fixture.model.apiKey == "Oasis-Token=old")
        #expect(fixture.model.savedKey == "Oasis-Token=old")
        #expect(fixture.model.sessionMessage == String.localized("Couldn't save the login on this Mac."))
        #expect(counter.changes == 0)
    }

    @Test("Choosing the current site clears nothing and refreshes nothing")
    func sameSite() throws {
        let fixture = try makeFixture()
        defer { fixture.cleanup() }
        let counter = Counter()
        fixture.settings.onChange = { _ in counter.changes += 1 }

        #expect(APIKeyStore.setKey("sid=old", for: .qoder, in: fixture.keys))
        #expect(APIKeyStore.setKey("Oasis-Token=old", for: .stepFun, in: fixture.keys))

        #expect(fixture.model.switchQoderSite(to: fixture.settings.qoderSite, for: AccountKey(.qoder)))
        #expect(fixture.model.switchStepFunSite(to: fixture.settings.stepFunSite, for: AccountKey(.stepFun)))
        #expect(APIKeyStore.key(for: .qoder, in: fixture.keys) == "sid=old")
        #expect(APIKeyStore.key(for: .stepFun, in: fixture.keys) == "Oasis-Token=old")
        #expect(counter.changes == 0)
    }

    @Test("Disabling an account prevents a pending browser read from saving its session")
    func disabledDuringRead() throws {
        let fixture = try makeFixture()
        defer { fixture.cleanup() }
        let account = AccountKey(.qoder)
        let readID = fixture.model.beginSessionRead()
        fixture.settings.setEnabled(false, for: account)
        #expect(!fixture.model.canKeepSessionRead(readID, host: fixture.settings.qoderSite.host, for: account))
    }

    @Test("A Qoder site switch attempt drops a browser read already in flight", arguments: [true, false])
    func staleQoderRead(succeeds: Bool) throws {
        let fixture = try makeFixture()
        defer { fixture.cleanup() }
        let account = AccountKey(.qoder)
        #expect(APIKeyStore.setKey("sid=old", for: .qoder, in: fixture.keys))
        if !succeeds { try makeReadOnly(fixture.keys) }

        let oldHost = QoderSite.international.host
        let readID = fixture.model.beginSessionRead()
        #expect(fixture.model.canKeepSessionRead(readID, host: oldHost, for: account))

        #expect(fixture.model.switchQoderSite(to: .china, for: account) == succeeds)
        #expect(!fixture.model.canKeepSessionRead(readID, host: oldHost, for: account))

        if succeeds {
            let next = fixture.model.beginSessionRead()
            #expect(!fixture.model.canKeepSessionRead(next, host: oldHost, for: account))
            #expect(fixture.model.canKeepSessionRead(next, host: QoderSite.china.host, for: account))
        }
    }

    @Test("A StepFun site switch attempt drops a browser read already in flight", arguments: [true, false])
    func staleStepFunRead(succeeds: Bool) throws {
        let fixture = try makeFixture()
        defer { fixture.cleanup() }
        let account = AccountKey(.stepFun)
        #expect(APIKeyStore.setKey("Oasis-Token=old", for: .stepFun, in: fixture.keys))
        if !succeeds { try makeReadOnly(fixture.keys) }

        let oldHost = StepFunSite.china.host
        let readID = fixture.model.beginSessionRead()
        #expect(fixture.model.canKeepSessionRead(readID, host: oldHost, for: account))

        #expect(fixture.model.switchStepFunSite(to: .international, for: account) == succeeds)
        #expect(!fixture.model.canKeepSessionRead(readID, host: oldHost, for: account))

        if succeeds {
            let next = fixture.model.beginSessionRead()
            #expect(!fixture.model.canKeepSessionRead(next, host: oldHost, for: account))
            #expect(fixture.model.canKeepSessionRead(
                next, host: StepFunSite.international.host, for: account
            ))
        }
    }
}
