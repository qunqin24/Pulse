// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import Observation
import SQLite3

/// Whether a supported local agent is working, read from the lifecycle records
/// its CLI writes as it goes.
///
/// The obvious approach — "written to in the last N seconds" — is wrong in
/// both directions at once, and no value of N fixes it. A turn that is running
/// a slow tool writes nothing for minutes, so a short N stops the spinner
/// while the agent is still busy; a finished turn goes on spinning for the
/// rest of N. What is actually wanted is *is this turn still in flight*, and
/// the supported agents happen to say so outright:
///
/// - Claude Code stamps every assistant record with a `stop_reason`.
///   `tool_use` means it is handing off to a tool and will be back; `end_turn`
///   means the turn is over. A trailing `user` record — a prompt, or a tool's
///   result coming back — means it is the model's move, unless it is the one
///   Claude Code writes when the turn is interrupted.
/// - Codex brackets each turn with `task_started` and `task_complete` events,
///   and its tool calls and their results say which half of a turn is in
///   flight.
/// - Kiro Desktop and ACP share v2 turn events; the CLI's v1 records state the
///   same lifecycle with Prompt, ToolResults and AssistantMessage records.
/// - ZCode Desktop, its TUI and `zcode-acp` share turn lifecycle telemetry,
///   including a stable turn id when several turns overlap.
/// - Command Code's CLI and desktop app append each message as it completes:
///   a `user` message (a prompt, or tool results coming back) leaves the move
///   with the model, an `assistant` message holding `tool_use` hands it to a
///   tool, and one without ends the turn.
/// - Antigravity's `agy` CLI and its desktop app each keep one SQLite
///   database per conversation, in sibling folders, and every step in it carries a status: generating, running,
///   done. A turn always ends on a finished model response; any other finished
///   step leaves the move with the model.
///
/// So only the tail of the newest transcripts is read, and the answer is exact
/// rather than a guess with a timer attached.
///
/// A timer is still needed for one case — a session that *died* mid-turn, from
/// a force quit, a crash, or a lid closed — because the transcript's last word
/// then claims a turn that will never finish. What that timer is worth
/// depends on what the turn was waiting for, which is why `Wait` exists.
enum AgentActivity {
    struct State: Sendable, Equatable {
        var lastWrite: Date?
        var isWorking: Bool
        /// Codex only: the newest model call long enough to time. See `Step`.
        var lastStep: Step? = nil
    }

    /// One Codex model call: how many tokens it wrote and how long it took
    /// (#126).
    ///
    /// Codex writes nothing while a call streams, only a `token_usage_record`
    /// as it ends, so this is the speed of the last call, not of the one
    /// running. Timed from the record that handed the model its move — a
    /// tool's result, a prompt, `task_started` — to the usage record, so the
    /// wait for the first token is in it, and a short call reads slow: only a
    /// call of `Step.minimumTokens` or more counts. Its `finishedAt` is the
    /// point: a time that stops moving while the ring still turns is a Codex
    /// that has stopped answering.
    struct Step: Sendable, Equatable {
        let outputTokens: Int
        let duration: TimeInterval
        let finishedAt: Date

        var tokensPerSecond: Double { Double(outputTokens) / duration }

        static let minimumTokens = 200
        /// Past this the card drops the line: an hour-old speed says nothing
        /// about the session in front of somebody.
        static let staleAfter: TimeInterval = 60 * 60
    }

    /// What a turn in flight is waiting for, which is what decides how long
    /// its claim to be working may outlive the record that made it. A single
    /// timeout cannot serve both: it has to be long enough for the slowest
    /// tool, and that is far longer than a dead session should go on spinning.
    ///
    /// Measured over this machine's own transcripts, 3,110 turns of one and
    /// 2,783 of the other:
    ///
    /// - **the model's move** — median 7s, 99% inside 70s, 10 of 3,110 over
    ///   two minutes. So a turn that has been the model's move for a minute
    ///   and a half is a session that ended without saying so.
    /// - **a tool** — median 2s, but shells, builds and test runs write
    ///   nothing while they run and the longest here was 15 minutes. This is
    ///   the case the old single timeout was sized for, and it keeps it.
    enum Wait: Equatable, Sendable {
        case tool
        case model

        var grace: TimeInterval {
            switch self {
            case .tool: 5 * 60
            case .model: 90
            }
        }
    }

    /// Used only when the tail says nothing recognisable: a format that has
    /// changed under us, or a transcript too new to have a decisive record
    /// yet. Falls back to the crude "written to just now".
    static let unknownFormatWindow: TimeInterval = 30

    static func states(
        for providers: Set<Provider>,
        now: Date = Date(),
        home: URL = URL(fileURLWithPath: NSHomeDirectory())
    ) -> [Provider: State] {
        var cache = Cache()
        return states(for: providers, now: now, home: home, cache: &cache)
    }

    static func states(
        for providers: Set<Provider>, now: Date, home: URL, cache: inout Cache
    ) -> [Provider: State] {
        var discovery = Discovery(watching: false)
        return states(for: providers, now: now, home: home, cache: &cache, discovery: &discovery)
    }

    /// Only parsed lifecycle facts are cached. Grace is reevaluated on every
    /// sample, even when no bytes changed. No transcript contents are retained.
    struct Cache: Sendable {
        fileprivate var readings: [URL: (file: ActivityFile, provider: Provider, reading: Reading)] = [:]

