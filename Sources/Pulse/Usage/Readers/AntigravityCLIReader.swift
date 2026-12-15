// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// Antigravity CLI's conversations, one SQLite database per conversation under
/// the client's `conversations/` folder, including private ACP profiles.
///
/// The token data is in protobuf blobs, and no `.proto` ships with the CLI.
/// This reader therefore carries its **own** minimal protobuf wire decoder —
/// written to the standard wire rules, not ported — which is kept deliberately
/// hostile-safe: a truncated buffer, an overlong varint, a length that runs
/// past the end, an unknown wire type and an unknown field number all end the
/// decode instead of reading out of bounds.
///
/// **Only fields whose meaning is established are counted.** The usage
/// message's `#2` (newly-processed input), `#5` (cache read), `#9` (output)
/// and `#10` (thinking) are the counters with an observed meaning; `#9 + #10`
/// is the contract's total output, so reasoning is folded into output once.
/// `#1` is a near-constant whose "fixed system prompt" reading is
/// reverse-engineered, **not** an established count, so it is read by nothing
/// here — not as input and not as unclassified work. A turn whose real
/// counters are all zero is dropped; nothing is estimated from text or cost.
///
/// **Every record is marked `isPartial`.** Excluding `#1` and having no
/// whole-usage total to reconcile the counted fields against means the read is
/// a proven subset rather than a confirmed complete one; the flag says so and
/// changes no count.
///
/// **Timestamps need evidence.** Only the explicit per-generation timestamp
/// (`#9.#4`) and the `steps` table's timestamp are used. The unknown
/// `#9.#10` bytes are never decoded into an event time: a lifetime check
/// cannot turn an unproven encoding into an exact one. A generation with no
/// such timestamp falls back to the conversation's created-at and is marked
/// **aggregate**, because a session anchor is not the moment of the turn. A
/// file modification date is never used.
enum AntigravityCLIReader {
    /// ACP hosts can pass `agy acp --gemini-dir <profile> --app-data-dir <name>`.
    /// Only inspect known profile locations and directories linked by the user.
    /// Do not walk a host's state tree or open its settings or logs.
    private static func acpDirectories(home: URL, root: URL, environment: [String: String]) -> [URL] {
        func children(_ directory: URL) -> [URL] {
            (try? FileManager.default.contentsOfDirectory(
                at: directory, includingPropertiesForKeys: nil, options: .skipsHiddenFiles
            )) ?? []
        }

        var directories = [root.appending(path: "antigravity-acp")]
        if let profile = DatabaseReaderSupport.environment("GEMINI_HOME", environment) {
            directories.append(DatabaseReaderSupport.directory(profile).appending(path: "antigravity-acp"))
        }

        // T3 Code keys each profile by the SHA-256 of its provider instance id.
        let t3 = DatabaseReaderSupport.environment("T3CODE_HOME", environment)
            .map(DatabaseReaderSupport.directory) ?? home.appending(path: ".t3")
        for state in ["userdata", "dev"] {
            let profiles = t3.appending(path: "\(state)/providers/antigravity")
            for profile in children(profiles) {
                let key = profile.lastPathComponent
                guard key.count == 64, key.allSatisfy(\.isHexDigit) else { continue }
                directories.append(profile.appending(path: "antigravity-acp"))
            }
        }

        let linked = CapturedUsageReaders.importRoot(home: home, client: "antigravity-cli")
        directories += children(linked)
        return directories.filter { directory in
            var folder: ObjCBool = false
            return FileManager.default.fileExists(
                atPath: directory.appending(path: "conversations").path, isDirectory: &folder
            ) && folder.boolValue
        }.sorted { $0.path < $1.path }
    }

