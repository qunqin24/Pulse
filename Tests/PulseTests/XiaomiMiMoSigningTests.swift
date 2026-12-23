import Foundation
import Testing
@testable import Pulse

/// Every request the console's API gets, answered from a canned script.
/// Thread-safe because the three routes are fetched together.
private final class SigningStub: URLProtocol, @unchecked Sendable {
    struct Seen {
        let path: String
        let headers: [String: String]
    }

    private static let lock = NSLock()
    nonisolated(unsafe) private static var seen: [Seen] = []
    nonisolated(unsafe) private static var refusedDetailOnce = false
    nonisolated(unsafe) private static var refusalSent = false

    static func reset(refusingDetailOnce: Bool) {
        lock.lock()
        seen = []
        refusedDetailOnce = refusingDetailOnce
        refusalSent = false
        lock.unlock()
    }

    static func snapshot() -> [Seen] {
        lock.lock()
        defer { lock.unlock() }
        return seen
    }

    static func refusalWasSent() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return refusalSent
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        let path = request.url?.path ?? ""
        let headers = Dictionary(
            (request.allHTTPHeaderFields ?? [:]).map { ($0.key.lowercased(), $0.value) },
            uniquingKeysWith: { first, _ in first })

        var reply = Data()
        Self.lock.lock()
        Self.seen.append(Seen(path: path, headers: headers))
        let refuse = Self.refusedDetailOnce && !Self.refusalSent && path.hasSuffix("/tokenPlan/detail")
        if refuse { Self.refusalSent = true }
        Self.lock.unlock()

        if path.hasSuffix("/user/sign-key") {
            reply = Data(#"{"code":200,"data":{"signKey":"test-key","epoch":1766500000,"expiresAt":1766586400}}"#.utf8)
        } else if refuse {
            reply = Data(#"{"code":"SIGN_KEY_MISSING","message":"签名密钥不存在或已过期"}"#.utf8)
        } else if path.hasSuffix("/tokenPlan/detail") {
            reply = Data(#"{"code":0,"data":{"planCode":"coding-pro","currentPeriodEnd":"2026-10-01 00:00:00","expired":false}}"#.utf8)
        } else if path.hasSuffix("/tokenPlan/usage") {
            reply = Data(#"{"code":0,"data":{"monthUsage":{"items":[{"name":"Coding Plan","used":10,"limit":100}]}}}"#.utf8)
        } else if path.hasSuffix("/balance") {
            reply = Data(#"{"code":0,"data":{"balance":"42.75","currency":"CNY"}}"#.utf8)
        }

        let response = HTTPURLResponse(
            url: request.url!, statusCode: 200, httpVersion: "HTTP/2",
            headerFields: ["Content-Type": "application/json", "x-server-time": "1766500000000"])!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: reply)
        client?.urlProtocolDidFinishLoading(self)
    }
}

/// What the console at `mimo.mi.com` asks for since the move: a key from
/// `/user/sign-key` and a signature on each route, with a refusal in the body
/// retried once. Pinned against the console's own bundle's scheme rather than
/// against a live account.
@Suite("Xiaomi Coding Plan signing", .serialized)
struct XiaomiMiMoSigningTests {
    private static func session() -> URLSession {
        let configuration = NetworkSession.sharedConfiguration(for: .default)
        configuration.urlCache = nil
        configuration.protocolClasses = [SigningStub.self]
        return URLSession(configuration: configuration)
    }

    @Test("Three routes, one key, every request signed, a refusal retried once")
    func signedFetch() async throws {
        SigningStub.reset(refusingDetailOnce: true)
        var client = XiaomiMiMoClient()
        client.session = Self.session()

        let cookie = "mimo-mi-st_serviceToken=tok; mimo-mi-st_ph=p; mimo-mi-st_slh=s"
        let snapshot = try await client.fetch(cookie: cookie)

        #expect(snapshot.plan?.used == 10)
        #expect(snapshot.plan?.limit == 100)
        #expect(snapshot.plan?.code == "coding-pro")
        #expect(snapshot.balance == 42.75)
        #expect(snapshot.currency == "CNY")
        #expect(SigningStub.refusalWasSent())

        let requests = SigningStub.snapshot()
        let keys = requests.filter { $0.path.hasSuffix("/user/sign-key") }
        let routes = requests.filter { !$0.path.hasSuffix("/user/sign-key") }

        // One key load, then another after the refusal — never a bare retry of
        // the same key, and never a signature on the key route itself.
        #expect(keys.count >= 2)
        #expect(keys.allSatisfy { $0.headers["x-sign"] == nil })
        #expect(keys.allSatisfy { $0.headers["cookie"] == cookie })

        // The refused detail route was asked again, and all three answered.
        let detail = routes.filter { $0.path.hasSuffix("/tokenPlan/detail") }
        #expect(detail.count == 2)
        #expect(routes.contains { $0.path.hasSuffix("/tokenPlan/usage") })
        #expect(routes.contains { $0.path.hasSuffix("/balance") })

        for request in routes {
            #expect(request.path.hasPrefix("/platform/api/v1/"))
            #expect(request.headers["cookie"] == cookie)
            let timestamp = try #require(request.headers["x-timestamp"])
            #expect(request.headers["x-key-epoch"] == "1766500000")
            let url = URL(string: "https://mimo.mi.com\(request.path)")!
            let canonical = XiaomiMiMoClient.signingString(
                method: "GET", url: url, body: "", timestamp: timestamp)
            #expect(request.headers["x-sign"] == XiaomiMiMoClient.signature(canonical, key: "test-key"))
            // The clock follows `x-server-time` (milliseconds here), so the
            // timestamp is the server's second, not this Mac's.
            let seconds = try #require(Int(timestamp))
            #expect(abs(seconds - 1_766_500_000) <= 1)
        }
    }

}