        fileprivate mutating func read(_ file: ActivityFile, provider: Provider) -> Reading {
            if let saved = readings[file.url], saved.file == file, saved.provider == provider {
                return saved.reading
            }
            if provider == .antigravity {
                // A database, not a log: its newest step is the whole answer.
                guard let verdict = antigravityVerdict(for: file.url) else {
                    readings[file.url] = nil
                    return Reading(lastWrite: file.modified, verdict: .unknown)
                }
                if !Task.isCancelled { readings[file.url] = (file, provider, Reading(lastWrite: file.modified, verdict: verdict)) }
                return Reading(lastWrite: file.modified, verdict: verdict)
            }
            let isZcode = provider == .zai || provider == .glmCoding
            let lines = tail(of: file.url, limit: isZcode ? 2 * 1024 * 1024 : 128 * 1024)
            let reading = isZcode
                ? zcodeReading(in: lines, modified: file.modified)
                : Reading(lastWrite: file.modified, verdict: verdict(in: lines, provider: provider),
                          step: provider == .codex ? codexStep(in: lines) : nil)
            // Empty/unreadable tails and cancelled reads must be retried.
            if !lines.isEmpty, !Task.isCancelled {
                readings[file.url] = (file, provider, reading)
            } else {
                readings[file.url] = nil
            }
            return reading
        }
    }

    actor Reader {
        private let home: URL
        private var cache = Cache()
        private var discovery = Discovery(watching: false)
        private var events: TranscriptEvents?
        /// Roots a stream could not be made for; not retried until they change.
        private var unwatchable: [String]?
        /// The monitor's generations: the newest that has read, and the newest
        /// that has stopped. `stop()` and the next start's first read are
        /// separate tasks and may arrive in either order.
        private var readThrough = -1
        private var stoppedThrough = -1

        init(home: URL = URL(fileURLWithPath: NSHomeDirectory())) { self.home = home }

        /// Read by the tests.
        var isWatching: Bool { events != nil }

        func states(for providers: Set<Provider>, generation: Int) -> [Provider: State] {
            // A read the monitor has already stopped must not open a stream
            // that nothing would close, nor an older one rebuild it for roots
            // the newer read has replaced.
            guard generation > stoppedThrough, generation >= readThrough else { return [:] }
            readThrough = max(readThrough, generation)
            // Only roots that exist: FSEvents cannot be trusted to report a
            // folder created after the stream, and a root appearing changes
            // this list, which starts a new stream and a walk.
            let roots = providers.filter(\.supportsLocalActivity)
                .flatMap { AgentActivity.roots(for: $0, home: home) }
                .map(\.path)
                .filter { FileManager.default.fileExists(atPath: $0) }
                .sorted()
            if events?.roots != roots, unwatchable != roots {
                events = TranscriptEvents(roots: roots)
                unwatchable = events == nil ? roots : nil
                discovery = Discovery(watching: events != nil)
            }
            if let events { discovery.receive(events.take()) }
            let states = AgentActivity.states(for: providers, now: Date(), home: home,
                                              cache: &cache, discovery: &discovery)
            // The batch this pass took may not have reached every provider.
            if Task.isCancelled { discovery.forget() }
            return states
        }

        /// The monitor stopped: nothing shows the mark, so nothing is watched.
        /// A stop older than a read that already began the next observation
        /// leaves that observation alone.
        func stop(generation: Int) {
            stoppedThrough = max(stoppedThrough, generation)
            guard readThrough <= generation else { return }
            events = nil
            unwatchable = nil
            discovery = Discovery(watching: false)
        }
    }

    static func states(
        for providers: Set<Provider>, now: Date, home: URL, cache: inout Cache, discovery: inout Discovery
    ) -> [Provider: State] {
        var states: [Provider: State] = [:]
        var retained: Set<URL> = []
        let written = discovery.take()

        for provider in providers where provider.supportsLocalActivity {
            guard !Task.isCancelled else { break }
            let files = discovery.transcripts(for: provider, home: home, now: now, written: written)
            var lastWrite = files.newest?.modified
            if let newest = files.newest, provider == .zai || provider == .glmCoding {
                retained.insert(newest.url)
                lastWrite = cache.read(newest, provider: provider).lastWrite
            }
            var state = State(lastWrite: lastWrite, isWorking: false)

            // Every file written within the hour the card shows a step for,
            // and the newest however old: a Codex that stopped answering ten
            // minutes ago has no recent file, and that is when the time of its
            // last call is worth showing. Not the five-minute set the working
            // check uses: with a newer session holding no timeable call, the
            // last one's step vanished at five minutes, not an hour (review).
            if provider == .codex {
                let candidates = files.lastHour + [files.newest].compactMap { $0 }
                retained.formUnion(candidates.map(\.url))
                state.lastStep = candidates
                    .compactMap { cache.read($0, provider: provider).step }
                    .max { $0.finishedAt < $1.finishedAt }
            }

            // Any live session counts: two terminals can be running at once,
            // and the newest file is not necessarily the busy one. The filter
            // is the longest grace any verdict can claim, so nothing older is
            // worth opening.
            // Kept whether or not this pass reaches them: the loop stops at
            // the first busy session, and a file behind it is no less recent.
            retained.formUnion(files.recent.map(\.url))
            for file in files.recent {
                guard !Task.isCancelled else { break }
                switch cache.read(file, provider: provider).verdict {
                case .working(let wait, let at):
                    // Timed from the record's *own* stamp, not the file's.
                    // Claude Code goes on writing bookkeeping into a transcript
                    // long after the turn it belongs to ended — titles, modes,
                    // background monitors — so a file's modification date says
                    // when something last touched it, not when the agent last
                    // did anything. Timing the grace off that let a session
                    // that died mid-turn look freshly written for ever, and the
                    // ring turned for as long as the file kept being poked.
                    state.isWorking = now.timeIntervalSince(at ?? file.modified) <= wait.grace
                case .finished:
                    continue
                case .unknown:
                    // A database that cannot be read is not a fresh log line.
                    guard provider != .antigravity else { continue }
                    state.isWorking = now.timeIntervalSince(file.modified) <= unknownFormatWindow
                }
                if state.isWorking { break }
            }

            states[provider] = state
        }

        // A cancelled pass only reached some providers; pruning by it would
        // drop every tail it never got to — a 2 MB Z.ai one among them — and
        // the next pass would read them all again.
        if !Task.isCancelled {
            cache.readings = cache.readings.filter { retained.contains($0.key) }
        }
        return states
    }