    static func inputs(client: String, home: URL, environment: [String: String]) -> [URL] {
        let root: URL
        if let value = DatabaseReaderSupport.environment("GEMINI_CLI_HOME", environment) {
            root = DatabaseReaderSupport.directory(value)
        } else {
            root = home.appending(path: ".gemini", directoryHint: .isDirectory)
        }

        let ide = ["antigravity", "antigravity-ide"].map { root.appending(path: $0, directoryHint: .isDirectory) }
        var directories: [URL]
        if client == "antigravity-ide" {
            directories = ide
        } else {
            let cli = root.appending(path: "antigravity-cli", directoryHint: .isDirectory)
            let extra = acpDirectories(home: home, root: root, environment: environment)
            directories = [cli]
            if !extra.isEmpty {
                // A link to an IDE store must never move its usage into the CLI.
                var seen = Set((ide + [cli]).map { $0.resolvingSymlinksInPath().path })
                for directory in extra {
                    let resolved = directory.resolvingSymlinksInPath()
                    if seen.insert(resolved.path).inserted { directories.append(resolved) }
                }
            }
        }

        // **And where the titles are**, so the cache stamp moves when only a
        // title or a subagent's parent changes (`conversations(beside:)`).
        // Read for the stamp only: `records(roots:)` takes conversations
        // from the `conversations` folders alone. The list is a WAL database,
        // so its `-wal` is where a new title lands first.
        return directories.flatMap { client -> [URL] in
            return [
                client.appending(path: "conversations", directoryHint: .isDirectory),
                client.appending(path: "conversation_summaries.db"),
                client.appending(path: "conversation_summaries.db-wal"),
                client.appending(path: "annotations", directoryHint: .isDirectory),
            ]
        }
    }

    static func records(roots: [URL]) -> [AgentUsageRecord] {
        let folders = roots.filter { $0.lastPathComponent == "conversations" }
        var conversations = Conversations()
        for root in folders { conversations.merge(self.conversations(beside: root)) }
        return AgentLogIO.files(in: folders, extensions: ["db"]).flatMap { read($0, conversations: conversations) }
    }

    /// The conversations' titles, by conversation id, from beside
    /// `conversations/`. The conversation databases carry none: without this
    /// every session was listed under its folder's name.
    ///
    /// 1. **`conversation_summaries.db`**, the client's own list
    ///    (`conversation_summaries.title`): the title it shows.
    /// 2. **`annotations/<id>.pbtxt`**, a text-format line `title:"…"`, for a
    ///    conversation the list has no title for.
    ///
    /// **A subagent's conversation is folded into its parent's** (the user's
    /// call, 2026-12-02), as Claude Code's subagent transcripts are: its
    /// records carry the top-level conversation's id and title, so the
    /// session list has one row for the task, its tokens and money summed and
    /// its span widened, instead of a row per subagent. `parent_conversation_id`
    /// is followed to the top; a parent the list does not know leaves the
    /// subagent its own row.
    ///
    /// Measured on the IDE's store on 2026-12-02: 30 conversations, 9 titled
    /// in the list, 12 subagents with an empty title and a titled parent.
    struct Conversations: Equatable {
        var titles: [String: String] = [:]
        /// A subagent's conversation id → its top-level conversation's.
        var parents: [String: String] = [:]

        mutating func merge(_ other: Conversations) {
            titles.merge(other.titles) { first, _ in first }
            parents.merge(other.parents) { first, _ in first }
        }

        func session(of id: String) -> String { parents[id] ?? id }
    }

    static func titles(beside conversations: URL) -> [String: String] {
        self.conversations(beside: conversations).titles
    }

