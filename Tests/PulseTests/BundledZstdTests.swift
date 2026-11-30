import CryptoKit
import CZstd
import Darwin
import Foundation
import Testing
@testable import Pulse

/// The zstd decoder compiled into Pulse (`Sources/CZstd`), on a file a real
/// compressor wrote.
///
/// `Fixtures/codex-rollout-two-frames.jsonl.zst` is a synthetic Codex rollout
/// (123 lines, 32,239 bytes, sixty `token_count` events of 1,100 tokens each)
/// compressed by the zstd 1.5.7 CLI in two frames, the first 61 lines at
/// `-19` and the rest at `-3`, each with its checksum, then concatenated:
/// `zstd -19 part1 -o a.zst; zstd -3 part2 -o b.zst; cat a.zst b.zst`. Its
/// blocks are compressed ones, unlike `ZstdFixture`'s raw and RLE blocks.
@Suite("Bundled zstd decoder")
struct BundledZstdTests {
    private static let decodedSHA256 = "dec1296acb73c2ef16f4854eca0089f0dba603226acb67328fd1315e0f3a869c"
    private static let decodedCount = 32_239
    private static let rolloutName = "rollout-2026-03-04T10-00-00-019f9a10-5c2e-7d41-b0aa-3e6f1c2d8e47.jsonl.zst"

