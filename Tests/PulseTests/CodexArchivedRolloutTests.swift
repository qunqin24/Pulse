import Foundation
import Testing
@testable import Pulse

/// Codex archives a finished rollout as `rollout-….jsonl.zst` and later
/// deletes the plain `.jsonl`; that work must stay in Token spend, once.
///
/// The archives are built here from raw and RLE blocks (`ZstdFixture`), so the
/// tests need no compressor; `BundledZstdTests` decodes one the zstd CLI made.
@Suite("Codex archived rollouts")
struct CodexArchivedRolloutTests {
    private let prices = [
        "gpt-5": ModelPrice(input: 1.25, output: 10, cacheRead: 0.125, cacheWrite: nil, name: "GPT-5"),
    ]
    private static let id = "019f8f06-dfd5-7cd2-a871-b31a926f92b7"
    private static let name = "rollout-2026-01-02T09-00-00-\(id).jsonl"

    private func temporary() throws -> URL {
        let root = URL.temporaryDirectory.appending(path: "PulseCodexZst-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: root.appending(path: "cache"), withIntermediateDirectories: true)
        return root
    }

    private func text(_ lines: [String]) -> Data { Data((lines.joined(separator: "\n") + "\n").utf8) }

    private func write(_ data: Data, to url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: url)
    }

    private func count(_ time: String, input: Int, output: Int, last: (input: Int, output: Int)) -> String {
        #"{"timestamp":"2026-01-02T\#(time)Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":\#(input),"cached_input_tokens":0,"output_tokens":\#(output),"total_tokens":\#(input + output)},"last_token_usage":{"input_tokens":\#(last.input),"cached_input_tokens":0,"output_tokens":\#(last.output),"total_tokens":\#(last.input + last.output)}}}}"#
    }

    private let model = #"{"timestamp":"2026-01-02T09:00:00Z","type":"turn_context","payload":{"model":"gpt-5"}}"#

