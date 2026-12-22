// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// One account's request, closed over everything it needs. Built on the main
/// actor at the start of a pass, so settings and credentials are read then and
/// the fetch itself touches no main-actor state.
typealias UsageFetch = @Sendable () async -> ProviderUsage

/// **The store's only way of asking a provider.** The full pass and the
/// per-account refresh both go through `fetch(for:key:)`; tests drive the
/// scheduling through a fake.
@MainActor
protocol UsageServiceFactory {
    /// Refresh console session availability and warm the enabled histories.
    func prepareConsole(for provider: Provider)
    func clearConsoleFlag(for provider: Provider)
    func codexResetCredits() async -> CodexResetCreditsReading
    func codexAccountUsage() async -> CodexAccountUsage?

    /// Read from storage now: a provider's Settings pane is reachable while its
    /// rail slot is off, so its key is not in the store's launch-time cache.
    func storedKey(for provider: Provider) -> String?

    /// The request for one account, with `key` as the credential it is to use.
    ///
    /// Primary accounts answer by their provider (hand-written or profiled),
    /// an extension answers by its program (or says it is gone), and any other
    /// added account by the login Pulse itself holds.
    func fetch(for account: AccountKey, key: String?) -> UsageFetch
}

extension UsageServiceFactory {
    func prepareConsole(for provider: Provider) {}
    func clearConsoleFlag(for provider: Provider) {}
    func codexResetCredits() async -> CodexResetCreditsReading { .init(summary: .unreported, expiring: nil) }
    func codexAccountUsage() async -> CodexAccountUsage? { nil }
}

@MainActor
final class LiveUsageServices: UsageServiceFactory {
    let settings: AppSettings
    private let codex: CodexUsageService
    private let kiro = KiroUsageService()
    private let claudeCode = ClaudeCodeUsageService()
    private let antigravity = AntigravityUsageService()
    private let grok = GrokUsageService()
    private let grokBot = GrokBotUsageService()
    private let cursor = CursorUsageService()

    init(settings: AppSettings, appServer: CodexAppServer) {
        self.settings = settings
        codex = CodexUsageService(server: appServer)
    }

    func storedKey(for provider: Provider) -> String? {
        APIKeyStore.key(for: provider, slot: settings.keySlot(for: provider))
    }

    func codexResetCredits() async -> CodexResetCreditsReading {
        await CodexAccountUsageService(server: codex.server).resetCredits()
    }

    func codexAccountUsage() async -> CodexAccountUsage? {
        await CodexAccountUsageService(server: codex.server).fetch()
    }

    func clearConsoleFlag(for provider: Provider) {
        if provider == .deepSeek { DeepSeekConsole.clearSessionFlag() }
        if provider == .openCodeGo { OpenCodeConsole.clearSessionFlag() }
    }

    func prepareConsole(for provider: Provider) {
        // A warm-up shares incremental work with the card. Disabled accounts
        // must not even look up a session just to decide whether to warm it.
        if provider == .openCodeGo, settings.isEnabled(AccountKey(.openCodeGo)) {
            OpenCodeConsole.refreshSession()
            if OpenCodeConsole.hasSession {
                Task(priority: .utility) { [settings] in
                    guard settings.isEnabled(AccountKey(.openCodeGo)),
                          let cookie = APIKeyStore.key(for: .openCodeGo, slot: OpenCodeConsole.slot) else { return }
                    _ = await OpenCodeConsoleHistory.shared.ledger(cookie: cookie)
                }
            }
        }
        if provider == .deepSeek, settings.isEnabled(AccountKey(.deepSeek)) {
            DeepSeekConsole.refreshSession()
            if DeepSeekConsole.hasSession {
                Task(priority: .utility) { [settings] in
                    guard settings.isEnabled(AccountKey(.deepSeek)), let token = DeepSeekConsole.keptToken else { return }
                    _ = await DeepSeekConsoleHistory.shared.ledger(token: token, currency: settings.deepSeekCurrency)
                }
            }
        }
    }

    func fetch(for account: AccountKey, key: String?) -> UsageFetch {
        if RustMode.enabled { return rustFetch(for: account, key: key) }
        return swiftFetch(for: account, key: key)
    }