    private func fixture() throws -> Data {
        let url = try #require(Bundle.module.url(
            forResource: "codex-rollout-two-frames.jsonl", withExtension: "zst", subdirectory: "Fixtures"
        ))
        return try Data(contentsOf: url)
    }

    private func sha256(_ data: Data) -> String {
        SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
    }

    /// The compressed length of each frame, as zstd itself splits them.
    private func frameLengths(_ data: Data) -> [Int] {
        data.withUnsafeBytes { raw -> [Int] in
            guard let base = raw.baseAddress else { return [] }
            var lengths: [Int] = []
            var offset = 0
            while offset < raw.count {
                let length = ZSTD_findFrameCompressedSize(base + offset, raw.count - offset)
                guard ZSTD_isError(length) == 0, length > 0 else { return lengths + [-1] }
                lengths.append(length)
                offset += length
            }
            return lengths
        }
    }

    @Test("A two-frame file the zstd CLI compressed decodes byte for byte")
    func cliFrames() throws {
        let compressed = try fixture()
        #expect(DSHZstdDecoder.isZstd(compressed))
        let frames = frameLengths(compressed)
        #expect(frames.count == 2)
        #expect(frames.reduce(0, +) == compressed.count)

        let decoded = try DSHZstdDecoder.decode(compressed)
        #expect(decoded.count == Self.decodedCount)
        #expect(sha256(decoded) == Self.decodedSHA256)
        // Real compression, not stored blocks.
        #expect(decoded.count > compressed.count * 10)
        #expect(Array(LogLines(data: decoded)).count == 123)
    }

    @Test("Streamed in small pieces it gives the same bytes, and a cut or damaged copy is caught")
    func cliFramesStreamed() throws {
        let compressed = try fixture()
        var offset = 0
        let stream = try DSHZstdDecoder.Stream(chunk: 1_000) {
            defer { offset += 13 }
            return offset < compressed.count
                ? compressed.subdata(in: offset..<min(offset + 13, compressed.count)) : nil
        }
        var output = Data()
        while let bytes = try stream.next() { output.append(bytes) }
        #expect(stream.ending == .complete)
        #expect(sha256(output) == Self.decodedSHA256)

        // The second frame's checksum cut off: a torn tail, not corruption,
        // and what decoded before the cut is the file's own start.
        let torn = compressed.prefix(compressed.count - 4)
        var handed = false
        let tornStream = try DSHZstdDecoder.Stream {
            defer { handed = true }
            return handed ? nil : torn
        }
        var tornOutput = Data()
        while let bytes = try tornStream.next() { tornOutput.append(bytes) }
        #expect(tornStream.ending == .torn)
        #expect(output.starts(with: tornOutput))
        #expect(try DSHZstdDecoder.decode(torn) == tornOutput)

        // A flipped byte inside the second frame's data is a zstd error.
        let first = frameLengths(compressed)[0]
        var damaged = compressed
        damaged[first + 40] ^= 0xFF
        #expect(throws: DSHZstdDecoder.Failure.self) {
            _ = try DSHZstdDecoder.decode(damaged)
        }
    }

    @Test("The CLI-compressed rollout counts as a Codex archive")
    func cliArchiveCounts() async throws {
        let home = URL.temporaryDirectory.appending(path: "PulseBundledZstd-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: home) }
        let archive = home.appending(path: ".codex/archived_sessions/\(Self.rolloutName)")
        try FileManager.default.createDirectory(at: archive.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: home.appending(path: "cache"), withIntermediateDirectories: true)
        try fixture().write(to: archive)

        let prices = ["gpt-5": ModelPrice(input: 1.25, output: 10, cacheRead: 0.125, cacheWrite: nil, name: "GPT-5")]
        let reader = UsageLedgerReader(home: home, cacheDirectory: home.appending(path: "cache"))
        let ledger = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(ledger.allTime.tokens == 66_000)
        #expect(await reader.notes(for: .codex).isEmpty)
    }

    @Test("An old plain copy put back beside the archive does not make the rollout count less")
    func restoredShorterPlainCopy() async throws {
        let home = URL.temporaryDirectory.appending(path: "PulseBundledZstd-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: home) }
        let cache = home.appending(path: "cache")
        let archive = home.appending(path: ".codex/archived_sessions/\(Self.rolloutName)")
        let plain = home.appending(path: ".codex/sessions/2026/03/04/\(String(Self.rolloutName.dropLast(".zst".count)))")
        for folder in [archive, plain].map({ $0.deletingLastPathComponent() }) + [cache] {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        }
        try fixture().write(to: archive)
        // A backup taken partway through the session: its first 61 lines.
        let lines = Array(LogLines(data: try DSHZstdDecoder.decode(fixture())))
        try Data((lines.prefix(61).map { String(decoding: $0, as: UTF8.self) }.joined(separator: "\n") + "\n").utf8)
            .write(to: plain)

        let prices = ["gpt-5": ModelPrice(input: 1.25, output: 10, cacheRead: 0.125, cacheWrite: nil, name: "GPT-5")]
        let reader = UsageLedgerReader(home: home, cacheDirectory: cache)
        let ledger = await reader.ledger(for: .codex, refresh: true, prices: prices)
        #expect(ledger.allTime.tokens == 66_000)
        #expect(ledger.sessions.count == 1)
        #expect(ledger.sessions.first?.id.hasSuffix(".zst") == true)

        // Both copies are cached by their own size and date, so the archive
        // is not decoded again: unreadable now, it still counts the same.
        let files = FileCache.load(for: .codex, directory: cache).files
        #expect(files.first { $0.key.hasSuffix(".zst") }?.value.stamp == FileCache.Stamp(archive))
        #expect(files.first { $0.key.hasSuffix(".jsonl") }?.value.stamp == FileCache.Stamp(plain))
        try FileManager.default.setAttributes([.posixPermissions: 0], ofItemAtPath: archive.path)
        defer { try? FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: archive.path) }
        let again = await UsageLedgerReader(home: home, cacheDirectory: cache)
            .ledger(for: .codex, refresh: true, prices: prices)
        #expect(again == ledger)

        // Both gone at once: the copy kept as deleted history is the whole one.
        try FileManager.default.setAttributes([.posixPermissions: 0o644], ofItemAtPath: archive.path)
        try FileManager.default.removeItem(at: archive)
        try FileManager.default.removeItem(at: plain)
        let gone = await UsageLedgerReader(home: home, cacheDirectory: cache)
            .ledger(for: .codex, refresh: true, prices: prices)
        #expect(gone.allTime.tokens == 66_000)
        #expect(TranscriptArchive.load(for: .codex, directory: cache)?.files.keys.map { $0.hasSuffix(".zst") } == [true])
    }

    @Test("The decoder is the copy compiled in: zstd 1.5.7, no libzstd loaded, no dlopen in the app")
    func noLoadedLibrary() throws {
        #expect(ZSTD_versionNumber() == 10_507)
        #expect(String(cString: ZSTD_versionString()) == "1.5.7")
        _ = try DSHZstdDecoder.decode(fixture())

        // The decoding entry point lives in the image this test was linked
        // into, not in a library loaded beside it.
        var symbol = Dl_info()
        var own = Dl_info()
        let entry = unsafeBitCast(
            ZSTD_decompressStream as @convention(c) (OpaquePointer?, UnsafeMutablePointer<ZSTD_outBuffer>?, UnsafeMutablePointer<ZSTD_inBuffer>?) -> Int,
            to: UnsafeRawPointer.self
        )
        #expect(dladdr(entry, &symbol) != 0)
        #expect(dladdr(#dsohandle, &own) != 0)
        #expect(symbol.dli_fbase == own.dli_fbase)

        let loaded = (0..<_dyld_image_count()).compactMap { _dyld_get_image_name($0).map { String(cString: $0) } }
        #expect(!loaded.isEmpty)
        #expect(!loaded.contains { $0.lowercased().contains("libzstd") })

        // And no source in the app goes looking for one.
        let sources = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appending(path: "Sources/Pulse")
        let files = try #require(FileManager.default.enumerator(at: sources, includingPropertiesForKeys: nil))
            .compactMap { $0 as? URL }
            .filter { $0.pathExtension == "swift" }
        #expect(files.count > 100)
        for file in files {
            let text = try String(contentsOf: file, encoding: .utf8)
            #expect(!text.contains("dlopen"), "\(file.lastPathComponent) calls dlopen")
            #expect(!text.contains("libzstd.1.dylib"), "\(file.lastPathComponent) names a libzstd")
        }
    }
}
