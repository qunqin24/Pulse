// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Darwin
import Foundation

/// Replayable, synchronous line IO with a cancellation checkpoint per read and
/// per line. IO buffers hold a 64 KiB chunk plus any cross-chunk line, never
/// the file. A line within a chunk shares its storage until the caller releases it.
/// A fresh iterator owns its descriptor; breaking a loop closes it on release.
///
/// **A zstd file is read the same way** (`init(zstdAt:outcome:)`): the file is
/// decoded as it is read (`DSHZstdDecoder.Stream`), so what is held is the
/// decoder's window, one decoded chunk and the current line — not the
/// transcript. A plain file's last line is read whatever it is; a compressed
/// one that does not decode to its end stops, and says why in its `Outcome`.
struct LogLines: Sequence {
    /// Why a compressed read stopped before the end of its stream: nil while
    /// it has not. Set by the iterator, read once the lines are through.
    final class Outcome: @unchecked Sendable {
        private let lock = NSLock()
        private var first: (any Error)?

        var failure: (any Error)? { lock.withLock { first } }

        func fail(_ error: any Error) {
            lock.withLock { if first == nil { first = error } }
        }
    }

    /// A decoded line longer than this stops the read (`tooLarge`). A plain
    /// file's line can only be as long as the file on disk; a few compressed
    /// bytes can claim gigabytes with no newline in them.
    static let maxCompressedLine = 64 * 1024 * 1024
    /// And so can a whole stream: past this much decoded output the read stops.
    static let maxCompressedBytes = 4 * 1024 * 1024 * 1024

    /// One plain-file read. The ledger only resumes from a fully consumed,
    /// newline-terminated file. Short reads and partial records are retried.
    final class Progress {
        let start: Int
        fileprivate(set) var bytes = 0
        fileprivate(set) var newline = false
        init(start: Int) { self.start = start }
    }

    private var progress: Progress?
    private let file: URL?
    private let data: Data?
    private let chunkSize: Int
    private let outcome: Outcome?

    init(at file: URL, chunkSize: Int = 64 * 1024, progress: Progress? = nil) {
        self.progress = progress
        self.file = file
        self.data = nil
        self.chunkSize = Swift.max(1, chunkSize)
        self.outcome = nil
    }

    /// The fixture parsers share the exact same line semantics as disk reads.
    init(data: Data) {
        self.file = nil
        self.data = data
        self.chunkSize = 64 * 1024
        self.outcome = nil
    }

    /// A zstd file's decoded lines. The file must begin with a zstd frame;
    /// one that does not, is torn, reports a zstd error or passes either
    /// ceiling ends early with `outcome` set.
    init(zstdAt file: URL, outcome: Outcome, chunkSize: Int = 64 * 1024) {
        self.file = file
        self.data = nil
        self.chunkSize = Swift.max(1, chunkSize)
        self.outcome = outcome
    }

    func makeIterator() -> Iterator { Iterator(file: file, data: data, chunkSize: chunkSize, outcome: outcome, progress: progress) }

    func forEachLine(_ body: (Data) -> Void) {
        for line in self { autoreleasepool { body(line) } }
    }

    final class Iterator: IteratorProtocol {
        private var handle: FileHandle?
        private var decoder: DSHZstdDecoder.Stream?
        private let outcome: Outcome?
        private var chunk: Data
        private var offset: Int
        private let chunkSize: Int

        private let progress: Progress?

        init(file: URL?, data: Data?, chunkSize: Int, outcome: Outcome?, progress: Progress?) {
            self.progress = progress
            handle = Task.isCancelled ? nil : file.flatMap { try? FileHandle(forReadingFrom: $0) }
            chunk = data ?? Data()
            offset = chunk.startIndex
            self.chunkSize = chunkSize
            self.outcome = outcome
            if let progress, progress.start > 0 {
                do { try handle?.seek(toOffset: UInt64(progress.start)) }
                catch { close() }
            }
            guard let outcome, !Task.isCancelled else { return }
            guard let handle else {
                outcome.fail(DSHZstdDecoder.Failure.corrupt("the file could not be opened"))
                return
            }
            // The extension alone is not trusted: the stream must open with
            // a frame's magic.
            var first = true
            do {
                decoder = try DSHZstdDecoder.Stream(decodedLimit: LogLines.maxCompressedBytes) {
                    let bytes = try handle.read(upToCount: chunkSize)
                    if first {
                        first = false
                        guard let bytes, DSHZstdDecoder.isZstd(bytes) else {
                            throw DSHZstdDecoder.Failure.corrupt("not a zstd stream")
                        }
                    }
                    return bytes
                }
            } catch {
                outcome.fail(error)
                close()
            }
        }

        deinit { try? handle?.close() }

        func next() -> Data? {
            var line = Data()
            while !Task.isCancelled {
                if offset < chunk.endIndex {
                    if let end = newline() {
                        let start = offset
                        offset = end + 1
                        if line.isEmpty {
                            if start == end { continue }
                            // Data's slice owns the storage; no borrowed pointer
                            // escapes and the next read cannot overwrite it.
                            return chunk[start..<end]
                        }
                        line.append(contentsOf: chunk[start..<end])
                        return line
                    }
                    line.append(contentsOf: chunk[offset...])
                    offset = chunk.endIndex
                    if decoder != nil, line.count > LogLines.maxCompressedLine {
                        outcome?.fail(DSHZstdDecoder.Failure.tooLarge)
                        close()
                        return nil
                    }
                }
                guard handle != nil else { return line.isEmpty ? nil : line }
                guard let bytes = read(), !bytes.isEmpty else {
                    close()
                    // A compressed read that stopped short keeps no torn line.
                    if outcome?.failure != nil { return nil }
                    return line.isEmpty ? nil : line
                }
                progress?.bytes += bytes.count
                progress?.newline = bytes.last == 0x0a
                chunk = bytes
                offset = chunk.startIndex
            }
            close()
            return nil
        }

        /// The next chunk: from the file as it is, or decoded from it.
        private func read() -> Data? {
            guard let handle else { return nil }
            guard let decoder else { return autoreleasepool { try? handle.read(upToCount: chunkSize) } }
            do {
                if let bytes = try autoreleasepool(invoking: { try decoder.next() }) { return bytes }
                if decoder.ending == .torn {
                    outcome?.fail(DSHZstdDecoder.Failure.corrupt("the stream ends inside a frame"))
                }
                return nil
            } catch {
                outcome?.fail(error)
                return nil
            }
        }

        /// Search contiguous bytes with libc's vectorized scanner instead of
        /// visiting every byte through Data's Collection conformance. Keep
        /// pointer offsets separate from Data indices (a slice may start > 0).
        private func newline() -> Int? {
            let start = chunk.startIndex
            let consumed = offset - start
            return chunk.withUnsafeBytes { bytes -> Int? in
                guard let base = bytes.baseAddress,
                      let found = memchr(base.advanced(by: consumed), 0x0a, bytes.count - consumed)
                else { return nil }
                return start + base.distance(to: UnsafeRawPointer(found))
            }
        }

        private func close() {
            try? handle?.close()
            handle = nil
            decoder = nil
            chunk = Data()
            offset = 0
        }
    }
}
