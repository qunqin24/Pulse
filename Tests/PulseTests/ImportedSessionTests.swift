import Foundation
import SQLite3
import Testing
@testable import Pulse

/// An imported whole session keeps each cookie's scope, and a request gets
/// only the cookies a browser would send to its URL (RFC 6265 §5.4).
///
/// Every store here is built on purpose in a temporary folder; no browser's
/// real cookies are opened.
@Suite("Imported session")
struct ImportedSessionTests {
    private typealias Cookie = BrowserCookies.Cookie

    private static let www = URL(string: "https://www.workbuddy.cn/billing/meter/get-user-resource-summary")!

    @Test("A store row's host gives the domain and whether it is host-only")
    func rowHost() {
        let shared = Cookie(name: "a", value: "1", host: ".WorkBuddy.cn", path: "", secure: false)
        #expect(shared.domain == "workbuddy.cn")
        #expect(!shared.hostOnly)
        #expect(shared.path == "/")
        let own = Cookie(name: "a", value: "1", host: "www.workbuddy.cn", path: "/x", secure: true)
        #expect(own.domain == "www.workbuddy.cn")
        #expect(own.hostOnly)
    }

    @Test("Domain match: a shared cookie reaches its subdomains, a host-only one only its host")
    func domains() {
        let shared = Cookie(name: "a", value: "1", host: ".workbuddy.cn", path: "/", secure: false)
        #expect(shared.isSent(to: Self.www))
        #expect(shared.isSent(to: URL(string: "https://workbuddy.cn/")!))
        #expect(!shared.isSent(to: URL(string: "https://notworkbuddy.cn/")!))

        let apex = Cookie(name: "a", value: "1", host: "workbuddy.cn", path: "/", secure: false)
        #expect(apex.isSent(to: URL(string: "https://workbuddy.cn/")!))
        #expect(!apex.isSent(to: Self.www))

        let other = Cookie(name: "a", value: "1", host: "console.workbuddy.cn", path: "/", secure: false)
        #expect(!other.isSent(to: Self.www))
        let otherShared = Cookie(name: "a", value: "1", host: ".console.workbuddy.cn", path: "/", secure: false)
        #expect(!otherShared.isSent(to: Self.www))

        // An address matches only itself.
        let address = Cookie(name: "a", value: "1", host: ".0.0.1", path: "/", secure: false)
        #expect(!address.isSent(to: URL(string: "http://127.0.0.1/")!))
    }

    @Test("Path match ends at a slash, and Secure goes only over HTTPS")
    func pathsAndSecure() {
        func path(_ path: String, _ url: String) -> Bool {
            Cookie(name: "a", value: "1", host: ".workbuddy.cn", path: path, secure: false).isSent(to: URL(string: url)!)
        }
        #expect(path("/", "https://www.workbuddy.cn"))
        #expect(path("/billing", "https://www.workbuddy.cn/billing"))
        #expect(path("/billing", "https://www.workbuddy.cn/billing/meter"))
        #expect(path("/billing/", "https://www.workbuddy.cn/billing/meter"))
        #expect(!path("/billing", "https://www.workbuddy.cn/billingx"))
        #expect(!path("/profile", "https://www.workbuddy.cn/billing/meter"))

        let secure = Cookie(name: "a", value: "1", host: ".workbuddy.cn", path: "/", secure: true)
        #expect(secure.isSent(to: Self.www))
        #expect(!secure.isSent(to: URL(string: "http://www.workbuddy.cn/")!))
    }

    @Test("The header holds what the browser would send, longer paths first; a JSON value that doesn't read sends nothing")
    func header() throws {
        let session = ImportedSession(browser: .chrome, cookies: [
            .init(name: "sid", value: "root", host: ".workbuddy.cn", path: "/", secure: true),
            .init(name: "sid", value: "other", host: ".console.workbuddy.cn", path: "/", secure: true),
            .init(name: "meter", value: "m", host: "www.workbuddy.cn", path: "/billing/meter", secure: true),
            .init(name: "page", value: "p", host: "www.workbuddy.cn", path: "/profile", secure: true),
        ])
        #expect(session.header(for: Self.www) == "meter=m; sid=root")
        #expect(session.header(for: URL(string: "https://console.workbuddy.cn/")!) == "sid=root; sid=other")
        #expect(session.header(for: URL(string: "https://example.com/")!) == nil)

        let saved = try #require(session.encoded())
        #expect(!saved.contains("\n"))
        #expect(ImportedSession.decode(saved) == session)
        #expect(ImportedSession.decode(saved)?.source == .chrome)
        #expect(ImportedSession.header(from: saved, for: Self.www) == "meter=m; sid=root")
        #expect(ImportedSession.shown(saved) == "sid=root; sid=other; meter=m; page=p")

        // A header, pasted or saved before the scope was kept, goes as it is.
        #expect(ImportedSession.decode("sid=abc") == nil)
        #expect(ImportedSession.header(from: " sid=abc ", for: Self.www) == "sid=abc")
        #expect(ImportedSession.shown("sid=abc") == "sid=abc")
        // Neither a header nor a session: never sent raw.
        #expect(ImportedSession.header(from: #"{"cookies":"x"}"#, for: Self.www) == nil)
        #expect(ImportedSession.header(from: #"{"pulseSession":2,"cookies":[]}"#, for: Self.www) == nil)
    }

