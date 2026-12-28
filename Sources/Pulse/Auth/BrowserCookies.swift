// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import CommonCrypto
import Foundation
import SQLite3

/// Reading one site's session cookie out of the browser the user signed in
/// with, so they don't have to copy it from developer tools by hand.
///
/// **Only one host's cookies are ever looked at, and only the names that
/// actually authenticate survive** — the caller passes a filter and everything
/// else is dropped before it leaves this file. Nothing is stored here; what
/// comes back goes straight into the caller's own encrypted store.
///
/// This exists because Ollama has no quota API: the figures come from a
/// signed-in page, so a browser session is the only credential. Every other
/// provider borrows a login its own tool stored.
///
/// **What it costs is different per browser, and the user has to be told.**
/// Firefox keeps cookies in plain SQLite and needs no permission at all.
/// Safari's file is inside its container and needs Full Disk Access, which is
/// granted per application — so a `swift run` build cannot have it and only
/// the bundled app can. Chromium encrypts its values with a key kept in the
/// login keychain, so reading them raises the "Pulse wants to use your
/// confidential information" prompt.
///
/// **The default browser is tried first regardless**, deliberately over trying
/// the free ones first: it is where the user is actually signed in, and the
/// others may hold a months-stale session, which is worse than a prompt. Each
/// browser is independent: one failing tells the next nothing.
enum BrowserCookies {
    enum Browser: String, CaseIterable, Identifiable, Sendable {
        var id: String { rawValue }

        case firefox
        case safari
        case chrome
        case edge
        case brave
        case vivaldi
        case arc
        case egoLite

        var name: String {
            switch self {
            case .firefox: "Firefox"
            case .safari: "Safari"
            case .chrome: "Chrome"
            case .edge: "Edge"
            case .brave: "Brave"
            case .vivaldi: "Vivaldi"
            case .arc: "Arc"
            case .egoLite: "ego lite"
            }
        }

        /// What the browser calls its key in the login keychain.
        ///
        /// **Not the display name**, which is the mistake this replaced: Edge is
        /// shown as "Edge" and stores its key under "Microsoft Edge Safe
        /// Storage", so a name built from the display name found nothing, failed
        /// silently, and fell through to a browser the user never signed in to.
        var keychainService: String? {
            switch self {
            case .firefox, .safari: nil
            case .chrome: "Chrome Safe Storage"
            case .edge: "Microsoft Edge Safe Storage"
            case .brave: "Brave Safe Storage"
            case .vivaldi: "Vivaldi Safe Storage"
            case .arc: "Arc Safe Storage"
            case .egoLite: "ego safe storage"
            }
        }

        /// Whether reading this one raises a prompt the user has to answer.
        /// Asked before anything is attempted, so the prompt is never a
        /// surprise.
        var promptsForKeychain: Bool {
            switch self {
            case .firefox, .safari: false
            case .chrome, .edge, .brave, .vivaldi, .arc, .egoLite: true
            }
        }
    }

    /// One cookie as the browser stores it: the pair, and where it may be
    /// sent. A store row for `host` and every subdomain of it comes back, so
    /// without its scope a cookie one subdomain set would be sent to
    /// another (`ImportedSession`).
    struct Cookie: Sendable, Equatable, Codable {
        let name: String
        let value: String
        /// The domain, lowercased and without its leading dot.
        let domain: String
        /// Set without a `Domain` attribute, so sent to `domain` itself and
        /// never to its subdomains. Every store writes such a row's host
        /// without the leading dot a `Domain` cookie's has.
        let hostOnly: Bool
        let path: String
        /// Sent only over HTTPS.
        let secure: Bool

        init(name: String, value: String, domain: String, hostOnly: Bool, path: String, secure: Bool) {
            self.name = name
            self.value = value
            self.domain = domain
            self.hostOnly = hostOnly
            self.path = path
            self.secure = secure
        }

        /// A row as a store has it: `host` with a leading dot for a cookie
        /// its subdomains share, without one for a host-only cookie.
        init(name: String, value: String, host: String, path: String, secure: Bool) {
            let lowered = host.lowercased()
            self.init(
                name: name,
                value: value,
                domain: lowered.hasPrefix(".") ? String(lowered.dropFirst()) : lowered,
                hostOnly: !lowered.hasPrefix("."),
                path: path.isEmpty ? "/" : path,
                secure: secure
            )
        }

