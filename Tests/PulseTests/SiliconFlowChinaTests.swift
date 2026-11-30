import Foundation
import Testing
@testable import Pulse

/// Answers as cloud.siliconflow.cn would, told apart by the value of the
/// session cookie, and writes down every request it was sent.
private final class SiliconFlowChinaStub: URLProtocol, @unchecked Sendable {
    struct Seen: Equatable {
        let path: String
        let cookie: String?
        let subject: String?
        let accept: String?
        let referer: String?
    }

    nonisolated(unsafe) private static var seen: [String: [Seen]] = [:]
    private static let lock = NSLock()

    static func requests(for scenario: String) -> [Seen] { lock.withLock { seen[scenario] ?? [] } }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        let cookie = request.value(forHTTPHeaderField: "Cookie")
        let scenario = cookie?.split(separator: ";").compactMap { part -> String? in
            let pair = part.trimmingCharacters(in: .whitespaces).split(separator: "=", maxSplits: 1)
            return pair.first == "__SF_auth.session-token" ? pair.last.map(String.init) : nil
        }.first ?? ""
        let url = request.url!
        Self.lock.withLock {
            Self.seen[scenario, default: []].append(Seen(
                path: url.path,
                cookie: cookie,
                subject: request.value(forHTTPHeaderField: "x-subject-id"),
                accept: request.value(forHTTPHeaderField: "Accept"),
                referer: request.value(forHTTPHeaderField: "Referer")
            ))
        }

        var headers = ["Content-Type": "text/html; charset=utf-8"]
        var status = 200
        var body = "<html></html>"
        if url.path == "/me/expensebill" {
            switch scenario {
            case "signedOut":
                status = 307
                headers["Location"] = "https://account.siliconflow.cn/login?redirect=fixture"
            case "noSubject": break
            case "badSubject": headers["X-Subject-Id"] = "not a subject"
            default: headers["X-Subject-Id"] = "subject-fixture"
            }
        } else {
            headers["Content-Type"] = "application/json"
            (status, body) = switch scenario {
            case "zero": (200, #"{"code":20000,"data":{"financialInfo":{"balance":"0"}}}"#)
            case "error": (200, SiliconFlowChinaTests.text("siliconflow-china-error"))
            case "walletExpired": (401, "{}")
            case "rateLimited": (429, "")
            case "down": (503, "")
            default: (200, SiliconFlowChinaTests.text("siliconflow-china-wallet"))
            }
        }
        let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: headers)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

/// SiliconFlow's China console (cloud.siliconflow.cn): the billing page's
/// `x-subject-id`, then the wallet's balance in 10⁻¹² yuan.
///
/// **The fixtures are second-hand**: written from CodexBar's SiliconFlow web
/// plugin and its tests (MIT, PR #5023), with figures of their own; the error
/// body is made up in the platform's usual envelope. None comes from a live
/// account. They pin the shape Pulse reads; they do not prove it is right.
@Suite("SiliconFlow (China)")
struct SiliconFlowChinaTests {
    private let context = ProfileContext(provider: .siliconFlowChina, credential: "x", serverAddress: nil)

    static func text(_ name: String) -> String {
        guard let url = Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Fixtures"),
              let text = try? String(contentsOf: url, encoding: .utf8)
        else { return "" }
        return text
    }

    private func session() -> URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [SiliconFlowChinaStub.self]
        return URLSession(configuration: configuration)
    }

    /// The session cookie's value is the scenario, and each test uses its
    /// own, so the requests it returns are that test's alone.
    private func fetch(_ scenario: String, extra: String = "") async -> (ProviderUsage, [SiliconFlowChinaStub.Seen]) {
        let credential = "\(extra)__SF_auth.session-token=\(scenario)"
        let usage = await SiliconFlowChinaUsageService.fetch(
            ProfileContext(provider: .siliconFlowChina, credential: credential, serverAddress: nil), session: session()
        )
        return (usage, SiliconFlowChinaStub.requests(for: scenario))
    }

    @Test("Signed in: the billing page's subject goes with the same session to the wallet, and the balance is read in yuan")
    func signedIn() async {
        let (usage, requests) = await fetch("ok", extra: "_ga=GA1.1; sf_locale=zh; ")
        #expect(usage.state == .live)
        #expect(usage.account == AccountKey(.siliconFlowChina))
        // No allowance: the ring, if any, is BalanceRing's.
        #expect(usage.windows.isEmpty)
        #expect(usage.creditRemaining == ProviderUsage.CreditAmount(amount: 88.88, currency: "CNY"))
        #expect(usage.creditBalance == Money.reported(88.88, code: "CNY"))

        #expect(requests.map(\.path) == ["/me/expensebill", "/walletd-server/api/v1/subject/profile/peek"])
        // Only the session cookie, on both requests.
        #expect(requests.map(\.cookie) == ["__SF_auth.session-token=ok", "__SF_auth.session-token=ok"])
        #expect(requests.map(\.subject) == [nil, "subject-fixture"])
        #expect(requests.map(\.accept) == ["text/html", "application/json"])
        #expect(requests[1].referer == "https://cloud.siliconflow.cn/me/expensebill")
    }