    // MARK: - Reading the tail

    /// Internal rather than private so the rule can be driven directly against
    /// real and synthetic transcripts — it is the whole feature, and "the
    /// spinner looked right for a moment" is not a check.
    enum Verdict: Equatable, Sendable {
        /// A turn is in flight, waiting on `wait`, as of the moment the record
        /// that says so was written. That stamp is nil only for a record which
        /// carries none, which in practice means a format we half-recognise.
        case working(Wait, at: Date?)
        case finished
        case unknown
    }

    /// Reads backwards from the end of a transcript for the first record that
    /// settles the question, so a 20MB file costs a few kilobytes to consult.
    static func verdict(for url: URL, provider: Provider) -> Verdict {
        let lines = tail(of: url, limit: provider == .zai || provider == .glmCoding ? 2 * 1024 * 1024 : 128 * 1024)
        return verdict(in: lines, provider: provider)
    }

    private static func verdict(in lines: [Data], provider: Provider) -> Verdict {
        if provider == .zai || provider == .glmCoding {
            return zcodeReading(in: lines, modified: .distantPast).verdict
        }

        for line in lines.reversed() {
            guard !Task.isCancelled else { return .unknown }
            guard let record = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { continue }

            // None of the profiled providers leaves transcripts Pulse reads,
            // so nothing ever gets this far for one of them either.
            guard let written = provider.handWritten else { return .finished }
            switch written {
            case .claudeCode:
                switch record["type"] as? String {
                case "assistant":
                    let stop = (record["message"] as? [String: Any])?["stop_reason"] as? String
                    guard let stop else {
                        // No stop reason at all is what a subagent's records
                        // look like: they are written into the same transcript
                        // inline, and one of them is the file's last word
                        // whenever a background agent outlives the turn that
                        // started it. Counting that as a turn still streaming
                        // gave it the full tool grace — five minutes of ring
                        // for an agent that had already answered.
                        return .working(.model, at: stamp(of: record))
                    }
                    return stop == "tool_use"
                        ? .working(.tool, at: stamp(of: record))
                        : .finished
                case "user":
                    // Pressing escape ends the turn and says so in the record
                    // it leaves behind. Read as an ordinary prompt it means the
                    // exact opposite — that the model is about to answer — so
                    // the ring went on turning after every interrupt for as
                    // long as the timeout allowed.
                    if isInterruption(record) { return .finished }
                    // Otherwise a prompt, or a tool's result coming back: both
                    // leave the next move with the model.
                    return .working(.model, at: stamp(of: record))
                default:
                    // Bookkeeping records (queued operations, attachments, the
                    // window title) say nothing about the turn.
                    continue
                }

            case .codex:
                switch (record["payload"] as? [String: Any])?["type"] as? String {
                case "task_complete", "turn_aborted":
                    return .finished
                case "task_started":
                    return .working(.model, at: stamp(of: record))
                // Codex writes the call, then the result, as two records. Which
                // of them the tail ends on is which half of the turn is running
                // — and they are the only way to tell, since a turn is bounded
                // by `task_started` alone until it completes.
                case "function_call", "custom_tool_call", "local_shell_call",
                     "web_search_call", "tool_search_call":
                    return .working(.tool, at: stamp(of: record))
                case "function_call_output", "custom_tool_call_output", "tool_search_output":
                    return .working(.model, at: stamp(of: record))
                default:
                    continue
                }

            case .kiro:
                switch (record["payload"] as? [String: Any])?["type"] as? String {
                case "turn_end":
                    return .finished
                case "turn_start", "tool_result", "interaction_resolved", "assistant",
                     "sub_agent_complete":
                    return .working(.model, at: stamp(of: record))
                case "tool_call", "sub_agent_start":
                    return .working(.tool, at: stamp(of: record))
                case "pending_interaction":
                    // The turn is open but is waiting for a person, not doing
                    // work. Do not animate a provider that needs attention.
                    return .finished
                default:
                    break
                }

                switch record["kind"] as? String {
                case "Prompt", "ToolResults":
                    return .working(.model, at: stamp(of: record))
                case "AssistantMessage":
                    let content = (record["data"] as? [String: Any])?["content"] as? [[String: Any]] ?? []
                    return content.contains { ($0["kind"] as? String) == "toolUse" }
                        ? .working(.tool, at: stamp(of: record))
                        : .finished
                default:
                    continue
                }

            case .commandCode:
                guard record["type"] as? String == "message",
                      let message = record["message"] as? [String: Any] else { continue }
                // Timed from the message's own `createdAt` where it has one.
                // A tool's results carry none, and their `timestamp` is the
                // moment the tool was *called*, minutes before a long one
                // returns — so those are timed from the file instead, which
                // the result was just written to.
                let at = (message["meta"] as? [String: Any])?["createdAt"]
                    .flatMap { ($0 as? NSNumber)?.doubleValue }
                    .map { Date(timeIntervalSince1970: $0 / 1000) }
                switch message["role"] as? String {
                case "user":
                    return .working(.model, at: at)
                case "assistant":
                    let parts = message["content"] as? [[String: Any]] ?? []
                    return parts.contains { ($0["type"] as? String) == "tool_use" }
                        ? .working(.tool, at: at)
                        : .finished
                default:
                    continue
                }

            case .antigravity, .cursor, .openCodeGo, .kimiCode, .ollamaCloud,
             .zai, .glmCoding, .minimax, .copilot, .grok, .grokBot,
             .volcengine, .deepSeek, .devin, .xiaomiMiMo,
             .sub2api, .newAPI, .v2ex, .qoder, .stepFun, .pulseExtension:
                // None of these leaves line records Pulse reads (Antigravity's
                // are databases, read by `antigravityVerdict`), so nothing
                // ever gets this far.
                return .finished
            }
        }

        return .unknown
    }

