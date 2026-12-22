// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
// Standalone adapter. Built with the app's NetworkProxy, CommandLocator and
// APIKeyStore, without starting Pulse or loading its refresh machinery.
import AppKit
import Network
import os

enum Provider: String {
    case claudeCode, codex, kiro, antigravity, codebuff, deepSeek, kimiCode
    case elevenLabs, synthetic, venice, zed, ollamaCloud, openCodeGo

    // Pin both the action and the whole URL, including the path. No arbitrary
    // URLs, redirects, local servers, browser discovery or caller-defined hosts.
    func accepts(_ method: String, _ url: String) -> Bool {
        if method == "POST" {
            return self == .codebuff && url == "https://www.codebuff.com/api/v1/usage"
        }
        guard method == "GET" else { return false }
        switch self {
        case .claudeCode:
            return ["https://api.anthropic.com/api/oauth/usage",
                    "https://api.anthropic.com/api/oauth/profile"].contains(url)
        case .codex: return url == "https://chatgpt.com/backend-api/wham/usage"
        case .openCodeGo:
            return ["https://opencode.ai/zen/go/v1/usage", "https://opencode.ai/console/api/orgs",
                    "https://opencode.ai/console/api/go/status"].contains(url)
        case .codebuff: return url == "https://www.codebuff.com/api/user/subscription"
        case .deepSeek:
            return ["https://api.deepseek.com/user/balance",
                    "https://platform.deepseek.com/api/v0/users/get_user_summary"].contains(url)
        case .kimiCode: return url == "https://api.kimi.com/coding/v1/usages"
        case .elevenLabs: return url == "https://api.elevenlabs.io/v1/user/subscription"
        case .synthetic: return url == "https://api.synthetic.new/v2/quotas"
        case .venice: return url == "https://api.venice.ai/api/v1/billing/balance"
        case .zed: return url == "https://cloud.zed.dev/frontend/billing/usage"
        case .ollamaCloud: return url == "https://ollama.com/settings"
        case .kiro, .antigravity: return false
        }
    }
}

// Small build-time dependencies of the shared sources. No app UI, replay
// transport or store writes are used by this executable.
extension String {
    static func localized(_ text: String) -> String { text }
}
enum PulseStorage {
    static let directory = URL.applicationSupportDirectory.appending(path: "Pulse")
    static func prepare() { exit(2) }
}
struct ProviderInputs {
    static let current = Self()
    var processes: (any Lookup)? { nil }
    func home() -> String { NSHomeDirectory() }
    protocol Lookup { func find(_ name: String) -> URL? }
}

