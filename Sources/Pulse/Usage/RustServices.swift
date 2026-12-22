// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import PulseRust
import os

extension LiveUsageServices {
    @MainActor
    func rustFetch(for account: AccountKey, key: String?, readOnly: Bool = false,
                   editorLogin: @escaping @Sendable () -> CursorAppLogin.Load = CursorAppLogin.load) -> UsageFetch {
        let provider = account.provider
        let source = settings.source(for: account)
        let browser = settings.sessionBrowser(for: account)
        let slot = settings.keySlot(for: account)
        var request = RustBridge.request(account, source: source)
        request.site = settings.profileSite(for: provider)?.id
        if provider.usesServerAddress || provider.addsAccountsByAddress {
            request.address = settings.serverAddress(for: account)
        }
        var options = [String: Any]()
        switch provider {
        case .qoder:
            request.site = settings.qoderSite.rawValue
            options["showsParts"] = settings.qoderShowsParts
        case .stepFun: request.site = settings.stepFunSite.rawValue
        case .minimax: request.site = settings.minimaxSite.rawValue
        case .deepSeek: options["currency"] = settings.deepSeekCurrency
        default: break
        }
        if account.isPrimary, provider == .openCodeGo || provider == .deepSeek, source == .automatic {
            options["console"] = APIKeyStore.key(for: provider, slot: "console")
        }
        if provider.profile?.sendsBrowserUserAgent == true,
           let selected = ProfileContext.sessionBrowser(saved: key, chosen: browser, fallback: BrowserCookies.preferred) {
            options["userAgents"] = BrowserUserAgent.candidates(for: selected)
        }
        request.settings = (try? JSONSerialization.data(withJSONObject: options)) ?? Data("{}".utf8)
        let input = request
        if provider == .pulseExtension { return swiftFetch(for: account, key: key) }
        return {
            var prepared = input
            var credential = key
            var usesEditorLogin = false
            if !account.isPrimary && !provider.addsAccountsByAddress {
                guard var login = AccountCredentialStore.credentials(for: account) else {
                    return .unavailable(account, reason: .signedOut)
                }
                if !login.isFresh {
                    guard !readOnly else { return .unavailable(account, reason: .signedOut) }
                    do { login = try await OAuthLogin.refresh(login, for: provider) }
                    catch { return .unavailable(account, reason: Self.renewalFailure(error)) }
                    AccountCredentialStore.renewed(login, for: account)
                }
                credential = login.accessToken
                if provider == .codex, let id = login.accountID {
                    prepared.settings = (try? JSONEncoder().encode(["accountID": id])) ?? input.settings
                }
            } else if account.isPrimary {
                switch provider {
                case .claudeCode:
                    if source == .desktopApp { return await Self.rustDesktop(provider, readOnly: readOnly) }
                    if source != .tooling { prepared.binaries["security"] = "/usr/bin/security" }
                case .antigravity:
                    if source != .tooling {
                        let desktop = await Self.rustDesktop(provider, readOnly: readOnly)
                        if source == .desktopApp || desktop.reportsSomething { return desktop }
                        guard let cli = AntigravityUsageService.locateCLI() else { return desktop }
                        prepared.source = UsageSource.tooling.rawValue
                        prepared.binaries["agy"] = cli.path
                        prepared.offline = NetworkPath.isOffline
                        var result = await RustBridge.read(prepared, for: account) { nil }
                        if result.reportsSomething || result.state == .unavailable(.noLimitsReported) {
                            result.attempts = desktop.attempts + result.attempts
                            return result
                        }
                        // A missing or old binary never ran /usage. As in
                        // Swift's automatic mode, keep only the desktop attempt.
                        if result.state == .unavailable(.antigravityCLIMissing) ||
                            result.state == .unavailable(.antigravityCLIOutdated) { return desktop }
                        var failure = desktop
                        failure.attempts += result.attempts
                        return failure
                    }
                    prepared.binaries["agy"] = AntigravityUsageService.locateCLI()?.path
                    prepared.offline = NetworkPath.isOffline
                case .codex:
                    if source != .endpoint { prepared.binaries["codex"] = CodexAppServer.locateCodex()?.path }
                case .kiro: prepared.binaries["kiro-cli"] = KiroACPClient.locateKiro()?.path
                case .cursor, .grokBot:
                    if provider == .grokBot, source != .savedLogin {
                        switch AccountCredentialStore.storedLogin(for: account) {
                        case .login(let login): credential = login.accessToken
                        case .unreadable: return .unavailable(account, reason: .signedOut)
                        case .none where source == .pulseSignIn: return .unavailable(account, reason: .notSignedIn)
                        case .none: break
                        }
                    }
                    if credential == nil {
                        switch editorLogin() {
                        case .token(let token):
                            credential = token
                            usesEditorLogin = true
                        case .absent:
                            return .unavailable(account, reason: provider == .cursor ? .cursorSignInRequired : .notSignedIn)
                        case .keychainRefused: return .unavailable(account, reason: .cursorKeyRefused)
                        case .unreadable: return .unavailable(account, reason: .cursorLoginExpired)
                        }
                    }
                case .devin:
                    if source != .tooling, DevinUsageService.Credential(pasted: key) == nil,
                       let login = DevinUsageService.fromBrowser(browser)?.credential {
                        credential = [login.token, login.organization].compactMap { $0 }.joined(separator: " ")
                        if let id = login.accountID {
                            prepared.settings = (try? JSONEncoder().encode(["accountID": id])) ?? input.settings
                        }
                    }
                case .workBuddy where source != .browserSession:
                    return await Self.workBuddy(prepared, account: account, key: key)
                default: break
                }
            }
            let held = credential
            let reading = await RustBridge.read(prepared, for: account) {
                if provider.addsAccountsByAddress && !account.isPrimary {
                    return APIKeyStore.key(for: provider, slot: slot)
                }
                if (provider == .deepSeek || provider == .openCodeGo) && source == .browserSession {
                    return APIKeyStore.key(for: provider, slot: "console")
                }
                return held
            }
            if usesEditorLogin, provider == .grokBot, reading.state == .unavailable(.signedOut) {
                return .unavailable(account, reason: GrokBotUsageService.refusedReason(usesStoredLogin: false))
            }
            if account.isPrimary, provider == .claudeCode, source == .automatic,
               let first = reading.attempts.first, first.route == .endpoint,
               first.state == .unavailable(.claudeSignInRequired) || first.state == .unavailable(.claudeLoginExpired) {
                return await Self.claudeFallback(reading, readOnly: readOnly)
            }
            return reading
        }
    }

