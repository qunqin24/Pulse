import Foundation
import Testing
@testable import Pulse

/// Muse's weekly allowance and additional tokens.
///
/// **The fixture is second-hand**: written from CodexBar's Muse provider and
/// its tests (MIT), not captured from a live account. It pins the shape Pulse
/// reads; it does not prove the shape is right.
@Suite("Muse", .serialized)
struct MuseTests {
    private let context = ProfileContext(provider: .muse, credential: "hatch_sess=abc", serverAddress: nil)
    private let now = Date(timeIntervalSince1970: 1_790_000_000)

    private func fixture(_ name: String) throws -> Data {
        let url = try #require(Bundle.module.url(forResource: name, withExtension: "txt", subdirectory: "Fixtures"))
        return try Data(contentsOf: url)
    }

    @Test("The weekly share and the additional tokens are read as reported")
    func subscription() throws {
        let usage = MuseUsageService.reading(from: try fixture("muse-subscription"), context: context, now: now)

        #expect(usage.state == .live)
        #expect(usage.account == AccountKey(.muse))
        #expect(usage.plan == "Power")
        #expect(usage.windows.map(\.kind) == [.weekly, .topUp])
        #expect(usage.windows.map(\.usedFraction) == [0.28, 0.75])
        #expect(usage.windows[0].windowSeconds == 7 * 86_400)
        #expect(usage.windows[0].resetsAt == Date(timeIntervalSince1970: 1_790_596_800))
        #expect(usage.windows[1].resetsAt == nil)
        #expect(!usage.windows[1].reportsLength)
        // Additional tokens are not money Pulse can warn against: muse.ai's
        // own wording, and no spendable amount.
        #expect(usage.creditBalance == "1B tokens left")
        #expect(usage.creditRemaining == nil)
    }

    @Test("A free plan with no additional tokens is the weekly window alone")
    func freePlan() {
        let body = #"1:{"success":true,"subscription":{"tier":{"name":"Muse Free"},"usage":{"percentUsed":28,"resetsAt":1790596800},"usageRowLabel":"Free plan","usageRowValueLabel":"28% used","topupBalance":0,"topupTotal":0,"agreement":null}}"#
        let usage = MuseUsageService.reading(from: Data(body.utf8), context: context, now: now)
        #expect(usage.plan == "Muse Free")
        #expect(usage.windows.map(\.kind) == [.weekly])
        #expect(usage.creditBalance == nil)
    }

    @Test("A top-up label that is not tokens-left wording is not shown as a balance")
    func rawLabelIsNotABalance() {
        let body = #"1:{"success":true,"subscription":{"usage":{"percentUsed":28,"resetsAt":1790596800},"topupBalance":250000000,"topupTotal":1000000000,"topupRowValueLabel":"75% used"}}"#
        let usage = MuseUsageService.reading(from: Data(body.utf8), context: context, now: now)
        #expect(usage.creditBalance != "75% used")
        #expect(usage.creditBalance?.contains("250") == true)
    }

    @Test("A share past the whole allowance is spent, and clamped")
    func spent() {
        let body = #"1:{"success":true,"subscription":{"usage":{"percentUsed":140}}}"#
        let usage = MuseUsageService.reading(from: Data(body.utf8), context: context, now: now)
        #expect(usage.windows.first?.usedFraction == 1)
        #expect(usage.windows.first?.isExhausted == true)
        #expect(usage.windows.first?.resetsAt == nil)
    }

    @Test("A reply with no subscription figure can't be read", arguments: [
        #"1:{"success":false}"#,
        #"1:{"success":true,"subscription":{"usage":{}}}"#,
        #"1:{"success":true,"subscription":{"usage":{"percentUsed":"28"}}}"#,
        #"{"success":true,"subscription":{"usage":{"percentUsed":28}}}"#,
        "not a flight reply",
    ])
    func unreadable(body: String) {
        let usage = MuseUsageService.reading(from: Data(body.utf8), context: context, now: now)
        #expect(usage.state == .unavailable(.unreadableReply))
    }

