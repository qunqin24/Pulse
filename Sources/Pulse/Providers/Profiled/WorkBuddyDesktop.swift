// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import CryptoKit
import Darwin
import Foundation

/// WorkBuddy's local channel for programs on the same Mac (WBIPC): while the
/// desktop app runs, it makes a billing request with its own sign-in and
/// hands back the reply. Pulse never reads WorkBuddy's token or its key blob;
/// since WorkBuddy 5.6.0 the token is sealed with a key only the app holds,
/// and opening it is not Pulse's to do. Of the login file, only whether the
/// account belongs to an enterprise is taken (`isEnterprise`, #135).
///
/// **The protocol**, as cc-switch's WorkBuddy module (MIT) speaks it; no
/// documentation of WorkBuddy's describes it, and no running app has been
/// asked here:
///
/// - `~/.workbuddy/wbipc/endpoint.json`, rewritten at every launch, holds
///   `{endpoint, ticket}`: a Unix socket path and a shared secret. The ticket
///   never goes on the wire; only the first eight bytes of its SHA-256 do.
/// - Frames are JSON, one per line. The client says `session_hello` with a
///   nonce; the server answers `session_challenge` with its own nonce and an
///   HMAC-SHA256 proof keyed with the ticket; the client checks that proof
///   **before sending anything else**, then sends its own (`session_prove`)
///   and waits for `session_hello_ack`. A proof is the HMAC of the length-
///   prefixed parts `[wbipc-s | wbipc-c, protocol version, endpoint, client
///   nonce, server nonce]`.
/// - JSON-RPC from there: `broker/GetPipe` for the `wb.request` pipe, whose
///   `channel` offers `http.fetch` only while the app is signed in; then
///   `<channel>/http.fetch` with a method, a path and a base64 body, answered
///   with the status and a base64 body.
///
/// **Only the billing reads Pulse already makes are ever sent**
/// (`allowedPaths`): `http.fetch` would make any request as the user, and
/// Pulse only reads.
enum WorkBuddyDesktop {
    enum Failure: Error, Equatable {
        /// No discovery file, or nobody listening at its endpoint: the app is
        /// not running. Not a failure of anything; the session route is next.
        case notRunning
        /// The app is running and not signed in, or WorkBuddy's backend
        /// turned its sign-in away.
        case notSignedIn
        /// Anything else, as the reason a profiled provider gives.
        case failed(ProviderUsage.Unavailability)
    }

    static var defaultDiscovery: URL {
        URL(fileURLWithPath: ProviderInputs.current.home())
            .appending(path: ".workbuddy/wbipc/endpoint.json")
    }

    static let allowedPaths: Set<String> = [
        WorkBuddyUsageService.summaryPath, WorkBuddyUsageService.paidPath, WorkBuddyUsageService.freePath,
        WorkBuddyUsageService.enterprisePath,
    ]

    /// WorkBuddy's login file and the marker it leaves on signing out, in
    /// its shared data folder (`filePathService.sharedDataPath`).
    static var defaultLoginFile: URL {
        URL(fileURLWithPath: ProviderInputs.current.home())
            .appending(path: "Library/Application Support/CodeBuddyExtension/Data/Public/auth/workbuddy-desktop.info")
    }

    /// Whether the account signed in to the app belongs to an enterprise: the
    /// login file's `account.enterpriseId`, which WorkBuddy keeps in the clear
    /// beside the sealed token (as cc-switch reads it). **Nothing else of the
    /// file is kept**, the id included: the answer is one yes or no. The file
    /// is read only as a regular file of the user's own, not a link, at most
    /// 4 MB; with the sign-out marker beside it the app ignores the file, and
    /// so does this.
    static func isEnterprise(loginFile: URL = defaultLoginFile) -> Bool {
        let marker = loginFile.deletingLastPathComponent().appending(path: loginFile.lastPathComponent + ".logged-out")
        guard !FileManager.default.fileExists(atPath: marker.path) else { return false }
        let fd = Darwin.open(loginFile.path, O_RDONLY | O_NOFOLLOW | O_CLOEXEC)
        guard fd >= 0 else { return false }
        defer { Darwin.close(fd) }
        var info = stat()
        guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG, info.st_uid == getuid(),
              info.st_size > 0, info.st_size <= 4 << 20
        else { return false }
        var data = Data(count: Int(info.st_size))
        let read = data.withUnsafeMutableBytes { Darwin.read(fd, $0.baseAddress, Int(info.st_size)) }
        guard read == Int(info.st_size),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let account = object["account"] as? [String: Any]
        else { return false }
        switch account["enterpriseId"] {
        case let id as String: return !id.trimmingCharacters(in: .whitespaces).isEmpty
        case let id as NSNumber: return CFGetTypeID(id) != CFBooleanGetTypeID()
        default: return false
        }
    }