    nonisolated private static func rustDesktop(_ provider: Provider, readOnly: Bool) async -> ProviderUsage {
        let (observed, body) = await DesktopProbe.read(provider, readOnly: readOnly)
        guard let body else {
            if readOnly, observed.reportsSomething { return .unavailable(provider, reason: .unreadableReply) }
            return observed
        }
        let parsed = RustBridge.core.desktop(provider: provider.rawValue, body: body, plan: observed.plan)
        let result = RustReading.decode(parsed, for: observed.account)?.recording(
            provider == .antigravity ? .languageServer : .desktopSession
        ) ?? .unavailable(provider, reason: .unreadableReply)
        // A comparison must expose parser failures, never compare Swift
        // against a Swift fallback. Normal refreshes keep the usable reply.
        if !readOnly, observed.reportsSomething, !result.reportsSomething { return observed }
        return result
    }

    nonisolated private static func claudeFallback(_ reading: ProviderUsage, readOnly: Bool) async -> ProviderUsage {
        var inputs = ProviderInputs.current
        inputs.readOnly = readOnly
        let quota = OSAllocatedUnfairLock<Data?>(initialState: nil)
        inputs.desktopQuota = { body in quota.withLock { $0 = body } }
        let desktop = await ProviderInputs.$current.withValue(inputs) {
            await ClaudeDesktopSession.attemptIfAlreadyPermitted(for: reading.account)
        }
        guard let desktop else { return reading }
        if desktop.compatible, desktop.usage.state == .live, let data = quota.withLock({ $0 }),
           let result = RustReading.decode(RustBridge.core.desktop(provider: "claudeCode", body: data,
                                                                   plan: desktop.usage.plan), for: reading.account) {
            return result.recording(.desktopSession, after: Array(reading.attempts.prefix(1)))
        }
        var result = reading
        result.attempts.insert(.init(route: .desktopSession, state: desktop.usage.state,
                                     discardedForAccountMismatch: !desktop.compatible), at: 1)
        return result
    }

    nonisolated private static func workBuddy(_ input: MacRead, account: AccountKey, key: String?) async -> ProviderUsage {
        var desktop = input
        desktop.source = UsageSource.desktopApp.rawValue
        let failed: ProviderUsage
        switch await WorkBuddyDesktop.open() {
        case .failure(.notRunning): failed = .unavailable(account, reason: .localAppNotRunning)
        case .failure(.notSignedIn): failed = .unavailable(account, reason: .localLoginMissing)
        case .failure(.failed(let reason)): failed = .unavailable(account, reason: reason)
        case .success(let connection):
            defer { connection.close() }
            desktop.settings = Data(#"{"connected":true}"#.utf8)
            let bytes = await RustBridge.core.fetch(input: desktop, host: RustHost(connection: connection))
            let result = RustReading.decode(bytes, for: account) ?? .unavailable(account, reason: .unreadableReply)
            if result.reportsSomething { return result }
            failed = result
        }
        let attempt = failed.recording(.desktopSession)
        if input.source == desktop.source { return attempt }
        let closed = failed.state == .unavailable(.localAppNotRunning)
        guard let key, WorkBuddyUsageService.credential(from: key) != nil else {
            return closed ? .unavailable(account, reason: .localAppClosed) : attempt
        }
        var web = input
        web.source = UsageSource.browserSession.rawValue
        var result = await RustBridge.read(web, for: account) { key }
        if !closed { result.attempts = attempt.attempts + result.attempts }
        return result
    }
}
