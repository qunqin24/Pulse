import Foundation
import Testing
@testable import Pulse

/// Answers as a Helmcode tenant's dashboard API would, told apart by the
/// session cookie's value. Records the hosts asked, so a test can see a
/// session went only to its own tenant.
private final class HelmcodeStub: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) static var requests: [URLRequest] = []
    private static let lock = NSLock()

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        Self.lock.lock()
        Self.requests.append(request)
        Self.lock.unlock()
        let cookie = request.value(forHTTPHeaderField: "Cookie") ?? ""
        // The last cookie's value.
        let last = cookie.split(separator: ";").last.map { $0.trimmingCharacters(in: .whitespaces) } ?? ""
        let scenario = last.split(separator: "=", maxSplits: 1).last.map(String.init) ?? ""
        let path = request.url?.path ?? ""
        let (status, body): (Int, String) = switch (scenario, path) {
        case ("signedOut", _): (302, "")
        case ("expired", _): (401, "")
        case ("credits", "/api/usage/credits"): (200, HelmcodeTests.text("helmcode-credits"))
        case ("noFlag", "/api/usage/credits"): (200, #"{"allowanceCredits":7000,"usedCredits":1}"#)
        case ("down", "/api/usage/credits"): (503, "")
        case ("disabled", "/api/usage/credits"): (200, #"{"enabled":false}"#)
        case (_, "/api/usage/credits"): (404, "")
        case ("premium", "/api/billing"): (200, HelmcodeTests.text("helmcode-billing-premium"))
        case (_, "/api/billing"): (500, "")
        case (_, "/api/usage/quota"): (200, HelmcodeTests.text("helmcode-quota"))
        default: (404, "")
        }
        let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

/// Helmcode's billing-period credits, and the token caps of a tenant still
/// metered in tokens.
///
/// **The fixtures are second-hand**: written from CodexBar's Helmcode plugin
/// and its fixtures (MIT), with figures of their own, not captured from a
/// live account. They pin the shape Pulse reads; they do not prove the shape
/// is right.
@Suite("Helmcode", .serialized)
struct HelmcodeTests {
    static let cloud = ProviderProfile.helmcodeSites[0]
    static let nan = ProviderProfile.helmcodeSites[1]

    static func text(_ name: String) -> String {
        guard let url = Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Fixtures"),
              let text = try? String(contentsOf: url, encoding: .utf8)
        else { return "" }
        return text
    }

    static func creditsURL(_ site: ProviderProfile.Site) -> URL {
        URL(string: "https://cloud-api.\(HelmcodeUsageService.domain(of: site))/api/usage/credits")!
    }

    private func session() -> URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [HelmcodeStub.self]
        return URLSession(configuration: configuration)
    }

    private func fetch(_ scenario: String, site: ProviderProfile.Site = HelmcodeTests.nan) async -> ProviderUsage {
        HelmcodeStub.requests = []
        let header = site == Self.cloud ? "__Host-session=\(scenario)" : "session=\(scenario)"
        var context = ProfileContext(provider: .helmcode, credential: header, serverAddress: nil)
        context.site = site
        return await HelmcodeUsageService.fetch(context, session: session())
    }

    @Test("A credit-metered tenant: credits used of the period's allowance, reset at the period's end")
    func credits() async throws {
        let usage = await fetch("credits")

        #expect(usage.state == .live)
        #expect(usage.account == AccountKey(.helmcode))
        let window = try #require(usage.windows.first)
        #expect(usage.windows.count == 1)
        #expect(window.id == "helmcode.credits")
        #expect(window.kind == .credits)
        #expect(window.usedFraction == 1_750.5 / 7_000)
        #expect(window.resetsAt == ProfileHTTP.date("2026-12-06T16:01:55Z"))
        // The billing period's own length, from its two stated ends.
        #expect(window.reportsLength)
        #expect(window.windowSeconds == 30 * 86_400)
        #expect(!window.isExhausted)
        #expect(window.amounts == .init(used: 1_750.5, remaining: 5_249.5, limit: 7_000))
        // The frozen token caps are never asked for.
        #expect(HelmcodeStub.requests.compactMap(\.url?.path) == ["/api/usage/credits"])
    }

    @Test("Each request goes to the chosen tenant's API, from its dashboard's origin", arguments: [
        (HelmcodeTests.cloud, "cloud-api.helmcode.com", "https://cloud.helmcode.com"),
        (HelmcodeTests.nan, "cloud-api.nan.builders", "https://cloud.nan.builders"),
    ])
    func tenant(site: ProviderProfile.Site, host: String, origin: String) async {
        _ = await fetch("tokens", site: site)
        #expect(!HelmcodeStub.requests.isEmpty)
        #expect(HelmcodeStub.requests.allSatisfy { $0.url?.host == host })
        #expect(HelmcodeStub.requests.allSatisfy { $0.value(forHTTPHeaderField: "Origin") == origin })
        #expect(HelmcodeStub.requests.allSatisfy { $0.value(forHTTPHeaderField: "Referer") == origin + "/dashboard" })
    }

    @Test("A tenant metered in tokens: each capped model's share, rolling tiers only on premium", arguments: [
        "tokens", "disabled",
    ])
    func tokens(scenario: String) async throws {
        let usage = await fetch(scenario)
        #expect(usage.state == .live)
        // The unlimited model has no share to draw; the rolling tier needs premium.
        #expect(usage.windows.map(\.id) == ["helmcode.model.fixture-monthly", "helmcode.model.fixture-spent"])
        let monthly = usage.windows[0]
        #expect(monthly.kind == .monthly)
        #expect(monthly.scope == "fixture-monthly")
        #expect(monthly.usedFraction == 0.25)
        #expect(monthly.resetsAt == ProfileHTTP.date("2026-12-01T00:00:00Z"))
        #expect(!monthly.reportsLength)
        #expect(!monthly.isExhausted)
        #expect(usage.windows[1].isExhausted)
    }

    @Test("Premium billing brings the rolling tier, with its stated length")
    func premium() async throws {
        let usage = await fetch("premium")
        let rolling = try #require(usage.windows.first { $0.id == "helmcode.model.fixture-rolling" })
        #expect(rolling.kind == .other(seconds: 4 * 3_600))
        #expect(rolling.windowSeconds == 4 * 3_600)
        #expect(rolling.reportsLength)
        #expect(rolling.usedFraction == 0)
    }

    @Test("A credits reply without its flag fails the reading, never falls back to the frozen caps")
    func noFlag() async {
        #expect(await fetch("noFlag").state == .unavailable(.unreadableReply))
        #expect(HelmcodeStub.requests.compactMap(\.url?.path) == ["/api/usage/credits"])
    }

    @Test("A failing credits endpoint fails the reading too")
    func creditsDown() async {
        #expect(await fetch("down").state == .unavailable(.serverError))
        #expect(HelmcodeStub.requests.count == 1)
    }

    @Test("A redirect to sign in, or a refusal, is an expired session", arguments: ["signedOut", "expired"])
    func expired(scenario: String) async {
        #expect(await fetch(scenario).state == .unavailable(.sessionExpired))
    }

    @Test("No session, or a Cloud one without its session cookie, is asked for, not sent", arguments: [
        nil, "", "theme=dark", "Cookie: __Host-session=a\nX-Injected: 1",
    ])
    func missingSession(header: String?) async {
        HelmcodeStub.requests = []
        var context = ProfileContext(provider: .helmcode, credential: header, serverAddress: nil)
        context.site = Self.cloud
        #expect(await HelmcodeUsageService.fetch(context, session: session()).state == .unavailable(.sessionMissing))
        #expect(HelmcodeStub.requests.isEmpty)
    }

    @Test("Cloud keeps its named session cookie; NaN Builders the whole session but analytics")
    func cookies() {
        #expect(HelmcodeUsageService.cookieHeader("Cookie: _ga=1; __Host-session=abc; theme=dark", site: Self.cloud,
                                                  for: Self.creditsURL(Self.cloud)) == "__Host-session=abc")
        #expect(HelmcodeUsageService.cookieHeader("_ga=1; sid=abc; theme=dark", site: Self.nan,
                                                  for: Self.creditsURL(Self.nan)) == "sid=abc; theme=dark")
        guard case .sessionCookie(let host, let names) = ProviderProfile.helmcode.credential else {
            Issue.record("Helmcode reads a browser session")
            return
        }
        // The profile's own credential is its first site's.
        #expect(host == Self.cloud.host)
        #expect(names == Self.cloud.cookies)
    }

    @Test("An imported NaN Builders session sends the API host only the cookies the browser would send it")
    func scopedSession() async throws {
        let session = ImportedSession(browser: .chrome, cookies: [
            .init(name: "session", value: "credits", host: ".nan.builders", path: "/", secure: true),
            // The dashboard's own, host-only: never the API's.
            .init(name: "dash", value: "1", host: "cloud.nan.builders", path: "/", secure: true),
            .init(name: "api", value: "2", host: "cloud-api.nan.builders", path: "/api/usage", secure: true),
            .init(name: "_ga", value: "3", host: ".nan.builders", path: "/", secure: false),
        ])
        let saved = try #require(session.encoded())
        HelmcodeStub.requests = []
        var context = ProfileContext(provider: .helmcode, credential: saved, serverAddress: nil)
        context.site = Self.nan
        let usage = await HelmcodeUsageService.fetch(context, session: self.session())
        #expect(usage.state == .live)
        #expect(HelmcodeStub.requests.map { $0.value(forHTTPHeaderField: "Cookie") } == ["api=2; session=credits"])
        // Not a path under the API cookie's.
        #expect(HelmcodeUsageService.cookieHeader(saved, site: Self.nan,
                                                  for: URL(string: "https://cloud-api.nan.builders/api/billing")!)
            == "session=credits")
    }

    @Test("Figures Helmcode did not state draw nothing", arguments: [
        #"{"enabled":true,"allowanceCredits":0,"usedCredits":0}"#,
    ])
    func noAllowance(json: String) throws {
        let context = ProfileContext(provider: .helmcode, credential: "x", serverAddress: nil)
        guard case .metered(let credits) = HelmcodeUsageService.Credits.read(Data(json.utf8)) else {
            Issue.record("A metered reply")
            return
        }
        #expect(HelmcodeUsageService.reading(credits, context: context).state == .unavailable(.noLimitsReported))
    }

    @Test("Replies that can't be read", arguments: [
        #"{"enabled":"yes"}"#, #"{"enabled":true,"usedCredits":1}"#,
        #"{"enabled":true,"allowanceCredits":-5,"usedCredits":1}"#, "<html>", "[]",
    ])
    func unreadableCredits(json: String) {
        #expect(HelmcodeUsageService.Credits.read(Data(json.utf8)) == .unreadable)
    }

    @Test("Spent only when nothing is left and no bought pack holds credits")
    func spent() throws {
        let context = ProfileContext(provider: .helmcode, credential: "x", serverAddress: nil)
        func reading(_ json: String) -> ProviderUsage {
            guard case .metered(let credits) = HelmcodeUsageService.Credits.read(Data(json.utf8)) else {
                return context.unavailable(.unreadableReply)
            }
            return HelmcodeUsageService.reading(credits, context: context)
        }
        let spent = reading(#"{"enabled":true,"allowanceCredits":100,"usedCredits":100,"remainingCredits":0}"#)
        #expect(spent.windows.first?.isExhausted == true)
        let pack = reading(#"{"enabled":true,"allowanceCredits":100,"usedCredits":100,"remainingCredits":0,"packCredits":5}"#)
        #expect(pack.windows.first?.isExhausted == false)
        // No remainder stated says nothing, and no period's ends no length.
        let silent = reading(#"{"enabled":true,"allowanceCredits":100,"usedCredits":100}"#)
        #expect(silent.windows.first?.isExhausted == false)
        #expect(silent.windows.first?.reportsLength == false)
        #expect(silent.windows.first?.resetsAt == nil)
    }
}

/// A profiled provider's site, as Settings keeps it.
@Suite("Profile sites")
@MainActor
struct ProfileSiteTests {
    @Test("The chosen site, else the first; nil for a provider with none")
    func choice() {
        let (defaults, cleanup) = TestDefaults.make("profileSites")
        defer { cleanup() }
        let settings = AppSettings(defaults: defaults)

        #expect(settings.profileSite(for: .helmcode) == ProviderProfile.helmcodeSites[0])
        settings.setProfileSite(ProviderProfile.helmcodeSites[1], for: .helmcode)
        #expect(settings.profileSite(for: .helmcode)?.id == "nanBuilders")
        #expect(defaults.dictionary(forKey: "settings.profileSites") as? [String: String] == ["helmcode": "nanBuilders"])
        settings.profileSites = ["helmcode": "retired"]
        #expect(settings.profileSite(for: .helmcode) == ProviderProfile.helmcodeSites[0])
        #expect(settings.profileSite(for: .workBuddy) == nil)
    }

    @Test("The session read for a site is looked for on that site's host")
    func host() {
        let (defaults, cleanup) = TestDefaults.make("profileSites")
        defer { cleanup() }
        let settings = AppSettings(defaults: defaults)

        #expect(ProviderCredentialModel.sessionHost(for: .helmcode, settings: settings) == "cloud-api.helmcode.com")
        settings.setProfileSite(ProviderProfile.helmcodeSites[1], for: .helmcode)
        #expect(ProviderCredentialModel.sessionHost(for: .helmcode, settings: settings) == "nan.builders")
    }

    /// Both tenants used to share one entry, so a switch had to delete the
    /// old session before the refresh it triggered — and a store that could
    /// be read but not written kept the old cookie, which the next refresh
    /// paired with the new site. Each site now keeps its own: the switch
    /// writes nothing, so a failed write cannot matter.
    @Test("Each site keeps its own session; a switch never hands one to the other, even when the store can't be written")
    func perSiteSession() throws {
        let (defaults, cleanup) = TestDefaults.make("profileSites")
        defer { cleanup() }
        let settings = AppSettings(defaults: defaults)
        let folder = FileManager.default.temporaryDirectory.appending(path: "PulseTests.keys.\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer {
            try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: folder.path)
            try? FileManager.default.removeItem(at: folder)
        }
        func kept() -> String? {
            APIKeyStore.key(for: .helmcode, slot: settings.keySlot(for: .helmcode), in: folder)
        }

        #expect(APIKeyStore.setKey("__Host-session=cloud", for: .helmcode,
                                   slot: settings.keySlot(for: .helmcode), in: folder))
        #expect(kept() == "__Host-session=cloud")

        // Readable, not writable: the case that kept the old session.
        try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: folder.path)
        #expect(!APIKeyStore.setKey(nil, for: .helmcode, slot: settings.keySlot(for: .helmcode), in: folder))

        settings.setProfileSite(ProviderProfile.helmcodeSites[1], for: .helmcode)
        #expect(kept() == nil)
        #expect(settings.keySlot(for: AccountKey(.helmcode)) == settings.keySlot(for: .helmcode))

        settings.setProfileSite(ProviderProfile.helmcodeSites[0], for: .helmcode)
        #expect(kept() == "__Host-session=cloud")
    }
}
