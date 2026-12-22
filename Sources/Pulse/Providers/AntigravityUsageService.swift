// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Antigravity's limits, read from a language server running on this Mac.
///
/// There is no account endpoint to ask and no stored login to borrow:
/// Antigravity starts a `language_server` process of its own and talks to it
/// over the loopback interface (HTTPS until 2.42, plain HTTP since), and that
/// process is the only thing that knows the quota. So these figures exist
/// **only while something of Antigravity's is running** — which is what
/// `.antigravityNotRunning` says, rather than dressing it up as a failure.
///
/// Three things have to be found, and not one of them can be assumed:
/// - **the process**, which lives inside an app bundle rather than on `PATH`;
/// - **the port**, because the server is started with `--https_server_port 0`,
///   meaning "take any free one" — it is a different port on every launch, so
///   anything hardcoded is wrong by the next restart;
/// - **the CSRF token**, a per-launch UUID passed on the command line, or
///   since Antigravity 2.34 in the environment as
///   `ANTIGRAVITY_SERVER_CSRF_TOKEN`. Without it the server answers
///   `unauthenticated`, and it is the reason this can only ever read the
///   quota of the Antigravity running as this same user.
///
/// **More than one process can match, and most of them are the wrong one.**
/// Antigravity IDE runs two language servers and only one answers; the other
/// refuses this RPC outright. Taking the first match and giving up if it did
/// not work was a real fault — measured, the one that answers was second.
/// Every candidate is tried, and every port each of them listens on.
///
/// **The `agy` CLI is the second route**, asked only when no language server
/// produced figures: `agy -p "/usage"` answers the same quota from the CLI's
/// own login with no editor open. See `AntigravityCLIUsage.swift`.
struct AntigravityUsageService: Sendable {
    /// The RPCs this uses. Antigravity is built on Codeium's language server,
    /// hence the `exa.` package and the `x-codeium-` header.
    ///
    /// Those two are all there is: of the 306 methods the server exposes, not
    /// one has "usage" or "credit" in its name, and nothing on disk carries a
    /// token count either. So Antigravity can say how much of a quota is left
    /// and what the plan is called, and nothing more.
    private static let quotaMethod = "exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary"
    private static let statusMethod = "exa.language_server_pb.LanguageServerService/GetUserStatus"
    private static let csrfHeader = "x-codeium-csrf-token"

    /// Automatically the language server goes first: it is local and fast,
    /// and it belongs to the account the open editor is using. The CLI starts
    /// a process that makes a network request, so it is asked only when the
    /// server produced no figures.
    func fetch(source: UsageSource) async -> ProviderUsage {
        switch source {
        case .desktopApp:
            return await languageServer().recording(.languageServer)
        case .tooling:
            guard let binary = Self.locateCLI() else {
                return ProviderUsage.unavailable(.antigravity, reason: .antigravityCLIMissing)
                    .recording(.antigravityCLI)
            }
            return Self.cliOnly(await Self.askCLI(binary))
        // `.endpoint` and the key, session and login routes are never
        // offered (`UsageSource.options(for:)`); `source(for:)` reads a value
        // stored before that as automatic.
        case .automatic, .endpoint, .apiKey, .browserSession, .savedLogin, .pulseSignIn:
            let server = await languageServer().recording(.languageServer)
            guard !server.reportsSomething, let binary = Self.locateCLI() else { return server }
            return Self.weigh(server: server, cli: await Self.askCLI(binary))
        }
    }

