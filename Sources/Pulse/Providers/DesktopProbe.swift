// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import os

enum DesktopProbe {
    static func read(_ provider: Provider, readOnly: Bool) async -> (ProviderUsage, Data?) {
        let quota = OSAllocatedUnfairLock<Data?>(initialState: nil)
        var inputs = ProviderInputs.current
        inputs.readOnly = readOnly
        inputs.desktopQuota = { data in quota.withLock { $0 = data } }
        let result = await ProviderInputs.$current.withValue(inputs) {
            switch provider {
            case .antigravity: return await AntigravityUsageService().fetch(source: .desktopApp)
            case .claudeCode: return await ClaudeCodeUsageService().fetch(source: .desktopApp)
            default: return .unavailable(provider, reason: .notConnected)
            }
        }
        return (result, quota.withLock { $0 })
    }

    static func run() async {
        var info = stat()
        guard fstat(STDOUT_FILENO, &info) == 0, (info.st_mode & S_IFMT) == S_IFIFO,
              CommandLine.arguments.count == 3,
              let id = CommandLine.arguments.last, let provider = Provider(rawValue: id),
              provider == .antigravity || provider == .claudeCode,
              let prefs = UserDefaults.standard.persistentDomain(forName: "io.github.qunqin24.Pulse"),
              let enabled = prefs["settings.enabledProviders"] as? [String], enabled.contains(id)
        else { exit(2) }
        if let raw = prefs["settings.networkProxy"] {
            guard let data = raw as? Data,
                  let policy = try? JSONDecoder().decode(NetworkProxySettings.self, from: data) else { exit(2) }
            NetworkSession.apply(policy)
        }
        let (usage, quota) = await read(provider, readOnly: true)
        if let quota {
            FileHandle.standardOutput.write(quota)
        } else if case .unavailable(let reason) = usage.state {
            FileHandle.standardOutput.write(Data(reason.rawValue.utf8))
        }
        exit(0)
    }
}
