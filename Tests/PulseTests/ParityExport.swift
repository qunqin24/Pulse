import CryptoKit
import Foundation
import Testing
@testable import Pulse

@Suite struct ParityExport {
    // An identical prebuilt test bundle can be copied into each Rust worktree.
    // Bind it to the tree holding that copy; never write into its build source.
    static func scenarioRoot() throws -> URL {
        let source = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        guard let local = ProcessInfo.processInfo.environment["PULSE_PARITY_LOCAL"] else {
            return source.appending(path: "core/parity/scenarios")
        }
        let root = URL(fileURLWithPath: local, isDirectory: true).resolvingSymlinksInPath()
        let bundle = Bundle(for: ParityReplay.self).bundleURL.resolvingSymlinksInPath()
        let scenarios = root.appending(path: "core/parity/scenarios")
        guard bundle.path.hasPrefix(root.path + "/.build/"),
              scenarios.resolvingSymlinksInPath().path == scenarios.path,
              FileManager.default.fileExists(atPath: root.appending(path: "Tests/PulseTests/ParityExport.swift").path)
        else { throw ParityFailure.input }
        return scenarios
    }

    static let traceID = "00000000-0000-4000-8000-000000000001"

    @Test func fixedTraceID() throws {
        let request = ProviderInputs.$current.withValue(ProviderInputs(traceID: { Self.traceID })) {
            QwenCloudUsageService.request(QwenCloudUsageService.usageAPI, data: [:], token: "", cookie: "")
        }
        let body = try #require(request.httpBody)
        #expect(String(decoding: body, as: UTF8.self).contains(Self.traceID))
    }

    @Test func requestMatching() throws {
        let url = try #require(URL(string: "https://example.invalid/p?a=1&b=2&a=3"))
        #expect(ParityData.sameURL("https://example.invalid/p?a=3&a=1&b=2", url))
        #expect(!ParityData.sameURL("https://example.invalid/p?a=3&b=2", url))
        #expect(!ParityData.sameURL("https://example.invalid/q?a=3&a=1&b=2", url))
        let a = Data(#"{"a":1,"b":2}"#.utf8)
        let b = Data(#"{"b":2,"a":1}"#.utf8)
        #expect(try ParityData.sameBody(a, b, "application/json; charset=utf-8"))
        #expect(try ParityData.recordedBody(b, "application/json; charset=utf-8") == a)
        #expect(try ParityData.recordedBody(b, "text/plain") == b)
        #expect(try !ParityData.sameBody(a, b, "text/plain"))
        #expect(try ParityData.sameBody(Data("a=b+c&d=e".utf8), Data("d=e&a=b%20c".utf8),
                                        "application/x-www-form-urlencoded"))
    }

    @Test func rawIdentifiers() {
        #expect(Provider.builtIn.count == 87)
        for provider in Provider.allCases {
            let account = AccountKey(provider, slot: "work")
            #expect(AccountKey(id: account.id) == account)
        }
    }