    private func languageServer() async -> ProviderUsage {
        let servers = Self.locateServers()
        guard !servers.isEmpty else {
            return .unavailable(.antigravity, reason: .antigravityNotRunning)
        }

        // An answer with no limits in it is a real answer, but not a reason to
        // stop: with two servers up it is what the wrong one says. Held, and
        // reported only if nothing better turns up.
        var answeredEmpty = false
        // A server that refused this RPC is still Antigravity running;
        // `.unreachable` would say otherwise, and notifications count it as a
        // failure while `.antigravityNotRunning` is not.
        var somethingAnswered = false

        for server in servers {
            // A server listens on more than one port and only one of them
            // speaks this. Which is which isn't advertised, so they are tried,
            // each in both schemes.
            for port in server.ports {
                for scheme in Scheme.allCases {
                    switch await Self.ask(scheme, port: port, token: server.token) {
                    case .success(let windows) where !windows.isEmpty:
                        return ProviderUsage(
                            account: AccountKey(.antigravity),
                            windows: windows,
                            observedAt: ProviderInputs.current.now(),
                            state: .live,
                            // A second call, because the quota reply doesn't name
                            // the plan. Its absence is not worth failing over.
                            plan: await Self.plan(scheme, port: port, token: server.token),
                            // Antigravity reports a monthly credit *allowance*,
                            // never a balance; here it would read as what is left.
                            creditBalance: nil
                        )
                    case .success:
                        answeredEmpty = true
                        somethingAnswered = true
                    case .failure(.wrongPort):
                        continue
                    case .failure(.refused):
                        // The other of Antigravity IDE's two servers answers 401 to
                        // this RPC: this process saying "not me", not the account
                        // being refused.
                        somethingAnswered = true
                        continue
                    case .failure(.unreadable):
                        // A 200 whose body would not decode. Not a reason to stop,
                        // or the server that would have answered is never asked.
                        somethingAnswered = true
                        continue
                    }
                }
            }
        }

        if answeredEmpty { return .unavailable(.antigravity, reason: .noLimitsReported) }
        // Neither is a fault to notify about. `.unreadableReply` was tried
        // first and kept the failure banner firing about an open app: the
        // reason must be one `AlertMemory.isFailure` spares.
        return .unavailable(
            .antigravity,
            reason: somethingAnswered ? .antigravityNotAnswering : .antigravityNotRunning
        )
    }

    /// Which Antigravity a language server belongs to, in the order they are
    /// asked.
    ///
    /// The app first. Both were measured to answer the same
    /// `RetrieveUserQuotaSummary` payload — the same two groups, the same
    /// weekly and five-hour buckets, the same reset times — so this ordering
    /// costs nothing when only one is running and settles it when both are.
    /// The app is the product these limits belong to; the IDE is an extension
    /// carrying a copy of the same server.
    private enum Origin: CaseIterable {
        case app
        case ide

        /// The **bundle**, never the executable's name: `language_server` is
        /// Codeium's binary and its other editors ship the same one. The
        /// slashes keep `/Antigravity.app/` from matching `/Antigravity IDE.app/`.
        var pathFragment: String {
            switch self {
            case .app: "/Antigravity.app/"
            case .ide: "/Antigravity IDE.app/"
            }
        }
    }

    private struct Server {
        let ports: [Int]
        let token: String
    }

    /// Every language server on this Mac that might be able to answer, best
    /// first. A process listening on nothing is dropped here rather than
    /// tried and left to time out.
    private static func locateServers() -> [Server] {
        languageServerProcesses().compactMap { candidate in
            let ports = listeningPorts(of: candidate.pid)
            return ports.isEmpty ? nil : Server(ports: ports, token: candidate.token)
        }
    }

    /// Every matching process's pid and CSRF token, in `Origin` order.
    private static func languageServerProcesses() -> [(pid: Int32, token: String)] {
        guard let listing = run("/bin/ps", ["-axww", "-o", "pid=,command="]) else { return [] }

        let lines = listing.split(separator: "\n").filter { $0.contains("/language_server") }

        return Origin.allCases.flatMap { origin in
            lines
                .filter { $0.contains(origin.pathFragment) }
                .compactMap { line in
                    // Splitting on spaces survives a bundle path that has one
                    // in it: the pid is still the first field, and the token is
                    // still whatever follows the flag.
                    let fields = line.split(separator: " ", omittingEmptySubsequences: true)
                    guard let pid = fields.first.flatMap({ Int32($0) }) else { return nil }

                    if let flag = fields.firstIndex(of: "--csrf_token"),
                       fields.index(after: flag) < fields.endIndex {
                        return (pid, String(fields[fields.index(after: flag)]))
                    }
                    // Antigravity 2.34 stopped putting the token on the
                    // command line and passes it in the environment (#116).
                    guard
                        let arguments = processArguments(of: pid),
                        let token = environmentValue(environmentToken, inProcessArguments: arguments)
                    else { return nil }
                    return (pid, token)
                }
        }
    }