    private func rollout(_ id: String = Self.id, forkedFrom parent: String? = nil) -> [String] {
        let fork = parent.map { #","forked_from_id":"\#($0)""# } ?? ""
        return [
            #"{"timestamp":"2026-01-02T09:00:00Z","type":"session_meta","payload":{"id":"\#(id)"\#(fork)}}"#,
            #"{"timestamp":"2026-01-02T09:00:00Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Tidy the parser"}]}}"#,
            model,
            count("09:00:00", input: 1_000, output: 100, last: (1_000, 100)),
            count("09:05:00", input: 2_000, output: 200, last: (1_000, 100)),
        ]
    }

    // MARK: - The decoder

    @Test("Several frames, one larger than an output chunk, decode whole")
    func decoderFlushesEveryFrame() throws {
        // 300,000 bytes in raw blocks against a 256 KiB output chunk, then a
        // frame that states its size.
        let first = Data((0..<300_000).map { UInt8(truncatingIfNeeded: $0 % 251) })
        let second = Data("second frame\n".utf8)
        let stream = ZstdFixture.frame(first) + ZstdFixture.frame(second, singleSegment: true)
        #expect(try DSHZstdDecoder.decode(stream) == first + second)
    }

    @Test("The stream says whether its last frame was whole, and pulls its input piece by piece")
    func streamEndings() throws {
        let payload = Data(String(repeating: "line of text\n", count: 20_000).utf8)
        let whole = ZstdFixture.frame(payload)
        for (input, ending) in [(whole, DSHZstdDecoder.Stream.Ending.complete), (whole.prefix(whole.count - 10), .torn)] {
            var offset = 0
            let stream = try DSHZstdDecoder.Stream(chunk: 4_096) {
                // Seven bytes at a time: frames and blocks split anywhere.
                defer { offset += 7 }
                return offset < input.count ? input.subdata(in: offset..<min(offset + 7, input.count)) : nil
            }
            var output = Data()
            while let bytes = try stream.next() { output.append(bytes) }
            #expect(stream.ending == ending)
            #expect(payload.starts(with: output))
            if ending == .complete { #expect(output == payload) }
        }
    }

    @Test("A compressed file reads as the same lines as the plain one; a torn or foreign one stops and says why")
    func compressedLines() throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let lines = (0..<5_000).map { #"{"n":\#($0),"pad":"\#(String(repeating: "x", count: $0 % 97))"}"# }
        let plain = text(lines)
        let archive = home.appending(path: "a.jsonl.zst")
        // Two frames, as a writer that flushed twice would leave.
        let half = plain.count / 2
        try write(ZstdFixture.frame(plain.prefix(half)) + ZstdFixture.frame(plain.suffix(from: half)), to: archive)

        let outcome = LogLines.Outcome()
        let read = Array(LogLines(zstdAt: archive, outcome: outcome, chunkSize: 1_000))
        #expect(outcome.failure == nil)
        #expect(read == Array(LogLines(data: plain)))

        let whole = ZstdFixture.frame(plain)
        for bad in [whole.prefix(whole.count - 3), Data("not zstd at all\n".utf8), Data()] {
            try write(bad, to: archive)
            let stopped = LogLines.Outcome()
            _ = Array(LogLines(zstdAt: archive, outcome: stopped))
            #expect(stopped.failure != nil)
        }
    }

    // MARK: - The Codex reader

    @Test("An archived rollout counts like its plain file, in sessions or archived_sessions")
    func archiveOnly() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let plainHome = try temporary()
        defer { try? FileManager.default.removeItem(at: plainHome) }
        try write(text(rollout()), to: plainHome.appending(path: ".codex/sessions/2026/01/02/\(Self.name)"))
        let expected = await UsageLedgerReader(home: plainHome, cacheDirectory: plainHome.appending(path: "cache"))
            .ledger(for: .codex, refresh: true, prices: prices)
        #expect(expected.allTime.tokens == 2_200)

        try write(ZstdFixture.frame(text(rollout())), to: home.appending(path: ".codex/sessions/2026/01/02/\(Self.name).zst"))
        let other = rollout("other")
        try write(ZstdFixture.frame(text(other)), to: home.appending(path: ".codex/archived_sessions/rollout-other.jsonl.zst"))
        let reader = UsageLedgerReader(home: home, cacheDirectory: home.appending(path: "cache"))
        let ledger = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(ledger.allTime.tokens == 4_400)
        #expect(await reader.notes(for: .codex).isEmpty)
        let session = try #require(ledger.sessions.first { $0.id.hasSuffix(".zst") && $0.id.contains("/sessions/") })
        let plainSession = try #require(expected.sessions.first)
        // The same row: the name is the rollout's, not the archive's.
        #expect(session.name == plainSession.name)
        #expect(session.title == plainSession.title)
        #expect(session.tokens == plainSession.tokens)
    }

    @Test("CODEX_HOME moves the sessions, the spend page's stores and nothing else's home (#151)")
    func movedFolder() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let moved = home.appending(path: "elsewhere")
        try write(text(rollout()), to: moved.appending(path: "sessions/2026/01/02/\(Self.name)"))
        try write(text(rollout("other")), to: moved.appending(path: "archived_sessions/rollout-other.jsonl"))
        let environment = ["CODEX_HOME": moved.path]
        let ledger = await UsageLedgerReader(home: home, environment: environment, cacheDirectory: home.appending(path: "cache"))
            .ledger(for: .codex, refresh: true, prices: prices)
        #expect(ledger.allTime.tokens == 4_400)
        #expect(SpendAgent.codex.stores(home: home, environment: environment).count == 2)

        // Blank is not set, and another home never follows this process's.
        for environment in [["CODEX_HOME": " "], [:], nil] as [[String: String]?] {
            #expect(UsageLedgerReader.codexFolder(home: home, environment: environment).path
                == home.appending(path: ".codex").path)
        }
    }

    @Test("A rollout kept both plain and compressed counts once, and nothing is lost when Codex deletes the plain one")
    func plainAndArchive() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        let plain = home.appending(path: ".codex/sessions/2026/01/02/\(Self.name)")
        try write(text(rollout()), to: plain)
        try write(ZstdFixture.frame(text(rollout())), to: home.appending(path: ".codex/archived_sessions/\(Self.name).zst"))
        let reader = UsageLedgerReader(home: home, cacheDirectory: cache)
        let both = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(both.allTime.tokens == 2_200)
        #expect(both.sessions.count == 1)
        // The plain copy is the one read: an archive's size is no length.
        #expect(both.sessions.first?.id.hasSuffix(".jsonl") == true)

        // The plain copy goes on growing while the archive holds less; the
        // plain one still counts, not the archive beside it.
        try write(text(rollout() + [count("09:20:00", input: 2_500, output: 250, last: (500, 50))]), to: plain)
        let grown = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(grown.allTime.tokens == 2_750)

        // Codex deletes the plain copy after archiving it whole.
        try write(ZstdFixture.frame(text(rollout() + [count("09:20:00", input: 2_500, output: 250, last: (500, 50))])),
                  to: home.appending(path: ".codex/archived_sessions/\(Self.name).zst"))
        try FileManager.default.removeItem(at: plain)
        let archived = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(archived.days == grown.days)
        #expect(archived.sessions.count == 1)
        #expect(archived.sessions.first?.id.hasSuffix(".zst") == true)
        #expect(archived.sessions.first?.name == grown.sessions.first?.name)
        // A move, not a loss: nothing is kept as deleted history.
        #expect(TranscriptArchive.load(for: .codex, directory: cache)?.files.isEmpty ?? true)
    }

    @Test("An archive is decoded once and then read from the cache by its own size and date")
    func archiveCached() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        let archive = home.appending(path: ".codex/archived_sessions/\(Self.name).zst")
        try write(ZstdFixture.frame(text(rollout())), to: archive)
        let first = await UsageLedgerReader(home: home, cacheDirectory: cache).ledger(for: .codex, refresh: true, prices: prices)
        #expect(first.allTime.tokens == 2_200)
        let entry = try #require(FileCache.load(for: .codex, directory: cache).files.first { $0.key.hasSuffix(".zst") })
        #expect(entry.value.stamp == FileCache.Stamp(archive))

        // Unreadable now, with its size and date unchanged: a reader that
        // decoded it again would get nothing.
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: archive.path)
        defer { try? FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: archive.path) }
        let reader = UsageLedgerReader(home: home, cacheDirectory: cache)
        let again = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(again == first)
        #expect(await reader.notes(for: .codex).isEmpty)
    }

    @Test("A corrupt or torn archive counts nowhere, blocks nothing, and does not take a deleted plain copy's place")
    func corruptArchive() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        let plain = home.appending(path: ".codex/sessions/2026/01/02/\(Self.name)")
        try write(text(rollout()), to: plain)
        try write(text(rollout("other")), to: home.appending(path: ".codex/sessions/2026/01/02/rollout-other.jsonl"))
        let reader = UsageLedgerReader(home: home, cacheDirectory: cache)
        let before = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(before.allTime.tokens == 4_400)

        // The plain copy is deleted, and its archive beside it is broken.
        let archive = home.appending(path: ".codex/archived_sessions/\(Self.name).zst")
        let whole = ZstdFixture.frame(text(rollout()))
        let broken = [
            whole.prefix(whole.count - 20),
            Data(DSHZstdDecoder.magic) + Data("not a zstd frame".utf8),
            Data("{\"plain\":\"text\"}\n".utf8),
        ]
        try FileManager.default.removeItem(at: plain)
        for bad in broken {
            try write(bad, to: archive)
            let after = await reader.ledger(for: .codex, refresh: true, prices: prices)
            // What the plain copy counted is kept, not dropped for a copy that
            // does not read.
            #expect(after.days == before.days)
            #expect(after.allTime.tokens == 4_400)
            let notes = await reader.notes(for: .codex)
            #expect(notes.count == 1)
            #expect(notes.first?.hasPrefix(Self.name + ".zst: ") == true)
            #expect(TranscriptArchive.load(for: .codex, directory: cache)?.files.count == 1)
        }

        // A good archive in its place is the rollout again.
        try write(whole, to: archive)
        let repaired = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(repaired.allTime.tokens == 4_400)
        #expect(repaired.days == before.days)
        #expect(await reader.notes(for: .codex).isEmpty)
        #expect(TranscriptArchive.load(for: .codex, directory: cache)?.files.isEmpty == true)
    }

    @Test("A rollout kept as deleted history before archives were read is counted from its archive instead, once")
    func keptHistoryPutBack() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        let plain = home.appending(path: ".codex/sessions/2026/01/02/\(Self.name)")
        try write(text(rollout()), to: plain)
        let reader = UsageLedgerReader(home: home, cacheDirectory: cache)
        let before = await reader.ledger(for: .codex, refresh: true, prices: prices)
        try FileManager.default.removeItem(at: plain)
        _ = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(TranscriptArchive.load(for: .codex, directory: cache)?.files.count == 1)

        try write(ZstdFixture.frame(text(rollout())), to: plain.appendingPathExtension("zst"))
        let back = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(back.days == before.days)
        #expect(back.allTime.tokens == 2_200)
        #expect(TranscriptArchive.load(for: .codex, directory: cache)?.files.isEmpty == true)
    }

    @Test("A fork whose parent survives only as an archive still drops the parent's replayed readings")
    func forkOfArchivedParent() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        try write(ZstdFixture.frame(text(rollout("parent"))),
                  to: home.appending(path: ".codex/archived_sessions/rollout-2026-01-02T09-00-00-parent.jsonl.zst"))
        // An older fork replays its parent's readings in an ordinary turn,
        // known only by the running totals they repeat.
        try write(text([
            #"{"timestamp":"2026-01-02T09:10:00Z","type":"session_meta","payload":{"id":"child","forked_from_id":"parent"}}"#,
            model,
            count("09:10:00", input: 1_000, output: 100, last: (1_000, 100)),
            count("09:10:00", input: 2_000, output: 200, last: (1_000, 100)),
            count("09:15:00", input: 2_500, output: 250, last: (500, 50)),
        ]), to: home.appending(path: ".codex/sessions/2026/01/02/rollout-2026-01-02T09-10-00-child.jsonl"))
        let ledger = await UsageLedgerReader(home: home, cacheDirectory: home.appending(path: "cache"))
            .ledger(for: .codex, refresh: true, prices: prices)
        #expect(ledger.allTime.tokens == 2_200 + 550)
    }

    @Test("An archive larger than the old 64 MiB ceiling is read line by line")
    func largeArchive() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        // 520 lines of 128 KiB of padding between the readings, about 65 MiB
        // decoded from a few kilobytes.
        var blocks: [ZstdFixture.Block] = [.raw(text(Array(rollout().prefix(4))))]
        for _ in 0..<520 {
            blocks.append(.rle(UInt8(ascii: " "), 128 * 1024 - 1))
            blocks.append(.raw(Data("\n".utf8)))
        }
        blocks.append(.raw(text(Array(rollout().suffix(1)))))
        let archive = ZstdFixture.frame(blocks: blocks)
        #expect(archive.count < 16 * 1024)
        try write(archive, to: home.appending(path: ".codex/archived_sessions/\(Self.name).zst"))
        let reader = UsageLedgerReader(home: home, cacheDirectory: home.appending(path: "cache"))
        let ledger = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(ledger.allTime.tokens == 2_200)
        #expect(await reader.notes(for: .codex).isEmpty)
    }

    @Test("A decoded line past the line ceiling stops the archive instead of growing without bound")
    func endlessLine() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        let blocks = [ZstdFixture.Block.raw(text(rollout()))]
            + Array(repeating: .rle(UInt8(ascii: "x"), 128 * 1024), count: LogLines.maxCompressedLine / (128 * 1024) + 2)
        try write(ZstdFixture.frame(blocks: blocks), to: home.appending(path: ".codex/archived_sessions/\(Self.name).zst"))
        let reader = UsageLedgerReader(home: home, cacheDirectory: home.appending(path: "cache"))
        let ledger = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(ledger.allTime.tokens == 0)
        #expect(await reader.notes(for: .codex).first?.contains("ceiling") == true)
    }

    @Test("Token spend reports an archive that did not decode")
    func paneNotes() async throws {
        let home = try temporary()
        defer { try? FileManager.default.removeItem(at: home) }
        try write(text(rollout("other")), to: home.appending(path: ".codex/sessions/2026/01/02/rollout-other.jsonl"))
        try write(Data(DSHZstdDecoder.magic) + Data("not a zstd frame".utf8),
                  to: home.appending(path: ".codex/archived_sessions/\(Self.name).zst"))
        let prices = prices
        let ledgers = AgentLedgers(home: home, environment: [:], cacheDirectory: home.appending(path: "cache"), prices: { prices })
        let snapshot = try await ledgers.scan()
        #expect(snapshot.ledgers[.codex]?.allTime.tokens == 2_200)
        #expect(snapshot.notes[.codex]?.count == 1)
    }
}