    @Test func scenarios() async throws {
        guard let mode = ProcessInfo.processInfo.environment["PULSE_PARITY"] else { return }
        guard ["check", "export"].contains(mode) else { throw ParityFailure.input }
        let fm = FileManager.default
        let folders = try fm.contentsOfDirectory(at: Self.scenarioRoot(), includingPropertiesForKeys: nil, options: .skipsHiddenFiles)
        for folder in folders.sorted(by: { $0.path < $1.path }) {
            guard folder.resolvingSymlinksInPath().path == folder.standardizedFileURL.path,
                  let provider = Provider(rawValue: folder.lastPathComponent) else { throw ParityFailure.input }
            let files = try fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil, options: .skipsHiddenFiles)
            for file in files.sorted(by: { $0.path < $1.path }) {
                guard file.pathExtension == "json", file.resolvingSymlinksInPath().path == file.standardizedFileURL.path
                else { throw ParityFailure.input }
                try await run(file, provider: provider, export: mode == "export")
            }
        }
    }

    private func run(_ file: URL, provider: Provider, export: Bool) async throws {
        var step = 0
        do {
            let data = try Data(contentsOf: file)
            guard var scenario = try JSONSerialization.jsonObject(with: data) as? ParityObject,
                  scenario["provider"] as? String == provider.rawValue,
                  scenario["swiftTests"] is [String],
                  let input = scenario["input"] as? ParityObject,
                  let id = input["account"] as? String, let account = AccountKey(id: id), account.provider == provider,
                  let raw = input["source"] as? String, let source = UsageSource(rawValue: raw),
                  let date = input["now"] as? String, var now = ParityUsage.parse(date), ParityUsage.timestamp(now) == date,
                  let settings = input["settings"] as? ParityObject,
                  let home = input["home"] as? String, home.hasPrefix("/"), home.count > 1,
                  let files = input["files"] as? [String: ParityObject],
                  let script = (input["processes"] ?? []) as? [ParityObject],
                  var steps = scenario["steps"] as? [ParityObject], !steps.isEmpty else { throw ParityFailure.input }
            let processes = try ParityProcesses(script)
            let pasted = provider == .workBuddy ? [
                "Cookie: _ga=<<KEY>>; sid=<<COOKIE>>\nUser-Agent: <<PASTED_AGENT>>",
                "sid=<<COOKIE>> User-Agent: <<PASTED_AGENT>>",
            ] : []
            let key = try placeholder(input["credential"], allowed: [
                "<<KEY>>", "<<KEY2>>", "<<TOKEN>>", "<<COOKIE>>", "<<EMPTY>>", "<<SESSION>>", "<<WINDSURF>>",
                "<<TOKEN>> <<ORG>>", "<<TOKEN>> <<TEAM>>", "<<TEAM>>:<<KEY>>", "<<KEY>>:<<KEY2>>",
            ] + pasted + (provider == .helmcode ? ["<<NAN_SESSION>>"] : []), cookie: true)
            guard let agents = (settings["userAgents"] ?? []) as? [String],
                  agents.isEmpty || (provider == .workBuddy && agents == ["<<AGENT1>>", "<<AGENT2>>"])
            else { throw ParityFailure.input }
            let console = try placeholder(settings["console"], allowed: ["<<COOKIE>>", "<<TOKEN>>"], cookie: true)
            let address = try placeholder(input["serverAddress"], allowed: ["<<ADDRESS>>", "<<HTTP_ADDRESS>>", "<<BARE_ADDRESS>>", "<<BLANK>>", "<<EMPTY>>"])
            let siteID = input["site"] as? String
            let site = provider.profile?.sites.first { $0.id == siteID }
            guard siteID == nil || site != nil || [.minimax, .stepFun, .qoder].contains(provider) else { throw ParityFailure.input }
            let context = ProfileContext(provider: provider, credential: key, serverAddress: address, site: site,
                                         sessionBrowser: agents.isEmpty ? nil : .chrome, source: source)
            let fm = FileManager.default
            let scratch = fm.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
            try fm.createDirectory(at: scratch, withIntermediateDirectories: false)
            defer { try? fm.removeItem(at: scratch) }
            for (path, spec) in files {
                guard path.hasPrefix(home + "/"), !path.split(separator: "/").contains(".."),
                      let bytes = try ParityData.bytes(spec) else { throw ParityFailure.input }
                let url = scratch.appending(path: String(path.dropFirst(home.count + 1)))
                guard url.standardizedFileURL.path.hasPrefix(scratch.standardizedFileURL.path + "/") else { throw ParityFailure.input }
                try fm.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
                try bytes.write(to: url)
                try fm.setAttributes([.modificationDate: now], ofItemAtPath: url.path)
            }
            let accepted = MoonshotUsageService.Accepted()
            let plan = ClaudeCodeUsageService.ClaudePlan()
            let workspace = OpenCodeConsoleWorkspace()
            let actions = TypeSafeUsageService.ActionCache()
            let desktop = ClaudeDesktopSession.Known()
            let muse = MuseUsageService.ActionCache()
            let config = URLSessionConfiguration.ephemeral
            config.protocolClasses = [ParityReplay.self]
            config.httpCookieStorage = nil
            config.urlCredentialStorage = nil
            config.urlCache = nil
            let session = URLSession(configuration: config)
            defer { session.invalidateAndCancel() }
            for index in steps.indices {
                step = index + 1
                guard var exchanges = steps[index]["exchanges"] as? [ParityObject] else { throw ParityFailure.input }
                now.addTimeInterval(steps[index]["advance"] as? Double ?? 0)
                let fixed = now
                let inputs = ProviderInputs(
                    session: session, now: { fixed }, home: { scratch.path },
                    osVersion: { OperatingSystemVersion(majorVersion: 15, minorVersion: 4, patchVersion: 1) },
                    calendar: {
                        var calendar = Calendar(identifier: .gregorian)
                        calendar.timeZone = .gmt
                        return calendar
                    },
                    appVersion: { "0" }, processes: processes, claudePlan: plan, workspace: workspace,
                    actionCache: actions, desktopSession: desktop, desktopCookie: key, traceID: { Self.traceID }
                )
                if export, provider == .volcengine, !exchanges.isEmpty {
                    exchanges = try signed(exchanges, key: key, now: fixed)
                    steps[index]["exchanges"] = exchanges
                }
                let concurrent: Range<Int> = switch provider {
                case .commandCode: 1..<3
                case .volcengine: 0..<2
                case .newAPI: 0..<3
                case .abacus, .sakana, .codebuff: 0..<2
                case .xiaomiMiMo: 1..<4 // after the sign key
                default: 0..<0
                }
                let chunks = exchanges.indices.filter {
                    ((exchanges[$0]["request"] as? ParityObject)?["url"] as? String)?.contains("/_next/") == true
                }
                let range = provider == .muse && !chunks.isEmpty ? chunks.first!..<(chunks.last! + 1) : concurrent
                ParityReplay.begin(exchanges, concurrent: range, awaitBatch: provider == .codebuff && exchanges.count == 2)
                let currency = settings["currency"] as? String
                let parts = settings["showsParts"] as? Bool ?? false
                let renew = provider == .jetBrainsAI && settings["expiringLogin"] as? Bool == true
                let usage = try await ProviderInputs.$current.withValue(inputs) {
                    try await read(context, account: account, accepted: accepted, site: siteID, currency: currency,
                                   console: console, parts: parts, agents: agents.map(ParityData.expand), renew: renew, muse: muse)
                }
                var history: ParityObject?
                if settings["creditDays"] as? Bool == true {
                    guard provider == .qoder, let key, let selected = QoderSite(rawValue: siteID ?? "international")
                    else { throw ParityFailure.input }
                    var calendar = Calendar(identifier: .gregorian)
                    calendar.timeZone = .gmt
                    let credits = await QoderClient(session: session).fetchCreditDays(
                        cookie: key, site: selected, now: fixed, calendar: calendar)
                    history = credits.map { creditDays in
                        ["days": creditDays.days.map { day -> ParityObject in
                            ["date": ParityUsage.timestamp(day.date), "used": day.used, "charged": day.charged]
                        }]
                    } ?? [:]
                }
                let requests = try ParityReplay.finish()
                var memo: [String: String] = [:]
                if provider == .moonshot, let key, let region = await accepted.region(for: key) {
                    let id = SHA256.hash(data: Data(key.utf8)).map { String(format: "%02x", $0) }.joined()
                    memo["moonshot.region.\(id)"] = region == .china ? "china" : "international"
                }
                if provider == .typeSafe, let action = await actions.id, let found = await actions.foundAt {
                    memo["typeSafe.action"] = action
                    memo["typeSafe.foundAt"] = ParityUsage.timestamp(found)
                }
                if provider == .openCodeGo, let cookie = source == .browserSession ? key : console,
                   let org = await workspace.workspaceID(for: cookie) {
                    let id = SHA256.hash(data: Data(cookie.utf8)).map { String(format: "%02x", $0) }.joined()
                    memo["openCodeGo.workspace.\(id)"] = org
                }
                if provider == .muse, let id = await muse.id, let found = await muse.foundAt {
                    memo["muse.action"] = id
                    memo["muse.foundAt"] = ParityUsage.timestamp(found)
                }
                if provider == .claudeCode {
                    if let entry = await plan.snapshot(for: account) {
                        memo["claudeCode.\(id).plan"] = entry.name
                        memo["claudeCode.\(id).checked"] = ParityUsage.timestamp(entry.checked)
                    }
                    if let entry = await desktop.snapshot {
                        memo["claudeCode.desktop.organization"] = entry.organization
                        memo["claudeCode.desktop.plan"] = entry.plan
                        memo["claudeCode.desktop.at"] = ParityUsage.timestamp(entry.at)
                    }
                }
                var result: ParityObject = ["usage": ParityUsage.encode(usage), "requests": requests,
                                            "processes": try processes.finish(last: index == steps.count - 1), "memo": memo]
                if let history { result["creditDays"] = history }
                let masked = ParityData.masked(String(decoding: try ParityData.json(result), as: UTF8.self))
                let expected = try JSONSerialization.jsonObject(with: Data(masked.utf8))
                if !export {
                    guard let old = steps[index]["expected"], try ParityData.json(old) == ParityData.json(expected)
                    else { throw ParityFailure.stale }
                }
                steps[index]["expected"] = expected
            }
            if export {
                scenario["steps"] = steps
                let out = try JSONSerialization.data(withJSONObject: scenario, options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
                try (out + Data([10])).write(to: file, options: .atomic)
            }
        } catch {
            let failure = (error as? ParityFailure) ?? .input
            throw ParityFailure.scenario("\(provider.rawValue)/\(file.lastPathComponent)", step, String(describing: failure))
        }
    }

    // Generate the signed header from fixed inputs during export. Both
    // runners then check the entire recorded value, including the signature.
    private func signed(_ exchanges: [ParityObject], key: String?, now: Date) throws -> [ParityObject] {
        guard let credentials = VolcengineUsageService.credentials(from: key) else { throw ParityFailure.input }
        return try exchanges.map { exchange in
            guard var request = exchange["request"] as? ParityObject,
                  let address = request["url"] as? String, let url = URL(string: address),
                  url.host == "open.volcengineapi.com", request["method"] as? String == "GET",
                  var headers = request["headers"] as? [String: String],
                  let type = headers["Content-Type"],
                  let value = VolcengineSigner.headers(method: "GET", url: url, body: Data(),
                                                       contentType: type, credentials: credentials,
                                                       date: now)["Authorization"] else { throw ParityFailure.input }
            headers["Authorization"] = ParityData.masked(value)
            request["headers"] = headers
            var signed = exchange
            signed["request"] = request
            return signed
        }
    }

    private func placeholder(_ input: Any?, allowed: [String], cookie: Bool = false) throws -> String? {
        if input == nil || input is NSNull { return nil }
        guard let value = input as? String, allowed.contains(value) || (cookie && value.wholeMatch(
            of: #/[A-Za-z0-9_.-]+=<<(?:COOKIE|TOKEN|SESSION|USER|TEAM|ORG|KEY)>>(?:; ?[A-Za-z0-9_.-]+=<<(?:COOKIE|TOKEN|SESSION|USER|TEAM|ORG|KEY)>>)*/#
        ) != nil) else { throw ParityFailure.input }
        return ParityData.expand(value)
    }

    /// Require the offline transports before dispatching any local route.
    private func read(_ c: ProfileContext, account: AccountKey, accepted: MoonshotUsageService.Accepted,
                      site: String?, currency: String?, console: String?, parts: Bool, agents: [String],
                      renew: Bool, muse: MuseUsageService.ActionCache) async throws -> ProviderUsage {
        guard ProviderInputs.current.processes != nil, let session = ProviderInputs.current.session else {
            throw ParityFailure.input
        }
        let key = c.credential
        let login = AccountCredentials(accessToken: key ?? "", refreshToken: key ?? "",
                                       expiresAt: ProviderInputs.current.now().addingTimeInterval(renew ? 30 : 3600),
                                       accountID: nil, idToken: key)
        switch c.provider {
        case .claudeCode:
            if !account.isPrimary { return await ClaudeCodeUsageService().fetch(account: account, token: key ?? "") }
            return await ClaudeCodeUsageService().fetch(source: c.source)
        case .codex:
            let service = CodexUsageService(server: CodexAppServer())
            if !account.isPrimary { return await service.fetch(account: account, credentials: login) }
            return await service.fetch(source: c.source)
        case .kiro: return await KiroUsageService().fetch()
        case .antigravity: return await AntigravityUsageService().fetch(source: c.source)
        case .cursor: return await CursorUsageService().fetch(login: key.map(CursorAppLogin.Load.token) ?? .absent)
        case .grok:
            if !account.isPrimary { return await GrokUsageService().fetch(account: account, token: key ?? "") }
            return await GrokUsageService().fetch()
        case .jetBrainsAI:
            return await JetBrainsAIUsageService.fetch(c, storedLogin: { key == nil ? .none : .login(login) },
                online: { await JetBrainsAIOnlineQuota.usage(login: $0, context: $1, keep: { _ in }) })
        case .workBuddy:
            return await WorkBuddyUsageService.fetch(c, session: session, userAgents: { _ in agents },
                                                     desktop: { .failure(.notRunning) }, enterprise: { false })
        case .qoder:
            guard let selected = QoderSite(rawValue: site ?? "international") else { throw ParityFailure.input }
            return await QoderUsageService(cookie: key, site: selected, showsParts: parts).fetch()
        case .ollamaCloud: return await OllamaCloudUsageService(cookie: key).fetch()
        case .stepFun:
            guard let selected = StepFunSite(rawValue: site ?? "china") else { throw ParityFailure.input }
            return await StepFunUsageService(cookie: key, site: selected).fetch()
        case .xiaomiMiMo: return await XiaomiMiMoUsageService(cookie: key).fetch()
        case .moonshot: return await MoonshotUsageService.fetch(c, accepted: accepted)
        case .devin:
            return await DevinUsageService(enteredKey: key, searchesBrowser: false).fetch(source: c.source)
        case .volcengine:
            return await VolcengineUsageService(enteredKey: key).fetch(source: c.source)
        case .commandCode, .openCodeGo, .glmCoding, .deepSeek:
            let entered = c.source == .browserSession ? nil : key
            let fallback = c.source == .browserSession ? key : console
            switch c.provider {
            case .commandCode: return await CommandCodeUsageService(enteredKey: key).fetch(source: c.source)
            case .openCodeGo: return await OpenCodeGoUsageService(enteredKey: entered, consoleCookie: fallback).fetch(source: c.source)
            case .deepSeek: return await DeepSeekUsageService(enteredKey: entered, currency: currency, consoleToken: fallback).fetch(source: c.source)
            default: return await ZaiUsageService(provider: c.provider, enteredKey: key).fetch(source: c.source)
            }
        case .zai: return await ZaiUsageService(provider: c.provider, enteredKey: key).fetch(source: c.source)
        case .minimax:
            guard let selected = MiniMaxSite(rawValue: site ?? "international") else { throw ParityFailure.input }
            return await MiniMaxUsageService(site: selected, enteredKey: key).fetch()
        case .kimiCode: return await KimiCodeUsageService(enteredKey: key).fetch()
        case .newAPI: return await NewAPIUsageService(enteredKey: key, address: c.serverAddress, account: account).fetch()
        case .sub2api: return await Sub2APIUsageService(enteredKey: key, address: c.serverAddress, account: account).fetch()
        case .copilot: return await CopilotUsageService(token: key).fetch()
        case .v2ex: return await V2EXUsageService(enteredKey: key).fetch()
        case .grokBot: return await GrokBotUsageService().fetch(account: account, token: key ?? "")
        case .huggingFace, .codebuff, .kiloCode, .gemini, .alibabaTokenPlan, .dimAgent, .nousPortal,
             .abacus, .augment, .zed, .helmcode, .longCat, .manus, .mistral, .notionAI, .openDesign,
             .perplexity, .qwenCloud, .raycastAI, .replicate, .sakana, .siliconFlowChina, .t3Chat,
             .typeSafe, .zoomMate, .windsurf,
             .liteLLM, .atlasCloud, .hyper, .meshy, .poe, .clawRouter, .clinePass, .tripo, .vercelAIGateway,
             .xKiro, .deepInfra, .elevenLabs, .xaiAPI, .v0, .openAIPlatform, .venice, .siliconFlow, .devPass,
             .bifrost, .llmProxy, .alibabaCodingPlan, .factory, .aixy, .zenMux, .amp, .chutes, .gitKraken,
             .ibmBob, .neuralwatt, .synthetic, .trustedRouter, .warp, .ompPass:
            guard let profile = c.provider.profile else { throw ParityFailure.unsupportedRoute }
            return await profile.fetch(c)
        case .muse: return await MuseUsageService.fetch(c, cache: muse, now: ProviderInputs.current.now())
        case .pulseExtension: throw ParityFailure.unsupportedRoute
        }
    }
}
