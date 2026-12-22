import Foundation
@testable import Pulse

enum ParityFailure: Error {
    case input, fixture, unsupportedRoute, unexpected, missing, method, url, headers, body, stale
    case request(Int, String)
    case scenario(String, Int, String)
}

enum ParityData {
    static let substitutions = [
        "<<NAN_SESSION>>": #"{"pulseSession":1,"browser":"chrome","cookies":[{"name":"session","value":"test-cookie-0001","domain":"nan.builders","hostOnly":false,"path":"/","secure":true},{"name":"dash","value":"test-other-0001","domain":"cloud.nan.builders","hostOnly":true,"path":"/","secure":true},{"name":"api","value":"test-token-0001","domain":"cloud-api.nan.builders","hostOnly":true,"path":"/api/usage","secure":true},{"name":"_ga","value":"test-key-0001","domain":"nan.builders","hostOnly":false,"path":"/","secure":false}]}"#,
        "<<AGENT1>>": "PulseTestBrowser/1",
        "<<AGENT2>>": "PulseTestBrowser/2",
        "<<PASTED_AGENT>>": "PulseTestPasted/1",
        "<<WINDSURF>>": #"{"devin_session_token":"test-token-0001","devin_auth1_token":"test-key-0002","devin_account_id":"test-user-0001","devin_primary_org_id":"org_test0001"}"#,
        "<<KEY>>": "test-key-0001", "<<KEY2>>": "test-key-0002", "<<TOKEN>>": "test-token-0001",
        "<<COOKIE>>": "test-cookie-0001", "<<ADDRESS>>": "https://gateway.invalid/v1",
        "<<HTTP_ADDRESS>>": "http://gateway.invalid", "<<USER>>": "test-user-0001",
        "<<TEAM>>": "test-team-0001", "<<OTHER>>": "test-other-0001",
        "<<BARE_ADDRESS>>": "gateway.invalid/v1", "<<BLANK>>": " ", "<<EMPTY>>": "",
        "<<ORG>>": "org_test0001",
        // Synthetic subject and expiry only. Neither segment is a real signature.
        "<<SESSION>>": "sample.eyJzdWIiOiJ0ZXN0LXVzZXItMDAwMSIsImV4cCI6MjA1MTIyMjQwMH0.invalid",
    ]

    static func expand(_ text: String) -> String {
        substitutions.reduce(text) { $0.replacingOccurrences(of: $1.key, with: $1.value) }
    }

    static func masked(_ text: String) -> String {
        substitutions.filter { !$0.value.trimmingCharacters(in: .whitespaces).isEmpty }
            .sorted { $0.value.count > $1.value.count }
            .reduce(text) { $0.replacingOccurrences(of: $1.value, with: $1.key) }
    }

    static func json(_ value: Any) throws -> Data {
        try JSONSerialization.data(withJSONObject: value, options: [.sortedKeys, .withoutEscapingSlashes, .fragmentsAllowed])
    }

    static func bytes(_ value: Any?) throws -> Data? {
        if value == nil || value is NSNull { return nil }
        guard let spec = value as? ParityObject, spec.count == 1 else { throw ParityFailure.body }
        if let text = spec["text"] as? String { return Data(expand(text).utf8) }
        if let encoded = spec["base64"] as? String, let data = Data(base64Encoded: encoded) { return data }
        if let object = spec["json"] { return Data(expand(String(decoding: try json(object), as: UTF8.self)).utf8) }
        guard let name = spec["fixture"] as? String, !name.contains("/"), !name.contains("\\"),
              name != ".", name != "..",
              let url = Bundle.module.url(forResource: name, withExtension: nil, subdirectory: "Fixtures"),
              url.resolvingSymlinksInPath().deletingLastPathComponent().lastPathComponent == "Fixtures"
        else { throw ParityFailure.fixture }
        let data = try Data(contentsOf: url)
        if let text = String(data: data, encoding: .utf8) { return Data(expand(text).utf8) }
        return data
    }

