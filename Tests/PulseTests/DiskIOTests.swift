// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import SQLite3
import Testing
@testable import Pulse

@Suite("Ledger disk I/O")
struct DiskIOTests {
    private func temporary() throws -> URL {
        let home = URL.temporaryDirectory.appending(path: "PulseIO-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        return home
    }

    @Test("OpenCode reads unchanged row headers only, reprices, and notices updates and deletes")
    func revisions() throws {
        guard sqlite3_libversion_number() >= 3_043_000 else { return }
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let file = home.appending(path: "store.db")
        var db: OpaquePointer?
        try #require(sqlite3_open(file.path, &db) == SQLITE_OK)
        defer { sqlite3_close(db) }
        func run(_ sql: String) throws {
            try #require(sqlite3_exec(db, sql, nil, nil, nil) == SQLITE_OK)
        }
        let payload = #"{"role":"assistant","modelID":"m","time":{"created":1789372800000},"tokens":{"input":123},"padding":""#
            + String(repeating: "z", count: 65536) + "\"}"
        try run("CREATE TABLE message(id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, time_updated INTEGER, data TEXT)")
        try run("CREATE TABLE session_message(id TEXT PRIMARY KEY, session_id TEXT, type TEXT, time_created INTEGER, time_updated INTEGER, data TEXT)")
        try run("INSERT INTO message VALUES ('copy','s',1,1,'\(payload)'),('old','s',2,2,'\(payload)')")
        try run("INSERT INTO session_message VALUES ('copy','s','assistant',1,1,'\(payload)')")
        var index = OpenCodeStore.Index()
        let first = OpenCodeStore.ledger(at: file, prices: [:], index: &index)
        #expect(first.allTime.tokens == 246)
        #expect(index.bytesFetched == payload.utf8.count * 2)
        try run("CREATE TABLE other(value TEXT)")
        let prices = ["m": ModelPrice(input: 1, output: 1, cacheRead: nil, cacheWrite: nil, name: nil)]
        let next = OpenCodeStore.ledger(at: file, prices: prices, index: &index)
        #expect(next.allTime.tokens == 246 && next.allTime.cost > 0)
        #expect(index.bytesFetched == 0)
        try run("UPDATE session_message SET time_updated=3, data=replace(data,'123','456')")
        let changed = OpenCodeStore.ledger(at: file, prices: prices, index: &index)
        #expect(changed.allTime.tokens == 579)
        #expect(index.bytesFetched == payload.utf8.count)
        try run("DELETE FROM session_message")
        let restored = OpenCodeStore.ledger(at: file, prices: prices, index: &index)
        #expect(restored.allTime.tokens == 246)
        #expect(index.bytesFetched == payload.utf8.count)
    }

    @Test("An explicit scan bypasses the OpenCode revision index and changed titles are visible")
    func forced() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let directory = home.appending(path: ".local/share/opencode")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var db: OpaquePointer?
        try #require(sqlite3_open(directory.appending(path: "opencode.db").path, &db) == SQLITE_OK)
        defer { sqlite3_close(db) }
        func run(_ sql: String) throws {
            try #require(sqlite3_exec(db, sql, nil, nil, nil) == SQLITE_OK)
        }
        try run("CREATE TABLE session (id TEXT, slug TEXT, title TEXT, directory TEXT)")
        try run("INSERT INTO session VALUES ('s','slug','first','/tmp')")
        try run("CREATE TABLE message(id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, time_updated INTEGER, data TEXT)")
        let data = #"{"role":"assistant","modelID":"m","time":{"created":1789372800000},"tokens":{"input":123}}"#
        try run("INSERT INTO message VALUES ('id','s',1,1,'\(data)')")
        let reader = AgentLedgers(home: home, environment: [:], cacheDirectory: home, prices: { [:] })
        let one = try await reader.scan()
        #expect(one.ledgers[.openCode]?.sessions.first?.title == "first")
        #expect(try await reader.scan().ledgers[.openCode] == one.ledgers[.openCode])
        try run("UPDATE session SET title='later'")
        #expect(try await reader.scan().ledgers[.openCode]?.sessions.first?.title == "later")
        try run("UPDATE message SET data=replace(data,'123','456')")
        #expect(try await reader.scan(refresh: true).ledgers[.openCode]?.allTime.tokens == 456)
    }

