// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit

/// Antigravity's limits as its CLI, `agy`, reports them.
///
/// `agy -p "/usage" --output-format json` answers the read-only `/usage`
/// command without starting an agent turn, spending quota or leaving a
/// conversation, and `command.data` carries the same groups and buckets as the
/// language server's `RetrieveUserQuotaSummary`, in snake case. Measured on
/// 2026-10-14 with `agy` 1.3.5; see
/// [Docs/providers/antigravity.md](../../Docs/providers/antigravity.md).
/// Pulse reads only the program's standard output, never the CLI's credentials.
extension AntigravityUsageService {
    enum CLIAnswer: Equatable {
        /// Limits, already inverted into what is gone.
        case windows([UsageWindow])
        case noLimits
        /// It ran and did not answer. The reason is for the diagnostics.
        case failed(ProviderUsage.Unavailability)
        /// Not asked: missing (`.antigravityCLIMissing`) or too old
        /// (`.antigravityCLIOutdated`, see `cliMinimumVersion`).
        case notAsked(ProviderUsage.Unavailability)
    }

    /// **Older versions must not be asked.** Before 1.1.11 a slash command in
    /// print mode fell through as prompt text, so `-p "/usage"` was *sent to
    /// the model*, spending quota and leaving a conversation on every refresh.
    /// Pulse sends nothing on the user's behalf, so an unreadable version counts
    /// as too old.
    static let cliMinimumVersion = [1, 1, 11]

    /// `--log-file /dev/null`: each run otherwise repoints `cli.log` away from
    /// the log of the user's own session.
    static let cliArguments = ["--log-file", "/dev/null", "-p", "/usage", "--output-format", "json"]

    /// Measured 8.5 seconds, mostly the CLI's own network eligibility check.
    private static let cliDeadline: TimeInterval = 30
    private static let versionDeadline: TimeInterval = 10
    private static let cliOutputCeiling = 512 * 1024

    /// Only `agy` is looked for: `antigravity` is the editor's own, different
    /// command.
    ///
    /// **Then the copies Gemini.app keeps**: it carries Antigravity with no
    /// language server, so someone with only Gemini.app has only its CLI
    /// (#106). Last, so a deliberately installed CLI is asked first.
    static func locateCLI(home: String = ProviderInputs.current.home(),
                          geminiApp: URL? = installedGeminiApp(),
                          isExecutable: (String) -> Bool = FileManager.default.isExecutableFile(atPath:)) -> URL? {
        if let processes = ProviderInputs.current.processes { return processes.find("agy") }
        return CommandLocator.locate("agy") ?? geminiAppCLI(home: home, app: geminiApp, isExecutable: isExecutable)
    }

    /// `~/.gemini/bin/agy` first: Gemini.app's updater keeps it current, but
    /// only once the updater has run (#129). The in-app
    /// `Contents/Helpers/agy` is always there but as old as the app (measured
    /// 2026-11-27: 1.5.5 against 1.5.10; both answered `/usage`).
    static func geminiAppCLI(home: String, app: URL?, isExecutable: (String) -> Bool) -> URL? {
        let bundle = app ?? URL(fileURLWithPath: "/Applications/Gemini.app")
        return ["\(home)/.gemini/bin/agy", bundle.appendingPathComponent("Contents/Helpers/agy").path]
            .first(where: isExecutable)
            .map { URL(fileURLWithPath: $0) }
    }

    /// Launch Services finds it by bundle id (checked on Gemini.app 1.147).
    static func installedGeminiApp() -> URL? {
        if ProviderInputs.current.processes != nil { return nil }
        return NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.google.GeminiMacOS")
    }

    /// - Parameter offline: whether macOS reports no route out at all.
    static func askCLI(_ binary: URL, offline: Bool = ProviderInputs.current.processes == nil && NetworkPath.isOffline) async -> CLIAnswer {
        // **Not without a network** (#134): `agy` takes a failed token renewal
        // for a missing login and starts signing in, so a Mac woken before
        // Wi-Fi rejoined got Google's page on every refresh. The reading
        // returns with the route (`NetworkPath.returned`).
        guard !offline else { return .failed(.unreachable) }

        let environment = cliEnvironment(
            binary: binary, inherited: BoundedProcess.inheritedEnvironment,
            openerFolder: ProviderInputs.current.processes == nil ? browserlessOpener() : nil)

        switch await BoundedProcess.run(
            binary, ["--version"],
            environment: environment,
            deadline: versionDeadline,
            outputCeiling: 4 * 1024
        ) {
        case .success(let printed) where answersUsageItself(version: String(decoding: printed, as: UTF8.self)):
            break
        case .failure(.couldNotStart):
            return .notAsked(.antigravityCLIMissing)
        default:
            return .notAsked(.antigravityCLIOutdated)
        }

        switch await BoundedProcess.run(
            binary, cliArguments,
            environment: environment,
            // An empty folder: the CLI looks for project files around its cwd.
            currentDirectory: FileManager.default.temporaryDirectory,
            deadline: cliDeadline,
            outputCeiling: cliOutputCeiling
        ) {
        case .success(let data): return cliAnswer(from: data)
        case .failure(.couldNotStart): return .notAsked(.antigravityCLIMissing)
        case .failure(.timedOut): return .failed(.unreachable)
        // A failed run exits 1 with `status: "ERROR"`, unreliable on network vs login.
        case .failure(.exited): return .failed(.unreadableReply)
        }
    }