    /// ZCode's native TUI and `zcode-acp` app-server both write this telemetry
    /// stream. Turns can overlap, so a completion only settles its own turn;
    /// the newest other turn may still be working.
    fileprivate struct Reading: Sendable {
        let lastWrite: Date?
        let verdict: Verdict
        var step: Step? = nil
    }

    /// The newest timeable model call in a Codex tail, read backwards: its
    /// `token_usage_record`, then the record before it that gave the model
    /// its move. Two usage records with nothing handed over between them leave
    /// the later one with no start, so the earlier is tried instead.
    static func codexStep(in lines: [Data]) -> Step? {
        var end: (at: Date, tokens: Int)?
        for line in lines.reversed() {
            guard !Task.isCancelled else { return nil }
            guard let record = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
                  let at = stamp(of: record) else { continue }
            let payload = record["payload"] as? [String: Any]
            if record["type"] as? String == "token_usage_record" {
                let tokens = ((payload?["usage"] as? [String: Any])?["output_tokens"] as? NSNumber)?.intValue ?? 0
                end = tokens >= Step.minimumTokens ? (at, tokens) : nil
                continue
            }
            guard let found = end else { continue }
            switch payload?["type"] as? String {
            case "task_started", "user_message", "token_count",
                 "function_call_output", "custom_tool_call_output", "tool_search_output":
                let duration = found.at.timeIntervalSince(at)
                guard duration >= 1 else { end = nil; continue }
                return Step(outputTokens: found.tokens, duration: duration, finishedAt: found.at)
            default:
                continue
            }
        }
        return nil
    }

    private static func zcodeReading(in lines: [Data], modified: Date) -> Reading {
        var completed: Set<String> = []
        var latest: [String: (wait: Wait, at: Date?)] = [:]
        var lastWrite: Date?

        for line in lines.reversed() {
            guard !Task.isCancelled else { return Reading(lastWrite: nil, verdict: .unknown) }
            guard let record = try? JSONSerialization.jsonObject(with: line) as? [String: Any],
                  let event = record["event"] as? String
            else { continue }
            // The newest lifecycle event and the verdict come from one tail
            // read/parse. Heartbeats alone are neither work nor recent activity.
            if lastWrite == nil, record["turnId"] != nil,
               event.hasPrefix("turn.") || event.hasPrefix("tool.") || event.hasPrefix("model.") {
                lastWrite = stamp(of: record) ?? modified
            }
            guard let turn = record["turnId"] as? String else { continue }

            switch event {
            case "turn.completed", "turn.failed", "turn.cancelled":
                completed.insert(turn)
            case "tool.call.started":
                if completed.contains(turn) { continue }
                latest[turn] = latest[turn] ?? (.tool, stamp(of: record))
            case "tool.call.completed", "tool.call.failed", "model.request.started",
                 "model.request.completed", "model.request.failed":
                if completed.contains(turn) { continue }
                latest[turn] = latest[turn] ?? (.model, stamp(of: record))
            case "turn.started":
                guard !completed.contains(turn) else { continue }
                let state = latest[turn] ?? (.model, stamp(of: record))
                return Reading(lastWrite: lastWrite, verdict: .working(state.wait, at: state.at))
            default:
                continue
            }
        }

        // A very verbose turn can push its start beyond the bounded tail. A
        // recent event without a later completion is still exact evidence of
        // an in-flight turn; a later completion would necessarily be nearer
        // the end and would have put the id in `completed` above.
        if let state = latest
            .filter({ !completed.contains($0.key) })
            .map(\.value)
            .max(by: { ($0.at ?? .distantPast) < ($1.at ?? .distantPast) })
        {
            return Reading(lastWrite: lastWrite, verdict: .working(state.wait, at: state.at))
        }
        // The same log also receives process heartbeat records while ZCode is
        // idle. Their fresh file timestamp is not evidence of a working turn.
        return Reading(lastWrite: lastWrite, verdict: .finished)
    }