    static func conversations(beside conversations: URL) -> Conversations {
        let root = conversations.deletingLastPathComponent()
        struct Summary { var title = ""; var parent = ""; var agent = "" }
        var summaries: [String: Summary] = [:]
        _ = AgentSQLite.read(at: root.appending(path: "conversation_summaries.db")) { database in
            AgentSQLite.each(
                database,
                sql: "SELECT conversation_id, title, parent_conversation_id, agent_name FROM conversation_summaries"
            ) { statement in
                guard let id = AgentSQLite.text(statement, column: 0), !id.isEmpty else { return }
                summaries[id] = Summary(
                    title: AgentSQLite.text(statement, column: 1) ?? "",
                    parent: AgentSQLite.text(statement, column: 2) ?? "",
                    agent: AgentSQLite.text(statement, column: 3) ?? ""
                )
            }
        }

        func own(_ id: String) -> String? {
            if let title = clean(summaries[id]?.title) { return title }
            let file = root.appending(path: "annotations/\(id).pbtxt")
            guard let text = try? String(contentsOf: file, encoding: .utf8) else { return nil }
            return clean(annotationTitle(text))
        }

        var titles: [String: String] = [:]
        var parents: [String: String] = [:]
        for id in summaries.keys {
            if let title = own(id) { titles[id] = title }
            // Up the chain to the conversation nobody opened, stopping at a
            // parent the list does not have and at a loop.
            var top = id
            var visited: Set<String> = [id]
            while let parent = summaries[top]?.parent, !parent.isEmpty, summaries[parent] != nil,
                  visited.insert(parent).inserted {
                top = parent
            }
            if top != id { parents[id] = top }
        }
        // A conversation only the annotations know.
        let annotations = root.appending(path: "annotations", directoryHint: .isDirectory)
        for file in (try? FileManager.default.contentsOfDirectory(at: annotations, includingPropertiesForKeys: nil)) ?? []
        where file.pathExtension == "pbtxt" {
            let id = file.deletingPathExtension().lastPathComponent
            if titles[id] == nil, let title = own(id) { titles[id] = title }
        }
        return Conversations(titles: titles, parents: parents)
    }

