import CryptoKit
import Foundation
import Testing
@testable import Pulse

@Suite struct ParityExport {
    private static let root = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        .appending(path: "core/parity/scenarios")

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
        #expect(Provider.builtIn.count == 85)
        for provider in Provider.allCases {
            let account = AccountKey(provider, slot: "work")
            #expect(AccountKey(id: account.id) == account)
        }
    }

    @Test func scenarios() async throws {
        guard let mode = ProcessInfo.processInfo.environment["PULSE_PARITY"] else { return }
        guard ["check", "export"].contains(mode) else { throw ParityFailure.input }
        let fm = FileManager.default
        let folders = try fm.contentsOfDirectory(at: Self.root, includingPropertiesForKeys: nil, options: .skipsHiddenFiles)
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
                  (input["processes"] as? [Any] ?? []).isEmpty,
                  var steps = scenario["steps"] as? [ParityObject], !steps.isEmpty else { throw ParityFailure.input }
            let key = try placeholder(input["credential"], allowed: [
                "<<KEY>>", "<<KEY2>>", "<<TOKEN>>", "<<COOKIE>>", "<<EMPTY>>", "<<SESSION>>",
                "<<TOKEN>> <<ORG>>", "<<TOKEN>> <<TEAM>>", "<<TEAM>>:<<KEY>>", "<<KEY>>:<<KEY2>>",
            ])
            let address = try placeholder(input["serverAddress"], allowed: ["<<ADDRESS>>", "<<HTTP_ADDRESS>>", "<<BARE_ADDRESS>>", "<<BLANK>>", "<<EMPTY>>"])
            let siteID = input["site"] as? String
            let site = provider.profile?.sites.first { $0.id == siteID }
            guard siteID == nil || site != nil || provider == .minimax else { throw ParityFailure.input }
            let context = ProfileContext(provider: provider, credential: key, serverAddress: address, site: site, source: source)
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
            }
            let accepted = MoonshotUsageService.Accepted()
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
                    appVersion: { "0" }
                )
                if export, provider == .volcengine, !exchanges.isEmpty {
                    exchanges = try signed(exchanges, key: key, now: fixed)
                    steps[index]["exchanges"] = exchanges
                }
                let concurrent: Range<Int> = switch provider {
                case .commandCode: 1..<3
                case .volcengine: 0..<2
                case .newAPI: 0..<3
                default: 0..<0
                }
                ParityReplay.begin(exchanges, concurrent: concurrent)
                let currency = settings["currency"] as? String
                let usage = try await ProviderInputs.$current.withValue(inputs) {
                    try await read(context, account: account, accepted: accepted, site: siteID, currency: currency)
                }
                let requests = try ParityReplay.finish()
                var memo: [String: String] = [:]
                if provider == .moonshot, let key, let region = await accepted.region(for: key) {
                    let id = SHA256.hash(data: Data(key.utf8)).map { String(format: "%02x", $0) }.joined()
                    memo["moonshot.region.\(id)"] = region == .china ? "china" : "international"
                }
                let result: ParityObject = ["usage": ParityUsage.encode(usage), "requests": requests,
                                             "processes": [], "memo": memo]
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

    private func placeholder(_ input: Any?, allowed: [String]) throws -> String? {
        if input == nil || input is NSNull { return nil }
        guard let value = input as? String, allowed.contains(value) else { throw ParityFailure.input }
        return ParityData.expand(value)
    }

    /// Only call credential-explicit routes. Never dispatch via the app's stores,
    /// a browser, a local program, or the automatic fallback to one of them.
    private func read(_ c: ProfileContext, account: AccountKey, accepted: MoonshotUsageService.Accepted,
                      site: String?, currency: String?) async throws -> ProviderUsage {
        let key = c.credential
        switch c.provider {
        case .moonshot: return await MoonshotUsageService.fetch(c, accepted: accepted)
        case .devin:
            guard c.source == .endpoint else { throw ParityFailure.unsupportedRoute }
            return await DevinUsageService(enteredKey: key, searchesBrowser: false).fetch(source: c.source)
        case .volcengine:
            guard c.source == .endpoint else { throw ParityFailure.unsupportedRoute }
            return await VolcengineUsageService(enteredKey: key).fetch(source: c.source)
        case .commandCode, .openCodeGo, .glmCoding, .deepSeek:
            guard c.source == .apiKey else { throw ParityFailure.unsupportedRoute }
            switch c.provider {
            case .commandCode: return await CommandCodeUsageService(enteredKey: key).fetch(source: c.source)
            case .openCodeGo: return await OpenCodeGoUsageService(enteredKey: key).fetch(source: c.source)
            case .deepSeek: return await DeepSeekUsageService(enteredKey: key, currency: currency).fetch(source: c.source)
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
        case .huggingFace, .codebuff, .kiloCode:
            guard c.source == .apiKey else { throw ParityFailure.unsupportedRoute }
            fallthrough
        case .liteLLM, .atlasCloud, .hyper, .meshy, .poe, .clawRouter, .clinePass, .tripo, .vercelAIGateway,
             .xKiro, .deepInfra, .elevenLabs, .xaiAPI, .v0, .openAIPlatform, .venice, .siliconFlow, .devPass,
             .bifrost, .llmProxy, .alibabaCodingPlan, .factory, .aixy, .zenMux, .amp, .chutes, .gitKraken,
             .ibmBob, .neuralwatt, .synthetic, .trustedRouter, .warp:
            guard let profile = c.provider.profile else { throw ParityFailure.unsupportedRoute }
            return await profile.fetch(c)
        default: throw ParityFailure.unsupportedRoute
        }
    }
}