        /// Whether a browser would send this cookie with a request to `url`,
        /// by RFC 6265 §5.4: the host domain-matches (exactly, for a
        /// host-only cookie), the path path-matches, and a secure cookie
        /// goes only over HTTPS.
        func isSent(to url: URL) -> Bool {
            guard let host = url.host(percentEncoded: false)?.lowercased(), !host.isEmpty else { return false }
            if secure, url.scheme?.lowercased() != "https" { return false }
            return Self.domainMatches(host, domain, hostOnly: hostOnly)
                && Self.pathMatches(url.path(percentEncoded: true), path)
        }

        /// §5.1.3, with §5.4's host-only rule. An IP address matches only
        /// itself.
        static func domainMatches(_ host: String, _ domain: String, hostOnly: Bool) -> Bool {
            guard !domain.isEmpty else { return false }
            if host == domain { return true }
            guard !hostOnly, host.hasSuffix("." + domain) else { return false }
            let isAddress = host.contains(":") || host.split(separator: ".").allSatisfy { $0.allSatisfy(\.isNumber) }
            return !isAddress
        }

        /// §5.1.4: the cookie's path is the request's, or a prefix of it
        /// that ends at a `/`.
        static func pathMatches(_ requestPath: String, _ cookiePath: String) -> Bool {
            let request = requestPath.isEmpty ? "/" : requestPath
            if request == cookiePath { return true }
            guard request.hasPrefix(cookiePath) else { return false }
            return cookiePath.hasSuffix("/") || request.dropFirst(cookiePath.count).first == "/"
        }
    }

    struct Found: Sendable {
        let browser: Browser
        /// What `keep` made of every cookie found, as one header.
        let header: String
        /// The same cookies with their scope: every row read whose name
        /// `keep` kept.
        var cookies: [Cookie] = []
    }

    /// Cookies a site keeps on its parent domain and a browser sends along:
    /// Xiaomi's `userId` is on `.mi.com`, not on `mimo.mi.com`.
    ///
    /// Only the named ones, and only those the domain shares with its
    /// subdomains: the leading dot leaves out a host-only row and every other
    /// subdomain's.
    struct Shared: Sendable {
        let domain: String
        let names: Set<String>

        func rows(_ read: (String) -> [Cookie]) -> [Cookie] {
            read(".\(domain)").filter { names.contains($0.name) }
        }
    }

    /// Every cookie found for `host`, browser by browser, quietest first.
    ///
    /// `shared` adds named cookies of a parent domain, from the same store the
    /// host's were found in, so two profiles' sign-ins are never mixed.
    ///
    /// `keep` is the caller's filter: it is handed a `name=value; …` header and
    /// returns what is worth keeping, or nil. Anything it does not keep is
    /// discarded here and never leaves the process.
    static func session(
        forHost host: String,
        sharing shared: Shared? = nil,
        allowing browsers: [Browser] = Browser.allCases,
        keep: (String) -> String?
    ) -> Found? {
        for browser in browsers {
            let rows: [Cookie]
            switch browser {
            case .firefox: rows = firefox(host: host, shared: shared)
            case .safari: rows = safari(host: host, shared: shared)
            default: rows = chromium(browser, host: host, shared: shared)
            }

            guard !rows.isEmpty else { continue }
            let header = rows.map { "\($0.name)=\($0.value)" }.joined(separator: "; ")
            if let kept = keep(header) {
                let names = Set(kept.split(separator: ";").compactMap { pair in
                    pair.split(separator: "=", maxSplits: 1).first.map { $0.trimmingCharacters(in: .whitespaces) }
                })
                return Found(browser: browser, header: kept, cookies: rows.filter { names.contains($0.name) })
            }
        }

        return nil
    }

    /// Which browsers are actually installed and have a cookie store, **the
    /// default one first** — so the first thing tried is where the session
    /// actually is, and the UI can say what it is about to open.
    static func present(_ browsers: [Browser] = Browser.allCases) -> [Browser] {
        let installed = browsers.filter { browser in
            switch browser {
            case .firefox: !firefoxStores().isEmpty
            case .safari: !safariStores().isEmpty
            default: !chromiumStores(browser).isEmpty
            }
        }

        // Moved to the front rather than sorted: "is it the default" is not an
        // ordering, and `sorted` given something that isn't one is free to
        // return anything at all.
        guard let preferred = preferred(), installed.contains(preferred) else { return installed }
        return [preferred] + installed.filter { $0 != preferred }
    }

