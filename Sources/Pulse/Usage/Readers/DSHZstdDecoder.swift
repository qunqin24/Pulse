// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CZstd
import Foundation

/// Streaming Zstandard decoding for DeepSeek Harness transcripts and any other
/// reader that needs it, through the decoder **compiled into Pulse**.
///
/// **Bundled, never loaded.** `CZstd` is zstd 1.5.7's official decoder-only
/// single-file build (`Sources/CZstd`; its README says where it came from and
/// how it was made), linked into the binary and called directly. No installed
/// `libzstd` is looked for: macOS ships none, and a copy from wherever one
/// happened to be installed was missing on most Macs and outside Pulse's
/// control (Docs/decisions/bundled-zstd-decoder.md). There is no compression
/// code.
///
/// **Streaming, because a live writer appends one frame per flush.** A scan can
/// catch a transcript mid-write and see a torn trailing frame. Complete frames
/// and the decodable prefix of a **truncated** one are kept; a frame that
/// reports a real zstd error (bad data, failed checksum) throws instead, so
/// corrupt bytes are never silently accepted as a complete account. Both the
/// raw input and the decoded output of `decode` are bounded, so a high-ratio
/// frame cannot allocate without limit. A frame's window is held to zstd's
/// default ceiling (128 MiB); one that asks for more is a zstd error.
///
/// **`Stream` is the same decoder without holding either side.** It pulls
/// compressed input as it goes and hands output back a chunk at a time; Codex's
/// archived rollouts (`rollout-*.jsonl.zst`) are read through it line by line
/// (`LogLines(zstdAt:)`), so a long transcript is never decoded whole.
enum DSHZstdDecoder {
    enum Failure: Error, CustomStringConvertible, Sendable {
        /// The stream reported a zstd error, or made no progress.
        case corrupt(String)
        /// A bound was reached before the stream ended.
        case tooLarge

        var description: String {
            switch self {
            case let .corrupt(reason): "zstd decode failed: \(reason)"
            case .tooLarge: "zstd stream exceeded the decoding ceiling"
            }
        }
    }

    /// The four bytes that begin a zstd frame; the suffix alone is not trusted.
    static let magic: [UInt8] = [0x28, 0xB5, 0x2F, 0xFD]

    /// Bounds mirroring the reader's: 64 MiB of input and 64 MiB of output.
    static let maxRawBytes = 64 * 1024 * 1024
    static let maxDecodedBytes = 64 * 1024 * 1024

    static func isZstd(_ data: Data) -> Bool {
        data.count >= magic.count && Array(data.prefix(magic.count)) == magic
    }

    /// Decodes a zstd stream (one or more concatenated frames).
    ///
    /// Throws `tooLarge` past either ceiling and `corrupt` when the stream
    /// reports a zstd error. A **torn** trailing frame — the input simply ends
    /// mid-frame — is not corruption: its decodable prefix is returned so the
    /// complete JSONL records before the break survive.
    static func decode(
        _ data: Data,
        rawLimit: Int = maxRawBytes,
        decodedLimit: Int = maxDecodedBytes
    ) throws -> Data {
        try Task.checkCancellation()
        guard data.count <= rawLimit else { throw Failure.tooLarge }
        var pending: Data? = data
        let stream = try Stream(decodedLimit: decodedLimit) {
            defer { pending = nil }
            return pending
        }
        var output = Data()
        while let bytes = try stream.next() { output.append(bytes) }
        return output
    }

    /// Decoded output a chunk at a time, from compressed input pulled only as
    /// the decoder asks for it, so neither side need be held whole.
    ///
    /// **A frame ends only when the decoder says it is flushed.** zstd's
    /// contract lets it hold output it has not handed over, so an output chunk
    /// that comes back full means another call, with or without new input,
    /// before the end of the input is believed. (zstd 1.5.7 does not take the
    /// input before its output fits; this does not rely on that.)
    ///
    /// Concatenated frames are decoded in turn. At the end of the input,
    /// `ending` says whether the last frame was whole (`complete`) or the input
    /// stopped inside one (`torn`); what a torn frame means is the caller's to
    /// decide (`decode` keeps its prefix, a Codex archive is skipped).
    final class Stream {
        enum Ending: Equatable, Sendable {
            case complete
            case torn
        }

        /// How the input ended; nil until `next()` has returned nil.
        private(set) var ending: Ending?
        /// Bytes handed out so far.
        private(set) var decoded = 0

        private let stream: OpaquePointer
        private let source: () throws -> Data?
        private let decodedLimit: Int
        private let chunk: Int
        private let buffer: UnsafeMutableRawPointer
        private var input = Data()
        private var consumed = 0
        private var inputEnded = false
        /// The last call filled the output chunk: there may be more to flush.
        private var mayFlush = false
        /// The decoder is inside a frame (its last answer was not zero).
        private var midFrame = false