    static let protocolVersion = 1
    static let pipe = "wb.request"
    static let fetchMethod = "http.fetch"
    /// The largest frame read; WorkBuddy's own client stops at the same.
    static let maxFrame = 1 << 20

    /// Connects and completes the handshake, within `timeout` for the whole
    /// connection's life, requests included.
    static func open(
        discovery: URL = defaultDiscovery,
        timeout: TimeInterval = 15
    ) async -> Result<Connection, Failure> {
        await withCheckedContinuation { continuation in
            let connection = Connection(deadline: Date().addingTimeInterval(timeout))
            connection.queue.async {
                continuation.resume(returning: connection.open(discovery: discovery).map { connection })
            }
        }
    }

    /// The discovery file, if it is one: a regular file of the user's own,
    /// not a link, and small. Its ticket never leaves this process but as
    /// the HMAC key and its digest's prefix.
    static func readDiscovery(_ url: URL) -> Result<(endpoint: String, ticket: String), Failure> {
        let fd = Darwin.open(url.path, O_RDONLY | O_NOFOLLOW | O_CLOEXEC)
        guard fd >= 0 else { return .failure(.notRunning) }
        defer { Darwin.close(fd) }
        var info = stat()
        guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG, info.st_uid == getuid(),
              info.st_size > 0, info.st_size <= 64 * 1_024
        else { return .failure(.notRunning) }
        var data = Data(count: Int(info.st_size))
        let read = data.withUnsafeMutableBytes { Darwin.read(fd, $0.baseAddress, Int(info.st_size)) }
        guard read == Int(info.st_size),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let endpoint = (object["endpoint"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
              let ticket = (object["ticket"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
              !endpoint.isEmpty, !ticket.isEmpty
        else { return .failure(.notRunning) }
        return .success((endpoint, ticket))
    }

    /// The first eight bytes of the ticket's SHA-256, in hex: how the client
    /// names the ticket it holds without sending it.
    static func ticketID(_ ticket: String) -> String {
        SHA256.hash(data: Data(ticket.utf8)).prefix(8).map { String(format: "%02x", $0) }.joined()
    }

    /// The handshake's proof, the server's (`server`) or the client's.
    static func proof(ticket: String, server: Bool, endpoint: String, clientNonce: String, serverNonce: String) -> Data {
        var message = Data()
        for part in [server ? "wbipc-s" : "wbipc-c", String(protocolVersion), endpoint, clientNonce, serverNonce] {
            let bytes = Data(part.utf8)
            withUnsafeBytes(of: UInt32(bytes.count).bigEndian) { message.append(contentsOf: $0) }
            message.append(bytes)
        }
        return Data(HMAC<SHA256>.authenticationCode(for: message, using: SymmetricKey(data: Data(ticket.utf8))))
    }

    /// Base64url without padding, as the handshake carries proofs.
    static func base64URLDecoded(_ text: String) -> Data? {
        var base64 = text.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        base64 += String(repeating: "=", count: (4 - base64.count % 4) % 4)
        return Data(base64Encoded: base64)
    }

    /// One connection to the app. Every call runs on its own queue, one at a
    /// time; the socket is closed when the reading is done or the connection
    /// is let go.
    final class Connection: @unchecked Sendable {
        fileprivate let queue = DispatchQueue(label: "Pulse.WorkBuddyDesktop")
        private let deadline: Date
        private var fd: Int32 = -1
        private var buffer = Data()
        private var channel = ""
        private var nextID = 2

        fileprivate init(deadline: Date) {
            self.deadline = deadline
        }

        deinit {
            if fd >= 0 { Darwin.close(fd) }
        }

        /// POSTs `body` to one of `allowedPaths` through the app; the reply's
        /// whole body when its status is 2xx.
        func post(_ path: String, body: Data) async -> Result<Data, Failure> {
            await withCheckedContinuation { continuation in
                queue.async { continuation.resume(returning: self.call(path, body: body)) }
            }
        }

        func close() {
            queue.sync {
                if fd >= 0 { Darwin.close(fd) }
                fd = -1
            }
        }

        // MARK: On the queue

        fileprivate func open(discovery: URL) -> Result<Void, Failure> {
            let found: (endpoint: String, ticket: String)
            switch WorkBuddyDesktop.readDiscovery(discovery) {
            case .failure(let failure): return .failure(failure)
            case .success(let value): found = value
            }
            if case .failure(let failure) = connect(to: found.endpoint) { return .failure(failure) }
            return handshake(endpoint: found.endpoint, ticket: found.ticket)
        }

        private func connect(to endpoint: String) -> Result<Void, Failure> {
            var address = sockaddr_un()
            let path = Array(endpoint.utf8)
            guard endpoint.hasPrefix("/"), path.count < MemoryLayout.size(ofValue: address.sun_path) else {
                return .failure(.failed(.unreadableReply))
            }
            fd = socket(AF_UNIX, SOCK_STREAM, 0)
            guard fd >= 0 else { return .failure(.failed(.unreachable)) }
            var on: Int32 = 1
            setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &on, socklen_t(MemoryLayout<Int32>.size))
            address.sun_family = sa_family_t(AF_UNIX)
            address.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
            withUnsafeMutableBytes(of: &address.sun_path) { raw in
                raw.copyBytes(from: path)
                raw[path.count] = 0
            }
            // Without blocking, so an app that hangs cannot hold the connect
            // past the connection's time; blocking again once connected.
            let flags = fcntl(fd, F_GETFL)
            guard flags >= 0, fcntl(fd, F_SETFL, flags | O_NONBLOCK) == 0 else { return .failure(.failed(.unreachable)) }
            let connected = withUnsafePointer(to: &address) {
                $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                    Darwin.connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
                }
            }
            var failure = connected == 0 ? 0 : errno
            if failure == EINPROGRESS || failure == EINTR {
                failure = awaitConnect()
            }
            guard failure == 0, fcntl(fd, F_SETFL, flags) == 0 else {
                // A file left by an app that has quit: the socket is gone, or
                // nobody is listening on it.
                return .failure(failure == ENOENT || failure == ECONNREFUSED ? .notRunning : .failed(.unreachable))
            }
            // Only a process of this user may answer: anyone else could not
            // have read the ticket, but need not get a hello either.
            var uid: uid_t = 0
            var gid: gid_t = 0
            guard getpeereid(fd, &uid, &gid) == 0, uid == getuid() else { return .failure(.failed(.serverError)) }
            return .success(())
        }

        /// Waits, within the connection's time, for a connect in progress to
        /// finish; its error, or `ETIMEDOUT` when the time ran out.
        private func awaitConnect() -> Int32 {
            while true {
                let left = deadline.timeIntervalSinceNow
                guard left > 0 else { return ETIMEDOUT }
                var poller = pollfd(fd: fd, events: Int16(POLLOUT), revents: 0)
                let ready = poll(&poller, 1, Int32(max(1, (left * 1_000).rounded(.up))))
                if ready < 0, errno == EINTR { continue }
                guard ready > 0 else { return ready == 0 ? ETIMEDOUT : errno }
                var error: Int32 = 0
                var length = socklen_t(MemoryLayout<Int32>.size)
                guard getsockopt(fd, SOL_SOCKET, SO_ERROR, &error, &length) == 0 else { return errno }
                return error
            }
        }

        private func handshake(endpoint: String, ticket: String) -> Result<Void, Failure> {
            let clientNonce = Data((0..<16).map { _ in UInt8.random(in: .min ... .max) }).base64URLEncoded
            let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "0"
            let hello: [String: Any] = [
                "type": "session_hello",
                "protocol_min": WorkBuddyDesktop.protocolVersion,
                "protocol_max": WorkBuddyDesktop.protocolVersion,
                "client_nonce": clientNonce,
                "ticket_id": WorkBuddyDesktop.ticketID(ticket),
                "client": ["kind": "external", "id": "pulse", "version": version],
            ]
            if case .failure(let failure) = send(hello) { return .failure(failure) }

            let challenge: [String: Any]
            switch receive() {
            case .failure(let failure): return .failure(failure)
            case .success(let frame): challenge = frame
            }
            guard challenge["type"] as? String == "session_challenge" else {
                // `session_hello_error`, or a protocol this does not speak.
                return .failure(.failed(.serverError))
            }
            guard let serverNonce = challenge["server_nonce"] as? String, !serverNonce.isEmpty,
                  let serverProof = (challenge["server_proof"] as? String).flatMap(WorkBuddyDesktop.base64URLDecoded)
            else { return .failure(.failed(.unreadableReply)) }
            // The server proves it holds the ticket first. One that cannot is
            // not WorkBuddy, and is sent nothing more.
            let expected = WorkBuddyDesktop.proof(ticket: ticket, server: true, endpoint: endpoint,
                                                  clientNonce: clientNonce, serverNonce: serverNonce)
            guard Self.constantTimeEqual(expected, serverProof) else { return .failure(.failed(.serverError)) }

            let clientProof = WorkBuddyDesktop.proof(ticket: ticket, server: false, endpoint: endpoint,
                                                     clientNonce: clientNonce, serverNonce: serverNonce)
            if case .failure(let failure) = send(["type": "session_prove", "client_proof": clientProof.base64URLEncoded]) {
                return .failure(failure)
            }
            switch receive() {
            case .failure(let failure): return .failure(failure)
            case .success(let ack) where ack["type"] as? String == "session_hello_ack": break
            case .success: return .failure(.failed(.serverError))
            }

            if case .failure(let failure) = send([
                "jsonrpc": "2.0", "id": 1, "method": "broker/GetPipe", "params": ["pipe": WorkBuddyDesktop.pipe],
            ]) { return .failure(failure) }
            let pipe: [String: Any]
            switch result(of: 1) {
            case .failure(let failure): return .failure(failure)
            case .success(let value):
                guard let value = value as? [String: Any] else { return .failure(.failed(.unreadableReply)) }
                pipe = value
            }
            guard let channel = pipe["channel"] as? String, !channel.isEmpty else {
                return .failure(.failed(.unreadableReply))
            }
            // The pipe offers no requests while the app is signed out.
            guard (pipe["methods"] as? [Any])?.contains(where: { $0 as? String == WorkBuddyDesktop.fetchMethod }) == true
            else { return .failure(.notSignedIn) }
            self.channel = channel
            return .success(())
        }

        fileprivate func call(_ path: String, body: Data) -> Result<Data, Failure> {
            guard fd >= 0, !channel.isEmpty else { return .failure(.failed(.unreachable)) }
            guard WorkBuddyDesktop.allowedPaths.contains(path) else { return .failure(.failed(.unreadableReply)) }
            let id = nextID
            nextID += 1
            if case .failure(let failure) = send([
                "jsonrpc": "2.0", "id": id, "method": "\(channel)/\(WorkBuddyDesktop.fetchMethod)", "mode": "call",
                "params": [
                    "method": "POST",
                    "path": path,
                    "headers": ["content-type": "application/json", "accept": "application/json"],
                    "body_b64": body.base64EncodedString(),
                ] as [String: Any],
            ]) { return .failure(failure) }
            let reply: [String: Any]
            switch result(of: id) {
            case .failure(let failure): return .failure(failure)
            case .success(let value):
                guard let value = value as? [String: Any] else { return .failure(.failed(.unreadableReply)) }
                reply = value
            }
            guard let status = (reply["status"] as? NSNumber)?.intValue else { return .failure(.failed(.unreadableReply)) }
            switch status {
            case 200..<300: break
            case 401, 403: return .failure(.notSignedIn)
            case 429: return .failure(.failed(.rateLimited))
            default: return .failure(.failed(.serverError))
            }
            guard let data = (reply["body_b64"] as? String).flatMap({ Data(base64Encoded: $0) }) else {
                return .failure(.failed(.unreadableReply))
            }
            return .success(data)
        }

        /// The `result` of the reply to request `id`, passing over the frames
        /// in between (notifications).
        private func result(of id: Int) -> Result<Any, Failure> {
            while true {
                let frame: [String: Any]
                switch receive() {
                case .failure(let failure): return .failure(failure)
                case .success(let value): frame = value
                }
                guard (frame["id"] as? NSNumber)?.intValue == id else { continue }
                if let error = frame["error"] as? [String: Any] {
                    return .failure(error["code"] as? String == "E_NOT_CONNECTED" ? .notSignedIn : .failed(.serverError))
                }
                return .success(frame["result"] ?? NSNull())
            }
        }

        private func send(_ frame: [String: Any]) -> Result<Void, Failure> {
            guard var line = try? JSONSerialization.data(withJSONObject: frame) else {
                return .failure(.failed(.unreadableReply))
            }
            line.append(0x0A)
            guard setTimeout(SO_SNDTIMEO) else { return .failure(.failed(.unreachable)) }
            var sent = 0
            while sent < line.count {
                let written = line.withUnsafeBytes { Darwin.write(fd, $0.baseAddress! + sent, line.count - sent) }
                if written < 0, errno == EINTR { continue }
                guard written > 0 else { return .failure(.failed(.unreachable)) }
                sent += written
            }
            return .success(())
        }

        /// The next frame that is not a blank line.
        private func receive() -> Result<[String: Any], Failure> {
            while true {
                if let newline = buffer.firstIndex(of: 0x0A) {
                    let line = buffer[buffer.startIndex..<newline]
                    buffer.removeSubrange(buffer.startIndex...newline)
                    if line.allSatisfy({ $0 == 0x20 || $0 == 0x09 || $0 == 0x0D }) { continue }
                    guard let frame = try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any] else {
                        return .failure(.failed(.unreadableReply))
                    }
                    return .success(frame)
                }
                guard buffer.count <= WorkBuddyDesktop.maxFrame else { return .failure(.failed(.unreadableReply)) }
                guard setTimeout(SO_RCVTIMEO) else { return .failure(.failed(.unreachable)) }
                var chunk = [UInt8](repeating: 0, count: 64 * 1_024)
                let read = Darwin.read(fd, &chunk, chunk.count)
                if read < 0, errno == EINTR { continue }
                // Closed, timed out, or broken: the app went away mid-reading.
                guard read > 0 else { return .failure(.failed(.unreachable)) }
                buffer.append(contentsOf: chunk[0..<read])
            }
        }

        /// What is left of the connection's time, as the socket's timeout for
        /// the next read or write; false once it has run out.
        private func setTimeout(_ option: Int32) -> Bool {
            let left = deadline.timeIntervalSinceNow
            guard left > 0, fd >= 0 else { return false }
            // A zero timeval means no timeout at all, so the last sliver of
            // time is at least a microsecond.
            let seconds = Int(left)
            let micros = max(Int32((left - Double(seconds)) * 1_000_000), seconds == 0 ? 1 : 0)
            var value = timeval(tv_sec: seconds, tv_usec: micros)
            return setsockopt(fd, SOL_SOCKET, option, &value, socklen_t(MemoryLayout<timeval>.size)) == 0
        }

        private static func constantTimeEqual(_ a: Data, _ b: Data) -> Bool {
            guard a.count == b.count else { return false }
            return zip(a, b).reduce(UInt8(0)) { $0 | ($1.0 ^ $1.1) } == 0
        }
    }
}
