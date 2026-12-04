import CoreServices
import Foundation
import Testing
@testable import Pulse

@Suite("Agent activity scope")
struct AgentActivityTests {
    private static let now = Date(timeIntervalSince1970: 1_800_000_000)

    @Test("Cached lifecycle facts still expire and changed, new or deleted files are noticed")
    func cachedActivity() throws {
        let home = try EditorTestSupport.temporary("activity-cache")
        defer { try? FileManager.default.removeItem(at: home) }
        let file = home.appending(path: ".codex/sessions/one.jsonl")
        let stamp = ISO8601DateFormatter().string(from: Self.now)
        try EditorTestSupport.jsonLines([
            ["timestamp": stamp, "payload": ["type": "task_started"]],
        ], to: file)
        try FileManager.default.setAttributes([.modificationDate: Self.now], ofItemAtPath: file.path)
        var cache = AgentActivity.Cache()
        func state(_ elapsed: TimeInterval) -> AgentActivity.State? {
            AgentActivity.states(for: [.codex], now: Self.now.addingTimeInterval(elapsed), home: home, cache: &cache)[.codex]
        }
        #expect(state(0)?.isWorking == true)
        #expect(state(89)?.isWorking == true)
        #expect(state(91)?.isWorking == false)
        // Size alone invalidates even when a filesystem's mtime has not moved.
        try EditorTestSupport.jsonLines([
            ["timestamp": stamp, "payload": ["type": "task_started"]],
            ["timestamp": stamp, "payload": ["type": "task_complete"]],
        ], to: file)
        try FileManager.default.setAttributes([.modificationDate: Self.now], ofItemAtPath: file.path)
        #expect(state(0)?.isWorking == false)
        let second = home.appending(path: ".codex/sessions/nested/two.jsonl")
        try EditorTestSupport.jsonLines([
            ["timestamp": stamp, "payload": ["type": "function_call"]],
        ], to: second)
        try FileManager.default.setAttributes([.modificationDate: Self.now.addingTimeInterval(-1)], ofItemAtPath: second.path)
        #expect(state(100)?.isWorking == true, "An older live file still counts beside the newest finished file")
        try FileManager.default.removeItem(at: second)
        #expect(state(100)?.isWorking == false)
        try FileManager.default.removeItem(at: file)
        #expect(state(100)?.lastWrite == nil)
    }

