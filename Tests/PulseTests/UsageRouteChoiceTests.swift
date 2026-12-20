import Foundation
import Testing
@testable import Pulse

/// Every provider's Connection group starts with *Read usage from*: a picker
/// where there is more than one route, the one route stated where there is
/// not (2026-12-02). Pinned, a route is asked alone and fails as itself.
/// Nothing here reaches the network: each case stops before a request.
@Suite("Usage route choice")
struct UsageRouteChoiceTests {
    private static let chooses: Set<Provider> = [
        .claudeCode, .codex, .antigravity, .volcengine, .devin,
        .openCodeGo, .deepSeek, .openDesign, .jetBrainsAI, .glmCoding, .commandCode,
        .codebuff, .huggingFace, .kiloCode, .grokBot, .workBuddy,
    ]

    @Test("The sixteen providers with more than one route offer a choice, starting with Automatic")
    func choices() {
        for provider in Provider.builtIn {
            let options = UsageSource.options(for: AccountKey(provider))
            #expect(provider.hasSourceChoice == Self.chooses.contains(provider), "\(provider)")
            #expect(options.first == .automatic, "\(provider)")
            #expect(Set(options).count == options.count, "\(provider)")
        }
    }

    @Test("Profile credentials determine gateway isolation and the order of pinned routes")
    func profileRoutes() {
        for provider in Provider.builtIn {
            guard let profile = provider.profile else { continue }
            let expected: [UsageSource] = switch provider {
            case .openDesign: [.automatic, .browserSession, .desktopApp]
            case .workBuddy: [.automatic, .desktopApp, .browserSession]
            case .jetBrainsAI: [.automatic, .desktopApp, .pulseSignIn]
            case .codebuff, .huggingFace, .kiloCode: [.automatic, .apiKey, .savedLogin]
            default: [.automatic]
            }
            #expect(UsageSource.options(for: AccountKey(provider)) == expected, "\(provider)")
            #expect(profile.requiresScopeMatch == (profile.credential == .keyAndAddress))
            if profile.credential == .apiKey(optional: true) {
                #expect(profile.routes.isEmpty)
            }
        }
    }

    @Test("Every other built-in provider states its one route")
    func everyProviderHasTheRow() {
        for provider in Provider.builtIn where !provider.hasSourceChoice {
            let route = provider.statedRoute
            #expect(route != nil, "\(provider) has no Read usage from row")
            #expect(route?.name.isEmpty == false && route?.note.isEmpty == false, "\(provider)")
        }
        #expect(Provider.pulseExtension.statedRoute == nil)
        #expect(Provider.jetBrainsAI.statedRoute == nil, "a choice is offered, not stated")
    }

    @Test("Every offered route has a title and a sentence of its own")
    func wording() {
        for provider in Self.chooses {
            for option in UsageSource.options(for: AccountKey(provider)) {
                #expect(!option.title(for: provider).isEmpty)
                #expect(!option.detail(for: provider).isEmpty)
            }
        }
        // The automatic sentence names the actual order, not the CLIs' one.
        #expect(UsageSource.automatic.detail(for: .deepSeek) != UsageSource.automatic.detail(for: .codex))
    }

    @Test("A stored route the provider does not offer reads as Automatic")
    @MainActor
    func storedRouteFiltered() {
        let suite = "UsageRouteChoiceTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }
        let settings = AppSettings(defaults: defaults)
        let deepSeek = AccountKey(.deepSeek)
        settings.setSource(.savedLogin, for: deepSeek)
        #expect(settings.source(for: deepSeek) == .automatic)
        settings.setSource(.browserSession, for: deepSeek)
        #expect(settings.source(for: deepSeek) == .browserSession)
    }

    private static func context(_ provider: Provider, _ source: UsageSource, key: String? = nil) -> ProfileContext {
        var context = ProfileContext(provider: provider, credential: key, serverAddress: nil)
        context.source = source
        return context
    }

    private static func home(_ files: [String: String] = [:]) throws -> URL {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        for (path, text) in files {
            let file = home.appendingPathComponent(path)
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try text.write(to: file, atomically: true, encoding: .utf8)
        }
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        return home
    }

    @Test("Pinned to the key, a saved login is not used; pinned to the login, a pasted key is not")
    func keyOrSavedLogin() async throws {
        let home = try Self.home([".cache/huggingface/token": "hf_saved\n"])
        defer { try? FileManager.default.removeItem(at: home) }
        let byKey = await HuggingFaceUsageService.fetch(Self.context(.huggingFace, .apiKey), home: home)
        #expect(byKey.state == .unavailable(.apiKeyMissing))

        let empty = try Self.home()
        defer { try? FileManager.default.removeItem(at: empty) }
        let byLogin = await HuggingFaceUsageService.fetch(Self.context(.huggingFace, .savedLogin, key: "hf_pasted"), home: empty)
        #expect(byLogin.state == .unavailable(.localLoginMissing))

        let kilo = await KiloCodeUsageService.fetch(Self.context(.kiloCode, .savedLogin, key: "pasted"), home: empty)
        #expect(kilo.state == .unavailable(.localLoginMissing))
        let codebuff = await CodebuffUsageService.fetch(Self.context(.codebuff, .savedLogin, key: "pasted"), home: empty)
        #expect(codebuff.state == .unavailable(.localLoginMissing))
    }

    @Test("Open Design pinned to one credential does not fall to the other")
    func openDesign() async throws {
        let empty = try Self.home()
        defer { try? FileManager.default.removeItem(at: empty) }
        let app = await OpenDesignUsageService.fetch(Self.context(.openDesign, .desktopApp), home: empty)
        #expect(app.state == .unavailable(.localLoginMissing))
        let browser = await OpenDesignUsageService.fetch(Self.context(.openDesign, .browserSession), home: empty)
        #expect(browser.state == .unavailable(.sessionMissing))
    }

    @Test("JetBrains AI pinned to the IDE's file answers from it alone")
    func jetBrains() async {
        let context = Self.context(.jetBrainsAI, .desktopApp)
        let local = context.unavailable(.localQuotaUnsaved)
        let usage = await JetBrainsAIUsageService.choose(local: local, storedLogin: .unreadable, context: context) { _, context in
            context.unavailable(.serverError)
        }
        #expect(usage.state == .unavailable(.localQuotaUnsaved))

        let online = Self.context(.jetBrainsAI, .pulseSignIn)
        let signedIn = await JetBrainsAIUsageService.choose(local: online.unavailable(.localQuotaUnsaved),
                                                            storedLogin: .none, context: online) { _, context in
            context.unavailable(.serverError)
        }
        #expect(signedIn.state == .unavailable(.notSignedIn))
    }

    @Test("DeepSeek and OpenCode Go pinned to the console need a console session")
    func consoles() async {
        let deepSeek = DeepSeekUsageService(enteredKey: "sk-entered", currency: nil, consoleToken: nil)
        #expect(await deepSeek.fetch(source: .browserSession).state == .unavailable(.sessionMissing))
        let keyless = DeepSeekUsageService(enteredKey: nil, currency: nil, consoleToken: "token")
        #expect(await keyless.fetch(source: .apiKey).state == .unavailable(.apiKeyMissing))

        let openCode = OpenCodeGoUsageService(enteredKey: "key", consoleCookie: nil)
        #expect(await openCode.fetch(source: .browserSession).state == .unavailable(.sessionMissing))
    }
}
