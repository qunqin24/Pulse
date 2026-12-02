// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CryptoKit
import Foundation

/// Where a self-hosted gateway lives, as the reader typed it.
///
/// **A trust boundary, not a convenience.** These providers are *told* where to
/// go, so Pulse can be pointed at any host with a credential attached; the
/// checks are about where the bearer token may go, not whether a string parses.
/// Shared so a second copy of the rule cannot be forgotten when tightened.
enum GatewayAddress {
    /// - A scheme is assumed when none is typed (`gateway.example.com`), and it
    ///   is **https**, never http.
    /// - Plain http only where nothing can intercept: loopback, a private
    ///   network, or `.local`. On a public host it is **refused rather than
    ///   upgraded**: silently rewriting an address is how a credential ends up
    ///   somewhere unexpected.
    /// - No user info or fragment (URLs whose host is not what the eye lands on).
    /// - No query: a query pasted from a dashboard link would be forwarded with
    ///   the key.
    ///
    /// - Parameters:
    ///   - typed: the address as entered.
    ///   - path: the route to reach, beginning with `/`.
    ///   - trimming: suffixes dropped before the route is appended; the base URL
    ///     from a client's config usually ends in `/v1`, and appending blindly
    ///     makes `/v1/v1/…`.
    static func url(from typed: String, path: String, trimming: [String] = []) -> URL? {
        let trimmed = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        let text = trimmed.contains("://") ? trimmed : "https://\(trimmed)"
        guard var parts = URLComponents(string: text) else { return nil }

        let scheme = (parts.scheme ?? "").lowercased()
        guard scheme == "https" || scheme == "http" else { return nil }
        guard let host = parts.host, !host.isEmpty else { return nil }
        guard parts.user == nil, parts.password == nil else { return nil }
        guard parts.fragment == nil, parts.query == nil else { return nil }
        guard scheme == "https" || allowsPlainHTTP(host) else { return nil }

        parts.path = root(of: parts.path, trimming: trimming) + path
        return parts.url
    }

    /// For the cache. The deployment is the root as it will be asked, so `host`,
    /// `https://host/` and `https://host/v1` are one server; the key is named by
    /// its SHA-256 (a different key is a different account). Nil without a
    /// usable address or key.
    static func scope(of typed: String?, key: String?) -> UsageScope? {
        guard let typed, let key, !key.isEmpty,
              let root = url(from: typed, path: "", trimming: ["/v1"])
        else { return nil }
        let fingerprint = SHA256.hash(data: Data(key.utf8)).map { String(format: "%02x", $0) }.joined()
        return UsageScope(route: .endpoint, organization: root.absoluteString.lowercased(), identity: fingerprint)
    }

    /// What Settings checks on Save, so the address is reported wrong once, not per endpoint.
    static func isUsable(_ typed: String) -> Bool {
        url(from: typed, path: "/") != nil
    }

    /// Longest suffix first, so `/v1/usage` is not left as `/usage` by a rule
    /// meant to strip `/v1`.
    static func root(of typed: String, trimming: [String]) -> String {
        var path = typed
        while path.hasSuffix("/") { path.removeLast() }

        for suffix in trimming.sorted(by: { $0.count > $1.count }) where path.hasSuffix(suffix) {
            path.removeLast(suffix.count)
            while path.hasSuffix("/") { path.removeLast() }
            break
        }
        return path
    }

    /// Loopback, RFC 1918, link-local, IPv6 loopback/unique-local/link-local
    /// and `.local`: demanding a certificate there would rule out the ordinary
    /// home gateway.
    static func allowsPlainHTTP(_ host: String) -> Bool {
        let name = host.lowercased().trimmingCharacters(in: CharacterSet(charactersIn: "[]"))

        if name == "localhost" || name.hasSuffix(".localhost") { return true }
        if name == "::1" { return true }
        if name.hasSuffix(".local") { return true }
        // Unique-local (fc00::/7) and link-local (fe80::/10). The colon test is
        // what keeps a *name* beginning "fd" out of this.
        if name.contains(":"),
           name.hasPrefix("fc") || name.hasPrefix("fd") || name.hasPrefix("fe80:") {
            return true
        }

        let octets = name.split(separator: ".", omittingEmptySubsequences: false)
        guard octets.count == 4 else { return false }
        let numbers = octets.compactMap { UInt8($0) }
        guard numbers.count == 4 else { return false }

        switch (numbers[0], numbers[1]) {
        case (127, _), (10, _), (192, 168), (169, 254): return true
        case (172, 16...31): return true
        default: return false
        }
    }
}