    static func params(_ string: String) -> [String] {
        string.split(separator: "&").map { pair in
            pair.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false).map {
                let text = $0.replacingOccurrences(of: "+", with: " ")
                return text.removingPercentEncoding ?? text
            }.joined(separator: "\u{0}")
        }.sorted()
    }

    static func sameURL(_ expected: String, _ actual: URL) -> Bool {
        guard var a = URLComponents(string: expected),
              var b = URLComponents(url: actual, resolvingAgainstBaseURL: false),
              params(a.percentEncodedQuery ?? "") == params(b.percentEncodedQuery ?? "") else { return false }
        a.query = nil
        b.query = nil
        return a == b
    }

    // JSONSerialization does not preserve dictionary order across test processes.
    static func recordedBody(_ data: Data, _ contentType: String?) throws -> Data {
        guard contentType?.lowercased().split(separator: ";").first == "application/json" else { return data }
        return try json(JSONSerialization.jsonObject(with: data, options: .fragmentsAllowed))
    }

    static func sameBody(_ a: Data?, _ b: Data?, _ contentType: String?) throws -> Bool {
        guard let a, let b else { return a == b }
        switch contentType?.lowercased().split(separator: ";").first {
        case "application/json":
            return try recordedBody(a, contentType) == recordedBody(b, contentType)
        case "application/x-www-form-urlencoded":
            return params(String(decoding: a, as: UTF8.self)) == params(String(decoding: b, as: UTF8.self))
        default: return a == b
        }
    }
}

/// Only installed on the exporter's ephemeral session. One test processes all
/// scenarios sequentially. URLProtocol callbacks may arrive on different queues.
final class ParityReplay: URLProtocol, @unchecked Sendable {
    private final class Tape: @unchecked Sendable {
        let lock = NSLock()
        var exchanges: [ParityObject] = []
        var sent: [ParityObject] = []
        var concurrent = 0..<0
        var awaitBatch = false
        var pending: [Int: ParityReplay] = [:]
        var failure: ParityFailure?
    }
    private static let tape = Tape()

    static func begin(_ exchanges: [ParityObject], concurrent: Range<Int> = 0..<0, awaitBatch: Bool = false) {
        tape.lock.withLock {
            tape.exchanges = exchanges
            tape.concurrent = concurrent
            tape.awaitBatch = awaitBatch
            tape.pending = [:]
            tape.sent = []
            tape.failure = nil
        }
    }

    static func finish() throws -> [ParityObject] {
        try tape.lock.withLock {
            defer { tape.pending = [:] }
            if let failure = tape.failure { throw failure }
            guard tape.sent.count == tape.exchanges.count else { throw ParityFailure.missing }
            return tape.sent
        }
    }

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {
        Self.tape.lock.withLock {
            Self.tape.pending = Self.tape.pending.filter { $0.value !== self }
        }
    }

    override func startLoading() {
        // Schedule only sibling async-let requests in declaration order. All
        // requests still pass through the same strict, sequential replay.
        let tape = Self.tape
        let results: [(ParityReplay, HTTPURLResponse?, Data)] = tape.lock.withLock {
            var ready: [(ParityReplay, HTTPURLResponse?, Data)] = []
            let first = tape.sent.count
            var slot = first
            if tape.concurrent.contains(first), let url = request.url {
                guard let index = tape.concurrent.first(where: { i in
                    guard i >= first, tape.exchanges.indices.contains(i),
                          let spec = tape.exchanges[i]["request"] as? ParityObject,
                          let address = spec["url"] as? String else { return false }
                    return ParityData.sameURL(ParityData.expand(address), url)
                }), tape.pending[index] == nil else {
                    tape.failure = tape.failure ?? .request(first + 1, "unexpected concurrent request")
                    defer { tape.pending = [:] }
                    return (Array(tape.pending.values) + [self]).map { ($0, nil, Data()) }
                }
                slot = index
            }
            tape.pending[slot] = self
            // Codebuff cancels its subscription task on a usage error. Let
            // both siblings reach URLProtocol before delivering either reply.
            if tape.awaitBatch, tape.concurrent.contains(first),
               !tape.concurrent.allSatisfy({ tape.pending[$0] != nil }) {
                return []
            }
            while let task = tape.pending.removeValue(forKey: tape.sent.count) {
                do {
                    let (response, data) = try task.replay(tape)
                    ready.append((task, response, data))
                } catch {
                    let reason = (error as? ParityFailure) ?? .input
                    tape.failure = tape.failure ?? .request(tape.sent.count + 1, String(describing: reason))
                    ready.append((task, nil, Data()))
                    ready += tape.pending.values.map { ($0, nil, Data()) }
                    tape.pending = [:]
                    break
                }
            }
            return ready
        }
        for (task, response, data) in results {
            task.deliver(response, data)
        }
    }