    // MARK: - Antigravity

    /// The newest step of one Antigravity conversation, or nil when the
    /// database cannot be opened or has no `steps` table.
    ///
    /// Prepared and stepped here rather than through `AgentSQLite.each`, which
    /// reads a failure as "no rows": a database caught mid-recovery
    /// (`SQLITE_BUSY`) would then read as a finished turn and be cached so
    /// until the next write, however long the tool running meanwhile. A
    /// failure is nil, not cached, and asked again on the next sample.
    static func antigravityVerdict(for url: URL) -> Verdict? {
        let read: Verdict?? = AgentSQLite.read(at: url) { database in
            var statement: OpaquePointer?
            guard sqlite3_prepare_v2(database, "SELECT step_type, status FROM steps ORDER BY idx DESC LIMIT 1",
                                     -1, &statement, nil) == SQLITE_OK,
                  let prepared = statement
            else {
                sqlite3_finalize(statement)
                return nil
            }
            defer { sqlite3_finalize(prepared) }
            switch sqlite3_step(prepared) {
            case SQLITE_ROW:
                return antigravityVerdict(type: Int(sqlite3_column_int64(prepared, 0)),
                                          status: Int(sqlite3_column_int64(prepared, 1)))
            // An empty conversation has started no turn.
            case SQLITE_DONE: return .finished
            default: return nil
            }
        }
        return read ?? nil
    }

    /// What one step says about the turn, from the `CortexStepStatus` and
    /// `CortexStepType` numbers in the descriptor `agy` 1.5 ships (names read
    /// from the binary, the progression observed on 2026-11-17 with an `agy -p`
    /// run and an Antigravity.app conversation).
    ///
    /// - **Pending, generating or queued** (1, 8, 11): the model is producing
    ///   the step. **Running** (2): a tool is.
    /// - **Done** (3) on a model response (`PLANNER_RESPONSE`, 15) ends the
    ///   turn: every turn in the store ends on one. Done on anything else, a
    ///   prompt or a tool's step, leaves the next move with the model, which
    ///   opened its next response about ten seconds after a tool finished.
    /// - **Waiting** (9) is waiting for a person, which is not work; error,
    ///   canceled, interrupted and the rest end the step without a successor
    ///   that can be counted on (a denied tool in print mode ended the run).
    ///
    /// No stamp: the step's own time is in a protobuf blob, so the grace is
    /// timed from the database's last write, which is when the step changed.
    static func antigravityVerdict(type: Int, status: Int) -> Verdict {
        switch status {
        case 1, 8, 11: .working(.model, at: nil)
        case 2: .working(.tool, at: nil)
        case 3: type == 15 ? .finished : .working(.model, at: nil)
        default: .finished
        }
    }

    /// Claude Code records an interrupted turn as a user message saying so,
    /// which is the only thing in the file that marks the difference between a
    /// turn the user stopped and one about to be answered.
    private static func isInterruption(_ record: [String: Any]) -> Bool {
        let content = (record["message"] as? [String: Any])?["content"]

        let text: String
        switch content {
        case let plain as String:
            text = plain
        case let blocks as [[String: Any]]:
            text = blocks.compactMap { $0["text"] as? String }.joined(separator: "\n")
        default:
            return false
        }

        return text.contains("[Request interrupted by user")
    }

    /// When the record was written, by its own account. Both CLIs stamp every
    /// record that means anything; the bookkeeping ones carry no stamp, which
    /// is part of what marks them out as bookkeeping.
    ///
    /// Built per call rather than kept: `ISO8601DateFormatter` is not
    /// `Sendable`, and this runs at most once per file consulted.
    private static func stamp(of record: [String: Any]) -> Date? {
        guard let text = record["timestamp"] as? String else { return nil }

        let formatter = ISO8601DateFormatter()
        formatter.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = formatter.date(from: text) { return date }

        formatter.formatOptions = [.withInternetDateTime]
        return formatter.date(from: text)
    }

    /// The last stretch of a file, split into whole lines.
    private static func tail(of url: URL, limit: Int = 128 * 1024) -> [Data] {
        guard let handle = try? FileHandle(forReadingFrom: url) else { return [] }
        defer { try? handle.close() }

        let size = (try? handle.seekToEnd()) ?? 0
        let start = size > UInt64(limit) ? size - UInt64(limit) : 0
        try? handle.seek(toOffset: start)

        guard let data = try? handle.readToEnd() else { return [] }
        var lines = Array(LogLines(data: data))

        // The first line is only half a line unless we started at the top.
        if start > 0, !lines.isEmpty { lines.removeFirst() }
        return lines
    }

    // MARK: - Finding the files

    fileprivate struct ActivityFile: Equatable, Sendable {
        let url: URL
        let modified: Date
        let size: Int
    }

    /// What one walk found for a provider: its newest file however old, and
    /// every file recent enough for any check here to open. Kept between walks
    /// and filtered against `now` on each sample, so a kept result still ages.
    struct Found: Sendable {
        /// The provider's roots when this was walked. They can change hands
        /// without the watched paths changing (ZCode's storefront).
        fileprivate var roots: [String] = []
        fileprivate var newest: ActivityFile?
        fileprivate var files: [URL: ActivityFile] = [:]

