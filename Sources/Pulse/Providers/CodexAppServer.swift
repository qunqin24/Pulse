// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit

/// A JSON-RPC client for `codex app-server`.
///
/// Codex's own documented protocol: the app server is already signed in, so
/// Pulse holds no Codex credentials and does not read `~/.codex/auth.json` or
/// call an undocumented endpoint. It pushes `account/rateLimits/updated`, so
/// the refresh loop is a fallback. The cost is a resident child process,
/// started lazily and restarted if it dies.
actor CodexAppServer {
    private var onRateLimitsChanged: (@Sendable () -> Void)?

    private var process: Process?
    private var stdin: FileHandle?
    /// Held so a restart or shutdown can take its `readabilityHandler` off.
    /// **A handler left on a closed pipe is a busy loop**; see `startReading`.
    private var reader: FileHandle?
    // Unique across restarts, including callbacks queued for an old request.
    private var nextID = 1
    // A JSON dictionary isn't Sendable, so results cross as bytes.
    private struct PendingRequest {
        let continuation: CheckedContinuation<Data, Error>
        let timeout: Task<Void, Never>
    }
    private var pending: [Int: PendingRequest] = [:]
    private var buffer = Data()
    private let executable: URL?
    private let requestTimeout: Duration
    /// Set once a helper started with `arguments` died before answering
    /// `initialize`: a CLI that rejects the override gets the plain command
    /// for the rest of this run.
    private var plainOnly = false

    /// **Plugins off, for this helper only.** With plugins on, Codex's app
    /// server warms the plugin marketplace at startup, and 0.145.0 downloads
    /// the entire global directory each time (about 25,000 plugins, 127 pages,
    /// 221 MB cached) without checking the cache it already wrote. Pulse asks
    /// only for rate limits, models and usage, none of which needs plugins.
    ///
    /// `-c features.plugins=false`, not `--disable plugins`: the flag is newer
    /// and refuses a feature name it does not know, while a config key it does
    /// not know is only logged. Nothing is written to `~/.codex/config.toml`,
    /// and the CLI and desktop app keep their plugins.
    static let arguments = ["-c", "features.plugins=false", "app-server"]
    static let plainArguments = ["app-server"]

    init(executable: URL? = nil, requestTimeout: Duration = .seconds(20)) {
        self.executable = executable
        self.requestTimeout = requestTimeout
    }

    enum Failure: Error {
        case executableNotFound
        case startFailed
        case timedOut
        case server(String)
    }

    func setRateLimitsChangedHandler(_ handler: @escaping @Sendable () -> Void) {
        onRateLimitsChanged = handler
    }

    /// `account/rateLimits/read`, as JSON.
    func rateLimits() async throws -> Data {
        try await ensureRunning()
        return try await send(method: "account/rateLimits/read")
    }

    /// `model/list`, as JSON.
    func models() async throws -> Data {
        try await ensureRunning()
        return try await send(method: "model/list")
    }

    /// `account/usage/read`, as JSON.
    func accountUsage() async throws -> Data {
        try await ensureRunning()
        return try await send(method: "account/usage/read")
    }

    func shutDown() {
        stopReading()
        process?.terminate()
        process = nil
        stdin = nil
        failAllPending()
    }

    /// Terminating the child is not enough: the handler belongs to the file
    /// handle, which stays readable for ever once the far end closes.
    func stopReading() {
        reader?.readabilityHandler = nil
        reader = nil
        buffer.removeAll(keepingCapacity: false)
    }

    private func failAllPending() {
        for id in Array(pending.keys) { finish(id, with: .failure(Failure.startFailed)) }
    }

    private func ensureRunning() async throws {
        if let transport = ProviderInputs.current.processes {
            guard transport.find("codex") != nil else { throw Failure.executableNotFound }
            do {
                try transport.start("codex", plainOnly ? Self.plainArguments : Self.arguments)
                try await initialize()
            } catch BoundedProcess.Failure.exited where !plainOnly {
                try transport.start("codex", Self.plainArguments)
                try await initialize()
                plainOnly = true
            } catch BoundedProcess.Failure.couldNotStart {
                throw Failure.startFailed
            }
            return
        }
        if let process, process.isRunning { return }

        // **Before starting another.** A process still set means the last one
        // died with its pipe wired to a handler; every restart left a spinning
        // thread behind (three were 290% of a CPU for eleven hours, issue #25).
        shutDown()

        guard let executable = executable ?? Self.locateCodex() else { throw Failure.executableNotFound }

        if plainOnly {
            try await start(executable, arguments: Self.plainArguments)
            return
        }
        do {
            try await start(executable, arguments: Self.arguments)
        } catch OverrideRefused.exited {
            // Only a plain start that then works says the override was the
            // problem (an older CLI); a helper that fails either way keeps it.
            shutDown()
            try await start(executable, arguments: Self.plainArguments)
            plainOnly = true
        }
    }

    /// The helper exited on its own, with a failure status, before answering
    /// `initialize`: what a CLI does with arguments it rejects. Not a helper
    /// Pulse closed, nor one that ended cleanly after replying in part.
    private enum OverrideRefused: Error { case exited }

    private static func exitedWithFailure(_ process: Process) async -> Bool {
        // EOF can reach the reader a moment before the exit is reaped.
        for _ in 0..<50 where process.isRunning {
            try? await Task.sleep(for: .milliseconds(10))
        }
        return !process.isRunning && process.terminationReason == .exit && process.terminationStatus != 0
    }

    private func start(_ executable: URL, arguments: [String]) async throws {
        let process = Process()
        process.executableURL = executable
        process.arguments = arguments
        process.environment = Self.environment(for: executable, over: BoundedProcess.inheritedEnvironment)

        let input = Pipe(), output = Pipe()
        process.standardInput = input
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice

        let reader = output.fileHandleForReading
        startReading(reader)

        do {
            try process.run()
        } catch {
            stopReading()
            throw Failure.startFailed
        }

        self.process = process
        self.stdin = input.fileHandleForWriting

        do {
            try await initialize()
        } catch Failure.startFailed where arguments == Self.arguments {
            if await Self.exitedWithFailure(process) { throw OverrideRefused.exited }
            throw Failure.startFailed
        }
    }

    private func initialize() async throws {
        _ = try await send(
            method: "initialize",
            params: ["clientInfo": ["name": "Pulse", "title": "Pulse", "version": "0.1"]]
        )
        notify(method: "initialized")
    }

    /// **An empty `availableData` is EOF, and the handler must come off right
    /// there.** A closed pipe is readable for ever, so a handler that merely
    /// returns is called again and again: issue #25, 290% of a CPU for eleven
    /// hours after `codex app-server` exited.
    ///
    /// Cleared **on this queue**, synchronously, not by hopping to the actor:
    /// the hop is the window the loop needs. (`VolcengineUsageService` does the
    /// same.)
    // Not private: `CodexAppServerTests` drives these against a plain pipe; the
    // invariant cannot be checked from outside.
    func startReading(_ reader: FileHandle) {
        self.reader = reader
        reader.readabilityHandler = { [weak self] handle in
            let chunk = handle.availableData
            guard !chunk.isEmpty else {
                handle.readabilityHandler = nil
                Task { await self?.readerClosed(handle) }
                return
            }
            Task { await self?.consume(chunk, from: handle) }
        }
    }

    /// For `CodexAppServerTests`: `ensureRunning` needs `codex` installed, and
    /// the invariant (EOF terminates rather than forgets) needs a real process.
    func adopt(_ process: Process, reader: FileHandle) {
        self.process = process
        startReading(reader)
    }

    /// Waiting requests are failed now rather than at the twenty-second
    /// timeout, and the handles dropped so the next request starts a fresh
    /// helper. Guarded on identity: an old reader's EOF must not tear down its
    /// replacement.
    func readerClosed(_ handle: FileHandle) {
        guard handle === reader else { return }
        // **Terminated, not merely forgotten**: EOF can mean a helper still
        // running with output closed, and dropping the `Process` leaves nothing
        // able to kill it (`shutDown` sees a nil `process`). `terminate()` on
        // an exited one is a no-op.
        shutDown()
    }

    /// See `BoundedProcess.environment(leading:over:)`.
    static func environment(for executable: URL, over inherited: [String: String]) -> [String: String] {
        BoundedProcess.environment(leading: executable, over: inherited)
    }

    /// A GUI app inherits almost no `PATH`, so install locations are checked by hand.
    static func locateCodex() -> URL? {
        let fileManager = FileManager.default
        // Launch Services finds the app wherever it is by bundle id; both the
        // ChatGPT and Codex apps answer to this one (checked on ChatGPT 26.917).
        let installed = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.openai.codex")
        return candidates(
            home: ProviderInputs.current.home(),
            path: ProcessInfo.processInfo.environment["PATH"],
            app: installed,
            versions: { (try? fileManager.contentsOfDirectory(atPath: $0))?.sorted() ?? [] }
        )
        .first { fileManager.isExecutableFile(atPath: $0) }
        .map { URL(fileURLWithPath: $0) }
    }

    /// Every place, in order. Internal and fed its listing so a test can see
    /// the order without a disk.
    ///
    /// **The desktop apps carry their own.** ChatGPT's and Codex's Mac apps ship
    /// a signed native `codex` in `Contents/Resources` (no `node` needed), and
    /// someone using Codex only through one has no other: reset credits read
    /// "Not available" (issue #67, `/Applications/ChatGPT.app/Contents/Resources/codex`,
    /// codex-cli 0.155.0-alpha). `app` is where Launch Services says the app
    /// is; the fixed paths catch an unregistered copy.
    ///
    /// **Where inside the app has moved once already**: ChatGPT 26.924 moved it
    /// to `Contents/Resources/codex-cli/bin/codex` and dropped the old place.
    /// Both are listed, newer first, for every app location (`bundled`).
    ///
    /// Node version managers use version directories; the folder it is found in
    /// leads the helper's `PATH`, where they keep `node`
    /// (`BoundedProcess.environment`).
    static let bundled = [
        "Contents/Resources/codex-cli/bin/codex",
        "Contents/Resources/codex",
    ]

    static func candidates(
        home: String,
        path: String?,
        app: URL? = nil,
        versions: (String) -> [String]
    ) -> [String] {
        var candidates = (path ?? "").split(separator: ":").map { "\($0)/codex" }
        if let app {
            candidates += bundled.map { app.appending(path: $0).path }
        }
        candidates += CommandLocator.directories(home: home).map { "\($0)/codex" }
        for app in ["/Applications/Codex.app", "\(home)/Applications/Codex.app",
                    "/Applications/ChatGPT.app", "\(home)/Applications/ChatGPT.app"] {
            candidates += bundled.map { "\(app)/\($0)" }
        }
        return candidates + CommandLocator.managed("codex", home: home, versions: versions)
    }

    private func send(method: String, params: [String: Any] = [:]) async throws -> Data {
        let id = nextID
        nextID += 1

        let message: [String: Any] = [
            "jsonrpc": "2.0", "id": id, "method": method, "params": params
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: message) else {
            throw Failure.startFailed
        }
        if let transport = ProviderInputs.current.processes {
            do {
                return try transport.write(data, id: id)
            } catch BoundedProcess.Failure.timedOut {
                throw Failure.timedOut
            } catch BoundedProcess.Failure.couldNotStart {
                throw Failure.startFailed
            }
        }

        return try await withCheckedThrowingContinuation { continuation in
            // Nothing to write to means nothing answers, and an unanswered
            // continuation suspends its caller for ever.
            guard let stdin else {
                continuation.resume(throwing: Failure.startFailed)
                return
            }

            // Strongly held, deliberately: weakly, this server going away before
            // the timeout leaves its requests suspended (a leaked continuation,
            // a hang). It costs at most twenty seconds of lifetime.
            let timeout = Task { [self] in
                do { try await Task.sleep(for: requestTimeout) }
                catch { return }
                finish(id, with: .failure(Failure.timedOut))
            }
            pending[id] = PendingRequest(continuation: continuation, timeout: timeout)
            write(data, to: stdin)
        }
    }

    private func notify(method: String, params: [String: Any] = [:]) {
        let message: [String: Any] = ["jsonrpc": "2.0", "method": method, "params": params]
        if let transport = ProviderInputs.current.processes {
            _ = try? transport.write(JSONSerialization.data(withJSONObject: message), id: nil)
            return
        }
        guard
            let data = try? JSONSerialization.data(withJSONObject: message),
            let stdin
        else { return }

        write(data, to: stdin)
    }

    /// **Writing to a pipe whose far end has closed raises SIGPIPE, which kills
    /// the process by default**, so the helper exiting would crash Pulse at
    /// random. `SIGPIPE` is ignored process-wide (see `AppDelegate`) so the
    /// write errors; this half treats the error as "the helper is gone".
    private func write(_ data: Data, to handle: FileHandle) {
        do {
            try handle.write(contentsOf: data)
            try handle.write(contentsOf: Data("\n".utf8))
        } catch {
            shutDown()
        }
    }

    private func finish(_ id: Int, with result: Result<Data, Error>) {
        guard let request = pending.removeValue(forKey: id) else { return }
        request.timeout.cancel()
        request.continuation.resume(with: result)
    }

    /// Newline-delimited JSON; a read can land mid-line, so the remainder is held.
    private func consume(_ chunk: Data, from source: FileHandle) {
        guard source === reader else { return }
        buffer.append(chunk)

        while let newline = buffer.firstIndex(of: UInt8(ascii: "\n")) {
            let line = buffer[buffer.startIndex..<newline]
            buffer = buffer[buffer.index(after: newline)...]
            guard !line.isEmpty,
                  let message = try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any]
            else { continue }
            handle(message)
        }
    }

    private func handle(_ message: [String: Any]) {
        if let id = message["id"] as? Int, pending[id] != nil {
            if let error = message["error"] as? [String: Any] {
                let text = error["message"] as? String ?? "unknown"
                finish(id, with: .failure(Failure.server(text)))
            } else {
                let result = message["result"] as? [String: Any] ?? [:]
                let data = (try? JSONSerialization.data(withJSONObject: result)) ?? Data("{}".utf8)
                finish(id, with: .success(data))
            }
            return
        }

        if message["method"] as? String == "account/rateLimits/updated" {
            onRateLimitsChanged?()
        }
    }
}