/// zstd frames made of raw and RLE blocks, which need no compressor: the
/// bytes a real archive holds, without the compression.
enum ZstdFixture {
    enum Block {
        case raw(Data)
        case rle(UInt8, Int)
    }

    /// `payload` as one frame of raw blocks of at most 100,000 bytes. By
    /// default the frame states no content size and has a 1 MiB window, as a
    /// streaming compressor writes; `singleSegment` states the size instead.
    static func frame(_ payload: Data, singleSegment: Bool = false) -> Data {
        var blocks: [Block] = []
        var offset = payload.startIndex
        while offset < payload.endIndex {
            let end = min(offset + 100_000, payload.endIndex)
            blocks.append(.raw(payload.subdata(in: offset..<end)))
            offset = end
        }
        if blocks.isEmpty { blocks = [.raw(Data())] }
        return frame(blocks: blocks, contentSize: singleSegment ? payload.count : nil)
    }

    static func frame(blocks: [Block], contentSize: Int? = nil) -> Data {
        var frame = Data([0x28, 0xB5, 0x2F, 0xFD])
        if let contentSize {
            // Single segment, eight-byte content size.
            frame.append(0xE0)
            withUnsafeBytes(of: UInt64(contentSize).littleEndian) { frame.append(contentsOf: $0) }
        } else {
            // No content size; window 2^(10 + 10) = 1 MiB.
            frame.append(0x00)
            frame.append(10 << 3)
        }
        for (index, block) in blocks.enumerated() {
            let last: UInt32 = index == blocks.count - 1 ? 1 : 0
            let header: UInt32
            switch block {
            case let .raw(data): header = last | (0 << 1) | (UInt32(data.count) << 3)
            case let .rle(_, count): header = last | (1 << 1) | (UInt32(count) << 3)
            }
            frame.append(contentsOf: [UInt8(header & 0xFF), UInt8((header >> 8) & 0xFF), UInt8((header >> 16) & 0xFF)])
            switch block {
            case let .raw(data): frame.append(data)
            case let .rle(byte, _): frame.append(byte)
            }
        }
        return frame
    }
}