    /// `title:"…"` from a text-format annotation, with its escapes undone.
    /// Protobuf's text format writes non-ASCII as octal bytes (`\344\270\255`
    /// for 中), so the title is rebuilt as bytes and read as UTF-8.
    static func annotationTitle(_ text: String) -> String? {
        // `title:"…"` as measured, or `title: "…"`, which the format allows.
        guard let start = text.range(of: #"title:\s*""#, options: .regularExpression) else { return nil }
        let bytes = Array(text[start.upperBound...].utf8)
        var result: [UInt8] = []
        var index = 0
        while index < bytes.count {
            let byte = bytes[index]
            if byte == UInt8(ascii: "\"") { return String(decoding: result, as: UTF8.self) }
            guard byte == UInt8(ascii: "\\"), index + 1 < bytes.count else {
                result.append(byte)
                index += 1
                continue
            }
            let next = bytes[index + 1]
            let octal = bytes[(index + 1)...].prefix(3).prefix { (UInt8(ascii: "0")...UInt8(ascii: "7")).contains($0) }
            if octal.count == 3, let value = UInt8(String(decoding: octal, as: UTF8.self), radix: 8) {
                result.append(value)
                index += 4
                continue
            }
            switch next {
            case UInt8(ascii: "n"), UInt8(ascii: "t"), UInt8(ascii: "r"): result.append(UInt8(ascii: " "))
            default: result.append(next)
            }
            index += 2
        }
        return nil
    }

    private static func clean(_ text: String?) -> String? {
        guard let text = text?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty else { return nil }
        return text
    }

    private static func read(_ file: URL, conversations: Conversations) -> [AgentUsageRecord] {
        AgentSQLite.read(at: file) { database -> [AgentUsageRecord] in
            let session = DatabaseReaderSupport.stem(file)
            let conversation = conversations.session(of: session)
            let anchor = trajectory(database)
            let steps = stepTimestamps(database)
            let generations = self.generations(database)

            // The models a label was seen with, and the file's single model if
            // it has exactly one. Used only to recover an identity the routing
            // label threw away.
            var labels: [String: Set<String>] = [:]
            var models: Set<String> = []
            for generation in generations {
                guard let model = generation.model, !routingLabels.contains(model) else { continue }
                models.insert(model)
                if let label = generation.label { labels[label, default: []].insert(model) }
            }
            let soleModel = models.count == 1 ? models.first : nil

            var seen: Set<String> = []
            var records: [AgentUsageRecord] = []
            for generation in generations {
                guard let usage = generation.usage, usage.counted > 0 else { continue }
                if let response = usage.responseID {
                    guard seen.insert(response).inserted else { continue }
                }

                // An exact event time, or the session anchor as an aggregate.
                // The unknown `#9.#10` bytes never become a turn time.
                let event = generation.explicitTimestamp
                    ?? usage.responseID.flatMap { steps.byResponse[$0] }
                    ?? steps.byIndex[generation.index]
                guard let timestamp = event ?? anchor.createdAt else { continue }

                let model = resolvedModel(
                    generation, labels: labels, sole: soleModel
                )
                records.append(
                    DatabaseReaderSupport.record(
                        at: timestamp,
                        model: model,
                        tally: TokenTally(
                            input: usage.input,
                            cacheRead: usage.cacheRead,
                            output: usage.output + usage.reasoning
                        ),
                        sessionID: conversation,
                        title: conversations.titles[conversation],
                        project: anchor.workspace,
                        deduplicationID: usage.responseID.map {
                            "antigravity:\(session):\($0)"
                        } ?? "antigravity:\(session):\(generation.index)",
                        isAggregate: event == nil,
                        // `#1` is deliberately not counted and there is no
                        // whole-usage total to reconcile the counted fields
                        // against, so the record is a proven subset.
                        isPartial: true
                    )
                )
            }
            return records
        } ?? []
    }

    /// Ids that name a routing tier rather than a model: `gemini-default`
    /// (Flash) and `gemini-pro-default` (Pro, seen with the label "Gemini 3.1
    /// Pro (High)"). Neither has a price, and the label says which model ran
    /// (#90).
    private static let routingLabels: Set<String> = ["gemini-default", "gemini-pro-default"]

    private struct Anchor {
        var createdAt: Date?
        var workspace: String?
    }

    private struct Steps {
        var byResponse: [String: Date] = [:]
        var byIndex: [Int: Date] = [:]
    }

    private struct Usage {
        /// `#2`, newly-processed (non-cached) input. `#1` is deliberately
        /// absent: its meaning is not established, so it is no count at all.
        var fresh = 0
        var cacheRead = 0
        var output = 0
        var reasoning = 0
        var responseID: String?

        var input: Int { fresh }
        var counted: Int { fresh + cacheRead + output + reasoning }
    }

    private struct Generation {
        var index: Int
        var model: String?
        var label: String?
        var usage: Usage?
        var explicitTimestamp: Date?
    }

    private static func trajectory(_ database: OpaquePointer) -> Anchor {
        var anchor = Anchor()
        AgentSQLite.each(
            database, sql: "SELECT data FROM trajectory_metadata_blob LIMIT 1"
        ) { statement in
            guard
                let blob = AgentSQLite.data(statement, column: 0),
                let message = AntigravityWire.decode(blob)
            else { return }

            anchor.createdAt = Self.timestamp(AntigravityWire.nested(message, 2))
            if let folder = AntigravityWire.nested(message, 1),
               let uri = folder.string(1) {
                anchor.workspace = Self.path(fromURI: uri)
            }
        }
        return anchor
    }

    private static func stepTimestamps(_ database: OpaquePointer) -> Steps {
        var steps = Steps()
        AgentSQLite.each(
            database, sql: "SELECT metadata FROM steps WHERE step_type = 15"
        ) { statement in
            guard
                let blob = AgentSQLite.data(statement, column: 0),
                let message = AntigravityWire.decode(blob),
                let timestamp = Self.timestamp(AntigravityWire.nested(message, 1))
            else { return }

            if let response = AntigravityWire.nested(message, 9)?.string(11) {
                steps.byResponse[response] = timestamp
            }
            if let index = AntigravityWire.nested(message, 20)?[3]?.varint {
                steps.byIndex[Int(index)] = timestamp
            }
        }
        return steps
    }

    private static func generations(_ database: OpaquePointer) -> [Generation] {
        var generations: [Generation] = []
        AgentSQLite.each(
            database, sql: "SELECT idx, data FROM gen_metadata ORDER BY idx"
        ) { statement in
            guard
                let index = DatabaseReaderSupport.intColumn(statement, 0),
                let blob = AgentSQLite.data(statement, column: 1),
                let message = AntigravityWire.decode(blob),
                let chat = AntigravityWire.nested(message, 1)
            else { return }

            var generation = Generation(index: index)
            generation.model = chat.string(19)
            generation.label = chat.string(21)

            generation.explicitTimestamp = Self.timestamp(
                AntigravityWire.nested(AntigravityWire.nested(chat, 9), 4)
            )

            if let usage = AntigravityWire.nested(chat, 4) {
                var parsed = Usage()
                parsed.fresh = Int(clamping: usage[2]?.varint ?? 0)
                parsed.cacheRead = Int(clamping: usage[5]?.varint ?? 0)
                parsed.output = Int(clamping: usage[9]?.varint ?? 0)
                parsed.reasoning = Int(clamping: usage[10]?.varint ?? 0)
                parsed.responseID = usage.string(11)
                generation.usage = parsed
            }
            generations.append(generation)
        }
        return generations
    }

    /// A `{#1 seconds, #2 nanos}` timestamp. A non-positive or absurd seconds
    /// value is not a time.
    private static func timestamp(_ message: AntigravityWire.Message?) -> Date? {
        guard let seconds = message?[1]?.varint, seconds > 0, seconds < 1_000_000_000_000
        else { return nil }
        let nanos = message?[2]?.varint ?? 0
        return Date(timeIntervalSince1970: Double(seconds) + Double(nanos) / 1_000_000_000)
    }

    private static func path(fromURI uri: String) -> String? {
        if let url = URL(string: uri), url.isFileURL { return url.path }
        return uri
    }

    /// The model identity, preferring the machine id, then a sibling row's id
    /// recovered through the display label, then a verified label table, then
    /// the file's single model, then the routing label itself.
    ///
    /// **The label table before the file's single model** (#90): a Pro row in
    /// a file whose only named model is a Flash one would otherwise be priced
    /// as that Flash.
    ///
    /// **No vendor default is invented.** A file that names no model at all
    /// falls back to `unknown`, an unpriced name, rather than to a concrete
    /// product model that would be priced at the wrong rate.
    private static func resolvedModel(
        _ generation: Generation,
        labels: [String: Set<String>],
        sole: String?
    ) -> String {
        if let model = generation.model, !routingLabels.contains(model) { return model }
        if let label = generation.label, let models = labels[label], models.count == 1,
           let only = models.first {
            return only
        }
        if let label = generation.label, let mapped = labelTable[label] { return mapped }
        if let sole { return sole }
        return generation.model ?? "unknown"
    }

    /// Labels whose model identity is verified. Server-supplied and
    /// localisable, so an unknown label is never guessed at.
    private static let labelTable: [String: String] = [
        "Gemini 3.5 Flash (Low)": "gemini-3.5-flash-extra-low",
        "Gemini 3.5 Flash (Medium)": "gemini-3.5-flash-medium",
        "Gemini 3.5 Flash (High)": "gemini-3.5-flash-high",
        "Gemini 3.1 Pro (High)": "gemini-3.1-pro-preview-high",
    ]
}

/// A minimal, bounds-checked protobuf wire decoder.
///
/// Only the wire format itself is implemented — tags, the three scalar wire
/// types and length-delimited bytes — because the message schemas differ per
/// client and none of their `.proto` files ship. Unknown field numbers are
/// kept; an unsupported wire type (the group types) or any malformed byte
/// **fails the whole message** rather than returning a partial one, so a
/// caller never reads a truncated field as a value.
///
/// Internal rather than private so a test can drive the wire rules directly,
/// including overlong varints and lengths that run past the buffer.
enum AntigravityWire {

