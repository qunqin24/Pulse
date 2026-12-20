import Foundation
import SQLite3
import Testing
@testable import Pulse

/// The four database and JSONL stores that count token fields themselves.
/// Every fixture is synthetic and lives in a temporary directory; no user
/// transcript or store is read.
@Suite("Store count validation")
struct StoreCountValidationTests {
    private static func temporary(_ name: String) throws -> URL {
        let root = URL.temporaryDirectory.appending(path: "PulseStoreCounts-\(name)-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        return root
    }

    private static func runSQL(_ file: URL, _ statements: [String]) {
        var handle: OpaquePointer?
        #expect(sqlite3_open(file.path, &handle) == SQLITE_OK)
        defer { sqlite3_close(handle) }
        for sql in statements {
            #expect(sqlite3_exec(handle, sql, nil, nil, nil) == SQLITE_OK)
        }
    }

    // MARK: - Grok

    @Test("Grok keeps missing fields at zero and skips present invalid counts")
    func grokInvalidCounts() throws {
        let root = try Self.temporary("grok-invalid")
        defer { try? FileManager.default.removeItem(at: root) }
        let run = root.appending(path: "project").appending(path: "run")
        try FileManager.default.createDirectory(at: run, withIntermediateDirectories: true)

        let lines = [
            #"{"timestamp":1789372800,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"m":{"inputTokens":10}}}}}}"#,
            #"{"timestamp":1789372801,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"m":{"inputTokens":-5,"outputTokens":100}}}}}}"#,
            #"{"timestamp":1789372802,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"m":{"inputTokens":true,"outputTokens":100}}}}}}"#,
            #"{"timestamp":1789372803,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"m":{"inputTokens":1.5,"outputTokens":100}}}}}}"#,
            #"{"timestamp":1789372804,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"m":{"inputTokens":9223372036854775808,"outputTokens":100}}}}}}"#,
            #"{"timestamp":1789372860,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"m":{"inputTokens":2,"outputTokens":3}}}}}}"#,
        ]
        try lines.joined(separator: "\n").write(
            to: run.appending(path: "updates.jsonl"), atomically: true, encoding: .utf8
        )

        let ledger = GrokStore.ledger(at: root, prices: [:])
        #expect(ledger.allTime.tokens == 15)
        #expect(!ledger.hasPartialCounts)
    }

    @Test("Grok rejects overflowing tallies and cumulative sums, flags partial, and recovers")
    func grokBoundedCounts() throws {
        let root = try Self.temporary("grok-overflow")
        defer { try? FileManager.default.removeItem(at: root) }
        let run = root.appending(path: "project").appending(path: "run")
        try FileManager.default.createDirectory(at: run, withIntermediateDirectories: true)

        let lines = [
            #"{"timestamp":1789372800,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"m":{"inputTokens":5000000000000000000,"outputTokens":0}}}}}}"#,
            #"{"timestamp":1789372860,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"m":{"inputTokens":5000000000000000000,"outputTokens":5000000000000000000}}}}}}"#,
            #"{"timestamp":1789372920,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"m":{"inputTokens":5000000000000000000,"outputTokens":0}}}}}}"#,
            #"{"timestamp":1789372980,"params":{"update":{"sessionUpdate":"turn_completed","usage":{"modelUsage":{"m":{"inputTokens":4,"outputTokens":0}}}}}}"#,
        ]
        try lines.joined(separator: "\n").write(
            to: run.appending(path: "updates.jsonl"), atomically: true, encoding: .utf8
        )

        let ledger = GrokStore.ledger(at: root, prices: [:])
        #expect(ledger.allTime.tokens == 5_000_000_000_000_000_004)
        #expect(ledger.hasPartialCounts)
    }

    // MARK: - OpenCode

    private static func openCodeMessage(_ tokens: String) -> String {
        #"{"role":"assistant","modelID":"m","time":{"created":1789372800000},"tokens":{\#(tokens)}}"#
    }

    private static func openCodeDB(_ file: URL, messages: [String]) {
        var statements = [
            "CREATE TABLE session (id TEXT, project_id TEXT, slug TEXT, directory TEXT, title TEXT)",
            "CREATE TABLE message (id TEXT, session_id TEXT, time_created INTEGER, data TEXT)",
            "INSERT INTO session VALUES ('s1','p','slug','/tmp/project','Title')",
        ]
        for (index, message) in messages.enumerated() {
            statements.append("INSERT INTO message VALUES ('m\(index)','s1',\(index),'\(message)')")
        }
        Self.runSQL(file, statements)
    }

    @Test("OpenCode keeps missing fields at zero and skips present invalid counts")
    func openCodeInvalidCounts() throws {
        let directory = try Self.temporary("opencode-invalid")
        defer { try? FileManager.default.removeItem(at: directory) }
        let file = directory.appending(path: "opencode.db")
        let messages = [
            Self.openCodeMessage(#""input":10"#),
            Self.openCodeMessage(#""input":5,"output":3,"reasoning":2,"total":10"#),
            Self.openCodeMessage(#""input":-5,"output":100"#),
            Self.openCodeMessage(#""input":true,"output":100"#),
            Self.openCodeMessage(#""output":1.5,"input":100"#),
            Self.openCodeMessage(#""output":100,"reasoning":20,"total":-1"#),
            Self.openCodeMessage(#""input":9223372036854775808,"output":100"#),
            Self.openCodeMessage(#""input":7"#),
        ]
        Self.openCodeDB(file, messages: messages)

        let ledger = OpenCodeStore.ledger(at: file, prices: [:])
        #expect(ledger.allTime.tokens == 27)
        #expect(!ledger.hasPartialCounts)
    }

    @Test("OpenCode rejects overflowing tallies and cumulative sums, flags partial, and recovers")
    func openCodeBoundedCounts() throws {
        let directory = try Self.temporary("opencode-overflow")
        defer { try? FileManager.default.removeItem(at: directory) }
        let file = directory.appending(path: "opencode.db")
        let messages = [
            Self.openCodeMessage(#""input":5000000000000000000,"output":0"#),
            Self.openCodeMessage(#""input":5000000000000000000,"output":5000000000000000000"#),
            Self.openCodeMessage(#""output":9223372036854775807,"reasoning":1,"total":1"#),
            Self.openCodeMessage(#""input":5000000000000000000,"output":0"#),
            Self.openCodeMessage(#""input":4,"output":0"#),
        ]
        Self.openCodeDB(file, messages: messages)

        let ledger = OpenCodeStore.ledger(at: file, prices: [:])
        #expect(ledger.allTime.tokens == 5_000_000_000_000_000_004)
        #expect(ledger.hasPartialCounts)
    }

    // MARK: - Kimi CLI

    @Test("Kimi keeps missing fields at zero and skips present invalid counts")
    func kimiInvalidCounts() throws {
        let root = try Self.temporary("kimi-invalid")
        defer { try? FileManager.default.removeItem(at: root) }
        let codeRun = root.appending(path: "code/sessions/wd_project_hash/session_1/agents/main")
        let legacyRun = root.appending(path: "legacy/sessions/hash/uuid")
        for directory in [codeRun, legacyRun] {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        }

        let codeLines = [
            #"{"type":"usage.record","time":1789372800000,"model":"m","usage":{"inputOther":10}}"#,
            #"{"type":"usage.record","time":1789372801000,"model":"m","usage":{"inputOther":-5,"output":100}}"#,
            #"{"type":"usage.record","time":1789372802000,"model":"m","usage":{"inputOther":true,"output":100}}"#,
            #"{"type":"usage.record","time":1789372803000,"model":"m","usage":{"inputOther":100,"output":1.5}}"#,
            #"{"type":"usage.record","time":1789372804000,"model":"m","usage":{"inputOther":9223372036854775808,"output":100}}"#,
            #"{"type":"usage.record","time":1789372860000,"model":"m","usage":{"inputOther":2,"inputCacheCreation":1,"inputCacheRead":3,"output":4}}"#,
        ]
        try codeLines.joined(separator: "\n").write(
            to: codeRun.appending(path: "wire.jsonl"), atomically: true, encoding: .utf8
        )
        let legacyLines = [
            #"{"timestamp":1789372900,"message":{"payload":{"token_usage":{"input_other":7}}}}"#,
            #"{"timestamp":1789372901,"message":{"payload":{"token_usage":{"input_other":-1,"output":50}}}}"#,
        ]
        try legacyLines.joined(separator: "\n").write(
            to: legacyRun.appending(path: "wire.jsonl"), atomically: true, encoding: .utf8
        )

        let code = root.appending(path: "code/sessions")
        let legacy = root.appending(path: "legacy/sessions")
        let ledger = KimiCLIStore.ledger(at: [code, legacy], prices: [:])
        #expect(ledger.allTime.tokens == 27)
        #expect(!ledger.hasPartialCounts)
    }

    @Test("Kimi rejects overflowing tallies and cumulative sums, flags partial, and recovers")
    func kimiBoundedCounts() throws {
        let root = try Self.temporary("kimi-overflow")
        defer { try? FileManager.default.removeItem(at: root) }
        let run = root.appending(path: "code/sessions/wd_project_hash/session_1/agents/main")
        try FileManager.default.createDirectory(at: run, withIntermediateDirectories: true)

        let lines = [
            #"{"type":"usage.record","time":1789372800000,"model":"m","usage":{"inputOther":5000000000000000000,"output":0}}"#,
            #"{"type":"usage.record","time":1789372801000,"model":"m","usage":{"inputOther":5000000000000000000,"output":5000000000000000000}}"#,
            #"{"type":"usage.record","time":1789372802000,"model":"m","usage":{"inputOther":5000000000000000000,"output":0}}"#,
            #"{"type":"usage.record","time":1789372803000,"model":"m","usage":{"inputOther":4,"output":0}}"#,
        ]
        try lines.joined(separator: "\n").write(
            to: run.appending(path: "wire.jsonl"), atomically: true, encoding: .utf8
        )

        let ledger = KimiCLIStore.ledger(at: root.appending(path: "code/sessions"), prices: [:])
        #expect(ledger.allTime.tokens == 5_000_000_000_000_000_004)
        #expect(ledger.hasPartialCounts)
    }

    // MARK: - Devin CLI

    private static func devinDB(_ file: URL, messages: [(String, String, Int)]) {
        var statements = [
            "CREATE TABLE sessions (id TEXT, working_directory TEXT, title TEXT)",
            "CREATE TABLE message_nodes (session_id TEXT, chat_message TEXT, created_at INTEGER)",
            "INSERT INTO sessions VALUES ('s1','/tmp/project','Title')",
        ]
        for message in messages {
            let json = #"{"role":"assistant","message_id":"\#(message.0)","metadata":{"generation_model":"m","metrics":\#(message.1)}}"#
            statements.append("INSERT INTO message_nodes VALUES ('s1','\(json)',\(message.2))")
        }
        Self.runSQL(file, statements)
    }

    @Test("Devin keeps missing and null fields at zero and skips present invalid counts")
    func devinInvalidCounts() throws {
        let directory = try Self.temporary("devin-invalid")
        defer { try? FileManager.default.removeItem(at: directory) }
        let file = directory.appending(path: "sessions.db")
        Self.devinDB(file, messages: [
            ("a", #"{"input_tokens":10,"output_tokens":2,"cache_creation_tokens":null}"#, 1_789_372_800),
            ("b", #"{"input_tokens":7}"#, 1_789_372_860),
            ("c", #"{"input_tokens":-5,"output_tokens":100}"#, 1_789_372_920),
            ("d", #"{"input_tokens":true,"output_tokens":100}"#, 1_789_372_980),
            ("e", #"{"input_tokens":100,"output_tokens":1.5}"#, 1_789_373_040),
            ("f", #"{"input_tokens":9223372036854775808,"output_tokens":100}"#, 1_789_373_100),
            ("g", #"{}"#, 1_789_373_160),
            ("h", #"{"input_tokens":3,"output_tokens":1}"#, 1_789_373_220),
        ])

        let ledger = DevinCLIStore.ledger(at: file, prices: [:])
        #expect(ledger.allTime.tokens == 23)
        #expect(!ledger.hasPartialCounts)
    }

    @Test("Devin rejects overflowing tallies and cumulative sums, flags partial, and recovers")
    func devinBoundedCounts() throws {
        let directory = try Self.temporary("devin-overflow")
        defer { try? FileManager.default.removeItem(at: directory) }
        let file = directory.appending(path: "sessions.db")
        Self.devinDB(file, messages: [
            ("a", #"{"input_tokens":5000000000000000000,"output_tokens":0}"#, 1_789_372_800),
            ("b", #"{"input_tokens":5000000000000000000,"output_tokens":5000000000000000000}"#, 1_789_372_860),
            ("c", #"{"input_tokens":5000000000000000000,"output_tokens":0}"#, 1_789_372_920),
            // Reuse a rejected message id. It was never counted.
            ("c", #"{"input_tokens":4,"output_tokens":0}"#, 1_789_372_980),
        ])

        let ledger = DevinCLIStore.ledger(at: file, prices: [:])
        #expect(ledger.allTime.tokens == 5_000_000_000_000_000_004)
        #expect(ledger.hasPartialCounts)
    }
}