    /// What **Default browser** reads: this Mac's default browser, when it is
    /// one of `candidates`, and nothing else. Not the default and then the
    /// rest: each Chromium browser asks for the keychain on its own, and a
    /// session found in a browser the reader did not mean is no help.
    static func defaultOnly(among candidates: [Browser]) -> [Browser] {
        guard let preferred = preferred(), candidates.contains(preferred) else { return [] }
        return [preferred]
    }

    /// The browsers whose cookies are on disk but macOS would not let Pulse
    /// open — Full Disk Access, or since macOS 26 the separate permission to
    /// read other apps' data, which an update of an ad-hoc signed app loses.
    ///
    /// Asked only after a read found nothing, so Settings can say *why*. A
    /// refusal and a missing session look the same from `session`, and one
    /// said as the other sent somebody to sign in again at a site where they
    /// were already signed in (issue #101). A refused folder is not even
    /// listed, so `present()` leaves the browser out and this has to look
    /// for itself.
    static func refused(_ browsers: [Browser] = Browser.allCases) -> [Browser] {
        browsers.filter { browser in
            switch browser {
            case .firefox:
                return isRefused(firefoxRoot, folder: true)
                    || firefoxStores().contains { isRefused($0, folder: false) }
            case .safari:
                return safariCandidates.contains { isRefused($0, folder: false) }
            default:
                guard let root = chromiumRoot(browser) else { return false }
                return isRefused(root, folder: true)
                    || chromiumStores(browser).contains { isRefused($0, folder: false) }
            }
        }
    }

    /// What Settings says when a read found nothing and some store was
    /// refused, or nil when none was. One browser is named — the default one
    /// when it is among them — because the remedy is the same for all.
    static func refusalMessage(_ refused: [Browser]) -> String? {
        guard let first = refused.first else { return nil }
        let named = preferred().flatMap { refused.contains($0) ? $0 : nil } ?? first
        return String.localized("macOS didn't allow Pulse to read \(named.name)'s cookies. In System Settings › Privacy & Security › Full Disk Access, turn on Pulse (if it is already on, remove it and add it again), then quit and reopen Pulse.")
    }

    /// Whether opening this is refused, as opposed to missing. A path that
    /// does not exist is `ENOENT`, which is no refusal.
    private static func isRefused(_ url: URL, folder: Bool) -> Bool {
        if folder {
            guard let handle = opendir(url.path) else { return errno == EPERM || errno == EACCES }
            closedir(handle)
        } else {
            let descriptor = open(url.path, O_RDONLY)
            guard descriptor >= 0 else { return errno == EPERM || errno == EACCES }
            close(descriptor)
        }
        return false
    }

    /// The browser this Mac opens links with.
    ///
    /// Asked of LaunchServices rather than guessed from what is installed:
    /// having Chrome on disk says nothing about whether it is ever used.
    static func preferred() -> Browser? {
        guard
            let https = URL(string: "https://example.com"),
            let application = NSWorkspace.shared.urlForApplication(toOpen: https),
            let bundle = Bundle(url: application)?.bundleIdentifier
        else { return nil }

        return switch bundle {
        case "com.apple.Safari", "com.apple.SafariTechnologyPreview": .safari
        case "org.mozilla.firefox", "org.mozilla.firefoxdeveloperedition": .firefox
        case "com.google.Chrome", "com.google.Chrome.canary": .chrome
        case "com.microsoft.edgemac", "com.microsoft.edgemac.Beta": .edge
        case "com.brave.Browser", "com.brave.Browser.beta": .brave
        case "com.vivaldi.Vivaldi": .vivaldi
        case "company.thebrowser.Browser": .arc
        case "com.citrolabs.ego.lite": .egoLite
        default: nil
        }
    }

    private static var home: URL { URL(fileURLWithPath: ProviderInputs.current.home()) }

    private static var firefoxRoot: URL { home.appending(path: "Library/Application Support/Firefox/Profiles") }