    private func deliver(_ response: HTTPURLResponse?, _ data: Data) {
        do {
            guard let response else { throw URLError(.cannotConnectToHost) }
            client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
            client?.urlProtocol(self, didLoad: data)
            client?.urlProtocolDidFinishLoading(self)
        } catch {
            client?.urlProtocol(self, didFailWithError: URLError(.cannotConnectToHost))
        }
    }

    private func replay(_ tape: Tape) throws -> (HTTPURLResponse?, Data) {
        guard tape.failure == nil, tape.sent.count < tape.exchanges.count else { throw ParityFailure.unexpected }
        let exchange = tape.exchanges[tape.sent.count]
        guard let wanted = exchange["request"] as? ParityObject,
              let reply = exchange["response"] as? ParityObject,
              let method = request.httpMethod, method == wanted["method"] as? String else { throw ParityFailure.method }
        guard let url = request.url, let address = wanted["url"] as? String,
              ParityData.sameURL(ParityData.expand(address), url) else { throw ParityFailure.url }
        guard let keys = (wanted["headers"] ?? [String: String]()) as? [String: String] else { throw ParityFailure.headers }
        var headers: [String: String] = [:]
        for (name, expected) in keys {
            guard let value = request.value(forHTTPHeaderField: name), value == ParityData.expand(expected)
            else { throw ParityFailure.headers }
            headers[name] = ParityData.masked(value)
        }
        var body = request.httpBody
        if let stream = request.httpBodyStream {
            stream.open()
            defer { stream.close() }
            var bytes = Data()
            var buffer = [UInt8](repeating: 0, count: 4096)
            while true {
                let count = stream.read(&buffer, maxLength: 4096)
                guard count >= 0 else { throw ParityFailure.body }
                if count == 0 { break }
                bytes.append(contentsOf: buffer.prefix(count))
            }
            body = bytes
        }
        guard try ParityData.sameBody(ParityData.bytes(wanted["body"]), body, request.value(forHTTPHeaderField: "Content-Type"))
        else { throw ParityFailure.body }
        var actual: ParityObject = ["method": method, "url": ParityData.masked(url.absoluteString),
                                    "headers": headers, "body": NSNull()]
        if let body {
            let recorded = try ParityData.recordedBody(body, request.value(forHTTPHeaderField: "Content-Type"))
            if let text = String(data: recorded, encoding: .utf8) {
                actual["body"] = ["text": ParityData.masked(text)]
            } else {
                actual["body"] = ["base64": recorded.base64EncodedString()]
            }
        }
        tape.sent.append(actual)
        if reply["error"] as? String == "unreachable" { return (nil, Data()) }
        guard let status = reply["status"] as? Int,
              let fields = (reply["headers"] ?? [String: String]()) as? [String: String],
              let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil,
                                             headerFields: fields.mapValues(ParityData.expand))
        else { throw ParityFailure.input }
        return (response, try ParityData.bytes(reply["body"]) ?? Data())
    }
}