    func swiftFetch(for account: AccountKey, key: String?) -> UsageFetch {
        let provider = account.provider
        if provider == .pulseExtension {
            // Gone from the folder since it was listed: say so rather than
            // keep the ring on its last reading.
            let service = settings.pulseExtension(for: account).map(ExtensionUsageService.init(pulseExtension:))
            return { await service?.fetch() ?? .unavailable(account, reason: .extensionMissing) }
        }
        // A gateway's added account is read exactly as its first one is, with
        // its own address and key, rather than by a login Pulse signed in to.
        if provider.addsAccountsByAddress {
            let key = account.isPrimary ? key : APIKeyStore.key(for: provider, slot: settings.keySlot(for: account))
            return gatewayFetch(for: account, key: key)
        }
        guard account.isPrimary else {
            let (claudeCode, codex, grok, grokBot) = (self.claudeCode, self.codex, self.grok, self.grokBot)
            return { await Self.fetchAdded(account, claudeCode: claudeCode, codex: codex, grok: grok, grokBot: grokBot) }
        }
        guard let written = provider.handWritten else {
            guard let profile = provider.profile else { return { .unavailable(account, reason: .loading) } }
            let context = profileContext(for: provider, key: key)
            return { await profile.fetch(context) }
        }

        // Read here rather than inside the services, which stay free of
        // storage concerns.
        let source = settings.source(for: account)
        switch written {
        case .codex:
            let codex = self.codex
            return { await codex.fetch(source: source) }
        case .kiro:
            let kiro = self.kiro
            return { await kiro.fetch() }
        case .claudeCode:
            let claudeCode = self.claudeCode
            return { await claudeCode.fetch(source: source) }
        case .antigravity:
            let antigravity = self.antigravity
            return { await antigravity.fetch(source: source) }
        case .cursor:
            let cursor = self.cursor
            return { await cursor.fetch() }
        case .openCodeGo:
            let service = OpenCodeGoUsageService(
                enteredKey: key,
                consoleCookie: APIKeyStore.key(for: .openCodeGo, slot: OpenCodeConsole.slot)
            )
            return { await service.fetch(source: source) }
        case .kimiCode:
            let service = KimiCodeUsageService(enteredKey: key)
            return { await service.fetch() }
        case .ollamaCloud:
            let service = OllamaCloudUsageService(cookie: key)
            return { await service.fetch() }
        case .zai, .glmCoding:
            let service = ZaiUsageService(provider: provider, enteredKey: key)
            return { await service.fetch(source: source) }
        case .minimax:
            let service = MiniMaxUsageService(site: settings.minimaxSite, enteredKey: key)
            return { await service.fetch() }
        case .copilot:
            let service = CopilotUsageService(token: key)
            return { await service.fetch() }
        case .grok:
            let grok = self.grok
            return { await grok.fetch() }
        case .grokBot:
            let grokBot = self.grokBot
            return {
                // Pinned to the editor's login, Pulse's own is not looked at;
                // pinned to Pulse's, a missing one is not answered by the editor.
                if source == .savedLogin { return await grokBot.fetch() }
                switch AccountCredentialStore.storedLogin(for: account) {
                case .login(let login): return await grokBot.fetch(storedLogin: login)
                case .none where source == .pulseSignIn: return .unavailable(account, reason: .notSignedIn)
                case .none: return await grokBot.fetch()
                case .unreadable: return await grokBot.fetch(storeUnreadable: true)
                }
            }
        case .volcengine:
            let service = VolcengineUsageService(enteredKey: key)
            return { await service.fetch(source: source) }
        case .commandCode:
            let service = CommandCodeUsageService(enteredKey: key)
            return { await service.fetch(source: source) }
        case .deepSeek:
            let service = DeepSeekUsageService(
                enteredKey: key,
                currency: settings.deepSeekCurrency,
                consoleToken: DeepSeekConsole.keptToken
            )
            return { await service.fetch(source: source) }
        case .devin:
            let service = DevinUsageService(enteredKey: key, browser: settings.sessionBrowser(for: account))
            return { await service.fetch(source: source) }
        case .xiaomiMiMo:
            let service = XiaomiMiMoUsageService(cookie: key)
            return { await service.fetch() }
        case .sub2api, .newAPI:
            return gatewayFetch(for: account, key: key)
        case .v2ex:
            let service = V2EXUsageService(enteredKey: key)
            return { await service.fetch() }
        case .qoder:
            let service = QoderUsageService(cookie: key, site: settings.qoderSite,
                                            showsParts: settings.qoderShowsParts)
            return { await service.fetch() }
        case .stepFun:
            let service = StepFunUsageService(cookie: key, site: settings.stepFunSite)
            return { await service.fetch() }
        // Every extension is a slot of its own, answered above.
        case .pulseExtension:
            return { .unavailable(account, reason: .extensionMissing) }
        }
    }