    private static func firefoxStores() -> [URL] {
        let profiles = (try? FileManager.default.contentsOfDirectory(at: firefoxRoot, includingPropertiesForKeys: nil)) ?? []
        return profiles
            .map { $0.appending(path: "cookies.sqlite") }
            .filter { FileManager.default.fileExists(atPath: $0.path) }
    }

    private static var safariCandidates: [URL] {
        [
            home.appending(path: "Library/Containers/com.apple.Safari/Data/Library/Cookies/Cookies.binarycookies"),
            home.appending(path: "Library/Cookies/Cookies.binarycookies"),
        ]
    }

    private static func safariStores() -> [URL] {
        safariCandidates.filter { FileManager.default.fileExists(atPath: $0.path) }
    }

    static func chromiumRoot(_ browser: Browser) -> URL? {
        let support = home.appending(path: "Library/Application Support")
        return switch browser {
        case .chrome: support.appending(path: "Google/Chrome")
        case .edge: support.appending(path: "Microsoft Edge")
        case .brave: support.appending(path: "BraveSoftware/Brave-Browser")
        case .vivaldi: support.appending(path: "Vivaldi")
        case .arc: support.appending(path: "Arc/User Data")
        case .egoLite: support.appending(path: "Citro Labs/ego lite")
        case .firefox, .safari: nil
        }
    }

    private static func chromiumStores(_ browser: Browser) -> [URL] {
        guard let root = chromiumRoot(browser) else { return [] }

        let profiles = ((try? FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: nil)) ?? [])
            .filter { $0.lastPathComponent == "Default" || $0.lastPathComponent.hasPrefix("Profile ") }