    @Test("The scanner reads only the selected activity providers", arguments: [
        Set<Provider>(), [.deepSeek], [.claudeCode], [.codex], [.kiro], [.commandCode], [.claudeCode, .codex]
    ])
    func selectedTranscripts(providers: Set<Provider>) throws {
        let home = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: home) }

        let stamp = ISO8601DateFormatter().string(from: Self.now)
        let logs = [
            ".claude/projects/test/session.jsonl":
                "{\"type\":\"user\",\"timestamp\":\"\(stamp)\",\"message\":{\"content\":\"test\"}}\n",
            ".codex/sessions/test/session.jsonl":
                "{\"type\":\"event_msg\",\"timestamp\":\"\(stamp)\",\"payload\":{\"type\":\"task_started\"}}\n",
            ".kiro/sessions/cli/session.jsonl":
                "{\"version\":\"v1\",\"kind\":\"Prompt\",\"data\":{\"content\":\"test\"}}\n",
            ".commandcode/projects/test/session.jsonl":
                "{\"type\":\"message\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"test\"}]}}\n"
        ]
        for (path, text) in logs {
            let file = home.appending(path: path)
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try Data(text.utf8).write(to: file)
            try FileManager.default.setAttributes([.modificationDate: Self.now], ofItemAtPath: file.path)
        }

        let states = AgentActivity.states(for: providers, now: Self.now, home: home)
        #expect(Set(states.keys) == providers.filter(\.supportsLocalActivity))
        #expect(states[.deepSeek] == nil)
        #expect(states.values.allSatisfy { $0.isWorking })
        #expect(states.values.allSatisfy { $0.lastWrite == Self.now })
    }

    @Test("Kiro CLI and ACP session records bracket model and tool work")
    func kiroVerdicts() throws {
        let home = try EditorTestSupport.temporary("kiro-activity")
        defer { try? FileManager.default.removeItem(at: home) }
        let file = home.appending(path: "session.jsonl")

        try EditorTestSupport.jsonLines([
            ["version": "v1", "kind": "Prompt", "data": ["content": "review"]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .kiro) == .working(.model, at: nil))

        try EditorTestSupport.jsonLines([
            ["version": "v1", "kind": "AssistantMessage", "data": [
                "content": [["kind": "toolUse", "name": "read"]],
            ]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .kiro) == .working(.tool, at: nil))

        try EditorTestSupport.jsonLines([
            ["version": "v1", "kind": "ToolResults", "data": ["content": []]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .kiro) == .working(.model, at: nil))

        try EditorTestSupport.jsonLines([
            ["version": "v1", "kind": "AssistantMessage", "data": [
                "content": [["kind": "text", "text": "done"]],
            ]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .kiro) == .finished)
    }

    /// Command Code appends each message as it completes, with the turn's
    /// state in who spoke last and whether the model asked for a tool.
    @Test("Command Code's messages bracket model and tool work")
    func commandCodeVerdicts() throws {
        let home = try EditorTestSupport.temporary("commandcode-activity")
        defer { try? FileManager.default.removeItem(at: home) }
        let file = home.appending(path: "session.jsonl")
        let createdAt = Self.now.timeIntervalSince1970 * 1000

        try EditorTestSupport.jsonLines([
            ["type": "session", "id": "s"],
            ["type": "message", "message": ["role": "user", "meta": ["createdAt": createdAt, "source": "user"],
                                            "content": [["type": "text", "text": "review"]]]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .commandCode) == .working(.model, at: Self.now))

        try EditorTestSupport.jsonLines([
            ["type": "message", "message": ["role": "assistant", "meta": ["createdAt": createdAt, "source": "model"],
                                            "content": [["type": "thinking"], ["type": "tool_use", "name": "read"]]]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .commandCode) == .working(.tool, at: Self.now))

        // A tool's results carry no `createdAt`: timed from the file instead.
        try EditorTestSupport.jsonLines([
            ["type": "message", "message": ["role": "user", "meta": ["source": "tool"],
                                            "content": [["type": "tool_result"]]]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .commandCode) == .working(.model, at: nil))

        try EditorTestSupport.jsonLines([
            ["type": "message", "message": ["role": "assistant", "meta": ["createdAt": createdAt, "source": "model"],
                                            "content": [["type": "thinking"], ["type": "text", "text": "done"]]]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .commandCode) == .finished)
    }

    @Test("A command Claude Code runs itself, and a compaction, end the turn")
    func claudeLocalCommands() throws {
        let home = try EditorTestSupport.temporary("claude-local-command")
        defer { try? FileManager.default.removeItem(at: home) }
        let file = home.appending(path: "session.jsonl")
        let stamp = "2027-01-15T08:00:00.000Z"
        let at = try #require(ISO8601DateFormatter().date(from: "2027-01-15T08:00:00Z"))
        let finished: [String: Any] = ["type": "assistant", "timestamp": stamp,
                                       "message": ["role": "assistant", "stop_reason": "end_turn", "content": []]]
        func user(_ text: String, meta: Bool = false) -> [String: Any] {
            ["type": "user", "timestamp": stamp, "isMeta": meta, "message": ["role": "user", "content": text]]
        }
        let caveat = user("<local-command-caveat>The command below was run directly</local-command-caveat>", meta: true)

        // `/autocompact`: the command, then its output as a system record,
        // then bookkeeping.
        try EditorTestSupport.jsonLines([
            finished, caveat,
            user("<command-name>/autocompact</command-name>\n<command-args>auto all</command-args>"),
            ["type": "system", "subtype": "local_command", "timestamp": stamp,
             "content": "<local-command-stdout>Autocompact is on</local-command-stdout>"],
            ["type": "custom-title", "customTitle": "x"],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .claudeCode) == .finished)

        // `/compact` while it runs is the model working; afterwards its summary
        // and output are user records nobody answers.
        let compacting: [[String: Any]] = [finished, caveat, user("<command-name>/compact</command-name>")]
        try EditorTestSupport.jsonLines(compacting, to: file)
        #expect(AgentActivity.verdict(for: file, provider: .claudeCode) == .working(.model, at: at))
        var summary = user("This session is being continued from a previous conversation")
        summary["isCompactSummary"] = true
        try EditorTestSupport.jsonLines(compacting + [
            ["type": "system", "subtype": "compact_boundary", "timestamp": stamp], summary,
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .claudeCode) == .finished)
        try EditorTestSupport.jsonLines(compacting + [summary, user("<local-command-stdout>Compacted </local-command-stdout>")], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .claudeCode) == .finished)

        // A `!` shell command.
        try EditorTestSupport.jsonLines([
            finished, user("<bash-input>ls</bash-input>"), user("<bash-stdout>a</bash-stdout><bash-stderr></bash-stderr>"),
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .claudeCode) == .finished)

        // A prompt, and a skill's slash command, are still the model's move.
        try EditorTestSupport.jsonLines([finished, user("fix it")], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .claudeCode) == .working(.model, at: at))
        try EditorTestSupport.jsonLines([finished, user("<command-name>/code-review</command-name>")], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .claudeCode) == .working(.model, at: at))
    }

    @Test("Command Code's checkpoint files are not sessions")
    func commandCodeCheckpointsIgnored() throws {
        let home = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: home) }
        let folder = home.appending(path: ".commandcode/projects/test")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let checkpoints = folder.appending(path: "s.checkpoints.jsonl")
        try Data("{\"kind\":\"checkpoint\"}\n".utf8).write(to: checkpoints)
        try FileManager.default.setAttributes([.modificationDate: Self.now], ofItemAtPath: checkpoints.path)

        let state = try #require(AgentActivity.states(for: [.commandCode], now: Self.now, home: home)[.commandCode])
        #expect(!state.isWorking)
        #expect(state.lastWrite == nil)
    }

    @Test("Kiro Desktop and v2 ACP lifecycle records bracket a turn")
    func kiroV2Verdicts() throws {
        let home = try EditorTestSupport.temporary("kiro-v2-activity")
        defer { try? FileManager.default.removeItem(at: home) }
        let file = home.appending(path: "messages.jsonl")
        let stamp = ISO8601DateFormatter().string(from: Self.now)

        try EditorTestSupport.jsonLines([
            ["timestamp": stamp, "payload": ["type": "turn_start", "executionId": "exec-a"]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .kiro) == .working(.model, at: Self.now))

        try EditorTestSupport.jsonLines([
            ["timestamp": stamp, "payload": ["type": "tool_call", "executionId": "exec-a"]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .kiro) == .working(.tool, at: Self.now))

        try EditorTestSupport.jsonLines([
            ["timestamp": stamp, "payload": ["type": "tool_result", "executionId": "exec-a"]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .kiro) == .working(.model, at: Self.now))

        try EditorTestSupport.jsonLines([
            ["timestamp": stamp, "payload": ["type": "turn_end", "executionId": "exec-a"]],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .kiro) == .finished)
    }

    @Test("Kiro v2 ignores sub-execution JSONL when the main turn is finished")
    func kiroV2IgnoresSubExecutions() throws {
        let home = try EditorTestSupport.temporary("kiro-v2-sub-execution")
        defer { try? FileManager.default.removeItem(at: home) }
        let session = home.appending(path: ".kiro/sessions/workspace/session")
        let stamp = ISO8601DateFormatter().string(from: Self.now)
        let messages = session.appending(path: "messages.jsonl")
        let sub = session.appending(path: "sub-executions/noise.jsonl")

        try EditorTestSupport.jsonLines([
            ["timestamp": stamp, "payload": ["type": "turn_end", "executionId": "exec-a"]],
        ], to: messages)
        try EditorTestSupport.jsonLines([["status": "complete"]], to: sub)
        for file in [messages, sub] {
            try FileManager.default.setAttributes([.modificationDate: Self.now], ofItemAtPath: file.path)
        }

        let state = try #require(AgentActivity.states(for: [.kiro], now: Self.now, home: home)[.kiro])
        #expect(!state.isWorking)
    }

    @Test("ZCode native and ACP telemetry follows each turn independently")
    func zcodeVerdicts() throws {
        let home = try EditorTestSupport.temporary("zcode-activity")
        defer { try? FileManager.default.removeItem(at: home) }
        let file = home.appending(path: "zcode.jsonl")
        let stamp = ISO8601DateFormatter().string(from: Self.now)

        try EditorTestSupport.jsonLines([
            ["event": "turn.started", "timestamp": stamp, "turnId": "turn-a"],
            ["event": "turn.started", "timestamp": stamp, "turnId": "turn-b"],
            ["event": "turn.completed", "timestamp": stamp, "turnId": "turn-b"],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .glmCoding) == .working(.model, at: Self.now))

        try EditorTestSupport.jsonLines([
            ["event": "turn.started", "timestamp": stamp, "turnId": "turn-a"],
            ["event": "tool.call.started", "timestamp": stamp, "turnId": "turn-a"],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .glmCoding) == .working(.tool, at: Self.now))

        try EditorTestSupport.jsonLines([
            ["event": "turn.started", "timestamp": stamp, "turnId": "turn-a"],
            ["event": "turn.completed", "timestamp": stamp, "turnId": "turn-a"],
        ], to: file)
        #expect(AgentActivity.verdict(for: file, provider: .glmCoding) == .finished)
    }

    @Test("ZCode background telemetry alone does not mark the GLM ring as working")
    func zcodeHeartbeatIsIdle() throws {
        let home = try EditorTestSupport.temporary("zcode-heartbeat")
        defer { try? FileManager.default.removeItem(at: home) }
        let config = home.appending(path: ".zcode/cli/config.json")
        let log = home.appending(path: ".zcode/cli/log/zcode-2026-09-23.jsonl")
        let stamp = ISO8601DateFormatter().string(from: Self.now)

        try FileManager.default.createDirectory(at: config.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(#"{"model":{"main":"bigmodel/GLM-5.3"},"provider":{"bigmodel":{"options":{"baseURL":"https://open.bigmodel.cn/api/anthropic"}}}}"#.utf8).write(to: config)
        try EditorTestSupport.jsonLines([
            ["event": "zcode_protocol.process.memory_sample", "timestamp": stamp],
        ], to: log)
        try FileManager.default.setAttributes([.modificationDate: Self.now], ofItemAtPath: log.path)

        #expect(AgentActivity.verdict(for: log, provider: .glmCoding) == .finished)
        let state = AgentActivity.states(for: [.glmCoding], now: Self.now, home: home)[.glmCoding]
        #expect(state?.isWorking == false)
        // Nor as recent activity: that would hold every provider at the
        // fastest refresh for as long as ZCode is open.
        #expect(state?.lastWrite == nil)
    }

    @Test("ZCode activity is attributed only to the configured GLM storefront")
    func zcodeStorefront() throws {
        let home = try EditorTestSupport.temporary("zcode-storefront")
        defer { try? FileManager.default.removeItem(at: home) }
        let config = home.appending(path: ".zcode/cli/config.json")
        let log = home.appending(path: ".zcode/cli/log/zcode-2026-09-22.jsonl")
        let stamp = ISO8601DateFormatter().string(from: Self.now)

        try FileManager.default.createDirectory(at: config.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data(#"{"model":{"main":"bigmodel/GLM-5.3"},"provider":{"bigmodel":{"options":{"baseURL":"https://open.bigmodel.cn/api/anthropic"}}}}"#.utf8).write(to: config)
        try EditorTestSupport.jsonLines([
            ["event": "turn.started", "timestamp": stamp, "turnId": "turn-a"],
        ], to: log)
        try FileManager.default.setAttributes([.modificationDate: Self.now], ofItemAtPath: log.path)

        let states = AgentActivity.states(for: [.glmCoding, .zai], now: Self.now, home: home)
        #expect(states[.glmCoding]?.isWorking == true)
        #expect(states[.zai]?.isWorking == false)
    }

    private actor Reader {
        var calls: [Set<Provider>] = []
        var working = true

        func read(_ providers: Set<Provider>) -> [Provider: AgentActivity.State] {
            calls.append(providers)
            return Dictionary(uniqueKeysWithValues: providers.map {
                ($0, AgentActivity.State(lastWrite: AgentActivityTests.now, isWorking: working))
            })
        }

        func finishWorking() { working = false }
    }

    @Test("A store with no local provider selected does not start a scan", arguments: [
        Set<String>(), [Provider.deepSeek.rawValue]
    ])
    @MainActor
    func storeWithoutLocalProviders(enabled: Set<String>) async {
        let reader = Reader()
        let monitor = AgentActivityMonitor { await reader.read($0) }
        let settings = AppSettings(enabledAccounts: enabled, readsTokenSpend: false)
        let store = UsageStore(settings: settings, activity: monitor)
        defer { monitor.stop() }

        store.updateActivityMonitor()
        #expect(monitor.sample() == nil)
        #expect(await reader.calls.isEmpty)
        #expect(monitor.running.isEmpty)
        #expect(monitor.lastWrite == nil)
    }

    @Test("The store follows enabled accounts, including an added account")
    @MainActor
    func storeSelection() async {
        let reader = Reader()
        let monitor = AgentActivityMonitor { await reader.read($0) }
        let extra = ExtraAccount(provider: .codex, slot: "test", label: "Test")
        let settings = AppSettings(
            enabledAccounts: [Provider.claudeCode.rawValue, Provider.deepSeek.rawValue],
            extraAccounts: [extra], readsTokenSpend: false
        )
        let store = UsageStore(settings: settings, activity: monitor)
        defer { monitor.stop() }

        store.updateActivityMonitor()
        await monitor.sample()?.value
        #expect(monitor.running == [.claudeCode])

        // Updating an unrelated setting must not restart the monitor.
        store.updateActivityMonitor()
        #expect(Set(await reader.calls) == [[.claudeCode]])
        #expect(monitor.running == [.claudeCode])

        settings.enabledAccounts = [extra.id]
        store.updateActivityMonitor()
        #expect(monitor.running.isEmpty)
        #expect(monitor.lastWrite == nil)
        #expect(monitor.finishedAt.isEmpty)
        await monitor.sample()?.value
        #expect(monitor.running == [.codex])
        #expect(Set(await reader.calls) == [[.claudeCode], [.codex]])

        settings.enabledAccounts = [Provider.deepSeek.rawValue]
        store.updateActivityMonitor()
        #expect(monitor.sample() == nil)
        #expect(monitor.running.isEmpty)
        #expect(monitor.lastWrite == nil)
        #expect(monitor.finishedAt.isEmpty)
    }

    @Test("Hiding the panel stops activity and reopening starts a new observation")
    @MainActor
    func panelVisibility() async {
        let reader = Reader()
        let monitor = AgentActivityMonitor { await reader.read($0) }
        let settings = AppSettings(isPanelVisible: false, enabledAccounts: [Provider.codex.rawValue])
        let store = UsageStore(settings: settings, activity: monitor)
        defer { monitor.stop() }

        store.updateActivityMonitor()
        #expect(monitor.sample() == nil)
        settings.isPanelVisible = true
        store.updateActivityMonitor()
        await monitor.sample()?.value
        #expect(monitor.running == [.codex])

        await reader.finishWorking()
        await monitor.sample()?.value
        #expect(monitor.finishedAt[.codex] != nil)
        #expect(monitor.lastWrite == Self.now)

        settings.isPanelVisible = false
        store.updateActivityMonitor()
        #expect(monitor.sample() == nil)
        #expect(monitor.lastWrite == nil)
        #expect(monitor.finishedAt.isEmpty)
        settings.isPanelVisible = true
        store.updateActivityMonitor()
        await monitor.sample()?.value
        #expect(monitor.running.isEmpty)
        #expect(monitor.finishedAt.isEmpty)
    }

    /// Deliberately returns even after cancellation, like a file read that was
    /// already in progress. No sleeps: the test decides when each scan ends.
    private actor HeldRead {
        private var result: CheckedContinuation<[Provider: AgentActivity.State], Never>?
        private var started: CheckedContinuation<Void, Never>?
        private var completed: [Provider: AgentActivity.State]?
        private(set) var wasCancelled = false

        func read() async -> [Provider: AgentActivity.State] {
            if let completed { return completed }
            let states = await withCheckedContinuation { continuation in
                result = continuation
                started?.resume()
                started = nil
            }
            wasCancelled = Task.isCancelled
            return states
        }

        func waitUntilStarted() async {
            if result != nil { return }
            await withCheckedContinuation { started = $0 }
        }

        func finish(_ states: [Provider: AgentActivity.State]) {
            completed = states
            result?.resume(returning: states)
            result = nil
        }
    }

    @Test("Changing selection cancels the old scan without blocking or overwriting the new one")
    @MainActor
    func selectionDuringScan() async {
        let old = HeldRead()
        let new = HeldRead()
        let monitor = AgentActivityMonitor { providers in
            if providers == [.claudeCode] { return await old.read() }
            return await new.read()
        }
        defer { monitor.stop() }
        monitor.start(providers: [.claudeCode])
        let oldScan = monitor.sample()
        await old.waitUntilStarted()

        monitor.start(providers: [.codex])
        let newScan = monitor.sample()
        await new.waitUntilStarted()
        await old.finish([.claudeCode: .init(lastWrite: Self.now, isWorking: true)])
        await oldScan?.value
        #expect(await old.wasCancelled)
        #expect(monitor.running.isEmpty)
        #expect(monitor.lastWrite == nil)
        #expect(monitor.finishedAt.isEmpty)
        // The old completion must not clear the new scan's handle.
        #expect(monitor.sample() == newScan)

        await new.finish([.codex: .init(lastWrite: Self.now, isWorking: true)])
        await newScan?.value
        #expect(monitor.running == [.codex])
        #expect(monitor.lastWrite == Self.now)
        #expect(monitor.finishedAt.isEmpty)
    }

    @Test("Stopping discards a late result and does not record a finished turn")
    @MainActor
    func stopDuringScan() async {
        let reader = HeldRead()
        let monitor = AgentActivityMonitor { _ in await reader.read() }
        monitor.start(providers: [.codex])
        let scan = monitor.sample()
        await reader.waitUntilStarted()
        monitor.stop()
        await reader.finish([.codex: .init(lastWrite: Self.now, isWorking: true)])
        await scan?.value
        #expect(await reader.wasCancelled)
        #expect(monitor.sample() == nil)
        #expect(monitor.running.isEmpty)
        #expect(monitor.lastWrite == nil)
        #expect(monitor.finishedAt.isEmpty)
    }

    // MARK: - Discovery between walks

    /// One Codex record at `at`, with the file's modification date set to match.
    private static func codex(_ type: String, at: Date, to file: URL, appending: Bool = false) throws {
        let line = ["timestamp": ISO8601DateFormatter().string(from: at), "payload": ["type": type]] as [String: Any]
        let previous = appending ? (try? String(contentsOf: file, encoding: .utf8)) ?? "" : ""
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        let data = try JSONSerialization.data(withJSONObject: line)
        try Data((previous + String(decoding: data, as: UTF8.self) + "\n").utf8).write(to: file)
        try FileManager.default.setAttributes([.modificationDate: at], ofItemAtPath: file.path)
    }

    @Test("A watched discovery walks once while nothing is written")
    func quietDiscoveryWalksOnce() throws {
        let home = try EditorTestSupport.temporary("activity-quiet")
        defer { try? FileManager.default.removeItem(at: home) }
        try Self.codex("task_complete", at: Self.now.addingTimeInterval(-3 * 86_400),
                       to: home.appending(path: ".codex/sessions/old.jsonl"))
        var cache = AgentActivity.Cache()
        var discovery = AgentActivity.Discovery(watching: true)
        for sample in 0..<10 {
            _ = AgentActivity.states(for: [.codex], now: Self.now.addingTimeInterval(Double(sample) * 2),
                                     home: home, cache: &cache, discovery: &discovery)
        }
        #expect(discovery.walks == 1)
    }

    @Test("Written paths are read without a walk: a resumed session, a new folder, an older file deleted")
    func writtenPathsWithoutWalk() throws {
        let home = try EditorTestSupport.temporary("activity-events")
        defer { try? FileManager.default.removeItem(at: home) }
        let old = home.appending(path: ".codex/sessions/old.jsonl")
        try Self.codex("task_complete", at: Self.now.addingTimeInterval(-3 * 86_400), to: old)
        var cache = AgentActivity.Cache()
        var discovery = AgentActivity.Discovery(watching: true)
        func state(_ elapsed: TimeInterval, written: [URL] = []) -> AgentActivity.State? {
            discovery.receive(.init(paths: Set(written.map(\.path))))
            return AgentActivity.states(for: [.codex], now: Self.now.addingTimeInterval(elapsed),
                                        home: home, cache: &cache, discovery: &discovery)[.codex]
        }
        #expect(state(0)?.isWorking == false)

        try Self.codex("task_started", at: Self.now.addingTimeInterval(10), to: old, appending: true)
        #expect(state(10, written: [old])?.isWorking == true, "A days-old session resumed in place")
        try Self.codex("task_complete", at: Self.now.addingTimeInterval(20), to: old, appending: true)
        #expect(state(20, written: [old])?.isWorking == false)

        let fresh = home.appending(path: ".codex/sessions/2026/11/28/fresh.jsonl")
        try Self.codex("function_call", at: Self.now.addingTimeInterval(30), to: fresh)
        #expect(state(30, written: [fresh])?.isWorking == true, "A session in a folder that did not exist at the walk")

        try FileManager.default.removeItem(at: old)
        #expect(state(30.5, written: [old])?.isWorking == true, "An older file going away")
        #expect(discovery.walks == 1)

        // The newest file going away is the one case that walks: the next
        // newest may be a file no event mentions.
        try FileManager.default.removeItem(at: fresh)
        #expect(state(31, written: [fresh])?.isWorking == false)
        #expect(discovery.walks == 2)
    }

    @Test("Dropped events and the periodic resync fall back to a walk")
    func fallbackWalks() throws {
        let home = try EditorTestSupport.temporary("activity-resync")
        defer { try? FileManager.default.removeItem(at: home) }
        try Self.codex("task_complete", at: Self.now.addingTimeInterval(-3 * 86_400),
                       to: home.appending(path: ".codex/sessions/old.jsonl"))
        var cache = AgentActivity.Cache()
        var discovery = AgentActivity.Discovery(watching: true)
        func state(_ elapsed: TimeInterval) -> AgentActivity.State? {
            AgentActivity.states(for: [.codex], now: Self.now.addingTimeInterval(elapsed),
                                 home: home, cache: &cache, discovery: &discovery)[.codex]
        }
        _ = state(0)
        discovery.receive(.init(needsWalk: true))
        _ = state(2)
        #expect(discovery.walks == 2)

        // Written with no event at all: only the resync can find it.
        let unseen = home.appending(path: ".codex/sessions/unseen.jsonl")
        try Self.codex("function_call", at: Self.now.addingTimeInterval(4), to: unseen)
        #expect(state(4)?.isWorking == false)
        try Self.codex("function_call", at: Self.now.addingTimeInterval(2 + AgentActivity.Discovery.resyncAfter),
                       to: unseen)
        #expect(state(2 + AgentActivity.Discovery.resyncAfter)?.isWorking == true)
        #expect(discovery.walks == 3)
    }

    @Test("An event path spelled through the real path replaces the walked file, not a second copy")
    func eventPathSpelling() throws {
        // The temporary directory is `/var/…`; FSEvents reports `/private/var/…`.
        let home = try EditorTestSupport.temporary("activity-spelling")
        defer { try? FileManager.default.removeItem(at: home) }
        let file = home.appending(path: ".codex/sessions/one.jsonl")
        try Self.codex("task_started", at: Self.now, to: file)
        var cache = AgentActivity.Cache()
        var discovery = AgentActivity.Discovery(watching: true)
        #expect(AgentActivity.states(for: [.codex], now: Self.now, home: home,
                                     cache: &cache, discovery: &discovery)[.codex]?.isWorking == true)

        try Self.codex("task_complete", at: Self.now.addingTimeInterval(5), to: file, appending: true)
        let real = file.resolvingSymlinksInPath().path.hasPrefix("/private")
            ? file.resolvingSymlinksInPath().path
            : "/private" + file.resolvingSymlinksInPath().path
        #expect(real != file.path)
        discovery.receive(.init(paths: [real]))
        #expect(AgentActivity.states(for: [.codex], now: Self.now.addingTimeInterval(5), home: home,
                                     cache: &cache, discovery: &discovery)[.codex]?.isWorking == false)
        #expect(discovery.walks == 1)
    }

    /// The state a fresh walk gives, to compare a watched discovery against.
    private static func walked(_ provider: Provider, at elapsed: TimeInterval, home: URL) -> AgentActivity.State? {
        AgentActivity.states(for: [provider], now: now.addingTimeInterval(elapsed), home: home)[provider]
    }

    @Test("The newest file going back in time walks, so lastWrite matches a fresh walk")
    func newestMovingBack() throws {
        let home = try EditorTestSupport.temporary("activity-backwards")
        defer { try? FileManager.default.removeItem(at: home) }
        let a = home.appending(path: ".codex/sessions/a.jsonl")
        let b = home.appending(path: ".codex/sessions/b.jsonl")
        try Self.codex("task_complete", at: Self.now.addingTimeInterval(-60), to: b)
        try Self.codex("task_complete", at: Self.now, to: a)
        var cache = AgentActivity.Cache()
        var discovery = AgentActivity.Discovery(watching: true)
        _ = AgentActivity.states(for: [.codex], now: Self.now, home: home, cache: &cache, discovery: &discovery)

        // Restored with an older date: B is now the newest.
        try FileManager.default.setAttributes([.modificationDate: Self.now.addingTimeInterval(-600)],
                                              ofItemAtPath: a.path)
        discovery.receive(.init(paths: [a.path]))
        let state = AgentActivity.states(for: [.codex], now: Self.now.addingTimeInterval(2), home: home,
                                         cache: &cache, discovery: &discovery)[.codex]
        #expect(state?.lastWrite == Self.walked(.codex, at: 2, home: home)?.lastWrite)
        #expect(state?.lastWrite == Self.now.addingTimeInterval(-60))
        #expect(discovery.walks == 2)
    }

    @Test("Events for files the walk skips change nothing: a package's contents, the hidden flag")
    func eventsFollowTheWalksRules() throws {
        let home = try EditorTestSupport.temporary("activity-skipped")
        defer { try? FileManager.default.removeItem(at: home) }
        let sessions = home.appending(path: ".codex/sessions")
        try Self.codex("task_complete", at: Self.now.addingTimeInterval(-86_400), to: sessions.appending(path: "old.jsonl"))
        var cache = AgentActivity.Cache()
        var discovery = AgentActivity.Discovery(watching: true)
        _ = AgentActivity.states(for: [.codex], now: Self.now, home: home, cache: &cache, discovery: &discovery)

        let packaged = sessions.appending(path: "Tool.app/Contents/p.jsonl")
        try Self.codex("function_call", at: Self.now.addingTimeInterval(2), to: packaged)
        var flagged = sessions.appending(path: "flagged.jsonl")
        try Self.codex("function_call", at: Self.now.addingTimeInterval(2), to: flagged)
        var hidden = URLResourceValues()
        hidden.isHidden = true
        try flagged.setResourceValues(hidden)
        #expect(Self.walked(.codex, at: 2, home: home)?.isWorking == false)

        discovery.receive(.init(paths: [packaged.path, flagged.path]))
        let state = AgentActivity.states(for: [.codex], now: Self.now.addingTimeInterval(2), home: home,
                                         cache: &cache, discovery: &discovery)[.codex]
        #expect(state?.isWorking == false)
        #expect(state?.lastWrite == Self.walked(.codex, at: 2, home: home)?.lastWrite)
        #expect(discovery.walks == 1)
    }

    @Test("A root that is itself a symbolic link is ignored by events, as by the walk")
    func linkedRoot() throws {
        let home = try EditorTestSupport.temporary("activity-linked")
        defer { try? FileManager.default.removeItem(at: home) }
        let elsewhere = home.appending(path: "elsewhere")
        try FileManager.default.createDirectory(at: elsewhere, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: home.appending(path: ".codex"), withIntermediateDirectories: true)
        try FileManager.default.createSymbolicLink(at: home.appending(path: ".codex/sessions"),
                                                   withDestinationURL: elsewhere)
        var cache = AgentActivity.Cache()
        var discovery = AgentActivity.Discovery(watching: true)
        _ = AgentActivity.states(for: [.codex], now: Self.now, home: home, cache: &cache, discovery: &discovery)

        let file = elsewhere.appending(path: "one.jsonl")
        try Self.codex("function_call", at: Self.now.addingTimeInterval(2), to: file)
        discovery.receive(.init(paths: [file.resolvingSymlinksInPath().path, "/private" + file.resolvingSymlinksInPath().path]))
        let state = AgentActivity.states(for: [.codex], now: Self.now.addingTimeInterval(2), home: home,
                                         cache: &cache, discovery: &discovery)[.codex]
        #expect(state?.isWorking == Self.walked(.codex, at: 2, home: home)?.isWorking)
        #expect(state?.isWorking == false)
    }

    @Test("Switching ZCode's storefront moves its log to the other provider on the next sample")
    func zcodeStorefrontSwitch() throws {
        let home = try EditorTestSupport.temporary("activity-zcode-switch")
        defer { try? FileManager.default.removeItem(at: home) }
        let config = home.appending(path: ".zcode/cli/config.json")
        let log = home.appending(path: ".zcode/cli/log/zcode-2026-09-22.jsonl")
        try FileManager.default.createDirectory(at: config.deletingLastPathComponent(), withIntermediateDirectories: true)
        func storefront(_ base: String) throws {
            try Data(#"{"model":{"main":"p/GLM-5.3"},"provider":{"p":{"options":{"baseURL":"\#(base)"}}}}"#.utf8)
                .write(to: config)
        }
        try storefront("https://open.bigmodel.cn/api/anthropic")
        try EditorTestSupport.jsonLines([
            ["event": "turn.started", "timestamp": ISO8601DateFormatter().string(from: Self.now), "turnId": "turn-a"],
        ], to: log)
        try FileManager.default.setAttributes([.modificationDate: Self.now], ofItemAtPath: log.path)
        var cache = AgentActivity.Cache()
        var discovery = AgentActivity.Discovery(watching: true)
        var states = AgentActivity.states(for: [.glmCoding, .zai], now: Self.now, home: home,
                                          cache: &cache, discovery: &discovery)
        #expect(states[.glmCoding]?.isWorking == true)
        #expect(states[.zai]?.isWorking == false)

        // No log written and no event: only the roots changed hands.
        try storefront("https://api.z.ai/api/anthropic")
        states = AgentActivity.states(for: [.glmCoding, .zai], now: Self.now.addingTimeInterval(2), home: home,
                                      cache: &cache, discovery: &discovery)
        #expect(states[.zai]?.isWorking == true)
        #expect(states[.glmCoding]?.isWorking == false)
    }

    @Test("FSEvents flags: lost events and a folder moved in ask for a walk, the rest are paths")
    func eventFlags() {
        let lost = [kFSEventStreamEventFlagMustScanSubDirs, kFSEventStreamEventFlagUserDropped,
                    kFSEventStreamEventFlagKernelDropped, kFSEventStreamEventFlagRootChanged]
        for flag in lost {
            #expect(TranscriptEvents.batch(paths: ["/a"], flags: [FSEventStreamEventFlags(flag)])
                == .init(needsWalk: true))
        }
        let folder = FSEventStreamEventFlags(kFSEventStreamEventFlagItemIsDir | kFSEventStreamEventFlagItemRenamed)
        #expect(TranscriptEvents.batch(paths: ["/d"], flags: [folder]) == .init(needsWalk: true))
        let file = FSEventStreamEventFlags(kFSEventStreamEventFlagItemIsFile | kFSEventStreamEventFlagItemRenamed)
        let modified = FSEventStreamEventFlags(kFSEventStreamEventFlagItemIsFile | kFSEventStreamEventFlagItemModified)
        let created = FSEventStreamEventFlags(kFSEventStreamEventFlagItemIsDir | kFSEventStreamEventFlagItemCreated)
        #expect(TranscriptEvents.batch(paths: ["/f", "/g", "/h"], flags: [file, modified, created])
            == .init(paths: ["/f", "/g", "/h"]))
    }

    @Test("A stream that fails to start is released once and leaves no stream behind")
    func streamStartFailure() throws {
        let root = try EditorTestSupport.temporary("activity-start")
        defer { try? FileManager.default.removeItem(at: root) }
        // A second release of the same stream crashes; repeat to make that certain.
        for _ in 0..<50 {
            #expect(TranscriptEvents(roots: [root.path], start: { _ in false }) == nil)
        }
        #expect(TranscriptEvents(roots: [root.path]) != nil)
    }

    @Test("A read the monitor already stopped opens no stream; a stop older than the next read keeps it")
    func readerOrdersStopsAndReads() async throws {
        let home = try EditorTestSupport.temporary("activity-reader")
        defer { try? FileManager.default.removeItem(at: home) }
        try FileManager.default.createDirectory(at: home.appending(path: ".codex/sessions"),
                                                withIntermediateDirectories: true)

        // Hiding: the stop for generation 0 reaches the reader before that
        // generation's cancelled read.
        let hidden = AgentActivity.Reader(home: home)
        await hidden.stop(generation: 0)
        _ = await hidden.states(for: [.codex], generation: 0)
        #expect(await hidden.isWatching == false)

        // Showing again: generation 1's read arrives before generation 0's stop.
        let shown = AgentActivity.Reader(home: home)
        _ = await shown.states(for: [.codex], generation: 1)
        await shown.stop(generation: 0)
        #expect(await shown.isWatching == true)

        // A plain hide still stops it.
        await shown.stop(generation: 1)
        #expect(await shown.isWatching == false)
    }

    @Test("Through the monitor, hiding stops the watcher and showing again starts it")
    @MainActor
    func monitorDrivesTheWatcher() async throws {
        let home = try EditorTestSupport.temporary("activity-monitor-watch")
        defer { try? FileManager.default.removeItem(at: home) }
        try FileManager.default.createDirectory(at: home.appending(path: ".codex/sessions"),
                                                withIntermediateDirectories: true)
        let reader = AgentActivity.Reader(home: home)
        let monitor = AgentActivityMonitor(reader: reader)
        // The stop is a task of its own; give it time to land in either order.
        func settle() async throws { try await Task.sleep(for: .milliseconds(100)) }

        monitor.start(providers: [.codex])
        await monitor.sample()?.value
        try await settle()
        #expect(await reader.isWatching)

        monitor.stop()
        try await settle()
        #expect(await reader.isWatching == false)

        monitor.start(providers: [.codex])
        await monitor.sample()?.value
        try await settle()
        #expect(await reader.isWatching)
        monitor.stop()
    }
}
