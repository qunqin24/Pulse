// Compiled into the test host only. Never discover a local tool or login.
import Foundation

final class Fixtures: URLProtocol, @unchecked Sendable {
    static var mode: String? { ProcessInfo.processInfo.environment["TEST_MODE"] }
    static var preferences: [String: Any] {
        let enabled = ProcessInfo.processInfo.environment["TEST_PROVIDER"] ?? ""
        return [
            "settings.enabledProviders": [enabled],
            "settings.sources": ["codex": mode == "endpoint" ? "endpoint" : "tooling",
                                 "claudeCode": mode == "unsupportedRoute" ? "savedLogin" : "endpoint",
                                 "codebuff": "savedLogin"],
            "settings.networkProxy": mode == "proxy" ? Data() : Data(#"{"mode":"direct","host":"","kind":"http"}"#.utf8),
        ]
    }

    static func locate(_ name: String) -> String? {
        let root = ProcessInfo.processInfo.environment["HOME"] ?? ""
        return ["kiro-cli", "codex", "agy"].contains(name) ? "\(root)/\(name)" : nil
    }

    static func key(_ provider: Provider, _ slot: String?) -> String? {
        switch provider {
        case .zed: return "zed.session=private-example"
        case .ollamaCloud: return "wos-session=private-example"
        case .claudeCode, .codebuff, .antigravity, .kiro, .codex: exit(2)
        default: return slot == nil ? "private-example" : nil
        }
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        guard let url = request.url else { exit(2) }
        let file: String
        var header = "Authorization"
        switch url.host() {
        case "chatgpt.com":
            guard request.value(forHTTPHeaderField: "ChatGPT-Account-Id") == "synthetic" else { exit(2) }
            file = ""
        case "api.anthropic.com": file = "claude-usage-product-share.json"
        case "api.deepseek.com": file = "deepseek-balance.json"
        case "api.kimi.com": file = "kimi-code-normal.json"
        case "opencode.ai": file = "opencode-go-normal.json"
        case "api.elevenlabs.io": file = "elevenlabs-subscription.json"; header = "xi-api-key"
        case "api.synthetic.new": file = "synthetic-quotas.json"
        case "api.venice.ai": file = "venice-balance.json"
        case "cloud.zed.dev": file = "zed-billing-usage.json"; header = "Cookie"
        case "ollama.com": file = "ollama-page-normal.html"; header = "Cookie"
        case "www.codebuff.com":
            file = request.httpMethod == "POST" ? "codebuff-usage.json" : "codebuff-subscription.json"
        default: exit(2)
        }
        let mime = file.hasSuffix(".html") ? "text/html" : "application/json"
        let status = Self.mode == "refused" ? 401 : 200
        let sample = Data(#"{"credits":{"balance":"12.30"},"rate_limit":{"primary_window":{"used_percent":14,"limit_window_seconds":18000}}}"#.utf8)
        guard request.value(forHTTPHeaderField: header)?.contains("private-example") == true,
              let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: ["Content-Type": mime]),
              let data = file.isEmpty ? sample : try? Data(contentsOf: URL(fileURLWithPath: "Tests/PulseTests/Fixtures/" + file))
        else { exit(2) }
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }
}
