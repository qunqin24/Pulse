import Foundation
import Testing
@testable import Pulse

/// The two transcript parsers accept only whole, non-negative, in-range token
/// counts. Every fixture here is synthetic and built in a temporary directory;
/// no user transcript is read.
@Suite("Ledger count validation")
struct LedgerCountValidationTests {
    private func temporary() throws -> URL {
        let root = URL.temporaryDirectory.appending(path: "PulseLedgerCounts-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        return root
    }

    private func claudeLine(id: String? = nil, time: String = "2026-09-20T10:00:00Z", usage: String) -> String {
        let idField = id.map { #""id":"\#($0)","# } ?? ""
        return #"{"type":"assistant","timestamp":"\#(time)","message":{\#(idField)"model":"claude-test","usage":{\#(usage)}}}"#
    }

    private func codexCount(
        time: String,
        input: String,
        cached: String? = "0",
        cacheWrite: String? = nil,
        output: String,
        totalTokens: String? = nil,
        last: String? = nil
    ) -> String {
        var fields = [#""input_tokens":\#(input)"#, #""output_tokens":\#(output)"#]
        if let cached { fields.append(#""cached_input_tokens":\#(cached)"#) }
        if let cacheWrite { fields.append(#""cache_write_input_tokens":\#(cacheWrite)"#) }
        if let totalTokens { fields.append(#""total_tokens":\#(totalTokens)"#) }
        var info = #"{"total_token_usage":{\#(fields.joined(separator: ","))}"#
        if let last { info += #","last_token_usage":{\#(last)}"# }
        info += "}"
        return #"{"timestamp":"\#(time)","type":"event_msg","payload":{"type":"token_count","info":\#(info)}}"#
    }

    private let codexModel = #"{"timestamp":"2026-09-20T10:00:00Z","type":"turn_context","payload":{"model":"gpt-test"}}"#

    private func scannedClaude(_ lines: [String]) async -> UsageLedgerReader.Scanned {
        let reader = UsageLedgerReader(cacheDirectory: URL.temporaryDirectory)
        return await reader.parseClaudeCode(Data(lines.joined(separator: "\n").utf8))
    }

    private func scannedCodex(_ lines: [String]) async throws -> UsageLedgerReader.Scanned {
        let root = try temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let file = root.appending(path: "rollout.jsonl")
        try Data(lines.joined(separator: "\n").utf8).write(to: file)
        return await UsageLedgerReader(cacheDirectory: root).parse(file, provider: .codex)
    }

    private func total(_ scanned: UsageLedgerReader.Scanned) -> Int {
        scanned.allDays.values.flatMap(\.values).reduce(TokenTally()) { $0 + $1 }.total
    }

    @Test("Claude Code rejects booleans, fractions, negatives and overflow, keeping later valid rows")
    func claudeRejectsInvalidCounts() async {
        let invalid = [
            #""input_tokens":true,"output_tokens":2"#,
            #""input_tokens":1.5,"output_tokens":2"#,
            #""input_tokens":-4,"output_tokens":2"#,
            #""input_tokens":9223372036854775808,"output_tokens":2"#,
            #""input_tokens":1e30,"output_tokens":2"#,
            #""input_tokens":"nope","output_tokens":2"#,
        ]
        var lines = [claudeLine(id: "good-1", usage: #""input_tokens":10,"output_tokens":5"#)]
        lines.append(#"{"type":"assistant","message":{"usage":"#) // malformed JSON
        for (index, usage) in invalid.enumerated() {
            lines.append(claudeLine(id: "bad-\(index)", usage: usage))
        }
        lines.append(claudeLine(id: "good-2", time: "2026-09-20T10:05:00Z", usage: #""input_tokens":20,"output_tokens":3"#))

        let scanned = await scannedClaude(lines)
        let tally = scanned.allDays.values.flatMap(\.values).reduce(TokenTally()) { $0 + $1 }
        #expect(tally == TokenTally(input: 30, output: 8, repliesWithoutCacheFields: 2))
        #expect(scanned.replies.count == 2)
    }

    @Test("Missing cache fields are flagged; an invalid present field drops the row")
    func claudeMissingVersusInvalidFields() async {
        let lines = [
            claudeLine(id: "missing-cache", usage: #""input_tokens":100"#),
            claudeLine(
                id: "reported-zero",
                time: "2026-09-20T10:01:00Z",
                usage: #""input_tokens":50,"cache_read_input_tokens":0,"cache_creation_input_tokens":0,"output_tokens":5"#
            ),
            // Each of these would count if an invalid field were silently zeroed.
            claudeLine(id: "bad-cache-read", time: "2026-09-20T10:02:00Z", usage: #""input_tokens":999,"cache_read_input_tokens":true"#),
            claudeLine(id: "bad-one-hour", time: "2026-09-20T10:03:00Z", usage: #""input_tokens":888,"cache_creation":{"ephemeral_1h_input_tokens":1.5}"#),
            // A missing token kind is zero, not a malformed row.
            claudeLine(id: "missing-output", time: "2026-09-20T10:04:00Z", usage: #""input_tokens":7"#),
        ]

        let scanned = await scannedClaude(lines)
        let tally = scanned.allDays.values.flatMap(\.values).reduce(TokenTally()) { $0 + $1 }
        #expect(tally.input == 157)
        #expect(tally.output == 5)
        #expect(tally.cacheRead == 0)
        #expect(tally.cacheWrite == 0)
        #expect(tally.repliesWithoutCacheFields == 2)
        #expect(scanned.replies["bad-cache-read"] == nil)
        #expect(scanned.replies["bad-one-hour"] == nil)
    }

    @Test("Claude Code skips overflowing records and keeps a bounded running sum")
    func claudeOverflowIsBounded() async {
        let lines = [
            // The fields fit individually, but the tally total does not.
            claudeLine(time: "2026-09-20T10:00:00Z", usage: #""input_tokens":9223372036854775807,"output_tokens":1"#),
            // The context sum overflows even with no output.
            claudeLine(time: "2026-09-20T10:00:00Z", usage: #""input_tokens":9223372036854775807,"cache_creation_input_tokens":1"#),
            claudeLine(time: "2026-09-20T10:00:00Z", usage: #""input_tokens":5000000000000000000"#),
            claudeLine(time: "2026-09-20T10:00:00Z", usage: #""input_tokens":5000000000000000000"#),
            claudeLine(time: "2026-09-20T10:00:00Z", usage: #""input_tokens":1"#),
        ]

        let scanned = await scannedClaude(lines)
        #expect(total(scanned) == 5_000_000_000_000_000_001)
    }

    @Test("Codex rejects invalid counts and keeps the previous reading for the next valid delta")
    func codexRejectsInvalidCounts() async throws {
        let lines = [
            codexModel,
            codexCount(time: "2026-09-20T10:00:00Z", input: "100", cached: "20", output: "10", totalTokens: "110"),
            #"{"timestamp":"2026-09-20T10:01:00Z","payload":{"type":"token_count","info":"#,
            codexCount(time: "2026-09-20T10:01:00Z", input: "true", output: "10"),
            codexCount(time: "2026-09-20T10:01:00Z", input: "100.5", output: "10"),
            codexCount(time: "2026-09-20T10:01:00Z", input: "200", cached: "40", output: "-1"),
            codexCount(time: "2026-09-20T10:01:00Z", input: "200", cached: "40", output: "20", totalTokens: "true"),
            codexCount(
                time: "2026-09-20T10:01:00Z", input: "200", cached: "40", output: "20",
                last: #""input_tokens":1.5"#
            ),
            codexCount(time: "2026-09-20T10:01:00Z", input: "200", cached: "40", output: "20"),
            codexCount(time: "2026-09-20T10:05:00Z", input: "300", cached: "60", output: "30", totalTokens: "330"),
        ]

        let scanned = try await scannedCodex(lines)
        let tally = scanned.allDays.values.flatMap(\.values).reduce(TokenTally()) { $0 + $1 }
        // Each of the three accepted readings adds 80 fresh input, 20 cache
        // read and 10 output; the invalid rows between them change nothing.
        #expect(tally == TokenTally(input: 240, cacheRead: 60, output: 30))
        #expect(scanned.runningTotals.count == 3)
    }

    @Test("Empty and partial usage objects cannot reset earlier cumulative counts")
    func codexPartialCounts() async throws {
        let lines = [
            codexModel,
            codexCount(time: "2026-09-20T10:00:00Z", input: "100", output: "5"),
            codexCount(time: "2026-09-20T10:01:00Z", input: "null", cached: nil, output: "null"),
            codexCount(time: "2026-09-20T10:02:00Z", input: "null", output: "6"),
            codexCount(time: "2026-09-20T10:03:00Z", input: "101", output: "7"),
        ]
        #expect(total(try await scannedCodex(lines)) == 108)
    }

    @Test("A rejected quarter-hour contribution never reappears in session totals or on reload",
          arguments: ["within-file", "replies", "across-files"])
    func mergedOverflow(mode: String) async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let logs = home.appending(path: ".claude/projects/test")
        try FileManager.default.createDirectory(at: logs, withIntermediateDirectories: true)
        var lines = [String]()
        for (index, value) in [Int.max - 1, 10, 1].enumerated() {
            let id = mode == "replies" ? "r\(index)" : nil
            let line = claudeLine(id: id, usage: #""input_tokens":\#(value)"#)
            if mode == "across-files" {
                try Data(line.utf8).write(to: logs.appending(path: "\(index).jsonl"))
            } else {
                lines.append(line)
            }
        }
        if !lines.isEmpty {
            try Data(lines.joined(separator: "\n").utf8).write(to: logs.appending(path: "log.jsonl"))
        }
        for pass in 0..<4 {
            if pass == 2 { try FileManager.default.removeItem(at: logs) }
            let reader = UsageLedgerReader(home: home, cacheDirectory: home)
            let ledger = await reader.ledger(for: .claudeCode, prices: [:])
            #expect(ledger.allTime.tokens == Int.max)
            #expect(ledger.hasPartialCounts)
            #expect(ledger.sessions.isEmpty)
            if pass == 1 { #expect(await reader.parsedBytes == 0) }
        }
    }

    @Test("An old cache reparses live logs and preserves logs deleted since the last scan")
    func legacyCache() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let logs = home.appending(path: ".claude/projects/test")
        try FileManager.default.createDirectory(at: logs, withIntermediateDirectories: true)
        let live = logs.appending(path: "live.jsonl")
        let gone = logs.appending(path: "gone.jsonl")
        try (claudeLine(usage: #""input_tokens":11"#) + "\n").write(to: live, atomically: true, encoding: .utf8)
        try (claudeLine(usage: #""input_tokens":22"#) + "\n").write(to: gone, atomically: true, encoding: .utf8)
        func scan() async -> Int {
            let reader = UsageLedgerReader(home: home, cacheDirectory: home)
            return await reader.ledger(for: .claudeCode, prices: [:]).allTime.tokens
        }
        #expect(await scan() == 33)
        var old = FileCache.load(for: .claudeCode, directory: home)
        for key in old.files.keys {
            let entry = try #require(old.files[key])
            old.files[key] = FileCache.Entry(stamp: entry.stamp, days: key.hasSuffix("live.jsonl") ? [:] : entry.days)
        }
        #expect(old.save(for: .claudeCode, directory: home))
        try FileManager.default.removeItem(at: gone)
        let restored = await UsageLedgerReader(home: home, cacheDirectory: home).ledger(for: .claudeCode, prices: [:])
        #expect(restored.allTime.tokens == 33)
        #expect(!restored.hasPartialCounts)
        #expect(restored.sessions.count == 2)
        let current = FileCache.load(for: .claudeCode, directory: home)
        #expect(current.files.count == 1)
        #expect(current.files.values.first?.checkedCounts == true)
        #expect(await scan() == 33)
    }

    @Test("Codex recovers after an overflowing reading and bounds the running sum")
    func codexOverflowIsBounded() async throws {
        let overflowing = [
            codexModel,
            // This reading's delta total overflows; it must not advance previous.
            codexCount(time: "2026-09-20T10:00:00Z", input: "9223372036854775807", output: "1"),
            codexCount(time: "2026-09-20T10:05:00Z", input: "100", output: "10", totalTokens: "110"),
        ]
        #expect(total(try await scannedCodex(overflowing)) == 110)

        let accumulating = [
            codexModel,
            codexCount(time: "2026-09-20T10:00:00Z", input: "5000000000000000000", output: "0"),
            // Its own delta fits, but adding it to the bucket overflows.
            codexCount(time: "2026-09-20T10:05:00Z", input: "5000000000000000000", output: "4500000000000000000"),
            codexCount(time: "2026-09-20T10:10:00Z", input: "5000000000000000000", output: "4500000000000000001"),
        ]
        #expect(total(try await scannedCodex(accumulating)) == 5_000_000_000_000_000_001)
    }

    @Test("A Codex fork difference at extreme values does not trap")
    func codexForkDifference() async throws {
        let lines = [
            #"{"timestamp":"2026-09-20T10:00:00Z","type":"session_meta","payload":{"id":"child","forked_from_id":"parent"}}"#,
            codexModel,
            // The fork base subtracts a larger last-token figure: the difference
            // is bounded at zero without trapping, and the reading contributes nothing.
            codexCount(
                time: "2026-09-20T10:00:00Z", input: "0", output: "0",
                last: #""input_tokens":9223372036854775807,"output_tokens":0"#
            ),
            codexCount(time: "2026-09-20T10:05:00Z", input: "1", output: "0"),
        ]
        let scanned = try await scannedCodex(lines)
        #expect(total(scanned) == 1)
    }
}