    /// Where Antigravity 2.34 and later pass the CSRF token instead of
    /// `--csrf_token`.
    private static let environmentToken = "ANTIGRAVITY_SERVER_CSRF_TOKEN"

    /// The process's `KERN_PROCARGS2` record: its arguments and the
    /// environment it was started with. Readable only for this user's own
    /// processes, which the language server is.
    private static func processArguments(of pid: Int32) -> [UInt8]? {
        var limit: Int32 = 0
        var size = MemoryLayout<Int32>.size
        var name: [Int32] = [CTL_KERN, KERN_ARGMAX]
        guard sysctl(&name, 2, &limit, &size, nil, 0) == 0, limit > 0 else { return nil }

        var buffer = [UInt8](repeating: 0, count: Int(limit))
        size = buffer.count
        name = [CTL_KERN, KERN_PROCARGS2, pid]
        guard sysctl(&name, 3, &buffer, &size, nil, 0) == 0 else { return nil }
        return Array(buffer.prefix(size))
    }

    /// The value of `name` in a `KERN_PROCARGS2` record, or nil when it is
    /// absent or empty.
    ///
    /// The record is `argc`, the executable's path, NUL padding, `argc`
    /// arguments, then the environment up to an empty string; every string is
    /// NUL-terminated. Only the one variable is taken; the rest of the
    /// environment is not kept.
    static func environmentValue(_ name: String, inProcessArguments record: [UInt8]) -> String? {
        guard record.count > 4 else { return nil }
        let argc = record.withUnsafeBytes { Int($0.loadUnaligned(as: Int32.self)) }
        var index = 4

        func skipString() {
            while index < record.count, record[index] != 0 { index += 1 }
            index += 1
        }

        skipString()  // the executable's path
        while index < record.count, record[index] == 0 { index += 1 }
        for _ in 0..<max(argc, 0) where index < record.count { skipString() }

        let prefix = Array((name + "=").utf8)
        while index < record.count, record[index] != 0 {
            let start = index
            while index < record.count, record[index] != 0 { index += 1 }
            let entry = record[start..<index]
            if entry.starts(with: prefix) {
                let value = String(decoding: entry.dropFirst(prefix.count), as: UTF8.self)
                return value.isEmpty ? nil : value
            }
            index += 1
        }
        return nil
    }

    /// `-F n` asks `lsof` for just the names, one per line, which is far
    /// steadier to read than its columns.
    private static func listeningPorts(of pid: Int32) -> [Int] {
        guard let listing = run(
            "/usr/sbin/lsof",
            ["-nP", "-a", "-p", "\(pid)", "-iTCP", "-sTCP:LISTEN", "-F", "n"]
        ) else { return [] }

        return listing
            .split(separator: "\n")
            .compactMap { line in
                guard line.hasPrefix("n") else { return nil }
                return line.split(separator: ":").last.flatMap { Int($0) }
            }
    }

    private static func run(_ path: String, _ arguments: [String]) -> String? {
        if let processes = ProviderInputs.current.processes {
            guard case .success(let data) = processes.run(URL(fileURLWithPath: path).lastPathComponent,
                                                          arguments, ceiling: .max) else { return nil }
            return String(data: data, encoding: .utf8)
        }
        let process = Process()
        process.executableURL = URL(fileURLWithPath: path)
        process.arguments = arguments

        let pipe = Pipe()
        process.standardOutput = pipe
        process.standardError = FileHandle.nullDevice

        do {
            try process.run()
        } catch {
            return nil
        }

        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return String(data: data, encoding: .utf8)
    }

    private enum Failure: Error {
        /// This port answered, but not with this service — try the next one.
        case wrongPort
        case refused
        case unreadable

        /// Unused: `languageServer()` picks the terminal reason itself, since
        /// none of these means the same after every candidate was tried.
        var unavailability: ProviderUsage.Unavailability {
            switch self {
            case .wrongPort, .refused: .antigravityNotRunning
            case .unreadable: .unreadableReply
            }
        }
    }