        /// False when the newest file went back in time: the next newest may
        /// be a file no event mentions, so only a walk can say.
        @discardableResult
        fileprivate mutating func note(_ file: ActivityFile, now: Date) -> Bool {
            if let newest, newest.url == file.url, file.modified < newest.modified { return false }
            if newest == nil || file.modified > newest!.modified { newest = file }
            files[file.url] = now.timeIntervalSince(file.modified) <= max(Wait.tool.grace, Step.staleAfter)
                ? file : nil
            return true
        }

        fileprivate func transcripts(
            for provider: Provider, now: Date
        ) -> (newest: ActivityFile?, recent: [ActivityFile], lastHour: [ActivityFile]) {
            let recent = files.values.filter { now.timeIntervalSince($0.modified) <= Wait.tool.grace }
            let lastHour = provider == .codex
                ? files.values.filter { now.timeIntervalSince($0.modified) <= Step.staleAfter }
                : []
            return (newest, recent.sorted { $0.modified > $1.modified }, lastHour)
        }
    }

    /// Discover new/resumed sessions by walking, but retain only the recent
    /// files. Old history contributes only its newest modification date.
    private static func walk(for provider: Provider, home: URL, now: Date) -> Found {
        let roots = roots(for: provider, home: home)
        var found = Found(roots: roots.map(\.path))
        for root in roots {
            guard let walker = FileManager.default.enumerator(
                at: root,
                includingPropertiesForKeys: [.contentModificationDateKey, .fileSizeKey],
                options: [.skipsHiddenFiles, .skipsPackageDescendants]
            ) else { continue }

            for case let url as URL in walker {
                guard !Task.isCancelled else { break }
                if let file = activityFile(at: url, provider: provider) { found.note(file, now: now) }
            }
        }
        return found
    }

    /// The one rule for whether a path is a transcript worth timing, shared by
    /// the walk and by a path FSEvents reported, so the two cannot disagree.
    fileprivate static func activityFile(at url: URL, provider: Provider) -> ActivityFile? {
        guard
            isActivityFile(url, provider: provider),
            var (modified, size) = Self.written(url),
            size > 0
        else { return nil }

        // A database in WAL mode takes its writes in the journal beside
        // it until a checkpoint, so the pair is one file's history.
        if provider == .antigravity, let journal = Self.written(URL(fileURLWithPath: url.path + "-wal")) {
            modified = max(modified, journal.modified)
            size += journal.size
        }
        return ActivityFile(url: url, modified: modified, size: size)
    }

    /// Which files a sample looks at. Unwatched (tests, or a home FSEvents
    /// cannot watch) it walks every root on every sample, as it always did.
    /// Watched, the walk stays the source of truth and runs at the start,
    /// whenever events were lost, and every `resyncAfter`; in between, only the
    /// paths FSEvents reported are read again. Anything it cannot place falls
    /// back to a walk rather than to a guess.
    struct Discovery: Sendable {
        /// Repairs whatever the events missed without anyone noticing, at the
        /// cost of one walk per five minutes instead of one per sample.
        static let resyncAfter: TimeInterval = 5 * 60

        let watching: Bool
        /// Walks so far; read by the tests.
        private(set) var walks = 0
        private var found: [Provider: Found] = [:]
        private var walkedAt: [Provider: Date] = [:]
        private var pending = TranscriptEvents.Batch()
        /// Each root's real path. The enumerator hands back URLs under it, not
        /// under the path it was given (`/var/…` comes back as `/private/var/…`),
        /// and FSEvents reports the same; a URL built from the given path would
        /// miss the cache and sit beside the walked one as a second copy.
        private var realRoots: [String: String?] = [:]

        init(watching: Bool) { self.watching = watching }

        mutating func receive(_ batch: TranscriptEvents.Batch) {
            pending.paths.formUnion(batch.paths)
            pending.needsWalk = pending.needsWalk || batch.needsWalk
        }

        /// A pass that took a batch and was cancelled may not have applied it.
        mutating func forget() { found = [:] }

        fileprivate mutating func take() -> TranscriptEvents.Batch {
            defer { pending = TranscriptEvents.Batch() }
            return pending
        }

        fileprivate mutating func transcripts(
            for provider: Provider, home: URL, now: Date, written: TranscriptEvents.Batch
        ) -> (newest: ActivityFile?, recent: [ActivityFile], lastHour: [ActivityFile]) {
            let roots = AgentActivity.roots(for: provider, home: home).map(\.path)
            if watching, !written.needsWalk, var kept = found[provider], kept.roots == roots,
               let walked = walkedAt[provider], now.timeIntervalSince(walked) < Self.resyncAfter {
                var placed = true
                for path in written.paths {
                    guard let url = location(of: path, under: roots) else { continue }
                    if let file = AgentActivity.activityFile(at: url, provider: provider) {
                        if !kept.note(file, now: now) { placed = false }
                    } else {
                        kept.files[url] = nil
                        // The next newest may be one no event mentions.
                        if kept.newest?.url == url { placed = false }
                    }
                }
                if placed {
                    found[provider] = kept
                    return kept.transcripts(for: provider, now: now)
                }
            }

            walks += 1
            let fresh = AgentActivity.walk(for: provider, home: home, now: now)
            if watching, !Task.isCancelled {
                found[provider] = fresh
                walkedAt[provider] = now
            }
            return fresh.transcripts(for: provider, now: now)
        }