    enum Value: Equatable {
        case varint(UInt64)
        case fixed64(UInt64)
        case length([UInt8])
        case fixed32(UInt32)

        var varint: UInt64? {
            if case .varint(let value) = self { return value }
            return nil
        }

        var fixed64: UInt64? {
            if case .fixed64(let value) = self { return value }
            return nil
        }

        var bytes: [UInt8]? {
            if case .length(let value) = self { return value }
            return nil
        }
    }

    struct Message: Equatable {
        private(set) var fields: [Int: [Value]] = [:]

        subscript(number: Int) -> Value? { fields[number]?.first }

        func all(_ number: Int) -> [Value] { fields[number] ?? [] }

        func string(_ number: Int) -> String? {
            guard let bytes = self[number]?.bytes else { return nil }
            let text = String(bytes: bytes, encoding: .utf8)?
                .trimmingCharacters(in: .whitespacesAndNewlines)
            return text?.isEmpty == false ? text : nil
        }

        mutating func append(_ value: Value, to number: Int) {
            fields[number, default: []].append(value)
        }
    }

    /// A length-delimited field decoded as a nested message, or nil when it is
    /// another wire type or not a valid message.
    static func nested(_ message: Message?, _ number: Int) -> Message? {
        guard let bytes = message?[number]?.bytes else { return nil }
        return decode(bytes)
    }