    /// How a port is spoken to, in the order tried. Until 2.42 the quota
    /// answered over HTTPS; Antigravity 2.42 answers it only on the server's
    /// plain-HTTP port and no longer completes a TLS handshake on any (#142;
    /// measured 2026-12-21 with Antigravity.app 2.42.0, against 2.41.1 on the
    /// same Mac). Loopback only, so nothing crosses the network either way.
    enum Scheme: String, CaseIterable {
        case https
        case http
    }

    private static func ask(_ scheme: Scheme, port: Int, token: String) async -> Result<[UsageWindow], Failure> {
        switch await post(quotaMethod, scheme: scheme, port: port, token: token) {
        case .failure(let failure):
            return .failure(failure)
        case .success(let data):
            guard let reply = try? JSONDecoder().decode(Reply.self, from: data) else {
                return .failure(.unreadable)
            }
            let limits = windows(from: reply)
            if !limits.isEmpty { ProviderInputs.current.desktopQuota?(data) }
            return .success(limits)
        }
    }

    /// The plan's name — "Pro", "Ultra".
    ///
    /// `GetUserStatus` answers with a good deal more than this, the account's
    /// name and email address among it. Only the plan's names are decoded:
    /// the rest is the user's, not ours, and nothing here has any use for it.
    private static func plan(_ scheme: Scheme, port: Int, token: String) async -> String? {
        guard case .success(let data) = await post(statusMethod, scheme: scheme, port: port, token: token) else { return nil }
        return plan(from: data)
    }

    /// **`userTier` first.** It is the Google AI subscription
    /// (`g1-ultra-lite-tier`, "Google AI Ultra"); `planInfo.planName` is the
    /// Codeium plan underneath, and it said "Pro" for an account upgraded to
    /// Ultra (measured 2026-12-04, Antigravity 2.37). The "Google AI" before
    /// the tier is dropped: the card already says whose plan it is. An account
    /// Antigravity could not match to a subscription has an empty `userTier`,
    /// and then the Codeium name is all there is.
    static func plan(from data: Data) -> String? {
        guard let status = (try? JSONDecoder().decode(StatusReply.self, from: data))?.userStatus else { return nil }
        let trimmed: (String?) -> String? = { name in
            guard let name = name?.trimmingCharacters(in: .whitespaces), !name.isEmpty else { return nil }
            for prefix in ["Google AI ", "Google One AI "] where name.count > prefix.count && name.hasPrefix(prefix) {
                return String(name.dropFirst(prefix.count))
            }
            return name
        }
        return trimmed(status.userTier?.name) ?? trimmed(status.planStatus?.planInfo?.planName)
    }

    private static func post(_ method: String, scheme: Scheme, port: Int, token: String) async -> Result<Data, Failure> {
        guard let url = URL(string: "\(scheme.rawValue)://127.0.0.1:\(port)/\(method)") else {
            return .failure(.wrongPort)
        }

        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue(token, forHTTPHeaderField: csrfHeader)
        request.httpBody = Data("{}".utf8)
        request.timeoutInterval = 6

        // Never through a proxy. Plain HTTP to 127.0.0.1 is sent to one that
        // is set explicitly, where HTTPS was not (measured 2026-12-21), and
        // a proxy cannot reach this Mac's own server.
        let configuration = URLSessionConfiguration.ephemeral
        configuration.connectionProxyDictionary = [:]
        let session = URLSession(
            configuration: configuration,
            delegate: LoopbackTrust(),
            delegateQueue: nil
        )
        defer { session.finishTasksAndInvalidate() }

        guard let (data, response) = try? await session.recordedData(for: request) else {
            return .failure(.wrongPort)
        }

        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 401, 403: return .failure(.refused)
        default: return .failure(.wrongPort)
        }