        /// The reported path as the walk spells it, or nil when it is not under
        /// a root or sits somewhere the walk does not go.
        private mutating func location(of reported: String, under roots: [String]) -> URL? {
            // A database's journal stands for the database.
            let path = reported.hasSuffix("-wal") ? String(reported.dropLast(4)) : reported
            for root in roots {
                guard let real = realRoot(of: root) else { continue }
                for prefix in [root, real] where path.hasPrefix(prefix + "/") {
                    let parts = path.dropFirst(prefix.count + 1).split(separator: "/").map(String.init)
                    var url = URL(fileURLWithPath: real, isDirectory: true)
                    // The enumerator's own rules, asked of the same resource
                    // values: a name check alone misses the hidden flag and
                    // packages, and a file only events see would turn the
                    // ring on until the next walk turned it off again.
                    for (index, part) in parts.enumerated() {
                        let last = index == parts.count - 1
                        url = url.appending(path: part, directoryHint: last ? .notDirectory : .isDirectory)
                        let values = try? url.resourceValues(forKeys: [.isHiddenKey, .isPackageKey])
                        if part.hasPrefix(".") || values?.isHidden == true { return nil }
                        if !last, values?.isPackage == true { return nil }
                    }
                    return url
                }
            }
            return nil
        }

        /// The root's real path, or nil when the root itself is a symbolic
        /// link: the enumerator lists nothing through one, so events under it
        /// must not either.
        private mutating func realRoot(of root: String) -> String? {
            if let known = realRoots[root] { return known }
            let url = URL(fileURLWithPath: root)
            let resolved: String? = (try? url.resourceValues(forKeys: [.isSymbolicLinkKey]))?.isSymbolicLink == true
                ? nil
                : realpath(root, nil).map { pointer in
                    defer { free(pointer) }
                    return String(cString: pointer)
                } ?? root
            realRoots[root] = .some(resolved)
            return resolved
        }
    }

    private static func written(_ url: URL) -> (modified: Date, size: Int)? {
        guard
            let values = try? url.resourceValues(forKeys: [.contentModificationDateKey, .fileSizeKey]),
            let modified = values.contentModificationDate,
            let size = values.fileSize
        else { return nil }
        return (modified, size)
    }

    private static func isActivityFile(_ url: URL, provider: Provider) -> Bool {
        if provider == .antigravity { return url.pathExtension == "db" }
        guard url.pathExtension == "jsonl" else { return false }
        // A session's checkpoints sit beside it in the same folder and say
        // nothing about a turn.
        if provider == .commandCode { return !url.lastPathComponent.hasSuffix(".checkpoints.jsonl") }
        guard provider == .kiro else { return true }

        // v1 CLI sessions are flat under `cli`; v2 Desktop and ACP sessions
        // use `messages.jsonl`. Their `sub-executions` files carry a different
        // schema and must not trigger the unknown-format freshness fallback.
        return url.lastPathComponent == "messages.jsonl"
            || url.deletingLastPathComponent().lastPathComponent == "cli"
    }

    /// Empty for an agent that leaves no transcripts, which is what keeps this
    /// from walking a directory that was never going to exist.
    static func roots(
        for provider: Provider,
        home: URL = URL(fileURLWithPath: NSHomeDirectory())
    ) -> [URL] {
        // `agy` writes `antigravity-cli`; Antigravity.app writes `antigravity`,
        // and `antigravity-ide` is the editor's other spelling. Each folder is
        // flat: one database per conversation. The ring is the product's, so
        // all three turn it.
        if provider == .antigravity {
            return ["antigravity", "antigravity-cli", "antigravity-ide"].map {
                home.appending(path: ".gemini/\($0)/conversations", directoryHint: .isDirectory)
            }
        }
        return root(for: provider, home: home).map { [$0] } ?? []
    }

    /// Nil for an agent that leaves no line records, which is what keeps this
    /// from walking a directory that was never going to exist.
    private static func root(for provider: Provider, home: URL) -> URL? {
        // No profiled provider has a root here either.
        guard let written = provider.handWritten else { return nil }
        return switch written {
        case .claudeCode: home.appending(path: ".claude/projects")
        case .codex: home.appending(path: ".codex/sessions")
        // Kiro CLI's v1 files live directly under `cli`; Kiro Desktop and ACP
        // v2 sessions live in workspace/session subdirectories. One recursive
        // walk covers both without treating the desktop process itself as work.
        case .kiro: home.appending(path: ".kiro/sessions")
        case .zai, .glmCoding:
            zcodeStorefront(home: home) == provider ? home.appending(path: ".zcode/cli/log") : nil
        // The CLI's and the desktop app's sessions, one file per session
        // under a folder per project.
        case .commandCode: home.appending(path: ".commandcode/projects")
        case .antigravity, .cursor, .openCodeGo, .kimiCode, .ollamaCloud,
             .minimax, .copilot, .grok, .grokBot,
             .volcengine, .deepSeek, .devin, .xiaomiMiMo,
             .sub2api, .newAPI, .v2ex, .qoder, .stepFun, .pulseExtension: nil
        }
    }

    /// ZCode can use many providers. Attribute its activity only when the
    /// selected provider's configured endpoint identifies one of Pulse's GLM
    /// storefronts; otherwise showing either ring would be a false claim.
    private static func zcodeStorefront(home: URL) -> Provider? {
        let config = home.appending(path: ".zcode/cli/config.json")
        guard let data = try? Data(contentsOf: config),
              let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let model = (object["model"] as? [String: Any])?["main"] as? String,
              let providerID = model.split(separator: "/", maxSplits: 1).first.map(String.init),
              let provider = (object["provider"] as? [String: Any])?[providerID] as? [String: Any],
              let options = provider["options"] as? [String: Any],
              let base = options["baseURL"] as? String,
              let host = URL(string: base)?.host?.lowercased()
        else { return nil }

        if host == "open.bigmodel.cn" || host.hasSuffix(".bigmodel.cn") { return .glmCoding }
        if host == "api.z.ai" || host.hasSuffix(".z.ai") { return .zai }
        return nil
    }
}