    static func decode(_ data: Data) -> Message? { decode(Array(data)) }

    static func decode(_ bytes: [UInt8]) -> Message? {
        var reader = ByteReader(bytes: bytes)
        var message = Message()
        while !reader.isAtEnd {
            guard let (number, value) = reader.next() else { return nil }
            message.append(value, to: number)
        }
        return message
    }

    /// A forward cursor over a buffer. Every read is bounds-checked and every
    /// failure returns nil rather than trapping.
    struct ByteReader {
        let bytes: [UInt8]
        private(set) var index = 0

        init(bytes: [UInt8]) { self.bytes = bytes }

        var isAtEnd: Bool { index >= bytes.count }

        mutating func next() -> (Int, Value)? {
            guard let tag = varint() else { return nil }
            let number = Int(tag >> 3)
            // Field zero is not a field.
            guard number > 0 else { return nil }

            switch tag & 7 {
            case 0:
                guard let value = varint() else { return nil }
                return (number, .varint(value))
            case 1:
                guard let value = fixed64() else { return nil }
                return (number, .fixed64(value))
            case 2:
                guard let length = varint(), length <= UInt64(bytes.count - index) else {
                    return nil
                }
                let end = index + Int(length)
                let slice = Array(bytes[index..<end])
                index = end
                return (number, .length(slice))
            case 5:
                guard let value = fixed32() else { return nil }
                return (number, .fixed32(value))
            default:
                // Wire types 3 and 4 are the deprecated groups.
                return nil
            }
        }

        /// A base-128 varint, refused past ten bytes or when the tenth would
        /// overflow.
        private mutating func varint() -> UInt64? {
            var result: UInt64 = 0
            var shift: UInt64 = 0
            for _ in 0..<10 {
                guard index < bytes.count else { return nil }
                let byte = bytes[index]
                index += 1
                if shift == 63 && byte > 1 { return nil }
                result |= UInt64(byte & 0x7F) << shift
                if byte & 0x80 == 0 { return result }
                shift += 7
            }
            return nil
        }

        private mutating func fixed64() -> UInt64? {
            guard bytes.count - index >= 8 else { return nil }
            var value: UInt64 = 0
            for offset in 0..<8 {
                value |= UInt64(bytes[index + offset]) << (8 * UInt64(offset))
            }
            index += 8
            return value
        }

        private mutating func fixed32() -> UInt32? {
            guard bytes.count - index >= 4 else { return nil }
            var value: UInt32 = 0
            for offset in 0..<4 {
                value |= UInt32(bytes[index + offset]) << (8 * UInt32(offset))
            }
            index += 4
            return value
        }
    }
}