    /// For any of a gateway's accounts: address and key are the account's own.
    private func gatewayFetch(for account: AccountKey, key: String?) -> UsageFetch {
        let address = settings.serverAddress(for: account)
        if account.provider == .newAPI {
            let service = NewAPIUsageService(enteredKey: key, address: address, account: account)
            return { await service.fetch() }
        }
        let service = Sub2APIUsageService(enteredKey: key, address: address, account: account)
        return { await service.fetch() }
    }

    /// Read here on the main actor so the profiled fetch touches no settings.
    private func profileContext(for provider: Provider, key: String?) -> ProfileContext {
        let account = AccountKey(provider)
        var context = ProfileContext(
            provider: provider,
            credential: key,
            serverAddress: provider.usesServerAddress ? settings.serverAddress(for: account) : nil
        )
        context.site = settings.profileSite(for: provider)
        context.source = settings.source(for: account)
        // Asked only of the provider that needs it: finding the default
        // browser goes through LaunchServices.
        if provider.profile?.sendsBrowserUserAgent == true {
            context.sessionBrowser = ProfileContext.sessionBrowser(
                saved: key, chosen: settings.sessionBrowser(for: account), fallback: BrowserCookies.preferred)
        }
        return context
    }

    /// **Only a refused login is signed out.** `.signedOut` takes no cached
    /// reading, so mapping a dropped network, 429 or 5xx to it once cleared the
    /// ring over a login that was still good; those are transient reasons.
    nonisolated static func renewalFailure(_ error: Error) -> ProviderUsage.Unavailability {
        switch error as? OAuthLogin.Failure {
        case .unreachable?: .unreachable
        case .rejected(let status, _)? where status == 429: .rateLimited
        case .rejected(let status, _)? where (500...599).contains(status): .serverError
        case .unreadableReply?: .unreadableReply
        // 400/401/403 (`invalid_grant`, a revoked or expired refresh token),
        // and a provider with no renewal at all, such as Grok Bot.
        default: error is CancellationError ? .unreachable : .signedOut
        }
    }

    /// An account Pulse signed in to itself. Its token is renewed here, because
    /// nothing else will: the CLI keeps only its own login fresh.
    private nonisolated static func fetchAdded(
        _ account: AccountKey,
        claudeCode: ClaudeCodeUsageService,
        codex: CodexUsageService,
        grok: GrokUsageService,
        grokBot: GrokBotUsageService
    ) async -> ProviderUsage {
        guard var credentials = AccountCredentialStore.credentials(for: account) else {
            return .unavailable(account, reason: .signedOut)
        }

        if !credentials.isFresh {
            // Grok Bot always fails here deliberately: its sign-in is not
            // OAuth and Cursor's client has no refresh endpoint. Its tokens run
            // **sixty days** (measured), so the user signs in again.
            do {
                credentials = try await OAuthLogin.refresh(credentials, for: account.provider)
            } catch {
                return .unavailable(account, reason: Self.renewalFailure(error))
            }
            // Compare-and-set: a pass that was given up on can still be in
            // here, and its answer must not replace a newer login.
            AccountCredentialStore.renewed(credentials, for: account)
        }

        // Nothing else can be signed in to, including every profiled provider.
        guard let written = account.provider.handWritten else {
            return .unavailable(account, reason: .loading)
        }
        return switch written {
        case .claudeCode: await claudeCode.fetch(account: account, token: credentials.accessToken)
        case .codex: await codex.fetch(account: account, credentials: credentials)
        case .grok: await grok.fetch(account: account, token: credentials.accessToken)
        case .grokBot: await grokBot.fetch(account: account, token: credentials.accessToken)
        case .kiro, .antigravity, .cursor, .openCodeGo, .kimiCode, .ollamaCloud,
             .zai, .glmCoding, .minimax, .copilot, .volcengine,
             .commandCode, .deepSeek, .devin, .xiaomiMiMo, .sub2api, .newAPI,
             .v2ex, .qoder, .stepFun, .pulseExtension:
            .unavailable(account, reason: .loading)
        }
    }
}