/// Watches for a provider's CLI being busy *right now*, so the rail can say so.
///
/// Deliberately a separate clock from the usage refresh. Usage is someone
/// else's server and moves in percent; this is a local read and has to keep up
/// with a turn that starts and finishes in seconds, or the spinner it drives
/// would be a lie in one direction or the other.
@MainActor
@Observable
final class AgentActivityMonitor {
    /// Providers whose CLI is in the middle of a turn.
    private(set) var running: Set<Provider> = []
    /// The most recent write from a monitored provider, which also paces the
    /// adaptive refresh interval.
    private(set) var lastWrite: Date?

    /// When each provider's turn last *ended*, which is a different fact from
    /// "is it running" and is not derivable from it after the event.
    ///
    /// Anything on the rail that marks a finished turn may only do that for
    /// something witnessed: this is the witness, and the robot in a ring nods
    /// on it (`RobotCue`). Kept here because
    /// this is the one place that sees the transition — a view comparing its
    /// own previous render would celebrate whenever SwiftUI rebuilt it.
    private(set) var finishedAt: [Provider: Date] = [:]

    /// Codex's last timed model call, for its card. See `AgentActivity.Step`.
    private(set) var lastStep: [Provider: AgentActivity.Step] = [:]

    /// Fast enough that the spinner starts and stops with the turn rather than
    /// lagging it noticeably. Free only because a sample reads what FSEvents
    /// reported instead of walking every root (`AgentActivity.Discovery`).
    private static let interval: TimeInterval = 2

    private var timer: Timer?
    private var providers: Set<Provider> = []
    private var scan: Task<Void, Never>?
    private let readStates: @Sendable (Set<Provider>, Int) async -> [Provider: AgentActivity.State]
    private let stopReading: @Sendable (Int) async -> Void
    /// Bumped by `stop()`, so a scan that was already in flight can tell that
    /// it has outlived the monitor. See `sample()`.
    private var generation = 0

    /// The reader is injectable so tests can hold an old scan across a change
    /// of providers without reading the user's transcripts.
    convenience init(
        readStates: (@Sendable (Set<Provider>) async -> [Provider: AgentActivity.State])? = nil
    ) {
        if let readStates {
            self.init(read: { providers, _ in await readStates(providers) }, stop: { _ in })
        } else {
            self.init(reader: AgentActivity.Reader())
        }
    }

    /// For the tests that need the real reader against a home of their own.
    convenience init(reader: AgentActivity.Reader) {
        self.init(read: { await reader.states(for: $0, generation: $1) },
                  stop: { await reader.stop(generation: $0) })
    }

    private init(
        read: @escaping @Sendable (Set<Provider>, Int) async -> [Provider: AgentActivity.State],
        stop: @escaping @Sendable (Int) async -> Void
    ) {
        readStates = read
        stopReading = stop
    }

    func start(providers: Set<Provider>) {
        let providers = providers.filter(\.supportsLocalActivity)
        guard providers != self.providers || timer == nil else { return }
        stop()
        self.providers = providers
        guard !providers.isEmpty else { return }

        let timer = Timer.scheduledTimer(withTimeInterval: Self.interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { _ = self?.sample() }
        }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
        sample()
    }

    func stop() {
        let stopped = generation
        generation += 1
        timer?.invalidate()
        timer = nil
        scan?.cancel()
        scan = nil
        providers = []
        let stopReading = self.stopReading
        Task { await stopReading(stopped) }
        // Not a finish: the monitor stopping says nothing about the turn. A
        // celebration here would fire every time the panel was hidden.
        running = []
        lastWrite = nil
        finishedAt = [:]
        lastStep = [:]
    }

    /// Internal, with the task returned, so tests can await a complete scan
    /// and its publication without waiting for the timer.
    @discardableResult
    func sample() -> Task<Void, Never>? {
        guard scan == nil, !providers.isEmpty else { return scan }
        let generation = self.generation
        let providers = self.providers
        let readStates = self.readStates
        scan = Task.detached(priority: .utility) { [weak self] in
            let states = await readStates(providers, generation)
            await self?.record(states, generation: generation)
        }
        return scan
    }

    private func record(_ states: [Provider: AgentActivity.State], generation: Int) {
        // A cancelled scan can still return. It must not publish old activity
        // or clear the handle belonging to the new selection's scan.
        guard generation == self.generation, timer != nil else { return }
        scan = nil

        let active = Set(states.filter(\.value.isWorking).keys)
        // Assign only on a change: this runs every couple of seconds, and
        // `@Observable` would otherwise redraw the rail each time for nothing.
        if active != running {
            let now = Date()
            for provider in running.subtracting(active) { finishedAt[provider] = now }
            running = active
        }

        let newest = states.values.compactMap(\.lastWrite).max()
        if newest != lastWrite { lastWrite = newest }

        let steps = states.compactMapValues(\.lastStep)
        if steps != lastStep { lastStep = steps }
    }
}
