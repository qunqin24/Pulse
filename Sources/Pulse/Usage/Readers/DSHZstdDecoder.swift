// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Darwin
import Foundation

/// Streaming Zstandard decoding for DeepSeek Harness transcripts and any other
/// reader that needs it, bound to a **locally installed** `libzstd`.
///
/// **No zstd implementation is vendored or bundled.** The symbols are resolved
/// from a library already on this machine, tried in a fixed, explicit order:
/// the system location (`/usr/lib`), then `/opt/homebrew/lib`, then
/// `/usr/local/lib`. A bare library name is deliberately **not** used, because
/// `dlopen` of a bare name searches an unpredictable set of paths and could
/// load a different copy than the one intended. Nothing is installed and no
/// source or binary is added.
///
/// **This is a local-library dependency, not an OS guarantee.** macOS does not
/// ship `libzstd` in `/usr/lib` on every version, and libarchive's zstd filter
/// is not a substitute (it is offered as an external program filter here, which
/// Pulse will not run). When no candidate loads, `limitation` says so and the
/// callers report the store as unreadable rather than as empty — an undecoded
/// transcript is never counted as zero.
///
/// **Streaming, because a live writer appends one frame per flush.** A scan can
/// catch a transcript mid-write and see a torn trailing frame. Complete frames
/// and the decodable prefix of a **truncated** one are kept; a frame that
/// reports a real zstd error (bad data, failed checksum) throws instead, so
/// corrupt bytes are never silently accepted as a complete account. Both the
/// raw input and the decoded output of `decode` are bounded, so a high-ratio
/// frame cannot allocate without limit.
///
/// **`Stream` is the same decoder without holding either side.** It pulls
/// compressed input as it goes and hands output back a chunk at a time; Codex's
/// archived rollouts (`rollout-*.jsonl.zst`) are read through it line by line
/// (`LogLines(zstdAt:)`), so a long transcript is never decoded whole.
enum DSHZstdDecoder {
    enum Failure: Error, CustomStringConvertible, Sendable {
        /// No candidate library, or one of its symbols, could be loaded.
        case unavailable(String)
        /// The stream reported a zstd error, or made no progress.
        case corrupt(String)
        /// A bound was reached before the stream ended.
        case tooLarge

        var description: String {
            switch self {
            case let .unavailable(reason): "zstd unavailable: \(reason)"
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

    /// Explicit locations, in the order they are tried. Never a bare name.
    static let libraryPaths = [
        "/usr/lib/libzstd.1.dylib",
        "/opt/homebrew/lib/libzstd.1.dylib",
        "/usr/local/lib/libzstd.1.dylib",
    ]

    static func isZstd(_ data: Data) -> Bool {
        data.count >= magic.count && Array(data.prefix(magic.count)) == magic
    }

    /// nil when a local library is usable; the reason when none is.
    static var limitation: String? {
        if case let .failure(error) = loaded { return error.description }
        return nil
    }

    /// Decodes a zstd stream (one or more concatenated frames).
    ///
    /// Throws `tooLarge` past either ceiling, `unavailable` when no local
    /// library can be loaded, and `corrupt` when the stream reports a zstd
    /// error. A **torn** trailing frame — the input simply ends mid-frame — is
    /// not corruption: its decodable prefix is returned so the complete JSONL
    /// records before the break survive.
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
    /// before the end of the input is believed. (With libzstd 1.5.7 the input
    /// is not taken before its output fits, so `decode`'s earlier loop lost
    /// nothing; this does not rely on that.)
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

        private let api: API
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
            let api = try DSHZstdDecoder.library()
            guard let stream = api.create() else { throw Failure.corrupt("no decoder stream") }
            guard api.isError(api.initialize(stream)) == 0 else {
                _ = api.free(stream)
                throw Failure.corrupt("decoder would not initialise")
            }
            self.api = api
            self.stream = stream
            self.source = source
            self.decodedLimit = decodedLimit
            self.chunk = Swift.max(1, chunk)
            buffer = .allocate(byteCount: self.chunk, alignment: 1)
        }

        deinit {
            _ = api.free(stream)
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
                if api.isError(result.answer) != 0 {
                    let name = api.errorName(result.answer).map { String(cString: $0) } ?? "zstd error"
                    throw Failure.corrupt(name)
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
                    let answer = withUnsafeMutablePointer(to: &out) { outPointer in
                        withUnsafeMutablePointer(to: &into) { inPointer in
                            api.decompress(
                                stream,
                                UnsafeMutableRawPointer(outPointer),
                                UnsafeMutableRawPointer(inPointer)
                            )
                        }
                    }
                    consumed = into.pos
                    return answer
                }
            }
            return (answer, out.pos)
        }
    }

    // MARK: - The local library

    private struct API: Sendable {
        let create: @convention(c) () -> OpaquePointer?
        let free: @convention(c) (OpaquePointer?) -> Int
        let initialize: @convention(c) (OpaquePointer?) -> Int
        let decompress: @convention(c) (OpaquePointer?, UnsafeMutableRawPointer?, UnsafeMutableRawPointer?) -> Int
        let isError: @convention(c) (Int) -> UInt32
        let errorName: @convention(c) (Int) -> UnsafePointer<CChar>?
    }

    private struct ZSTD_inBuffer {
        var src: UnsafeRawPointer?
        var size: Int
        var pos: Int
    }

    private struct ZSTD_outBuffer {
        var dst: UnsafeMutableRawPointer?
        var size: Int
        var pos: Int
    }

    private static let loaded: Result<API, Failure> = {
        func open(_ path: String) -> API? {
            guard let handle = dlopen(path, RTLD_LAZY | RTLD_LOCAL) else { return nil }

            func symbol<T>(_ name: String, _ type: T.Type) -> T? {
                guard let pointer = dlsym(handle, name) else { return nil }
                return unsafeBitCast(pointer, to: T.self)
            }

            guard
                let create = symbol("ZSTD_createDStream", (@convention(c) () -> OpaquePointer?).self),
                let free = symbol("ZSTD_freeDStream", (@convention(c) (OpaquePointer?) -> Int).self),
                let initialize = symbol("ZSTD_initDStream", (@convention(c) (OpaquePointer?) -> Int).self),
                let decompress = symbol(
                    "ZSTD_decompressStream",
                    (@convention(c) (OpaquePointer?, UnsafeMutableRawPointer?, UnsafeMutableRawPointer?) -> Int).self
                ),
                let isError = symbol("ZSTD_isError", (@convention(c) (Int) -> UInt32).self),
                let errorName = symbol(
                    "ZSTD_getErrorName",
                    (@convention(c) (Int) -> UnsafePointer<CChar>?).self
                )
            else {
                return nil
            }

            return API(
                create: create,
                free: free,
                initialize: initialize,
                decompress: decompress,
                isError: isError,
                errorName: errorName
            )
        }

        for path in libraryPaths {
            if let api = open(path) { return .success(api) }
        }
        return .failure(.unavailable(
            "no local libzstd (tried \(libraryPaths.joined(separator: ", ")))"
        ))
    }()

    private static func library() throws -> API {
        switch loaded {
        case let .success(api): return api
        case let .failure(error): throw error
        }
    }
}
