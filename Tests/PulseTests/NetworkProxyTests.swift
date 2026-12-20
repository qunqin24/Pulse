import Foundation
import Testing
@testable import Pulse

@Suite("Network proxy")
struct NetworkProxyTests {
    private func withIsolatedDefaults(_ body: (UserDefaults) throws -> Void) rethrows {
        let (defaults, cleanup) = TestDefaults.make("networkProxy")
        defer { cleanup() }
        try body(defaults)
    }

    @Test("An upgrade keeps following the system")
    func defaultFollowsSystem() {
        withIsolatedDefaults { defaults in
            #expect(AppSettings.storedNetworkProxy(in: defaults) == .default)
            #expect(NetworkProxySettings.default.mode == .system)
            #expect(NetworkSession.configured(.ephemeral, for: .default).proxyConfigurations.isEmpty)
        }
    }

    @Test("Every offered manual proxy survives a round trip")
    func manualProxyRoundTrips() {
        withIsolatedDefaults { defaults in
            for kind in NetworkProxyKind.allCases {
                let settings = NetworkProxySettings(
                    mode: .manual,
                    kind: kind,
                    host: "127.0.0.1",
                    port: 7_897
                )
                AppSettings.storeNetworkProxy(settings, in: defaults)
                #expect(AppSettings.storedNetworkProxy(in: defaults) == settings)
                #expect(NetworkSession.configured(.ephemeral, for: settings).proxyConfigurations.count == 1)
            }
        }
    }

    @Test("Unreadable storage falls back to the system")
    func unreadableStorageFallsBack() {
        withIsolatedDefaults { defaults in
            defaults.set(Data("not json".utf8), forKey: AppSettings.networkProxyDefaultsKey)
            #expect(AppSettings.storedNetworkProxy(in: defaults) == .default)
        }
    }

    @Test("Host and port validation refuses incomplete endpoints", arguments: [
        ("", "7897", false),
        ("   ", "7897", false),
        ("127.0.0.1", "0", false),
        ("127.0.0.1", "65536", false),
        ("127.0.0.1", "1.5", false),
        ("http://proxy.local", "8080", false),
        ("proxy.local:8000", "8080", false),
        ("proxy.local/path", "8080", false),
        ("person@proxy.local", "8080", false),
        ("proxy local", "8080", false),
        ("[::1]", "8080", true),
        (" proxy.local ", " 443 ", true)
    ])
    func endpointValidation(host: String, port: String, valid: Bool) {
        let parsedHost = NetworkProxySettings.validHost(host)
        let parsedPort = NetworkProxySettings.validPort(port)
        #expect((parsedHost != nil && parsedPort != nil) == valid)
    }