        return profiles
            .flatMap { [$0.appending(path: "Network/Cookies"), $0.appending(path: "Cookies")] }
            .filter { FileManager.default.fileExists(atPath: $0.path) }
    }

    private static func firefox(host: String, shared: Shared?) -> [Cookie] {
        for store in firefoxStores() {
            let rows = firefoxCookieRows(at: store, host: host)
            if !rows.isEmpty {
                return rows + (shared?.rows { firefoxCookieRows(at: store, host: $0) } ?? [])
            }
        }

        return []
    }

    static func firefoxCookieRows(at store: URL, host: String) -> [Cookie] {
        query(
            store,
            "SELECT name, value, host, path, isSecure FROM moz_cookies WHERE host = ? OR host = ? OR host LIKE ?",
            [host, ".\(host)", "%.\(host)"]
        ) { statement -> Cookie? in
            guard
                let name = sqlite3_column_text(statement, 0),
                let value = sqlite3_column_text(statement, 1),
                let rowHost = sqlite3_column_text(statement, 2)
            else { return nil }
            return Cookie(
                name: String(cString: name),
                value: String(cString: value),
                host: String(cString: rowHost),
                path: sqlite3_column_text(statement, 3).map { String(cString: $0) } ?? "/",
                secure: sqlite3_column_int(statement, 4) != 0
            )
        }
    }

    private static func chromium(_ browser: Browser, host: String, shared: Shared?) -> [Cookie] {
        guard
            let service = browser.keychainService,
            let key = safeStorageKey(service: service)
        else { return [] }

        for store in chromiumStores(browser) {
            let rows = chromiumCookieRows(at: store, host: host, key: key)
            if !rows.isEmpty {
                return rows + (shared?.rows { chromiumCookieRows(at: store, host: $0, key: key) } ?? [])
            }
        }

        return []
    }

    /// One Chromium-format store, read for a single host.
    ///
    /// Internal because a Chromium cookie file is not the same thing as a
    /// browser: the Claude desktop app is Electron and keeps a store of this
    /// shape under its own `Safe Storage` key. `ClaudeDesktopSession` reads it
    /// through here rather than owning a second copy of the format.
    ///
    /// The host match is the host, its dot-form and its subdomains, never a
    /// suffix — asking for `claude.ai` must not return `notclaude.ai`, whose
    /// value would then be joined into the header sent to the real one.
    static func chromiumCookies(at store: URL, host: String, key: Data) -> [(String, String)] {
        chromiumCookieRows(at: store, host: host, key: key).map { ($0.name, $0.value) }
    }

    /// The same rows with each cookie's scope.
    static func chromiumCookieRows(at store: URL, host: String, key: Data) -> [Cookie] {
        query(
            store,
            "SELECT name, encrypted_value, host_key, path, is_secure FROM cookies "
                + "WHERE host_key = ? OR host_key = ? OR host_key LIKE ?",
            [host, ".\(host)", "%.\(host)"]
        ) { statement -> Cookie? in
            guard
                let name = sqlite3_column_text(statement, 0),
                let blob = sqlite3_column_blob(statement, 1),
                let rowHost = sqlite3_column_text(statement, 2)
            else { return nil }

            let count = Int(sqlite3_column_bytes(statement, 1))
            let encrypted = Data(bytes: blob, count: count)
            guard let value = decrypt(encrypted, with: key) else { return nil }
            return Cookie(
                name: String(cString: name),
                value: value,
                host: String(cString: rowHost),
                path: sqlite3_column_text(statement, 3).map { String(cString: $0) } ?? "/",
                secure: sqlite3_column_int(statement, 4) != 0
            )
        }
    }

    /// The storage key an Electron app keeps in the login keychain — this is
    /// the read that raises the prompt.
    ///
    /// Named by its service rather than by a browser, because the Claude desktop
    /// app has one too (`Claude Safe Storage`) and is not a browser. The caller
    /// always writes the service out in full; see `Browser.keychainService`.
    static func safeStorageKey(service: String) -> Data? {
        var request: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        // Brave and Arc name the account differently from the service in some
        // versions, so the account is left unconstrained.
        request[kSecAttrAccount as String] = nil

        var item: CFTypeRef?
        guard
            SecItemCopyMatching(request as CFDictionary, &item) == errSecSuccess,
            let password = item as? Data
        else { return nil }

        // Chromium's own parameters, unchanged since the scheme was
        // introduced: PBKDF2-SHA1 over the keychain password, a fixed salt,
        // 1003 rounds, 16 bytes out.
        var key = Data(count: 16)
        let derived = key.withUnsafeMutableBytes { out in
            password.withUnsafeBytes { secret in
                CCKeyDerivationPBKDF(
                    CCPBKDFAlgorithm(kCCPBKDF2),
                    secret.baseAddress, secret.count,
                    "saltysalt", 9,
                    CCPseudoRandomAlgorithm(kCCPRFHmacAlgSHA1), 1003,
                    out.baseAddress, 16
                )
            }
        }
        return derived == kCCSuccess ? key : nil
    }

    /// AES-128-CBC with an all-spaces IV, after the version prefix.
    ///
    /// Internal for the same reason the binary format is: it can be driven
    /// against a value encrypted on purpose with a known key, which settles
    /// the padding, the prefix and the newer 32-byte hash without going near
    /// anyone's real cookies or their keychain.
    static func decrypt(_ encrypted: Data, with key: Data) -> String? {
        guard encrypted.count > 3 else { return nil }

        let prefix = String(decoding: encrypted.prefix(3), as: UTF8.self)
        guard prefix == "v10" || prefix == "v11" else {
            // Not encrypted at all on some older profiles.
            return String(data: encrypted, encoding: .utf8)
        }

        let body = encrypted.dropFirst(3)
        var out = Data(count: body.count + kCCBlockSizeAES128)
        var moved = 0

        let status = out.withUnsafeMutableBytes { output in
            body.withUnsafeBytes { input in
                key.withUnsafeBytes { keyBytes in
                    CCCrypt(
                        CCOperation(kCCDecrypt),
                        CCAlgorithm(kCCAlgorithmAES),
                        CCOptions(kCCOptionPKCS7Padding),
                        keyBytes.baseAddress, 16,
                        String(repeating: " ", count: 16),
                        input.baseAddress, input.count,
                        output.baseAddress, output.count,
                        &moved
                    )
                }
            }
        }
        guard status == kCCSuccess else { return nil }

        out = out.prefix(moved)
        if let text = String(data: out, encoding: .utf8) { return text }

        // Newer profiles prepend a 32-byte hash of the host to the value.
        guard out.count > 32, let text = String(data: out.dropFirst(32), encoding: .utf8) else { return nil }
        return text
    }

    /// Apple's `binarycookies` format: a header, then pages, then cookies with
    /// their strings at offsets from each record's own start.
    private static func safari(host: String, shared: Shared?) -> [Cookie] {
        for store in safariStores() {
            guard let data = try? Data(contentsOf: store) else { continue }
            let found = binaryCookies(data, host: host)
            if !found.isEmpty {
                return found + (shared?.rows { binaryCookies(data, host: $0) } ?? [])
            }
        }

        return []
    }

    /// Internal so the format can be driven against a file built on purpose; a
    /// binary parser looks right and reads the wrong four bytes.
    static func binaryCookies(_ data: Data, host: String) -> [Cookie] {
        guard data.count > 8, data.prefix(4) == Data("cook".utf8) else { return [] }

        var found: [Cookie] = []
        do {
            // The page table is big-endian; everything inside a page is little.
            // Reading either one the other way gives sizes in the millions and
            // a parser that walks off the end, which is why this is testable.
            let pageCount = Int(be32(data, at: 4))
            var sizes: [Int] = []
            var cursor = 8
            for _ in 0..<pageCount {
                guard cursor + 4 <= data.count else { break }
                sizes.append(Int(be32(data, at: cursor)))
                cursor += 4
            }

            for size in sizes {
                let page = cursor
                cursor += size
                guard cursor <= data.count, page + 8 <= data.count else { break }

                let cookieCount = Int(le32(data, at: page + 4))
                for index in 0..<cookieCount {
                    let offsetAt = page + 8 + index * 4
                    guard offsetAt + 4 <= data.count else { break }
                    let record = page + Int(le32(data, at: offsetAt))
                    guard record + 48 <= data.count else { continue }

                    // Scoped to the host, exactly as the two SQL routes are.
                    // `hasSuffix` is not that test: `ollama.com` also matched
                    // `notollama.com` and `evil-ollama.com`, unrelated domains
                    // whose cookies would have been joined into the header sent
                    // to the real one.
                    let url = string(data, at: record + Int(le32(data, at: record + 16)))
                    guard url == host || url == "." + host || url.hasSuffix("." + host)
                    else { continue }

                    let name = string(data, at: record + Int(le32(data, at: record + 20)))
                    let path = string(data, at: record + Int(le32(data, at: record + 24)))
                    let value = string(data, at: record + Int(le32(data, at: record + 28)))
                    // Bit 0 of the record's flags is Secure.
                    let secure = le32(data, at: record + 8) & 1 != 0
                    if !name.isEmpty, !value.isEmpty {
                        found.append(Cookie(name: name, value: value, host: url, path: path, secure: secure))
                    }
                }
            }

            if !found.isEmpty { return found }
        }

        return []
    }

    private static func be32(_ data: Data, at offset: Int) -> UInt32 {
        var value: UInt32 = 0
        for byte in data[data.startIndex + offset..<data.startIndex + offset + 4] {
            value = value << 8 | UInt32(byte)
        }
        return value
    }

    private static func le32(_ data: Data, at offset: Int) -> UInt32 {
        var value: UInt32 = 0
        for (shift, byte) in data[data.startIndex + offset..<data.startIndex + offset + 4].enumerated() {
            value |= UInt32(byte) << (8 * shift)
        }
        return value
    }

    private static func string(_ data: Data, at offset: Int) -> String {
        guard offset > 0, offset < data.count else { return "" }
        var end = data.startIndex + offset
        while end < data.endIndex, data[end] != 0 { end = data.index(after: end) }
        return String(decoding: data[(data.startIndex + offset)..<end], as: UTF8.self)
    }

    /// Opened read-only: the browser may be running, and its journal belongs
    /// to that process — the same reason `CursorAppLogin` does not copy the
    /// file aside.
    private static func query<T>(
        _ file: URL,
        _ sql: String,
        _ bindings: [String],
        _ read: (OpaquePointer?) -> T?
    ) -> [T] {
        var handle: OpaquePointer?
        guard sqlite3_open_v2(file.path, &handle, SQLITE_OPEN_READONLY, nil) == SQLITE_OK else {
            sqlite3_close(handle)
            return []
        }
        defer { sqlite3_close(handle) }

        var statement: OpaquePointer?
        guard sqlite3_prepare_v2(handle, sql, -1, &statement, nil) == SQLITE_OK else { return [] }
        defer { sqlite3_finalize(statement) }

        let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
        for (index, binding) in bindings.enumerated() {
            sqlite3_bind_text(statement, Int32(index + 1), binding, -1, transient)
        }

        var rows: [T] = []
        while sqlite3_step(statement) == SQLITE_ROW {
            if let row = read(statement) { rows.append(row) }
        }
        return rows
    }
}