private final class NoRedirect: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask,
                    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
                    completionHandler: @escaping @Sendable (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

struct Job: Decodable {
    let source: String?
    let provider: String
    let action: String
    let method: String?
    let url: String?
    let headers: [String: String]?
    let body: Data?
    let seconds: Double?
}

struct Preparation: Encodable {
    var source: String
    var credential: String?
    var settings: [String: String] = [:]
    var binaries: [String: String] = [:]
    var proxy: [String: String]?
    var offline = false
    var os: String
}

private struct Exchange: Encodable {
    let status: Int
    let headers: [String: String]
    let body: Data
}

@main
struct SmokeHost {
    static func send<T: Encodable>(_ value: T) {
        guard let data = try? JSONEncoder().encode(value) else { exit(2) }
        FileHandle.standardOutput.write(data)
    }

    // Never turn a direct invocation into a credential-printing command.
    private static func privateChannel() -> Bool {
        var path = [CChar](repeating: 0, count: 4096)
        let length = proc_pidpath(getppid(), &path, UInt32(path.count))
        guard length > 0, let executable = Bundle.main.executableURL else { return false }
        let parent = String(decoding: path.prefix(Int(length)).prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
        let sibling = executable.deletingLastPathComponent().appending(path: "pulse-core")
        // /var and /private/var may name the same directory.
        var expected = stat(), actual = stat(), info = stat()
        return lstat(sibling.path, &expected) == 0 && stat(parent, &actual) == 0 &&
            expected.st_dev == actual.st_dev && expected.st_ino == actual.st_ino &&
            fstat(STDOUT_FILENO, &info) == 0 && (info.st_mode & S_IFMT) == S_IFIFO
    }

    static func main() async {
        guard privateChannel(),
              let job = try? JSONDecoder().decode(Job.self, from: FileHandle.standardInput.readDataToEndOfFile())
        else { exit(2) }
        guard let provider = Provider(rawValue: job.provider) else { return send(["error": "unsupportedProvider"]) }
        #if SMOKE_FIXTURES
        let prefs = Fixtures.preferences
        #else
        guard ProcessInfo.processInfo.environment["TEST_PROVIDER"] == nil else { exit(2) }
        let prefs = UserDefaults.standard.persistentDomain(forName: "io.github.qunqin24.Pulse") ?? [:]
        #endif
        guard let enabled = prefs["settings.enabledProviders"] as? [String], enabled.contains(job.provider)
        else { return send(["error": "disabled"]) }
        var policy = NetworkProxySettings.default
        if let raw = prefs["settings.networkProxy"] {
            guard let data = raw as? Data, let decoded = try? JSONDecoder().decode(NetworkProxySettings.self, from: data)
            else { return send(["error": "proxy"]) }
            policy = decoded.recovered
        }
        if job.action == "prepare" {
            let sources = prefs["settings.sources"] as? [String: String]
            let source = job.source ?? sources?[job.provider] ?? "automatic"
            guard source != "desktopApp" || provider == .claudeCode || provider == .antigravity
            else { return send(["error": "unsupportedRoute"]) }
            let version = ProcessInfo.processInfo.operatingSystemVersion
            var input = Preparation(source: source, proxy: policy.processEnvironment(over: [:]),
                                    os: "\(version.majorVersion).\(version.minorVersion).\(version.patchVersion)")
            prepare(provider, prefs, &input)
            send(input)
        } else if job.action == "http" {
            await exchange(provider, job, policy)
        } else {
            exit(2)
        }
    }

    static func prepare(_ provider: Provider, _ prefs: [String: Any], _ input: inout Preparation) {
        #if SMOKE_FIXTURES
        let locate = Fixtures.locate
        let offline = { false }
        let key = Fixtures.key
        #else
        let key = { (provider: Provider, slot: String?) in APIKeyStore.key(for: provider, slot: slot) }
        #endif
        switch provider {
        case .claudeCode:
            if input.source != "tooling" { input.binaries["security"] = locate("security") }
        case .codex:
            if input.source != "endpoint" { input.binaries["codex"] = locate("codex") }
        case .kiro:
            input.binaries["kiro-cli"] = locate("kiro-cli")
        case .antigravity:
            if input.source == "desktopApp" { return }
            // The probe has no access to other processes' environments.
            input.source = "tooling"
            input.binaries["agy"] = locate("agy")
            input.offline = offline()
        case .deepSeek, .openCodeGo:
            if provider == .deepSeek { input.settings["currency"] = prefs["settings.deepSeekCurrency"] as? String }
            if input.source == "browserSession" {
                input.credential = key(provider, "console")
            } else {
                input.credential = key(provider, nil)
                if input.source == "automatic" {
                    input.settings["console"] = key(provider, "console")
                }
            }
        default:
            if input.source != "savedLogin" { input.credential = key(provider, nil) }
        }
    }

    static func locate(_ name: String) -> String? {
        let home = NSHomeDirectory()
        let path = ProcessInfo.processInfo.environment["PATH"] ?? ""
        let folders = path.split(separator: ":").filter { $0.hasPrefix("/") }
        var candidates = folders.map { "\($0)/\(name)" }
        switch name {
        case "security": return "/usr/bin/security"
        case "kiro-cli":
            candidates += ["/opt/homebrew/bin/kiro-cli", "/usr/local/bin/kiro-cli", "\(home)/bin/kiro-cli",
                           "\(home)/.local/bin/kiro-cli", "/Applications/Kiro CLI.app/Contents/MacOS/kiro-cli",
                           "/Applications/Kiro.app/Contents/Resources/app/bin/kiro-cli"]
        case "codex":
            func bundled(_ app: String) -> [String] {
                ["\(app)/Contents/Resources/codex-cli/bin/codex", "\(app)/Contents/Resources/codex"]
            }
            if let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.openai.codex") {
                candidates += bundled(app.path)
            }
            candidates += CommandLocator.directories(home: home).map { "\($0)/codex" }
            for app in ["/Applications/Codex.app", "\(home)/Applications/Codex.app",
                        "/Applications/ChatGPT.app", "\(home)/Applications/ChatGPT.app"] {
                candidates += bundled(app)
            }
            candidates += CommandLocator.managed(name, home: home) {
                (try? FileManager.default.contentsOfDirectory(atPath: $0))?.sorted() ?? []
            }
        case "agy":
            candidates = CommandLocator.candidates(name, home: home, path: folders.joined(separator: ":")) {
                (try? FileManager.default.contentsOfDirectory(atPath: $0))?.sorted() ?? []
            }
            if let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.google.GeminiMacOS") {
                candidates += ["\(home)/.gemini/bin/agy", app.appending(path: "Contents/Helpers/agy").path]
            }
        default: return nil
        }
        return candidates.first { FileManager.default.isExecutableFile(atPath: $0) }
    }

    private static func offline() -> Bool {
        let monitor = NWPathMonitor()
        let received = DispatchSemaphore(value: 0)
        let offline = OSAllocatedUnfairLock(initialState: true)
        monitor.pathUpdateHandler = { path in
            offline.withLock { $0 = path.status != .satisfied }
            received.signal()
        }
        monitor.start(queue: DispatchQueue.global())
        defer { monitor.cancel() }
        guard received.wait(timeout: .now() + 2) == .success else { return true }
        return offline.withLock { $0 }
    }

    static func exchange(_ provider: Provider, _ job: Job, _ policy: NetworkProxySettings) async {
        guard let method = job.method, let address = job.url, provider.accepts(method, address),
              let url = URL(string: address), let seconds = job.seconds, (0...60).contains(seconds),
              let headers = job.headers else { exit(2) }
        var request = URLRequest(url: url, timeoutInterval: seconds)
        request.httpMethod = method
        request.httpBody = job.body
        for (name, value) in headers {
            guard !value.unicodeScalars.contains(where: CharacterSet.controlCharacters.contains),
                  ["accept", "authorization", "anthropic-beta", "user-agent", "chatgpt-account-id",
                   "content-type", "xi-api-key", "cookie", "accept-language", "x-org-id"].contains(name.lowercased())
            else { exit(2) }
            request.setValue(value, forHTTPHeaderField: name)
        }
        NetworkSession.apply(policy)
        let config = NetworkSession.configured(.ephemeral)
        config.urlCache = nil
        config.urlCredentialStorage = nil
        config.httpCookieStorage = nil
        config.httpShouldSetCookies = false
        config.httpCookieAcceptPolicy = .never
        config.timeoutIntervalForResource = seconds
        #if SMOKE_FIXTURES
        config.protocolClasses = [Fixtures.self]
        #endif
        let session = URLSession(configuration: config, delegate: NoRedirect(), delegateQueue: nil)
        defer { session.invalidateAndCancel() }
        do {
            let (bytes, response) = try await session.bytes(for: request)
            guard let http = response as? HTTPURLResponse else { exit(2) }
            var body = Data()
            for try await byte in bytes {
                guard body.count < 8 * 1024 * 1024 else { exit(2) }
                body.append(byte)
            }
            var fields: [String: String] = [:]
            fields["Content-Type"] = http.value(forHTTPHeaderField: "Content-Type")
            send(Exchange(status: http.statusCode, headers: fields, body: body))
        } catch {
            exit(2)
        }
    }
}