    /// **A background read never opens a browser** (#134). When `agy` thinks it
    /// is signed out, print mode runs `open` on Google's sign-in address, found
    /// on `PATH` (measured with `agy` 1.5.20 in a sandbox; `BROWSER` is not
    /// read). A leading folder whose `open` does nothing makes the run fail as
    /// signed out silently.
    static func cliEnvironment(binary: URL, inherited: [String: String], openerFolder: URL?) -> [String: String] {
        var environment = BoundedProcess.environment(leading: binary, over: inherited)
        if let folder = openerFolder?.path, let path = environment["PATH"] {
            environment["PATH"] = folder + ":" + path
        }
        return environment
    }

    /// Nil if unwritable (`agy` then runs as before). Rewritten on need: macOS
    /// clears old temporary files.
    static func browserlessOpener(in base: URL = FileManager.default.temporaryDirectory) -> URL? {
        let folder = base.appendingPathComponent("Pulse-agy-opener", isDirectory: true)
        let opener = folder.appendingPathComponent("open")
        let script = Data("#!/bin/sh\n# Pulse runs agy in the background; it opens nothing (#134).\nexit 0\n".utf8)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            if (try? Data(contentsOf: opener)) != script { try script.write(to: opener, options: .atomic) }
            try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: opener.path)
            return folder
        } catch {
            return nil
        }
    }

    static func answersUsageItself(version printed: String) -> Bool {
        let text = printed.trimmingCharacters(in: .whitespacesAndNewlines)
        // "1.3.5", possibly with a suffix such as "-beta" on the last part.
        let parts = text.split(separator: ".").map { part in Int(part.prefix { $0.isNumber }) }
        guard parts.count >= 2, !parts.contains(nil) else { return false }

        let numbers = parts.compactMap { $0 }
        for (index, minimum) in cliMinimumVersion.enumerated() {
            let value = index < numbers.count ? numbers[index] : 0
            if value != minimum { return value > minimum }
        }
        return true
    }

    /// Internal so a test can hold a captured reply against it; do not tidy it
    /// back to `private`.
    static func cliAnswer(from data: Data) -> CLIAnswer {
        guard
            let reply = try? JSONDecoder().decode(CLIReply.self, from: data),
            reply.status == "SUCCESS",
            let usage = reply.command?.data
        else { return .failed(.unreadableReply) }

        let windows = windows(from: usage.asQuotaReply)
        return windows.isEmpty ? .noLimits : .windows(windows)
    }

    /// **When the CLI does not answer, the language server's reason stands.**
    /// The CLI is a fallback whose failures do not say why (network or never
    /// signed in); reporting one would notify someone who installed `agy`,
    /// never used it and closed the editor. The attempt is still recorded.
    static func weigh(server: ProviderUsage, cli: CLIAnswer, now: Date = ProviderInputs.current.now()) -> ProviderUsage {
        switch cli {
        case .windows(let windows):
            return ProviderUsage(
                account: AccountKey(.antigravity),
                windows: windows,
                observedAt: now,
                state: .live,
                // Neither `/usage` nor anything else in print mode names the plan.
                plan: nil,
                // `/credits` is a separate AI-credit balance; not read.
                creditBalance: nil
            )
            .recording(.antigravityCLI, after: server.attempts)

        case .noLimits:
            // Answered with no limits: better than "open Antigravity".
            return ProviderUsage.unavailable(.antigravity, reason: .noLimitsReported)
                .recording(.antigravityCLI, after: server.attempts)

        case .failed(let reason):
            var result = server
            result.attempts.append(.init(route: .antigravityCLI, state: .unavailable(reason)))
            return result

        case .notAsked:
            return server
        }
    }

    /// When the CLI is the only route (Settings → *Read usage from* → *CLI*),
    /// every failure is reported as itself; a pinned route failing quietly is a
    /// setting that lies.
    static func cliOnly(_ cli: CLIAnswer, now: Date = ProviderInputs.current.now()) -> ProviderUsage {
        switch cli {
        case .windows:
            return weigh(server: .unavailable(.antigravity, reason: .loading), cli: cli, now: now)
        case .noLimits:
            return ProviderUsage.unavailable(.antigravity, reason: .noLimitsReported).recording(.antigravityCLI)
        case .failed(let reason), .notAsked(let reason):
            return ProviderUsage.unavailable(.antigravity, reason: reason).recording(.antigravityCLI)
        }
    }

    /// The envelope also has a tab-separated `response` text (rounded
    /// percentages) and an all-zero token `usage` block for a slash command.
    struct CLIReply: Decodable {
        struct Bucket: Decodable {
            let id: String?
            let window: String?
            let remainingFraction: Double?
            let resetTime: String?

            enum CodingKeys: String, CodingKey {
                case id, window
                case remainingFraction = "remaining_fraction"
                case resetTime = "reset_time"
            }
        }

        struct Group: Decodable {
            let name: String?
            let buckets: [Bucket]?
        }

        struct Usage: Decodable {
            let groups: [Group]?

            /// The language server's shape, so one mapping serves both.
            var asQuotaReply: Reply {
                Reply(response: Reply.Response(groups: (groups ?? []).map { group in
                    Reply.Group(
                        displayName: group.name,
                        buckets: (group.buckets ?? []).map { bucket in
                            Reply.Bucket(
                                bucketId: bucket.id,
                                window: bucket.window,
                                remainingFraction: bucket.remainingFraction,
                                resetTime: bucket.resetTime
                            )
                        }
                    )
                }))
            }
        }

        struct Command: Decodable {
            let name: String?
            let data: Usage?
        }

        let status: String?
        let command: Command?
    }
}