    @Test("A zero balance is zero, not missing")
    func zero() async {
        let (usage, _) = await fetch("zero")
        #expect(usage.state == .live)
        #expect(usage.creditRemaining == ProviderUsage.CreditAmount(amount: 0, currency: "CNY"))
    }

    @Test("Signed out: no session asks for one and sends nothing; a redirect to the sign-in page is an expired session")
    func signedOut() async {
        let empty = ProfileContext(provider: .siliconFlowChina, credential: "", serverAddress: nil)
        #expect(await SiliconFlowChinaUsageService.fetch(empty, session: session()).state == .unavailable(.sessionMissing))
        // A header without the session cookie is no session either.
        let other = ProfileContext(provider: .siliconFlowChina, credential: "_ga=GA1.1; sf_locale=zh", serverAddress: nil)
        #expect(await SiliconFlowChinaUsageService.fetch(other, session: session()).state == .unavailable(.sessionMissing))
        #expect(SiliconFlowChinaStub.requests(for: "").isEmpty)

        let (usage, requests) = await fetch("signedOut")
        #expect(usage.state == .unavailable(.sessionExpired))
        #expect(requests.map(\.path) == ["/me/expensebill"])
    }

    @Test("A wallet that turns the session away is an expired session")
    func walletExpired() async {
        #expect(await fetch("walletExpired").0.state == .unavailable(.sessionExpired))
    }

    @Test("A billing page without a usable x-subject-id is unreadable, and the wallet is never asked", arguments: ["noSubject", "badSubject"])
    func missingSubject(scenario: String) async {
        let (usage, requests) = await fetch(scenario)
        #expect(usage.state == .unavailable(.unreadableReply))
        #expect(requests.map(\.path) == ["/me/expensebill"])
    }

    @Test("An error reply is the service's error; a busy or failing service says so")
    func errors() async {
        #expect(await fetch("error").0.state == .unavailable(.serverError))
        #expect(await fetch("rateLimited").0.state == .unavailable(.rateLimited))
        #expect(await fetch("down").0.state == .unavailable(.serverError))
    }

    @Test("Amounts in 10⁻¹² yuan convert exactly, a negative one kept", arguments: [
        ("0", 0.0), ("12500000000000", 12.5), ("-1500000000000", -1.5), ("1", 0.000_000_000_001),
        ("98765432100000000000000", 98_765_432_100.0),
    ])
    func amounts(text: String, expected: Double) {
        #expect(SiliconFlowChinaUsageService.yuan(text) == expected)
    }

    @Test("A balance that is not an integer string is unreadable, never zero", arguments: [
        "not json", "{}", #"{"code":20000,"data":{}}"#,
        #"{"code":20000,"data":{"financialInfo":{"balance":""}}}"#,
        #"{"code":20000,"data":{"financialInfo":{"balance":"1.5"}}}"#,
        #"{"code":20000,"data":{"financialInfo":{"balance":12}}}"#,
        #"{"code":20000,"data":{"financialInfo":{"balance":null}}}"#,
        #"{"code":"20000","data":{"financialInfo":{"balance":"1"}}}"#,
    ])
    func unreadable(json: String) {
        let usage = SiliconFlowChinaUsageService.reading(from: Data(json.utf8), context: context)
        #expect(usage.state == .unavailable(.unreadableReply))
    }

    @Test("A pasted Cookie header is kept to the session cookie and its chunks")
    func pastedHeader() {
        #expect(SiliconFlowChinaUsageService.cookieHeader("Cookie: _ga=1; __SF_auth.session-token=abc; other=2")
            == "__SF_auth.session-token=abc")
        #expect(SiliconFlowChinaUsageService.cookieHeader(
            "__SF_auth.session-token.0=a; __SF_auth.session-token.1=b; _ga=1"
        ) == "__SF_auth.session-token.0=a; __SF_auth.session-token.1=b")
        #expect(SiliconFlowChinaUsageService.cookieHeader("__SF_auth.session-token=a\nb") == nil)
        #expect(SiliconFlowChinaUsageService.cookieHeader("_ga=1") == nil)
    }

    @Test("The session is read from siliconflow.cn, where the cookie is set, and kept to the session cookie")
    func profile() {
        guard case .sessionCookie(let host, let names) = ProviderProfile.siliconFlowChina.credential else {
            Issue.record("Not a browser session")
            return
        }
        #expect(host == "siliconflow.cn")
        #expect(names == SiliconFlowChinaUsageService.cookies)
        #expect(Provider.siliconFlowChina.billing == .api)
        #expect(Provider.siliconFlowChina.reportsSpendableBalance)
        #expect(Provider.siliconFlowChina.displayName == "SiliconFlow (China)")
    }
}