        return .success(data)
    }

    /// Internal so a test can hold a captured payload against this and
    /// `windows(from:)`; do not tidy them back to `private`.
    struct Reply: Decodable {
        struct Bucket: Decodable {
            let bucketId: String?
            let window: String?
            let remainingFraction: Double?
            let resetTime: String?
        }

        struct Group: Decodable {
            let displayName: String?
            let buckets: [Bucket]?
        }

        struct Response: Decodable {
            let groups: [Group]?
        }

        let response: Response?
    }

    private struct StatusReply: Decodable {
        struct PlanInfo: Decodable { let planName: String? }
        struct PlanStatus: Decodable { let planInfo: PlanInfo? }
        struct UserTier: Decodable { let name: String? }
        struct UserStatus: Decodable {
            let planStatus: PlanStatus?
            let userTier: UserTier?
        }

        let userStatus: UserStatus?
    }

    static func windows(from reply: Reply) -> [UsageWindow] {
        (reply.response?.groups ?? []).flatMap { group -> [UsageWindow] in
            let scope = modelGroup(group.displayName)

            return (group.buckets ?? [])
                .compactMap { window(from: $0, scope: scope) }
                // Shortest window first: the one about to bite comes first.
                .sorted { $0.windowSeconds < $1.windowSeconds }
        }
    }

    private static func window(from bucket: Reply.Bucket, scope: String?) -> UsageWindow? {
        guard
            let id = bucket.bucketId,
            let remaining = bucket.remainingFraction,
            let (kind, seconds) = length(of: bucket.window)
        else { return nil }

        // Antigravity reports what is *left*; everything downstream is in
        // terms of what is gone.
        let used = min(max(1 - remaining, 0), 1)

        return UsageWindow(
            id: id,
            kind: kind,
            scope: scope,
            usedFraction: used,
            windowSeconds: seconds,
            resetsAt: bucket.resetTime.flatMap(Self.date(from:)),
            isExhausted: remaining <= 0
        )
    }

    /// A bucket whose window can't be read is left out rather than guessed at.
    /// `5h` and `weekly` are what the server sends today; the numbered forms
    /// are there so a new window length is understood rather than dropped.
    private static func length(of window: String?) -> (UsageWindow.Kind, Int)? {
        guard let window = window?.lowercased() else { return nil }

        switch window {
        case "5h": return (.fiveHour, 5 * 3_600)
        case "weekly": return (.weekly, 7 * 86_400)
        case "daily": return (.other(seconds: 86_400), 86_400)
        case "monthly": return (.other(seconds: 30 * 86_400), 30 * 86_400)
        default: break
        }

        guard let unit = window.last, let count = Int(window.dropLast()), count > 0 else { return nil }

        switch unit {
        case "h": return count == 5 ? (.fiveHour, 5 * 3_600) : (.other(seconds: count * 3_600), count * 3_600)
        case "d":
            let seconds = count * 86_400
            return count == 7 ? (.weekly, seconds) : (.other(seconds: seconds), seconds)
        default: return nil
        }
    }

    /// "Gemini Models" → "Gemini". The group's name is what the limit is
    /// scoped to, and it is shown after the window's own name — "5-hour limit ·
    /// Gemini" — where the trailing "models" is a word the row can't spare.
    private static func modelGroup(_ name: String?) -> String? {
        guard let name = name?.trimmingCharacters(in: .whitespaces), !name.isEmpty else { return nil }

        let words = name.split(separator: " ")
        guard words.count > 1, words.last?.lowercased() == "models" else { return name }
        return words.dropLast().joined(separator: " ")
    }

    /// Built per call rather than kept as a shared instance: `ISO8601DateFormatter`
    /// is not `Sendable`, and this parses at most a handful of stamps a refresh.
    private static func date(from text: String) -> Date? {
        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime]
        return formatter.date(from: text)
    }
}

/// Trusts the language server's certificate, and nothing else.
///
/// It signs its own. The exception is held to the loopback address; any other
/// host gets the default handling.
private final class LoopbackTrust: NSObject, URLSessionDelegate, Sendable {
    func urlSession(
        _ session: URLSession,
        didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping @Sendable (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        guard
            challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust,
            challenge.protectionSpace.host == "127.0.0.1",
            let trust = challenge.protectionSpace.serverTrust
        else {
            return completionHandler(.performDefaultHandling, nil)
        }

        completionHandler(.useCredential, URLCredential(trust: trust))
    }
}