    @Test("A browser Pulse no longer knows leaves the session readable, with no browser")
    func unknownBrowser() throws {
        let saved = #"{"browser":"netscape","cookies":[{"domain":"workbuddy.cn","hostOnly":false,"name":"sid","path":"/","secure":true,"value":"a"}],"pulseSession":1}"#
        let session = try #require(ImportedSession.decode(saved))
        #expect(session.source == nil)
        #expect(session.header(for: Self.www) == "sid=a")
    }

    @Test("The User-Agent's browser is the one the session was imported from, whatever the default is now")
    func sessionBrowser() throws {
        let saved = try #require(ImportedSession(browser: .chrome, cookies: [
            .init(name: "sid", value: "a", host: ".workbuddy.cn", path: "/", secure: true),
        ]).encoded())
        #expect(ProfileContext.sessionBrowser(saved: saved, chosen: .safari, fallback: { .safari }) == .chrome)
        // Pasted, or saved before the browser was kept: today's rule.
        #expect(ProfileContext.sessionBrowser(saved: "sid=a", chosen: .edge, fallback: { .safari }) == .edge)
        #expect(ProfileContext.sessionBrowser(saved: "sid=a", chosen: nil, fallback: { .safari }) == .safari)
        #expect(ProfileContext.sessionBrowser(saved: nil, chosen: nil, fallback: { nil }) == nil)
    }

    // MARK: - The readers keep the scope

    @Test("Chromium's rows come back with host, path and Secure")
    func chromiumRows() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "pulse-cookies-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = folder.appending(path: "Cookies")

        var handle: OpaquePointer?
        #expect(sqlite3_open(store.path, &handle) == SQLITE_OK)
        // Values left unencrypted, as an old profile's are, which `decrypt`
        // passes through: no key is needed.
        let sql = """
        CREATE TABLE cookies (host_key TEXT, name TEXT, encrypted_value BLOB, path TEXT, is_secure INTEGER);
        INSERT INTO cookies VALUES ('.workbuddy.cn', 'sid', CAST('abcd' AS BLOB), '/', 1);
        INSERT INTO cookies VALUES ('console.workbuddy.cn', 'console', CAST('defg' AS BLOB), '/app', 0);
        INSERT INTO cookies VALUES ('notworkbuddy.cn', 'evil', CAST('x' AS BLOB), '/', 0);
        """
        #expect(sqlite3_exec(handle, sql, nil, nil, nil) == SQLITE_OK)
        sqlite3_close(handle)

        let rows = BrowserCookies.chromiumCookieRows(at: store, host: "workbuddy.cn", key: Data(count: 16))
            .sorted { $0.name > $1.name }
        #expect(rows == [
            Cookie(name: "sid", value: "abcd", domain: "workbuddy.cn", hostOnly: false, path: "/", secure: true),
            Cookie(name: "console", value: "defg", domain: "console.workbuddy.cn", hostOnly: true, path: "/app",
                   secure: false),
        ])
        #expect(BrowserCookies.chromiumCookies(at: store, host: "workbuddy.cn", key: Data(count: 16)).count == 2)
    }

    @Test("Safari's binary records come back with their path and Secure flag")
    func safariRecords() {
        let file = Self.binaryCookies([
            (domain: ".workbuddy.cn", name: "sid", path: "/", value: "abc", flags: 1),
            (domain: "console.workbuddy.cn", name: "console", path: "/app", value: "def", flags: 4),
            (domain: "notworkbuddy.cn", name: "evil", path: "/", value: "x", flags: 0),
        ])
        #expect(BrowserCookies.binaryCookies(file, host: "workbuddy.cn") == [
            Cookie(name: "sid", value: "abc", domain: "workbuddy.cn", hostOnly: false, path: "/", secure: true),
            Cookie(name: "console", value: "def", domain: "console.workbuddy.cn", hostOnly: true, path: "/app",
                   secure: false),
        ])
    }

    /// Xiaomi's `userId`: only that name, and only the row the parent domain
    /// shares with its subdomains.
    @Test("A parent domain gives up only the named cookies it shares")
    func sharedRows() {
        let file = Self.binaryCookies([
            (domain: "mi.com", name: "userId", path: "/", value: "host-only", flags: 1),
            (domain: "store.mi.com", name: "userId", path: "/", value: "store", flags: 1),
            (domain: ".store.mi.com", name: "userId", path: "/", value: "stores", flags: 1),
            (domain: ".kimi.com", name: "userId", path: "/", value: "other-site", flags: 1),
            (domain: ".mi.com", name: "passToken", path: "/", value: "secret", flags: 1),
            (domain: ".mi.com", name: "userId", path: "/", value: "42", flags: 1),
        ])
        let rows = XiaomiMiMoCookie.shared.rows { BrowserCookies.binaryCookies(file, host: $0) }
        #expect(rows.map(\.value) == ["42"])
        #expect(rows.allSatisfy { $0.isSent(to: XiaomiMiMoClient.base) })
    }

    @Test("Chromium's and Firefox's stores give up the same shared row")
    func sharedRowsFromDatabases() throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: "pulse-cookies-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let store = folder.appending(path: "Cookies")

        var handle: OpaquePointer?
        #expect(sqlite3_open(store.path, &handle) == SQLITE_OK)
        let sql = """
        CREATE TABLE cookies (host_key TEXT, name TEXT, encrypted_value BLOB, path TEXT, is_secure INTEGER);
        INSERT INTO cookies VALUES ('mi.com', 'userId', CAST('host' AS BLOB), '/', 1);
        INSERT INTO cookies VALUES ('.store.mi.com', 'userId', CAST('store' AS BLOB), '/', 1);
        INSERT INTO cookies VALUES ('.mi.com', 'passToken', CAST('secret' AS BLOB), '/', 1);
        INSERT INTO cookies VALUES ('.mi.com', 'userId', CAST('4242' AS BLOB), '/', 1);
        CREATE TABLE moz_cookies (host TEXT, name TEXT, value TEXT, path TEXT, isSecure INTEGER);
        INSERT INTO moz_cookies SELECT host_key, name, CAST(encrypted_value AS TEXT), path, is_secure FROM cookies;
        """
        #expect(sqlite3_exec(handle, sql, nil, nil, nil) == SQLITE_OK)
        sqlite3_close(handle)

        let shared = XiaomiMiMoCookie.shared
        #expect(shared.rows { BrowserCookies.chromiumCookieRows(at: store, host: $0, key: Data(count: 16)) }
            .map(\.value) == ["4242"])
        #expect(shared.rows { BrowserCookies.firefoxCookieRows(at: store, host: $0) }.map(\.value) == ["4242"])
    }

    /// A `Cookies.binarycookies` file with one page: the big-endian page
    /// table, then little-endian records whose strings follow at offsets
    /// from each record's start.
    private static func binaryCookies(
        _ cookies: [(domain: String, name: String, path: String, value: String, flags: UInt32)]
    ) -> Data {
        func le(_ value: UInt32) -> Data { withUnsafeBytes(of: value.littleEndian) { Data($0) } }
        func be(_ value: UInt32) -> Data { withUnsafeBytes(of: value.bigEndian) { Data($0) } }

        let records = cookies.map { cookie -> Data in
            let strings = [cookie.domain, cookie.name, cookie.path, cookie.value].map { Data($0.utf8) + Data([0]) }
            var offsets: [UInt32] = []
            var at: UInt32 = 56
            for string in strings {
                offsets.append(at)
                at += UInt32(string.count)
            }
            var record = le(at) + le(0) + le(cookie.flags) + le(0)
            record += offsets.map(le).reduce(Data(), +)
            record += Data(count: 8) + Data(count: 16)
            return record + strings.reduce(Data(), +)
        }
        var page = Data([0, 0, 1, 0]) + le(UInt32(records.count))
        var offset = UInt32(8 + 4 * records.count + 4)
        for record in records {
            page += le(offset)
            offset += UInt32(record.count)
        }
        page += Data(count: 4)
        page += records.reduce(Data(), +)
        return Data("cook".utf8) + be(1) + be(UInt32(page.count)) + page
    }
}
