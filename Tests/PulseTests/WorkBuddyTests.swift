import CryptoKit
import Foundation
import Testing
@testable import Pulse

/// Answers as WorkBuddy's billing routes would, told apart by the session's
/// `scenario` cookie. Every session but `anyAgent` is refused unless it comes
/// with `WorkBuddyTests.acceptedAgent`, the way WorkBuddy binds a session to
/// its browser.
private final class WorkBuddyStub: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) static var agents: [String?] = []
    /// The pages asked of the free listing, in order.
    nonisolated(unsafe) static var freePages: [Int] = []
    /// Every request's `Cookie` header, in order.
    nonisolated(unsafe) static var cookies: [String] = []
    private static let lock = NSLock()

    /// What a request carried as its body: URLSession hands a protocol the
    /// body as a stream.
    private static func body(of request: URLRequest) -> [String: Any] {
        var data = request.httpBody ?? Data()
        if data.isEmpty, let stream = request.httpBodyStream {
            stream.open()
            var buffer = [UInt8](repeating: 0, count: 4_096)
            while stream.hasBytesAvailable {
                let read = stream.read(&buffer, maxLength: buffer.count)
                guard read > 0 else { break }
                data.append(buffer, count: read)
            }
            stream.close()
        }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
    }

    /// A free listing of `total` grants served 100 a page: the filler is
    /// spent reward grants, and the last grant of all is a reward grant that
    /// still holds 7 credits and lapses on 2 December — so only a reader that
    /// reached the last page knows of it.
    private static func pagedFree(page: Int, total: Int, served: Int? = nil) -> String {
        let all = served ?? total
        let first = (page - 1) * 100
        let accounts = (first..<max(first, min(first + 100, all))).map { index in
            index == all - 1
                ? #"{"PackageCode":"TCACA_code_007_nzdH5h4Nl0","CapacityUnit":"credits","CycleEndTime":"2026-12-02 10:00:00","CycleCapacityRemain":"7"}"#
                : #"{"PackageCode":"TCACA_code_007_nzdH5h4Nl0","CapacityUnit":"credits","CycleEndTime":"2026-12-28 10:00:00","CycleCapacityRemain":"0"}"#
        }
        return #"{"code":0,"data":{"TotalCount":\#(total),"Accounts":[\#(accounts.joined(separator: ","))]}}"#
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}

    override func startLoading() {
        let cookie = request.value(forHTTPHeaderField: "Cookie") ?? ""
        let scenario = cookie.split(separator: ";").compactMap { part -> String? in
            let pair = part.trimmingCharacters(in: .whitespaces).split(separator: "=", maxSplits: 1)
            return pair.first == "scenario" ? pair.last.map(String.init) : nil
        }.first ?? ""
        let agent = request.value(forHTTPHeaderField: "User-Agent")
        if request.url?.path == WorkBuddyUsageService.summaryPath {
            Self.lock.lock()
            Self.agents.append(agent)
            Self.lock.unlock()
        }
        let path = request.url?.path ?? ""
        let page = (Self.body(of: request)["PageNumber"] as? Int) ?? 0
        Self.lock.lock()
        Self.cookies.append(cookie)
        Self.lock.unlock()
        if path == WorkBuddyUsageService.freePath {
            Self.lock.lock()
            Self.freePages.append(page)
            Self.lock.unlock()
        }
        let accepted = scenario == "anyAgent" || agent == WorkBuddyTests.acceptedAgent
        let (status, body): (Int, String) = switch (scenario, path) {
        case ("expired", _): (401, "{}")
        case _ where !accepted: (401, "{}")
        case ("code", _): (200, #"{"code":10001,"msg":"fixture"}"#)
        case ("html", _): (200, "<html>sign in</html>")
        case ("rateLimited", _): (429, "")
        case ("noListings", WorkBuddyUsageService.summaryPath): (200, WorkBuddyTests.text("workbuddy-summary"))
        case ("noListings", _): (500, "")
        case ("nullData", _): (200, #"{"code":0,"data":null}"#)
        case ("stringData", _): (200, #"{"code":0,"data":"fixture"}"#)
        case ("listData", _): (200, #"{"code":0,"data":[1,2]}"#)
        case ("paidNull", WorkBuddyUsageService.paidPath): (200, #"{"code":0,"data":null}"#)
        case ("paidFails", WorkBuddyUsageService.paidPath): (500, "")
        case ("noPaid", WorkBuddyUsageService.paidPath): (200, #"{"code":0,"data":{"TotalCount":0,"Accounts":[]}}"#)
        case ("paged", WorkBuddyUsageService.freePath): (200, Self.pagedFree(page: page, total: 150))
        case ("endless", WorkBuddyUsageService.freePath): (200, Self.pagedFree(page: page, total: 5_000))
        // Says 150, serves 120: the second page stops short and the third is empty.
        case ("shortTotal", WorkBuddyUsageService.freePath): (200, Self.pagedFree(page: page, total: 150, served: 120))
        case (_, WorkBuddyUsageService.summaryPath): (200, WorkBuddyTests.text("workbuddy-summary"))
        case (_, WorkBuddyUsageService.paidPath): (200, WorkBuddyTests.text("workbuddy-paid-packages"))
        case (_, WorkBuddyUsageService.freePath): (200, WorkBuddyTests.text("workbuddy-free-packages"))
        default: (404, "")
        }
        let response = HTTPURLResponse(url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

/// WorkBuddy's credit allowance and its reward credits.
///
/// **The fixtures are second-hand**: written from CodexBar's WorkBuddy plugin
/// and its tests (MIT), with figures of their own, not captured from a live
/// account. They pin the shape Pulse reads; they do not prove the shape is
/// right.
@Suite("WorkBuddy", .serialized)
struct WorkBuddyTests {
    static let acceptedAgent = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/154.0.0.0 Safari/537.36"

    /// 2026-11-26 00:00 UTC: after the trial grant's month began, before
    /// every grant in the fixtures ends.
    static let now = Date(timeIntervalSince1970: 1_795_651_200)

    static func text(_ name: String) -> String {
        guard let url = Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Fixtures"),
              let text = try? String(contentsOf: url, encoding: .utf8)
        else { return "" }
        return text
    }

    /// China Standard Time, plus the second the page adds.
    private static func cst(_ year: Int, _ month: Int, _ day: Int, _ hour: Int, _ minute: Int, _ second: Int) -> Date? {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 8 * 3_600)!
        return calendar.date(from: DateComponents(year: year, month: month, day: day,
                                                  hour: hour, minute: minute, second: second))?
            .addingTimeInterval(1)
    }

    private func session() -> URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [WorkBuddyStub.self]
        return URLSession(configuration: configuration)
    }

    private func fetch(
        _ scenario: String,
        browser: BrowserCookies.Browser? = .chrome,
        pasted: String? = nil,
        agents: [String] = [WorkBuddyTests.acceptedAgent]
    ) async -> ProviderUsage {
        var context = ProfileContext(provider: .workBuddy, credential: pasted ?? "_ga=1; scenario=\(scenario)",
                                     serverAddress: nil)
        context.sessionBrowser = browser
        return await WorkBuddyUsageService.fetch(context, session: session(), userAgents: { _ in agents },
                                                 desktop: Self.appClosed, now: Self.now)
    }

    /// The desktop app as it is on a Mac where it is not running, so no test
    /// reaches a WorkBuddy that happens to be open.
    static let appClosed: WorkBuddyUsageService.Desktop = { .failure(.notRunning) }

    @Test("The allowance with the paid cycle's end as its reset, and the rewards inside it with their soonest expiry")
    func reading() async throws {
        let usage = await fetch("ok")

        #expect(usage.state == .live)
        #expect(usage.account == AccountKey(.workBuddy))
        #expect(usage.plan == "标准版")
        #expect(usage.windows.map(\.id) == ["workbuddy.credits", "workbuddy.rewards"])

        let credits = usage.windows[0]
        #expect(credits.kind == .credits)
        #expect(credits.usedFraction == 1_799.5 / 6_000)
        // The paid cycle, not the trial grant that ends sooner.
        #expect(credits.resetsAt == Self.cst(2026, 12, 24, 12, 44, 13))
        #expect(!credits.reportsLength)
        #expect(!credits.isExhausted)
        #expect(credits.amounts == .init(used: 1_799.5, remaining: 4_200.5, limit: 6_000))

        let rewards = usage.windows[1]
        #expect(rewards.kind == .rewardCredits)
        #expect(rewards.usedFraction == 1_299.5 / 2_000)
        #expect(rewards.resetsAt == nil)
        // The spent grant on 3 December is passed over; the trial grant is
        // not a reward at all.
        let expiry = try #require(rewards.nextExpiry)
        #expect(expiry.at == Self.cst(2026, 12, 9, 17, 11, 10))
        #expect(expiry.amount == 600.5)
        #expect(expiry.lots == 2)
        #expect(expiry.totalAmount == 700.5)
    }

    @Test("Listings that fail cost the reset and the expiry, never the figures")
    func listingsFail() async {
        let usage = await fetch("noListings")
        #expect(usage.state == .live)
        // Typed apart: newer Swift gives up type-checking the literal inside #expect.
        let expected: [Double] = [1_799.5 / 6_000, 1_299.5 / 2_000]
        #expect(usage.windows.map(\.usedFraction) == expected)
        #expect(usage.windows.allSatisfy { $0.resetsAt == nil && $0.nextExpiry == nil })
    }

    @Test("A success whose data is not an object is unreadable, and never reaches the serializer",
          arguments: ["nullData", "stringData", "listData"])
    func dataNotAnObject(scenario: String) async {
        #expect(await fetch(scenario).state == .unavailable(.unreadableReply))
    }

    @Test("A paid listing that fails, or whose data is null, gives no reset — not the trial's end")
    func paidListingFails() async throws {
        for scenario in ["paidFails", "paidNull"] {
            let usage = await fetch(scenario)
            #expect(usage.state == .live)
            #expect(usage.windows.first?.resetsAt == nil)
            #expect(usage.windows.first?.amounts == .init(used: 1_799.5, remaining: 4_200.5, limit: 6_000))
            // The free listing still answers for the rewards.
            #expect(try #require(usage.windows.last?.nextExpiry).at == Self.cst(2026, 12, 9, 17, 11, 10))
        }
    }

    @Test("A paid listing that answers with no paid cycle lets the trial grant's end be the reset")
    func noPaidCycle() async {
        let usage = await fetch("noPaid")
        #expect(usage.windows.first?.resetsAt == Self.cst(2026, 11, 30, 23, 59, 59))
    }

    @Test("A listing longer than a page is read to its last page")
    func pages() async throws {
        WorkBuddyStub.freePages = []
        let usage = await fetch("paged")
        #expect(WorkBuddyStub.freePages == [1, 2])
        let expiry = try #require(usage.windows.last?.nextExpiry)
        #expect(expiry.at == Self.cst(2026, 12, 2, 10, 0, 0))
        #expect(expiry.amount == 7)
    }

    @Test("A listing cut short — past ten pages, or ending before its stated total — is no listing", arguments: [
        ("endless", [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]), ("shortTotal", [1, 2, 3]),
    ])
    func incompleteListing(scenario: String, pages: [Int]) async {
        WorkBuddyStub.freePages = []
        let usage = await fetch(scenario)
        #expect(WorkBuddyStub.freePages == pages)
        #expect(usage.state == .live)
        #expect(usage.windows.last?.nextExpiry == nil)
        // The paid cycle still stands: it came from its own listing.
        #expect(usage.windows.first?.resetsAt == Self.cst(2026, 12, 24, 12, 44, 13))
    }

    @Test("With no paid cycle ahead, a free grant that is not a reward gives the reset")
    func freeReset() {
        let free = WorkBuddyUsageService.Grant.read(Data(#"""
        {"Accounts":[
          {"PackageCode":"TCACA_code_007_nzdH5h4Nl0","CapacityUnit":"credits","CycleEndTime":"2026-11-27 08:00:00","CycleCapacityRemain":"5"},
          {"PackageCode":"TCACA_code_008_cfWoLwvjU4","CapacityUnit":"credits","CycleEndTime":"2026-11-30 23:59:59"},
          {"PackageCode":"TCACA_code_008_cfWoLwvjU4","CapacityUnit":"requests","CycleEndTime":"2026-11-28 23:59:59"},
          {"PackageCode":"TCACA_code_008_cfWoLwvjU4","CapacityUnit":"credits","CycleEndTime":"2026-11-30"}
        ]}
        """#.utf8))
        #expect(free?.count == 3)
        #expect(free?.map(\.endsAt) == [Self.cst(2026, 11, 27, 8, 0, 0), Self.cst(2026, 11, 30, 23, 59, 59), nil])
    }

    @Test("The session's browser's User-Agent goes with every request, and the previous version is tried next")
    func userAgent() async {
        WorkBuddyStub.agents = []
        let older = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/155.0.0.0 Safari/537.36"
        let usage = await fetch("ok", agents: [older, Self.acceptedAgent])
        #expect(usage.state == .live)
        #expect(WorkBuddyStub.agents == [older, Self.acceptedAgent])
    }

    @Test("A pasted User-Agent is the only one tried, on the next line or the same one", arguments: [
        "Cookie: _ga=1; scenario=ok\nUser-Agent: \(WorkBuddyTests.acceptedAgent)",
        "scenario=ok User-Agent: \(WorkBuddyTests.acceptedAgent)",
    ])
    func pastedAgent(pasted: String) async {
        WorkBuddyStub.agents = []
        let usage = await fetch("ok", browser: .safari, pasted: pasted, agents: ["Safari"])
        #expect(usage.state == .live)
        #expect(WorkBuddyStub.agents == [Self.acceptedAgent])
    }

    @Test("An imported session sends each request only the cookies the browser would send to www.workbuddy.cn")
    func importedSession() async throws {
        let saved = try #require(ImportedSession(browser: .chrome, cookies: [
            // Another subdomain's, shared below it: never www's.
            .init(name: "scenario", value: "expired", host: ".console.workbuddy.cn", path: "/", secure: true),
            .init(name: "scenario", value: "ok", host: ".workbuddy.cn", path: "/", secure: true),
            .init(name: "sid", value: "abc", host: "www.workbuddy.cn", path: "/billing", secure: true),
            .init(name: "leak", value: "1", host: "api.workbuddy.cn", path: "/", secure: true),
            .init(name: "page", value: "1", host: "www.workbuddy.cn", path: "/profile", secure: true),
            .init(name: "_ga", value: "1", host: ".workbuddy.cn", path: "/", secure: false),
        ]).encoded())
        WorkBuddyStub.cookies = []
        let usage = await fetch("ok", pasted: saved)
        #expect(usage.state == .live)
        #expect(usage.windows.first?.resetsAt == Self.cst(2026, 12, 24, 12, 44, 13))
        #expect(!WorkBuddyStub.cookies.isEmpty)
        #expect(WorkBuddyStub.cookies.allSatisfy { $0 == "sid=abc; scenario=ok" })
    }

    @Test("An imported session goes with its own browser's User-Agent after the default browser changes")
    func importedBrowser() async throws {
        let saved = try #require(ImportedSession(browser: .chrome, cookies: [
            .init(name: "scenario", value: "ok", host: ".workbuddy.cn", path: "/", secure: true),
        ]).encoded())
        // Imported from Chrome; Safari is the default now.
        var context = ProfileContext(provider: .workBuddy, credential: saved, serverAddress: nil)
        context.sessionBrowser = ProfileContext.sessionBrowser(saved: saved, chosen: nil, fallback: { .safari })
        WorkBuddyStub.agents = []
        let usage = await WorkBuddyUsageService.fetch(context, session: session(), userAgents: { browser in
            browser == .chrome ? [Self.acceptedAgent] : ["Safari"]
        }, desktop: Self.appClosed, now: Self.now)
        #expect(usage.state == .live)
        #expect(WorkBuddyStub.agents == [Self.acceptedAgent])
    }

    @Test("Refused under every User-Agent is an expired session", arguments: [
        ("expired", [WorkBuddyTests.acceptedAgent]), ("ok", ["Chrome/1", "Chrome/0"]),
    ])
    func refused(scenario: String, agents: [String]) async {
        #expect(await fetch(scenario, agents: agents).state == .unavailable(.sessionExpired))
    }

    @Test("A browser whose User-Agent Pulse can't build sends none, and is refused")
    func noAgent() async {
        WorkBuddyStub.agents = []
        #expect(await fetch("ok", browser: .arc, agents: []).state == .unavailable(.sessionExpired))
        #expect(WorkBuddyStub.agents == [nil])
    }

    @Test("Replies that aren't an answer", arguments: [
        ("code", ProviderUsage.Unavailability.serverError), ("html", .unreadableReply), ("rateLimited", .rateLimited),
    ])
    func failures(scenario: String, reason: ProviderUsage.Unavailability) async {
        #expect(await fetch(scenario).state == .unavailable(reason))
    }

    @Test("With the app closed, no session is asked for, not sent", arguments: [nil, "", "   ", "_ga=1; _gid=2"])
    func missingSession(header: String?) async {
        let context = ProfileContext(provider: .workBuddy, credential: header, serverAddress: nil)
        WorkBuddyStub.cookies = []
        #expect(await WorkBuddyUsageService.fetch(context, session: session(), desktop: Self.appClosed).state
            == .unavailable(.localAppClosed))
        #expect(WorkBuddyStub.cookies.isEmpty)
    }

    @Test("A summary without its packages, or with a credit package it can't read, can't be read", arguments: [
        "{}", #"{"Packages":{}}"#,
        #"{"Packages":[{"CycleTotalCapacity":"500","CycleRemainCapacity":"-1","CapacityUnit":"credits"}]}"#,
        #"{"Packages":[{"CycleTotalCapacity":"5e2","CycleRemainCapacity":"1","CapacityUnit":"credits"}]}"#,
    ])
    func unreadableSummary(json: String) {
        #expect(WorkBuddyUsageService.Summary.read(Data(json.utf8)) == nil)
    }

    @Test("No credits in the allowance draws nothing; a reward group it can't read is left out")
    func noAllowance() throws {
        let context = ProfileContext(provider: .workBuddy, credential: "x=1", serverAddress: nil)
        let empty = try #require(WorkBuddyUsageService.Summary.read(Data(
            #"{"Packages":[{"CycleTotalCapacity":"0","CycleRemainCapacity":"0","CapacityUnit":"credits"}]}"#.utf8)))
        #expect(WorkBuddyUsageService.reading(empty, reset: nil, rewardGrants: [], context: context).state
            == .unavailable(.noLimitsReported))

        let odd = try #require(WorkBuddyUsageService.Summary.read(Data(#"""
        {"Packages":[{"CycleTotalCapacity":500,"CycleRemainCapacity":"0","CapacityUnit":"credits"}],
         "CreditGroups":[{"Kind":"benefit","CapacityUnit":"credits","CycleTotalCapacity":"many"}]}
        """#.utf8)))
        let usage = WorkBuddyUsageService.reading(odd, reset: nil, rewardGrants: [], context: context)
        #expect(usage.windows.map(\.id) == ["workbuddy.credits"])
        // Nothing left of the whole allowance is spent, by WorkBuddy's figure.
        #expect(usage.windows.first?.isExhausted == true)
    }

    @Test("Every cookie but the analytics ones is kept, and the User-Agent is taken apart from them")
    func credential() {
        guard case .sessionCookie(let host, let names) = ProviderProfile.workBuddy.credential else {
            Issue.record("WorkBuddy reads a browser session")
            return
        }
        #expect(host == "workbuddy.cn")
        #expect(ProviderProfile.keep("_ga=1; sid=abc; Hm_lvt_x=2; theme=dark", cookies: names) == "sid=abc; theme=dark")
        #expect(ProviderProfile.keep("_ga=1; _gid=2", cookies: names) == nil)

        let pasted = WorkBuddyUsageService.credential(from: "Cookie: sid=abc; _ga=1\r\nuser-agent: Mozilla/5.0 (X)")
        #expect(pasted == .init(cookie: "sid=abc", userAgent: "Mozilla/5.0 (X)"))
        #expect(WorkBuddyUsageService.credential(from: "sid=abc")?.userAgent == nil)
        // A User-Agent with something in it that cannot go in a header is dropped.
        #expect(WorkBuddyUsageService.credential(from: "sid=abc User-Agent: Mozilla\u{7}")?.userAgent == nil)
    }

    @Test("An enterprise reply: the share less what is used, in either spelling; no limit draws nothing")
    func enterpriseReply() throws {
        func read(_ json: String) -> WorkBuddyUsageService.Enterprise? {
            WorkBuddyUsageService.Enterprise.read(Data(json.utf8))
        }
        let figures = try #require(read(#"{"credit":325.35,"limitNum":1000,"cycleEndTime":"2026-11-30 23:59:59"}"#))
        #expect(figures.limit == 1_000 && figures.used == 325.35)
        #expect(figures.cycleEnd == WorkBuddyUsageService.cycleEnd("2026-11-30 23:59:59"))
        #expect(read(#"{"used_num":"10","limit_num":"50"}"#) == .init(limit: 50, used: 10, cycleEnd: nil))
        #expect(read(#"{"limitNum":200}"#)?.used == 0)
        #expect(read(#"{"credit":true,"limitNum":200}"#) == nil)
        #expect(read(#"{"credit":5}"#) == nil)
        #expect(read(#"{"credit":5,"limitNum":"lots"}"#) == nil)

        let context = ProfileContext(provider: .workBuddy, credential: nil, serverAddress: nil)
        let unlimited = try #require(read(#"{"credit":5,"limitNum":-1}"#))
        #expect(unlimited.limit == nil)
        #expect(WorkBuddyUsageService.reading(unlimited, context: context, now: Self.now).state == .unavailable(.noLimitsReported))
        let over = WorkBuddyUsageService.reading(.init(limit: 100, used: 120, cycleEnd: nil), context: context, now: Self.now)
        #expect(over.windows.first?.isExhausted == true)
        #expect(over.windows.first?.amounts == .init(used: 120, remaining: 0, limit: 100))
    }

    @Test("The login file says enterprise only with an id, as the user's own regular file, and not once signed out")
    func loginFile() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "pwb-login-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appending(path: "workbuddy-desktop.info")
        func write(_ json: String) throws { try Data(json.utf8).write(to: file) }

        #expect(!WorkBuddyDesktop.isEnterprise(loginFile: file))
        try write(#"{"account":{"uid":"u1","enterpriseId":"ent-1"},"auth":"sealed"}"#)
        #expect(WorkBuddyDesktop.isEnterprise(loginFile: file))
        try write(#"{"account":{"uid":"u1","enterpriseId":"  "},"auth":"sealed"}"#)
        #expect(!WorkBuddyDesktop.isEnterprise(loginFile: file))
        try write(#"{"account":{"uid":"u1"},"auth":"sealed"}"#)
        #expect(!WorkBuddyDesktop.isEnterprise(loginFile: file))
        try write(#"{"enterpriseId":"ent-1"}"#)
        #expect(!WorkBuddyDesktop.isEnterprise(loginFile: file))

        try write(#"{"account":{"enterpriseId":"ent-1"}}"#)
        let marker = folder.appending(path: "workbuddy-desktop.info.logged-out")
        try Data().write(to: marker)
        #expect(!WorkBuddyDesktop.isEnterprise(loginFile: file))
        try FileManager.default.removeItem(at: marker)

        let link = folder.appending(path: "link.info")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: file)
        #expect(!WorkBuddyDesktop.isEnterprise(loginFile: link))
    }

    @Test("Figures are decimal strings or numbers, never booleans or negatives", arguments: [
        ("500", 500.0), (" 12.5 ", 12.5), ("-1", nil), ("1e3", nil), ("", nil),
    ] as [(String, Double?)])
    func amounts(text: String, expected: Double?) {
        #expect(WorkBuddyUsageService.amount(text) == expected)
        #expect(WorkBuddyUsageService.amount(NSNumber(value: true)) == nil)
        #expect(WorkBuddyUsageService.amount(NSNumber(value: 7)) == 7)
    }
}

/// A stand-in for the WorkBuddy app's local channel: a Unix socket and its
/// discovery file, speaking the handshake and `http.fetch` as cc-switch's
/// module describes them, and answering the billing routes with the fixtures.
///
/// **Its side of the handshake is written here, not taken from WorkBuddy**, so
/// it pins the format Pulse speaks; it does not prove WorkBuddy speaks it.
private final class FakeWorkBuddyApp: @unchecked Sendable {
    /// `enterprise`: an enterprise account, whose personal summary is empty.
    enum Mode { case signedIn, signedOut, wrongProof, enterprise }

    static let ticket = "fixture-ticket"
    let discovery: URL
    private let socketPath: String
    private let mode: Mode
    private let listener: Int32
    private let lock = NSLock()
    private var _paths: [String] = []
    private var _clientProofValid: Bool?
    private var _ticketIDMatched: Bool?
    private var _framesAfterChallenge = 0

    var paths: [String] { lock.withLock { _paths } }
    var clientProofValid: Bool? { lock.withLock { _clientProofValid } }
    var ticketIDMatched: Bool? { lock.withLock { _ticketIDMatched } }
    var framesAfterChallenge: Int { lock.withLock { _framesAfterChallenge } }

    init(_ mode: Mode) throws {
        self.mode = mode
        let name = "pwb-\(UUID().uuidString.prefix(8))"
        let folder = FileManager.default.temporaryDirectory.appending(path: name)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        discovery = folder.appending(path: "endpoint.json")
        // `sun_path` holds 104 bytes; a long temporary folder does not fit.
        let inFolder = folder.appending(path: "s.sock").path
        socketPath = inFolder.utf8.count < 100 ? inFolder : "/tmp/\(name).sock"

        listener = socket(AF_UNIX, SOCK_STREAM, 0)
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let path = Array(socketPath.utf8)
        withUnsafeMutableBytes(of: &address.sun_path) { raw in
            raw.copyBytes(from: path)
            raw[path.count] = 0
        }
        let bound = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                bind(listener, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        guard bound == 0, listen(listener, 1) == 0 else { throw CocoaError(.fileWriteUnknown) }
        let file = try JSONSerialization.data(withJSONObject: ["endpoint": socketPath, "ticket": Self.ticket])
        try file.write(to: discovery)
        Thread { [self] in serve() }.start()
    }

    func stop() {
        shutdown(listener, SHUT_RDWR)
        close(listener)
        unlink(socketPath)
        try? FileManager.default.removeItem(at: discovery.deletingLastPathComponent())
    }

    static func proof(server: Bool, endpoint: String, clientNonce: String, serverNonce: String) -> Data {
        var message = Data()
        for part in [server ? "wbipc-s" : "wbipc-c", "1", endpoint, clientNonce, serverNonce] {
            var length = UInt32(part.utf8.count).bigEndian
            message.append(Data(bytes: &length, count: 4))
            message.append(Data(part.utf8))
        }
        return Data(HMAC<SHA256>.authenticationCode(for: message, using: SymmetricKey(data: Data(ticket.utf8))))
    }

    private func serve() {
        let fd = accept(listener, nil, nil)
        guard fd >= 0 else { return }
        defer { close(fd) }
        var buffer = Data()
        func read() -> [String: Any]? {
            while true {
                if let newline = buffer.firstIndex(of: 0x0A) {
                    let line = buffer[buffer.startIndex..<newline]
                    buffer.removeSubrange(buffer.startIndex...newline)
                    return try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any]
                }
                var chunk = [UInt8](repeating: 0, count: 4_096)
                let count = Darwin.read(fd, &chunk, chunk.count)
                guard count > 0 else { return nil }
                buffer.append(contentsOf: chunk[0..<count])
            }
        }
        func write(_ frame: [String: Any]) {
            var line = (try? JSONSerialization.data(withJSONObject: frame)) ?? Data()
            line.append(0x0A)
            _ = line.withUnsafeBytes { Darwin.write(fd, $0.baseAddress, line.count) }
        }

        guard let hello = read(), let clientNonce = hello["client_nonce"] as? String else { return }
        lock.withLock { _ticketIDMatched = hello["ticket_id"] as? String == WorkBuddyDesktop.ticketID(Self.ticket) }
        let serverNonce = "fixture-server-nonce"
        let serverProof = mode == .wrongProof
            ? Data(repeating: 7, count: 32)
            : Self.proof(server: true, endpoint: socketPath, clientNonce: clientNonce, serverNonce: serverNonce)
        write(["type": "session_challenge", "server_nonce": serverNonce, "server_proof": serverProof.base64URLEncoded])
        if mode == .wrongProof {
            while read() != nil { lock.withLock { _framesAfterChallenge += 1 } }
            return
        }

        guard let prove = read() else { return }
        let expected = Self.proof(server: false, endpoint: socketPath, clientNonce: clientNonce, serverNonce: serverNonce)
        let valid = prove["client_proof"] as? String == expected.base64URLEncoded
        lock.withLock { _clientProofValid = valid }
        guard valid else {
            write(["type": "session_hello_error", "code": "E_PROOF"])
            return
        }
        write(["type": "session_hello_ack"])

        guard let getPipe = read(), getPipe["method"] as? String == "broker/GetPipe" else { return }
        write(["jsonrpc": "2.0", "id": 1,
               "result": ["channel": "ch-1", "methods": mode == .signedOut ? [] : ["http.fetch"]] as [String: Any]])

        while let call = read() {
            guard call["method"] as? String == "ch-1/http.fetch",
                  let id = call["id"] as? Int,
                  let params = call["params"] as? [String: Any],
                  let path = params["path"] as? String
            else { continue }
            lock.withLock { _paths.append(path) }
            let fixture = switch path {
            case WorkBuddyUsageService.summaryPath where mode == .enterprise: "workbuddy-summary-empty"
            case WorkBuddyUsageService.summaryPath: "workbuddy-summary"
            case WorkBuddyUsageService.enterprisePath where mode == .enterprise: "workbuddy-enterprise-usage"
            // A personal account's enterprise route refuses, in the service's words.
            case WorkBuddyUsageService.enterprisePath: "workbuddy-refused"
            case WorkBuddyUsageService.paidPath: "workbuddy-paid-packages"
            default: "workbuddy-free-packages"
            }
            // A notification in between, which the reader passes over.
            write(["jsonrpc": "2.0", "method": "ch-1/event", "params": [:] as [String: Any]])
            write(["jsonrpc": "2.0", "id": id, "result": [
                "status": 200, "body_b64": Data(WorkBuddyTests.text(fixture).utf8).base64EncodedString(),
            ] as [String: Any]])
        }
    }
}

/// WorkBuddy read through its running desktop app, and the session after it.
/// Nested in the serialized WorkBuddy suite: both drive `WorkBuddyStub`'s
/// shared records, and run side by side they read each other's requests.
extension WorkBuddyTests {
@Suite("WorkBuddy desktop app")
struct DesktopTests {
    private func session() -> URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [WorkBuddyStub.self]
        return URLSession(configuration: configuration)
    }

    private func fetch(_ app: FakeWorkBuddyApp?, cookie: String? = nil,
                       source: UsageSource = .automatic, enterprise: Bool = false) async -> ProviderUsage {
        var context = ProfileContext(provider: .workBuddy, credential: cookie, serverAddress: nil)
        context.sessionBrowser = .chrome
        context.source = source
        let discovery = app?.discovery ?? URL(fileURLWithPath: "/nonexistent/pulse/endpoint.json")
        return await WorkBuddyUsageService.fetch(context, session: session(),
                                                 userAgents: { _ in [WorkBuddyTests.acceptedAgent] },
                                                 desktop: { await WorkBuddyDesktop.open(discovery: discovery, timeout: 5) },
                                                 enterprise: { enterprise },
                                                 now: WorkBuddyTests.now)
    }

    @Test("The running app answers with its own sign-in, with no browser session at all")
    func app() async throws {
        let app = try FakeWorkBuddyApp(.signedIn)
        defer { app.stop() }
        let usage = await fetch(app)

        #expect(usage.state == .live)
        #expect(usage.origin == .desktopSession)
        #expect(usage.plan == "标准版")
        #expect(usage.windows.map(\.id) == ["workbuddy.credits", "workbuddy.rewards"])
        #expect(usage.windows.first?.amounts == .init(used: 1_799.5, remaining: 4_200.5, limit: 6_000))
        #expect(usage.windows.first?.resetsAt != nil)
        #expect(usage.windows.last?.nextExpiry?.amount == 600.5)
        #expect(app.paths == [WorkBuddyUsageService.summaryPath, WorkBuddyUsageService.paidPath,
                              WorkBuddyUsageService.freePath])
        #expect(app.ticketIDMatched == true)
        #expect(app.clientProofValid == true)
    }

    @Test("An app that cannot prove it holds the ticket is sent nothing more, and the session is read")
    func wrongProof() async throws {
        let app = try FakeWorkBuddyApp(.wrongProof)
        defer { app.stop() }
        let usage = await fetch(app, cookie: "scenario=ok")

        #expect(usage.state == .live)
        #expect(usage.origin == .webSession)
        #expect(usage.attempts.first == .init(route: .desktopSession, state: .unavailable(.serverError)))
        #expect(app.framesAfterChallenge == 0)
    }

    @Test("A signed-out app with no session to fall back on asks for the app's sign-in")
    func signedOut() async throws {
        let app = try FakeWorkBuddyApp(.signedOut)
        defer { app.stop() }
        let usage = await fetch(app)

        #expect(usage.state == .unavailable(.localLoginMissing))
        #expect(usage.attempts == [.init(route: .desktopSession, state: .unavailable(.localLoginMissing))])
        #expect(app.paths.isEmpty)
    }

    @Test("A closed app leaves no trace: the session is read, or the app or a session asked for")
    func closed() async {
        let usage = await fetch(nil, cookie: "scenario=ok")
        #expect(usage.state == .live)
        #expect(usage.attempts.map(\.route) == [.webSession])
        let none = await fetch(nil)
        #expect(none.state == .unavailable(.localAppClosed))
        #expect(none.attempts.isEmpty)
    }

    @Test("Pinned to the app, the session is never sent, and a closed app asks for the app")
    func pinnedToApp() async throws {
        WorkBuddyStub.cookies = []
        let closed = await fetch(nil, cookie: "scenario=ok", source: .desktopApp)
        #expect(closed.state == .unavailable(.localAppNotRunning))
        #expect(closed.attempts.map(\.route) == [.desktopSession])
        #expect(WorkBuddyStub.cookies.isEmpty)
        #expect(ConnectionRemedy.forReason(.localAppNotRunning, account: AccountKey(.workBuddy)) == .openApp("WorkBuddy"))

        let signedOut = try FakeWorkBuddyApp(.signedOut)
        defer { signedOut.stop() }
        #expect(await fetch(signedOut, cookie: "scenario=ok", source: .desktopApp).state
            == .unavailable(.localLoginMissing))
        #expect(WorkBuddyStub.cookies.isEmpty)

        let app = try FakeWorkBuddyApp(.signedIn)
        defer { app.stop() }
        let usage = await fetch(app, source: .desktopApp)
        #expect(usage.state == .live)
        #expect(usage.origin == .desktopSession)
    }

    @Test("Pinned to the browser session, the app is never asked")
    func pinnedToSession() async throws {
        let app = try FakeWorkBuddyApp(.signedIn)
        defer { app.stop() }
        let usage = await fetch(app, cookie: "scenario=ok", source: .browserSession)
        #expect(usage.state == .live)
        #expect(usage.origin == .webSession)
        #expect(app.ticketIDMatched == nil, "the app was connected to")
        #expect(await fetch(app, source: .browserSession).state == .unavailable(.sessionMissing))
    }

    @Test("An enterprise account is read from its own route, named by the login file or found after an empty summary")
    func enterprise() async throws {
        let app = try FakeWorkBuddyApp(.enterprise)
        defer { app.stop() }
        let named = await fetch(app, enterprise: true)
        #expect(named.state == .live)
        #expect(named.origin == .desktopSession)
        #expect(named.windows.map(\.id) == ["workbuddy.enterprise"])
        let amounts = try #require(named.windows.first?.amounts)
        #expect(amounts.limit == 1_000 && amounts.used == 325.35 && abs((amounts.remaining ?? 0) - 674.65) < 0.001)
        #expect(app.paths == [WorkBuddyUsageService.enterprisePath])

        let unnamed = try FakeWorkBuddyApp(.enterprise)
        defer { unnamed.stop() }
        let found = await fetch(unnamed)
        #expect(found.windows.map(\.id) == ["workbuddy.enterprise"])
        #expect(unnamed.paths == [WorkBuddyUsageService.summaryPath, WorkBuddyUsageService.enterprisePath])
    }

    @Test("A personal account with credits never asks the enterprise route")
    func personalNeverAsksEnterprise() async throws {
        let app = try FakeWorkBuddyApp(.signedIn)
        defer { app.stop() }
        _ = await fetch(app)
        #expect(!app.paths.contains(WorkBuddyUsageService.enterprisePath))
    }

    @Test("Only the billing reads are ever sent through the app")
    func onlyBillingReads() async throws {
        let app = try FakeWorkBuddyApp(.signedIn)
        defer { app.stop() }
        guard case .success(let connection) = await WorkBuddyDesktop.open(discovery: app.discovery, timeout: 5) else {
            Issue.record("The fake app did not accept the connection")
            return
        }
        defer { connection.close() }
        let refused = await connection.post("/v2/billing/meter/daily-checkin", body: Data("{}".utf8))
        #expect(refused == .failure(.failed(.unreadableReply)))
        let summary = await connection.post(WorkBuddyUsageService.summaryPath, body: Data("{}".utf8))
        #expect((try? summary.get()) != nil)
        #expect(app.paths == [WorkBuddyUsageService.summaryPath])
    }

    @Test("A discovery file that is a link, or missing, is the app not running")
    func discovery() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "pwb-link-\(UUID().uuidString.prefix(8))")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let real = folder.appending(path: "real.json")
        try Data(#"{"endpoint":"/tmp/x.sock","ticket":"t"}"#.utf8).write(to: real)
        let link = folder.appending(path: "endpoint.json")
        try FileManager.default.createSymbolicLink(at: link, withDestinationURL: real)

        #expect(WorkBuddyDesktop.readDiscovery(real).map(\.endpoint) == .success("/tmp/x.sock"))
        #expect(WorkBuddyDesktop.readDiscovery(link).map(\.endpoint) == .failure(.notRunning))
        #expect(WorkBuddyDesktop.readDiscovery(folder.appending(path: "none.json")).map(\.endpoint) == .failure(.notRunning))
    }
}
}

/// The User-Agents Pulse rebuilds from a browser's installed version.
@Suite("Browser User-Agent")
struct BrowserUserAgentTests {
    @Test("Chrome and Edge in their reduced shape, with the previous major version next")
    func chromium() {
        let chrome = BrowserUserAgent.candidates(for: .chrome) { _ in "154.0.7444.60" }
        #expect(chrome == [
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/154.0.0.0 Safari/537.36",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/153.0.0.0 Safari/537.36",
        ])
        let edge = BrowserUserAgent.candidates(for: .edge) { _ in "154.0.3595.53" }
        #expect(edge.first == "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/154.0.0.0 Safari/537.36 Edg/154.0.0.0")
    }

    @Test("Safari and Firefox in theirs")
    func others() {
        #expect(BrowserUserAgent.candidates(for: .safari) { _ in "26.1" } == [
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.1 Safari/605.1.15",
        ])
        #expect(BrowserUserAgent.candidates(for: .firefox) { _ in "145.0.1" } == [
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:145.0) Gecko/20100101 Firefox/145.0",
        ])
    }

    @Test("No version, a version that isn't one, or a browser built on an unnamed Chromium gives none")
    func none() {
        #expect(BrowserUserAgent.candidates(for: .chrome) { _ in nil }.isEmpty)
        #expect(BrowserUserAgent.candidates(for: .chrome) { _ in "154\r\nX: 1" }.isEmpty)
        #expect(BrowserUserAgent.candidates(for: .brave) { _ in "1.84.132" }.isEmpty)
        #expect(BrowserUserAgent.candidates(for: .arc) { _ in "1.120.0" }.isEmpty)
    }
}