    @Test("A signed-out page is an expired session, escaped or not", arguments: [
        #"{"prelude":{"user":{"kind":"loggedOut"}}}"#,
        #"{\"prelude\":{\"user\":{\"kind\":\"loggedOut\"}}}"#,
    ])
    func signedOut(body: String) {
        let usage = MuseUsageService.reading(from: Data(body.utf8), context: context, now: now)
        #expect(usage.state == .unavailable(.sessionExpired))
        #expect(MuseUsageService.isSignedOut(.init(data: Data(), status: 403)))
        #expect(MuseUsageService.isSignedOut(.init(
            data: Data(), status: 307, headers: ["location": "https://auth.muse.ai/aymh/?origin=x"]
        )))
    }

    @Test("Only a stale action asks for rediscovery", arguments: [400, 404, 409])
    func stale(status: Int) {
        #expect(MuseUsageService.needsRediscovery(.init(data: Data(), status: status)))
        #expect(!MuseUsageService.needsRediscovery(.init(data: Data(), status: 403)))
        #expect(!MuseUsageService.needsRediscovery(.init(data: Data(), status: 429)))
        #expect(!MuseUsageService.needsRediscovery(.init(data: Data(), status: 500)))
    }

    @Test("The action id is the one named for the subscription action")
    func actionID() {
        let id = String(repeating: "a1", count: 20)
        let plans = String(repeating: "b2", count: 20)
        let chunk = #"(0,d.createServerReference)("\#(plans)",d.callServer,void 0,d.findSourceMapURL,"fetchSubscriptionPlansAction");"#
            + #"(0,d.createServerReference)("\#(id)",d.callServer,void 0,d.findSourceMapURL,"fetchSubscriptionAction")"#
        #expect(MuseUsageService.actionID(inChunk: chunk) == id)
        #expect(MuseUsageService.actionID(inChunk: "no action here") == nil)
    }

    @Test("Chunk paths are the site's, each once")
    func chunkPaths() {
        let page = """
        <script src="/_next/static/chunks/app.js"></script>
        <link href="/_next/static/immutable/chunks/settings-1.js">
        <script src="/_next/static/chunks/app.js"></script>
        <script src="https://elsewhere.example/static/chunks/other.js"></script>
        """
        #expect(MuseUsageService.chunkPaths(in: page) == [
            "/_next/static/chunks/app.js",
            "/_next/static/immutable/chunks/settings-1.js",
            "/_next/static/chunks/other.js",
        ])
    }

    @Test("The settings loader row lists the module's chunks")
    func settingsLoader() {
        let text = #"e.A(434304).then(({preloadHatchSettingsData:x})=>x);{434304,s=>{s.v(t=>Promise.all(["static/chunks/settings.js","static/chunks/shared.js"].map(t=>s.l(t))))}}"#
        let loader = MuseUsageService.settingsLoader(in: text)
        #expect(loader.map { MuseUsageService.chunkPaths(in: $0) } == [
            "/_next/static/chunks/settings.js",
            "/_next/static/chunks/shared.js",
        ])
        #expect(MuseUsageService.settingsLoader(in: "nothing here") == nil)
    }

    @Test("The whole session is kept, the analytics cookies are not")
    func cookie() {
        #expect(MuseUsageService.cookieHeader("hatch_sess=abc; _ga=xyz") == "hatch_sess=abc")
        #expect(MuseUsageService.cookieHeader("Cookie: hatch_sess=abc") == "hatch_sess=abc")
        #expect(MuseUsageService.cookieHeader("_ga=xyz") == nil)
        #expect(MuseUsageService.cookieHeader("") == nil)
    }

    @Test("No session is no session")
    func missingSession() async {
        let empty = ProfileContext(provider: .muse, credential: nil, serverAddress: nil)
        let usage = await MuseUsageService.fetch(empty, cache: .init(), now: now)
        #expect(usage.state == .unavailable(.sessionMissing))
    }

    @Test("Discovery finds the action in a page chunk, then the reply is read")
    func fetchDiscovers() async throws {
        let id = String(repeating: "c3", count: 20)
        MuseReplyProtocol.install { request in
            switch (request.httpMethod, request.url?.path) {
            case ("GET", "/"):
                (200, Data(#"<script src="/_next/static/chunks/app.js"></script>"#.utf8))
            case ("GET", "/_next/static/chunks/app.js"):
                (200, Data(#"createServerReference("\#(id)",callServer,void 0,findSourceMapURL,"fetchSubscriptionAction")"#.utf8))
            case ("POST", "/"):
                request.value(forHTTPHeaderField: "Next-Action") == id
                    ? (200, try! Data(contentsOf: Bundle.module.url(
                        forResource: "muse-subscription", withExtension: "txt", subdirectory: "Fixtures")!))
                    : (404, Data("Server action not found.".utf8))
            default:
                (404, Data())
            }
        }
        let usage = await MuseUsageService.fetch(
            context, session: MuseReplyProtocol.session, cache: .init(), now: now
        )
        #expect(usage.state == .live)
        #expect(usage.windows.first?.usedFraction == 0.28)
        // The chunk was asked for without the session.
        let chunk = MuseReplyProtocol.requests.first { $0.url?.path.hasSuffix("app.js") == true }
        #expect(chunk?.value(forHTTPHeaderField: "Cookie") == nil)
    }

    @Test("A stale cached action is rediscovered once")
    func fetchRediscovers() async throws {
        let stale = String(repeating: "d4", count: 20)
        let fresh = String(repeating: "e5", count: 20)
        let cache = MuseUsageService.ActionCache()
        await cache.remember(stale, at: now)
        MuseReplyProtocol.install { request in
            switch (request.httpMethod, request.url?.path) {
            case ("GET", "/"):
                (200, Data(#"<script src="/_next/static/chunks/app.js"></script>"#.utf8))
            case ("GET", "/_next/static/chunks/app.js"):
                (200, Data(#"createServerReference("\#(fresh)",callServer,void 0,findSourceMapURL,"fetchSubscriptionAction")"#.utf8))
            case ("POST", "/"):
                request.value(forHTTPHeaderField: "Next-Action") == fresh
                    ? (200, Data(#"1:{"success":true,"subscription":{"usage":{"percentUsed":10}}}"#.utf8))
                    : (409, Data())
            default:
                (404, Data())
            }
        }
        let usage = await MuseUsageService.fetch(
            context, session: MuseReplyProtocol.session, cache: cache, now: now
        )
        #expect(usage.state == .live)
        #expect(await cache.current(at: now) == fresh)
    }
}

/// Answers Muse's requests from the handler a test installed, and writes
/// them down. The suite is serialized, so one handler at a time is enough.
final class MuseReplyProtocol: URLProtocol, @unchecked Sendable {
    typealias Handler = @Sendable (URLRequest) -> (status: Int, body: Data)

    nonisolated(unsafe) private static var handler: Handler = { _ in (404, Data()) }
    nonisolated(unsafe) private static var asked: [URLRequest] = []
    private static let lock = NSLock()

    static func install(_ handler: @escaping Handler) {
        lock.withLock {
            self.handler = handler
            asked = []
        }
    }

    static var requests: [URLRequest] { lock.withLock { asked } }

    static var session: URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [MuseReplyProtocol.self]
        configuration.httpCookieStorage = nil
        return URLSession(configuration: configuration)
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        let reply = Self.lock.withLock { () -> (status: Int, body: Data) in
            Self.asked.append(request)
            return Self.handler(request)
        }
        let response = HTTPURLResponse(
            url: request.url!, statusCode: reply.status, httpVersion: nil, headerFields: nil
        )!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: reply.body)
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() {}
}
