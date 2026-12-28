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
    nonisolated(unsafe) private static var signedOut = false
    nonisolated(unsafe) private static var keysGiven = 0

    static func reset(refusingDetailOnce: Bool = false, signedOut: Bool = false) {
        lock.lock()
        seen = []
        refusedDetailOnce = refusingDetailOnce
        refusalSent = false
        self.signedOut = signedOut
        keysGiven = 0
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
        let signedOut = Self.signedOut
        if path.hasSuffix("/user/sign-key") { Self.keysGiven += 1 }
        let number = Self.keysGiven
        Self.lock.unlock()

        if path.hasSuffix("/user/sign-key") {
            // A different key each time, a day ahead of the server's clock
            // below, whatever this Mac's says.
            reply = signedOut
                ? Data(#"{"code":401,"message":"unauthorized","data":null}"#.utf8)
                : Data(#"{"code":200,"data":{"signKey":"key-\#(number)","epoch":\#(number),"expiresAt":1766586400}}"#.utf8)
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

        // One key load for all three routes, then one more after the refusal,
        // and never a signature on the key route itself.
        #expect(keys.count == 2)
        #expect(keys.allSatisfy { $0.headers["x-sign"] == nil })
        #expect(keys.allSatisfy { $0.headers["cookie"] == cookie })

        // The refused detail route was asked again, and all three answered.
        let detail = routes.filter { $0.path.hasSuffix("/tokenPlan/detail") }
        #expect(detail.map { $0.headers["x-key-epoch"] } == ["1", "2"])
        #expect(routes.contains { $0.path.hasSuffix("/tokenPlan/usage") })
        #expect(routes.contains { $0.path.hasSuffix("/balance") })

        for request in routes {
            #expect(request.path.hasPrefix("/platform/api/v1/"))
            #expect(request.headers["cookie"] == cookie)
            let timestamp = try #require(request.headers["x-timestamp"])
            let epoch = try #require(request.headers["x-key-epoch"])
            let url = URL(string: "https://mimo.mi.com\(request.path)")!
            let canonical = XiaomiMiMoClient.signingString(
                method: "GET", url: url, body: "", timestamp: timestamp)
            #expect(request.headers["x-sign"] == XiaomiMiMoClient.signature(canonical, key: "key-\(epoch)"))
            // The clock follows `x-server-time` (milliseconds here), so the
            // timestamp is the server's second, not this Mac's.
            let seconds = try #require(Int(timestamp))
            #expect(abs(seconds - 1_766_500_000) <= 1)
        }
    }

    /// The key route answers first, so a session refused there has to read as
    /// one, or "sign in again" turns into "the reply could not be read".
    @Test("A sign-key route that refuses the session inside a 200 is an expired session")
    func signedOutKeyRoute() async {
        SigningStub.reset(signedOut: true)
        var client = XiaomiMiMoClient()
        client.session = Self.session()
        await #expect(throws: XiaomiMiMoError.sessionExpired) {
            try await client.fetch(cookie: "mimo-mi-st_serviceToken=tok")
        }
        #expect(SigningStub.snapshot().allSatisfy { $0.path.hasSuffix("/user/sign-key") })
    }

    /// Two routes can be refused over one key. The slower one must not throw
    /// away the key the faster one has already fetched.
    @Test("Refusing an old key leaves its replacement in place")
    func staleRefusalKeepsTheNewKey() async throws {
        SigningStub.reset()
        let signer = XiaomiMiMoClient.XiaomiMiMoSigner(
            cookie: "mimo-mi-st_serviceToken=tok", session: Self.session())
        let url = XiaomiMiMoClient.base.appendingPathComponent("balance")

        let first = try await signer.headers(for: url).key
        signer.invalidate(first)
        let second = try await signer.headers(for: url).key
        #expect(second != first)
        signer.invalidate(first)
        #expect(try await signer.headers(for: url).key == second)
        #expect(SigningStub.snapshot().count == 2)
    }
}
