// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// A packaged, offline refresh test. This entry precedes app startup, migration,
/// and notification registration. Never borrow the installed app's defaults.
@MainActor
enum CoreSwitchCheck {
    private final class Fixture: URLProtocol, @unchecked Sendable {
        override class func canInit(with request: URLRequest) -> Bool { true }
        override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
        override func stopLoading() {}
        override func startLoading() {
            guard let url = request.url, url.host == "api.kimi.com",
                  let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: nil, headerFields: nil)
            else { client?.urlProtocol(self, didFailWithError: URLError(.badURL)); return }
            // The bridge explicitly bypasses URLCache. Give that request a
            // distinct reading, so a switch that only flips a flag fails.
            let used = request.cachePolicy == .reloadIgnoringLocalCacheData ? 500 : 250
            let body = Data(#"{"usage":{"limit":"1000","used":"\#(used)","resetTime":"2099-01-01T00:00:00.000Z"}}"#.utf8)
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: body)
            client?.urlProtocolDidFinishLoading(self)
        }
    }

    private final class Services: UsageServiceFactory {
        let live: LiveUsageServices
        init(_ settings: AppSettings) { live = LiveUsageServices(settings: settings, appServer: CodexAppServer()) }
        func storedKey(for provider: Provider) -> String? { "fixture" }
        func fetch(for account: AccountKey, key: String?) -> UsageFetch {
            live.fetch(for: account, key: "fixture")
        }
    }

    static func run() async -> Bool {
        let suite = "Pulse.SwitchTest.\(UUID().uuidString)"
        guard let defaults = UserDefaults(suiteName: suite) else { return false }
        let file = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        let before = RustMode.enabled
        defer {
            RustMode.enabled = before
            defaults.removePersistentDomain(forName: suite)
            try? FileManager.default.removeItem(at: file)
        }
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: ["kimiCode"], defaults: defaults)
        guard !settings.usesRustCore else { return false }
        settings.activateCore()
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [Fixture.self]
        let session = URLSession(configuration: config)
        defer { session.invalidateAndCancel() }
        let store = UsageStore(settings: settings, services: Services(settings), cache: UsageCache(file: file, prepare: {}))
        defer { store.stop() }
        settings.onChange = { [weak store] change in
            store?.settingsChanged(change)
        }
        var inputs = ProviderInputs()
        inputs.session = session
        inputs.home = { "/nonexistent" }
        return await ProviderInputs.$current.withValue(inputs) {
            for rust in [false, true, false] {
                if rust == settings.usesRustCore { store.refresh() }
                else { settings.usesRustCore = rust }
                guard RustMode.enabled == rust, store.isRefreshing,
                      AppSettings(enabledAccounts: ["kimiCode"], defaults: defaults).usesRustCore == rust else { return false }
                let deadline = ContinuousClock.now + .seconds(8)
                while store.isRefreshing && ContinuousClock.now < deadline { try? await Task.sleep(for: .milliseconds(10)) }
                let reading = store.usage(for: AccountKey(.kimiCode))
                guard !store.isRefreshing, reading.state == .live, !reading.isCached,
                      reading.windows.first?.usedFraction == (rust ? 0.5 : 0.25) else { return false }
            }
            return true
        }
    }
}