    @Test("HTTP helpers receive only the chosen proxy")
    func httpProcessEnvironment() throws {
        let settings = NetworkProxySettings(mode: .manual, kind: .http, host: "proxy.local", port: 8_080)
        let environment = try #require(settings.processEnvironment(over: [
            "PATH": "/usr/bin",
            "ALL_PROXY": "socks5://old:1",
            "https_proxy": "http://old:2"
        ]))

        #expect(environment["PATH"] == "/usr/bin")
        #expect(environment["HTTP_PROXY"] == "http://proxy.local:8080")
        #expect(environment["HTTPS_PROXY"] == "http://proxy.local:8080")
        #expect(environment["ALL_PROXY"] == nil)
        #expect(environment["https_proxy"] == nil)
        #expect(environment["NO_PROXY"] == "localhost,127.0.0.1,::1")
    }

    @Test("SOCKS helpers receive ALL_PROXY and bracket an IPv6 host")
    func socksProcessEnvironment() throws {
        let settings = NetworkProxySettings(mode: .manual, kind: .socks5, host: "::1", port: 1_080)
        let environment = try #require(settings.processEnvironment(over: [
            "HTTP_PROXY": "http://old:1",
            "HTTPS_PROXY": "http://old:1"
        ]))

        #expect(environment["ALL_PROXY"] == "socks5://[::1]:1080")
        #expect(environment["HTTP_PROXY"] == nil)
        #expect(environment["HTTPS_PROXY"] == nil)
        #expect(environment["NO_PROXY"] == "localhost,127.0.0.1,::1")
    }

    @Test("Following the system does not replace a helper's environment")
    func systemProcessEnvironmentIsInherited() {
        #expect(NetworkProxySettings.default.processEnvironment(over: ["HTTPS_PROXY": "http://shell:9"]) == nil)
        #expect(NetworkSession.configured(.ephemeral, for: .default).connectionProxyDictionary == nil)
    }

    @Test("No proxy turns the system's off for requests and survives a round trip")
    func directSession() {
        withIsolatedDefaults { defaults in
            // A saved endpoint stays saved, ready for the custom proxy again.
            let settings = NetworkProxySettings(mode: .direct, kind: .http, host: "127.0.0.1", port: 7_897)
            AppSettings.storeNetworkProxy(settings, in: defaults)
            #expect(AppSettings.storedNetworkProxy(in: defaults) == settings)
            #expect(settings.endpoint == nil)

            let configuration = NetworkSession.configured(.ephemeral, for: settings)
            #expect(configuration.proxyConfigurations.isEmpty)
            // Empty, not nil: nil is the system's proxy.
            let dictionary = configuration.connectionProxyDictionary
            #expect(dictionary != nil)
            #expect(dictionary?.isEmpty == true)
        }
    }

    @Test("No proxy clears every proxy a helper would inherit, and nothing else")
    func directProcessEnvironment() throws {
        let settings = NetworkProxySettings(mode: .direct, kind: .socks5, host: "proxy.local", port: 1_080)
        let environment = try #require(settings.processEnvironment(over: [
            "PATH": "/usr/bin",
            "HTTP_PROXY": "http://shell:1", "https_proxy": "http://shell:2",
            "ALL_PROXY": "socks5://shell:3", "no_proxy": "example.com"
        ]))
        #expect(environment == ["PATH": "/usr/bin"])
    }

    @Test("Follow System stays the default, and System Proxy Only survives a round trip")
    func systemRequiredRoundTrip() {
        withIsolatedDefaults { defaults in
            #expect(NetworkProxySettings.default.mode == .system)
            let settings = NetworkProxySettings(mode: .systemRequired, kind: .http, host: "", port: nil)
            AppSettings.storeNetworkProxy(settings, in: defaults)
            #expect(AppSettings.storedNetworkProxy(in: defaults) == settings)
            // The system's proxy, as Follow System has it: nothing set here.
            let configuration = NetworkSession.configured(.ephemeral, for: settings)
            #expect(configuration.connectionProxyDictionary == nil)
            #expect(configuration.proxyConfigurations.isEmpty)
        }
    }

    @Test("Every session Pulse makes carries the guard, whatever the setting")
    func guardInstalled() {
        for mode in NetworkProxyMode.allCases {
            let settings = NetworkProxySettings(mode: mode, kind: .http, host: "127.0.0.1", port: 7_897)
            let classes = NetworkSession.configured(.ephemeral, for: settings).protocolClasses ?? []
            #expect(classes.first == ProxyGuard.self)
        }
    }

    @Test("Only System Proxy Only with nothing switched on refuses, and never loopback", arguments: [
        (NetworkProxyMode.systemRequired, false, "https://api.anthropic.com/x", true),
        (.systemRequired, true, "https://api.anthropic.com/x", false),
        (.systemRequired, false, "http://127.0.0.1:4000/v1", false),
        (.systemRequired, false, "http://localhost:4000/v1", false),
        (.systemRequired, false, "http://[::1]:4000/v1", false),
        (.system, false, "https://api.anthropic.com/x", false),
        (.direct, false, "https://api.anthropic.com/x", false),
        (.manual, false, "https://api.anthropic.com/x", false),
    ])
    func refusal(mode: NetworkProxyMode, systemOn: Bool, url: String, refused: Bool) {
        let settings = NetworkProxySettings(mode: mode, kind: .http, host: "127.0.0.1", port: 7_897)
        #expect(NetworkSession.refuses(URL(string: url), settings: settings, systemProxyOn: { systemOn }) == refused)
    }

    @Test("A proxy counts as on when any of macOS's switches is")
    func systemProxySwitches() {
        #expect(!SystemProxy.isOn(in: [:]))
        #expect(!SystemProxy.isOn(in: ["HTTPEnable": 0, "HTTPSEnable": 0, "ExceptionsList": ["*.local"]]))
        for key in ["HTTPEnable", "HTTPSEnable", "SOCKSEnable", "ProxyAutoConfigEnable", "ProxyAutoDiscoveryEnable"] {
            #expect(SystemProxy.isOn(in: [key: 1]), "\(key)")
        }
    }

    @Test("System Proxy Only leaves a helper's environment alone, like Follow System")
    func systemRequiredProcessEnvironment() {
        let settings = NetworkProxySettings(mode: .systemRequired, kind: .http, host: "", port: nil)
        #expect(settings.processEnvironment(over: ["HTTPS_PROXY": "http://shell:9"]) == nil)
    }

    @MainActor
    @Test("A refused request reads as the proxy being off, and nothing else is renamed")
    func heldBackReason() {
        let account = AccountKey(.claudeCode)
        let unreachable = ProviderUsage.unavailable(account, reason: .unreachable)
        #expect(UsageStore.namingHeldBack(unreachable, isHoldingBack: true).state == .unavailable(.systemProxyOff))
        #expect(UsageStore.namingHeldBack(unreachable, isHoldingBack: false).state == .unavailable(.unreachable))
        let signIn = ProviderUsage.unavailable(account, reason: .claudeSignInRequired)
        #expect(UsageStore.namingHeldBack(signIn, isHoldingBack: true).state == .unavailable(.claudeSignInRequired))
        // Quitting the proxy app is not an outage to announce.
        #expect(AlertMemory.standing(of: .systemProxyOff) == .neutral)
    }

    @Test("A first Custom Proxy choice does not commit or refresh until the complete endpoint is valid")
    @MainActor
    func manualDraftCommitsTogether() {
        let (defaults, cleanup) = TestDefaults.make("networkProxyDraft")
        defer { cleanup() }
        let settings = AppSettings(defaults: defaults)
        let previous = NetworkSession.currentSettings
        defer { NetworkSession.apply(previous) }
        var changes = 0
        settings.onChange = { _ in changes += 1 }

        var draft = NetworkProxyDraft(settings.networkProxy)
        #expect(draft.selectMode(.manual, over: settings.networkProxy) == nil)
        #expect(draft.mode == .manual)
        #expect(settings.networkProxy == .default)
        #expect(defaults.data(forKey: AppSettings.networkProxyDefaultsKey) == nil)
        #expect(changes == 0)

        // The type is part of the same draft; nothing commits while incomplete.
        #expect(draft.selectKind(.socks5, over: settings.networkProxy) == nil)
        draft.host = " proxy.local "
        draft.port = ""
        #expect(draft.commitManual(over: settings.networkProxy) == nil)
        #expect(!draft.hostInvalid)
        #expect(draft.portInvalid)
        #expect(settings.networkProxy == .default)
        #expect(defaults.data(forKey: AppSettings.networkProxyDefaultsKey) == nil)
        #expect(changes == 0)

        draft.port = " 7897 "
        let committed = draft.commitManual(over: settings.networkProxy)
        let expected = NetworkProxySettings(mode: .manual, kind: .socks5, host: "proxy.local", port: 7_897)
        #expect(committed == expected)
        if let committed { settings.networkProxy = committed }
        #expect(settings.networkProxy == expected)
        #expect(AppSettings.storedNetworkProxy(in: defaults) == expected)
        #expect(NetworkSession.currentSettings == expected)
        #expect(NetworkSession.shared.configuration.httpCookieStorage == nil)
        #expect(changes == 1)
        let environment = committed?.processEnvironment(over: ["HTTP_PROXY": "http://old:1", "PATH": "/usr/bin"])
        let expectedEnvironment: [String: String] = [
            "PATH": "/usr/bin",
            "ALL_PROXY": "socks5://proxy.local:7897",
            "NO_PROXY": "localhost,127.0.0.1,::1",
        ]
        #expect(environment == expectedEnvironment)
    }

    @Test("A saved endpoint lets mode and type apply directly, while an invalid draft leaves the policy alone")
    func manualDraftWithSavedEndpoint() {
        let manual = NetworkProxySettings(mode: .manual, kind: .http, host: "127.0.0.1", port: 7_897)
        var draft = NetworkProxyDraft(manual)

        // Switching away is complete without an endpoint and keeps the saved endpoint.
        #expect(draft.selectMode(.direct, over: manual)
            == NetworkProxySettings(mode: .direct, kind: .http, host: "127.0.0.1", port: 7_897))

        // An incomplete edit is flagged on commit and does not replace the saved policy.
        draft = NetworkProxyDraft(manual)
        draft.host = ""
        draft.port = "0"
        #expect(draft.commitManual(over: manual) == nil)
        #expect(draft.hostInvalid)
        #expect(draft.portInvalid)
        #expect(draft.selectKind(.socks5, over: manual) == nil)
        #expect(draft.kind == .socks5)

        // A saved endpoint under another mode applies immediately when Custom Proxy is chosen.
        let savedButInactive = NetworkProxySettings(mode: .system, kind: .http, host: "proxy.local", port: 8_080)
        var savedDraft = NetworkProxyDraft(savedButInactive)
        let applied = savedDraft.selectMode(.manual, over: savedButInactive)
        let manualSaved = NetworkProxySettings(mode: .manual, kind: .http, host: "proxy.local", port: 8_080)
        #expect(applied == manualSaved)

        // Changing type with a complete endpoint commits the type together with the endpoint.
        let changed = savedDraft.selectKind(.socks5, over: applied ?? savedButInactive)
        let expected = NetworkProxySettings(mode: .manual, kind: .socks5, host: "proxy.local", port: 8_080)
        #expect(changed == expected)
        let environment = changed?.processEnvironment(over: ["HTTP_PROXY": "http://old:1", "PATH": "/usr/bin"])
        let expectedEnvironment: [String: String] = [
            "PATH": "/usr/bin",
            "ALL_PROXY": "socks5://proxy.local:8080",
            "NO_PROXY": "localhost,127.0.0.1,::1",
        ]
        #expect(environment == expectedEnvironment)
    }

    @Test("An old incomplete manual setting recovers to holding back, never a direct URLSession")
    func incompleteManualRecovery() throws {
        try withIsolatedDefaults { defaults in
            let legacyValues = [
                NetworkProxySettings(mode: .manual, kind: .http, host: "", port: 7_897),
                NetworkProxySettings(mode: .manual, kind: .socks5, host: "proxy.local", port: nil),
                NetworkProxySettings(mode: .manual, kind: .http, host: "proxy.local", port: 0),
                NetworkProxySettings(mode: .manual, kind: .http, host: "proxy.local", port: 70_000),
            ]
            for legacy in legacyValues {
                defaults.set(try JSONEncoder().encode(legacy), forKey: AppSettings.networkProxyDefaultsKey)
                let recovered = AppSettings.storedNetworkProxy(in: defaults)
                #expect(recovered.mode == .systemRequired)
                #expect(recovered.endpoint == nil)
                #expect(recovered.kind == legacy.kind)
                #expect(recovered.host == legacy.host)
                #expect(recovered.port == legacy.port)

                let url = URL(string: "https://api.anthropic.com/x")
                #expect(NetworkSession.refuses(url, settings: legacy, systemProxyOn: { false }))
                #expect(!NetworkSession.refuses(url, settings: legacy, systemProxyOn: { true }))
                #expect(!NetworkSession.refuses(
                    URL(string: "http://127.0.0.1:4000/v1"),
                    settings: legacy,
                    systemProxyOn: { false }
                ))

                let configuration = NetworkSession.configured(.ephemeral, for: legacy)
                #expect(configuration.proxyConfigurations.isEmpty)
                // Nil is the system's proxy, guarded against direct use; never empty (direct).
                #expect(configuration.connectionProxyDictionary == nil)
                #expect(configuration.protocolClasses?.first == ProxyGuard.self)

                // Helpers receive neither a partial proxy nor a direct-clearing environment.
                #expect(legacy.processEnvironment(over: ["HTTPS_PROXY": "http://shell:9"]) == nil)
                #expect(recovered.processEnvironment(over: ["HTTPS_PROXY": "http://shell:9"]) == nil)

                AppSettings.storeNetworkProxy(legacy, in: defaults)
                let stored = AppSettings.storedNetworkProxy(in: defaults)
                #expect(stored == NetworkProxySettings(
                    mode: .systemRequired,
                    kind: legacy.kind,
                    host: legacy.host,
                    port: legacy.port
                ))
            }
        }
    }

    @Test("Assigning an incomplete manual value recovers before storing or applying it")
    @MainActor
    func assigningIncompleteManualRecovers() {
        withIsolatedDefaults { defaults in
            let settings = AppSettings(defaults: defaults)
            let previous = NetworkSession.currentSettings
            defer { NetworkSession.apply(previous) }
            var changes = 0
            settings.onChange = { _ in changes += 1 }

            let legacy = NetworkProxySettings(mode: .manual, kind: .socks5, host: "proxy.local", port: nil)
            settings.networkProxy = legacy
            #expect(settings.networkProxy.mode == .systemRequired)
            #expect(settings.networkProxy.kind == .socks5)
            #expect(settings.networkProxy.host == "proxy.local")
            #expect(settings.networkProxy.port == nil)
            #expect(changes == 1)
            #expect(AppSettings.storedNetworkProxy(in: defaults).mode == .systemRequired)
            #expect(NetworkSession.currentSettings.mode == .systemRequired)
        }
    }

    @Test("Loopback is an address, not a name that starts like one", arguments: [
        ("localhost", true), ("api.localhost", true), ("127.0.0.1", true), ("127.8.9.10", true),
        ("::1", true), ("[::1]", true),
        ("127.audit.example.com", false), ("127.0.0.1.example.com", false), ("128.0.0.1", false),
        ("api.anthropic.com", false), ("::2", false),
    ])
    func loopback(host: String, isLoopback: Bool) {
        #expect(NetworkSession.isLoopback(host) == isLoopback)
    }
}
