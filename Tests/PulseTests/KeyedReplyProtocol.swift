import Foundation

/// A stand-in for a provider's API that answers each bearer key with the
/// reply a test filed under it, and writes down every address that key was
/// sent to. Keyed by the token so suites running side by side cannot see each
/// other's replies; a key nothing was filed for gets an empty 401.
final class KeyedReplyProtocol: URLProtocol, @unchecked Sendable {
    nonisolated(unsafe) private static var replies: [String: (status: Int, body: Data)] = [:]
    nonisolated(unsafe) private static var asked: [String: [URL]] = [:]
    private static let lock = NSLock()

    static func file(_ status: Int, _ body: Data, for key: String) {
        lock.withLock { replies[key] = (status, body) }
    }

    static func urls(for key: String) -> [URL] {
        lock.withLock { asked[key] ?? [] }
    }

    /// An ephemeral session that sends everything here.
    static var session: URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [KeyedReplyProtocol.self]
        return URLSession(configuration: configuration)
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        let key = String((request.value(forHTTPHeaderField: "Authorization") ?? "").dropFirst("Bearer ".count))
        let url = request.url!
        let reply = Self.lock.withLock { () -> (status: Int, body: Data)? in
            Self.asked[key, default: []].append(url)
            return Self.replies[key]
        } ?? (401, Data())
        let response = HTTPURLResponse(url: url, statusCode: reply.status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: reply.body)
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() {}
}