    @Test("An append reads only new lines and matches a cold parse", arguments: [Provider.codex, .claudeCode])
    func append(_ provider: Provider) async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let folder = home.appending(path: provider == .codex ? ".codex/sessions" : ".claude/projects/p")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let log = folder.appending(path: "rollout-a.jsonl")
        let reader = UsageLedgerReader(home: home, cacheDirectory: home)
        let padding = String(repeating: String(repeating: " ", count: 999) + "\n", count: 300)
        func event(_ total: Int) -> String {
            if provider == .codex {
                return #"{"timestamp":"2026-09-20T10:00:04Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":\#(total)}}}}"#
            }
            return #"{"timestamp":"2026-09-20T10:00:04Z","type":"assistant","message":{"id":"one","model":"m","usage":{"output_tokens":\#(total)}}}"#
        }
        let start = padding + #"{"type":"turn_context","payload":{"model":"m"}}"# + "\n" + event(100) + "\n"
        try Data(start.utf8).write(to: log)
        let first = await reader.ledger(for: provider, prices: [:])
        #expect(first.allTime.tokens == 100)
        func append(_ text: String) throws {
            let handle = try FileHandle(forWritingTo: log)
            defer { try? handle.close() }
            try handle.seekToEnd()
            try handle.write(contentsOf: Data(text.utf8))
        }
        let added = event(125) + "\n"
        try append(added)
        let grown = await reader.ledger(for: provider, refresh: true, prices: [:])
        #expect(grown.allTime.tokens == 125)
        #expect(await reader.parsedBytes == added.utf8.count)
        let cold = UsageLedgerReader(home: home, cacheDirectory: home.appending(path: "cold"))
        #expect(await cold.ledger(for: provider, prices: [:]) == grown)
        try append(String(event(156).dropLast()))
        _ = await reader.ledger(for: provider, refresh: true, prices: [:])
        try append("}\n")
        let completed = await reader.ledger(for: provider, refresh: true, prices: [:])
        #expect(completed.allTime.tokens == 156)
        #expect(await reader.parsedBytes > padding.utf8.count)
        try Data((start + padding).utf8).write(to: log, options: .atomic)
        let replacement = await reader.ledger(for: provider, refresh: true, prices: [:])
        #expect(replacement.allTime.tokens == 100)
        #expect(await reader.parsedBytes > padding.utf8.count)
    }

    @Test("Large caches persist small edits separately and compact on deletion")
    func delta() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let logs = home.appending(path: ".claude/projects/p")
        try FileManager.default.createDirectory(at: logs, withIntermediateDirectories: true)
        let row = #"{"type":"assistant","timestamp":"2026-09-20T10:00:00Z","message":{"id":"one","model":"m","usage":{"input_tokens":10}}}"#
        let large = row.replacingOccurrences(of: "one", with: String(repeating: "a", count: 1_100_000))
        try Data(large.utf8).write(to: logs.appending(path: "big.jsonl"))
        let reader = UsageLedgerReader(home: home, cacheDirectory: home)
        let first = await reader.ledger(for: .claudeCode, prices: [:])
        #expect(first.allTime.tokens == 10)
        let base = FileCache.file(for: .claudeCode, directory: home)
        let patch = base.appendingPathExtension("delta")
        let original = try Data(contentsOf: base)
        #expect(original.count > 1_048_576)
        let small = logs.appending(path: "small.jsonl")
        try Data(row.utf8).write(to: small)
        let updated = await reader.ledger(for: .claudeCode, refresh: true, prices: [:])
        #expect(updated.allTime.tokens == 20)
        #expect(try Data(contentsOf: base) == original)
        #expect(try Data(contentsOf: patch).count < 1024)
        let reopened = UsageLedgerReader(home: home, cacheDirectory: home)
        #expect(await reopened.ledger(for: .claudeCode, prices: [:]).allTime.tokens == 20)
        #expect(await reopened.parsedBytes == 0)
        try Data("torn".utf8).write(to: patch)
        #expect(await reopened.ledger(for: .claudeCode, refresh: true, prices: [:]).allTime.tokens == 20)
        #expect(await reopened.parsedBytes == row.utf8.count)
        try FileManager.default.removeItem(at: small)
        #expect(await reopened.ledger(for: .claudeCode, refresh: true, prices: [:]).allTime.tokens == 20)
        #expect(!FileManager.default.fileExists(atPath: patch.path))
        #expect(FileCache.load(for: .claudeCode, directory: home).files.count == 1)
    }
}
