// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Runs before application startup. Nothing goes through UsageStore, response
/// recording, migration, login renewal, notifications or history writers.
enum ReadingComparison {
    static func differences(_ a: ProviderUsage, _ b: ProviderUsage) -> [String] {
        var errors = [String]()
        if a.account != b.account { errors.append("slot") }
        if a.origin != b.origin { errors.append("route") }
        if a.windows.count != b.windows.count { errors.append("count") }
        let rows = zip(a.windows, b.windows)
        if rows.contains(where: { x, y in
            x.id != y.id || x.kind != y.kind || x.scope != y.scope || x.windowSeconds != y.windowSeconds ||
                x.isExhausted != y.isExhausted || x.amounts != y.amounts ||
                x.reportsExhaustion != y.reportsExhaustion || x.reportsLength != y.reportsLength ||
                !x.usedFraction.isFinite || !y.usedFraction.isFinite || abs(x.usedFraction - y.usedFraction) > 1e-9
        }) { errors.append("quota") }
        if rows.contains(where: { x, y in
            switch (x.resetsAt, y.resetsAt) {
            case (.none, .none): return false
            case (.some(let left), .some(let right)): return abs(left.timeIntervalSince(right)) >= 0.001
            default: return true
            }
        }) { errors.append("reset") }
        if a.comparisonCredits != b.comparisonCredits ||
            a.creditRemaining != b.creditRemaining || a.unitBalance != b.unitBalance ||
            a.creditBalance != b.creditBalance || a.balanceExhausted != b.balanceExhausted {
            errors.append("balance")
        }
        return errors
    }

    private static func status(_ usage: ProviderUsage) -> String {
        if usage.isCached || usage.origin == .statusLine || usage.origin == .appCache { return "cached" }
        switch usage.state {
        case .stale: return "stale"
        case .live: return usage.reportsSomething ? "live" : "empty"
        case .unavailable(let reason): return reason.rawValue
        }
    }

    static func report(_ swift: ProviderUsage, _ rust: ProviderUsage) -> String {
        let a = status(swift), b = status(rust)
        guard a == "live", b == "live" else { return "unverified swift=\(a) rust=\(b)" }
        let errors = differences(swift, rust)
        if !errors.isEmpty { return "different " + errors.joined(separator: ",") }
        let resets = swift.windows.filter { $0.resetsAt != nil }.count
        let balance = swift.creditBalance != nil || swift.creditRemaining != nil || swift.unitBalance != nil
        return "match windows=\(swift.windows.count) resets=\(resets) balance=\(balance ? "reported" : "absent")"
    }

    @MainActor
    static func run(_ route: String) async -> Bool {
        guard let prefs = UserDefaults.standard.persistentDomain(forName: "io.github.qunqin24.Pulse"),
              let enabled = prefs["settings.enabledProviders"] as? [String] else { return false }
        let accounts = enabled.compactMap(AccountKey.init(id:))
        guard accounts.count == enabled.count, !accounts.isEmpty else { return false }
        let sources = prefs["settings.sources"] as? [String: String] ?? [:]
        if let raw = prefs["settings.language"] as? String, let language = AppLanguage(rawValue: raw) {
            LocalizationSource.use(language)
        }
        if let raw = prefs["settings.networkProxy"] {
            guard let data = raw as? Data,
                  let proxy = try? JSONDecoder().decode(NetworkProxySettings.self, from: data) else { return false }
            NetworkSession.apply(proxy.recovered)
        }
        let suite = "Pulse.Compare.\(UUID().uuidString)"
        guard let defaults = UserDefaults(suiteName: suite) else { return false }
        defer { defaults.removePersistentDomain(forName: suite) }
        let settings = AppSettings(enabledAccounts: Set(enabled), defaults: defaults)
        let server = CodexAppServer()
        let services = LiveUsageServices(settings: settings, appServer: server)
        let configuration = NetworkSession.configured(.ephemeral)
        configuration.httpCookieStorage = nil
        configuration.httpShouldSetCookies = false
        configuration.urlCache = nil
        configuration.urlCredentialStorage = nil
        configuration.requestCachePolicy = .reloadIgnoringLocalCacheData
        let session = URLSession(configuration: configuration)
        defer { session.invalidateAndCancel() }
        var success = true
        var checked = false
        for (index, account) in accounts.enumerated() {
            let provider = account.provider
            if route == "codex-server", provider != .codex { continue }
            if route == "agy", provider != .antigravity { continue }
            if route == "console", provider != .openCodeGo { continue }
            let selected = sources[account.id].flatMap(UsageSource.init(rawValue:)) ?? .automatic
            let label = "\(provider.rawValue)[\(index + 1)]"
            if !account.isPrimary {
                print("\(label) unverified separateLogin")
                success = false
                continue
            }
            let source: UsageSource
            switch (route, provider) {
            case ("codex-server", .codex):
                guard isolatedServer else { return false }
                source = .tooling
            case ("agy", .antigravity):
                guard scratch(prefix: "pulse-agy-") != nil else { return false }
                source = .tooling
            case ("console", .openCodeGo): source = .browserSession
            case ("enabled", .codex) where selected != .tooling: source = .endpoint
            case ("enabled", .antigravity) where selected != .tooling: source = .desktopApp
            case ("enabled", .claudeCode) where selected == .desktopApp: source = selected
            case ("enabled", .openCodeGo): source = selected
            case ("enabled", _):
                print("\(label) unverified unsupportedRoute")
                success = false
                continue
            default: continue
            }
            settings.setSource(source, for: account)
            let key = provider == .openCodeGo && source != .browserSession ? services.storedKey(for: provider) : nil
            let plain = services.swiftFetch(for: account, key: key)
            let shared = services.rustFetch(for: account, key: key, readOnly: true)
            var inputs = ProviderInputs()
            inputs.readOnly = true
            // Both desktop clients need their own sessions (including the
            // loopback trust delegate and explicit proxy bypass).
            if source != .desktopApp { inputs.session = session }
            checked = true
            let message = await ProviderInputs.$current.withValue(inputs) {
                let swift = await plain()
                let rust = await shared()
                return report(swift, rust)
            }
            print("\(label) \(source.rawValue) \(message)")
            fflush(nil)
            if !message.hasPrefix("match ") { success = false }
        }
        await server.shutDown()
        return checked && success
    }

    private static func scratch(prefix: String) -> String? {
        guard let temp = ProcessInfo.processInfo.environment["TMPDIR"] else { return nil }
        let path = URL(fileURLWithPath: temp).resolvingSymlinksInPath()
        let base = FileManager.default.temporaryDirectory.resolvingSymlinksInPath()
        guard path.lastPathComponent.hasPrefix(prefix),
              path.path == base.path || path.path.hasPrefix(base.path + "/"),
              path.path == URL(fileURLWithPath: FileManager.default.currentDirectoryPath).resolvingSymlinksInPath().path
        else { return nil }
        return path.path
    }

    private static var isolatedServer: Bool {
        guard let path = scratch(prefix: "pulse-codex-"),
              let home = ProcessInfo.processInfo.environment["CODEX_HOME"],
              URL(fileURLWithPath: home).resolvingSymlinksInPath().path == path else { return false }
        var info = stat()
        return lstat(path + "/auth.json", &info) == 0 && info.st_mode & S_IFMT == S_IFIFO
    }
}