        /// `source` returns the next piece of compressed input, and nil or
        /// empty once there is none.
        init(
            decodedLimit: Int = .max,
            chunk: Int = 256 * 1024,
            source: @escaping () throws -> Data?
        ) throws {
            guard let stream = ZSTD_createDStream() else { throw Failure.corrupt("no decoder stream") }
            guard ZSTD_isError(ZSTD_initDStream(stream)) == 0 else {
                ZSTD_freeDStream(stream)
                throw Failure.corrupt("decoder would not initialise")
            }
            self.stream = stream
            self.source = source
            self.decodedLimit = decodedLimit
            self.chunk = Swift.max(1, chunk)
            buffer = .allocate(byteCount: self.chunk, alignment: 1)
        }

        deinit {
            ZSTD_freeDStream(stream)
            buffer.deallocate()
        }

        /// The next decoded bytes (never empty), or nil once the input has
        /// ended; `ending` then says how.
        ///
        /// Throws `corrupt` for a zstd error or for a call that moved nothing
        /// with input left, `tooLarge` past `decodedLimit`, and the source's or
        /// the task's own errors as they are.
        func next() throws -> Data? {
            while ending == nil {
                try Task.checkCancellation()
                if consumed >= input.count, !inputEnded {
                    if let more = try source(), !more.isEmpty {
                        input = more
                        consumed = 0
                    } else {
                        inputEnded = true
                    }
                }
                let hasInput = consumed < input.count
                if !hasInput, inputEnded, !mayFlush {
                    ending = midFrame ? .torn : .complete
                    return nil
                }

                let before = consumed
                let result = call()

                // A real zstd error is thrown even after a prefix decoded: bad
                // data must not be accepted as a whole transcript.
                if ZSTD_isError(result.answer) != 0 {
                    throw Failure.corrupt(DSHZstdDecoder.name(ofError: result.answer))
                }

                if result.produced > 0 {
                    midFrame = result.answer != 0
                    mayFlush = result.produced == chunk
                    decoded += result.produced
                    if decoded > decodedLimit { throw Failure.tooLarge }
                    return Data(bytes: buffer, count: result.produced)
                }
                if hasInput {
                    // Input remains and nothing moved: not a clean torn tail.
                    guard consumed > before else { throw Failure.corrupt("decoder made no progress") }
                    midFrame = result.answer != 0
                }
                // A call only to flush that produced nothing leaves the decoder
                // where it was: between frames it answers with the size of the
                // next header, which is no torn frame.
                mayFlush = false
            }
            return nil
        }

        /// One `ZSTD_decompressStream` into the output chunk: its answer and
        /// how many bytes it wrote. Advances `consumed`.
        private func call() -> (answer: Int, produced: Int) {
            var out = ZSTD_outBuffer(dst: buffer, size: chunk, pos: 0)
            var placeholder: UInt8 = 0
            let answer = input.withUnsafeBytes { raw -> Int in
                withUnsafeMutablePointer(to: &placeholder) { empty in
                    // An empty buffer has no address; zstd is handed a valid
                    // one with nothing in it.
                    var into = ZSTD_inBuffer(
                        src: raw.baseAddress ?? UnsafeRawPointer(empty), size: raw.count, pos: consumed
                    )
                    let answer = ZSTD_decompressStream(stream, &out, &into)
                    consumed = into.pos
                    return answer
                }
            }
            return (answer, out.pos)
        }
    }

    // MARK: - Errors

    /// What a zstd error result means. The single-file build strips zstd's
    /// own error strings (`ZSTD_STRIP_ERROR_STRINGS`, set by its
    /// `zstddeclib-in.c`), so the errors a decoder meets are named here and
    /// any other by its code.
    static func name(ofError result: Int) -> String {
        let code = ZSTD_getErrorCode(result)
        return switch code {
        case ZSTD_error_prefix_unknown: "unknown frame descriptor"
        case ZSTD_error_version_unsupported: "unsupported frame version"
        case ZSTD_error_frameParameter_unsupported: "unsupported frame parameter"
        case ZSTD_error_frameParameter_windowTooLarge: "frame window too large to decode"
        case ZSTD_error_corruption_detected: "data corruption detected"
        case ZSTD_error_checksum_wrong: "decoded data does not match its checksum"
        case ZSTD_error_literals_headerWrong: "malformed literals block header"
        case ZSTD_error_dictionary_wrong: "frame needs a dictionary"
        case ZSTD_error_memory_allocation: "not enough memory"
        case ZSTD_error_srcSize_wrong: "wrong source size"
        default: "zstd error \(code.rawValue)"
        }
    }
}
