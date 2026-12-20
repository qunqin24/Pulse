// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import os

/// Sends one "hi" through a provider's own command-line tool, so a usage
/// window that only starts counting at the first message starts now.
///
/// **Why this exists.** Claude Code's five-hour window and Codex's windows
/// start at the first message after a reset, not at the reset; someone back
/// three hours later waits out a full fresh window. `WindowPrimer` decides
/// when; this only sends.
///
/// **The cheapest thing that counts, and nothing kept**: smallest model, no
/// tools, MCP servers, hooks or settings, an empty folder of Pulse's own, and
/// no saved session, so no transcript, no history entry, and Pulse's spend
/// figures never see it. Each tool uses its own login.
enum WindowStarter {
    static let prompt = "hi"

    enum Outcome: String, Equatable, Sendable {
        case sent
        case toolMissing
        case failed
        case timedOut
    }

    /// Empty and Pulse's own, so no project's settings are picked up.
    static var folder: URL { PulseStorage.directory.appending(path: "Window starter") }

    /// A tool stuck on an unanswered prompt must not hold anything up longer.
    static let deadline: TimeInterval = 120

    /// `--setting-sources project` loads only the empty folder's settings (none),
    /// so the user's hooks (sounds, notifications, Pulse's status line) do not run.
    static func claudeArguments() -> [String] {
        [
            "-p", prompt,
            "--model", "haiku",
            "--no-session-persistence",
            "--tools", "",
            "--strict-mcp-config",
            "--setting-sources", "project",
        ]
    }

    /// With `model` when one cheaper than the default was found (`cheapestCodexModel`).
    static func codexArguments(model: String?, folder: URL) -> [String] {
        var arguments = [
            "exec",
            "--ephemeral",
            "--skip-git-repo-check",
            "-s", "read-only",
            "-C", folder.path,
            "-c", "model_reasoning_effort=\"low\"",
        ]
        if let model { arguments += ["-m", model] }
        return arguments + [prompt]
    }

    /// One named Luna (the fast tier at the time of writing), else one described
    /// as fast, efficient or mini; nil keeps the default. Read from the list each
    /// time because OpenAI renames these.
    static func cheapestCodexModel(in reply: Data) -> String? {
        guard let root = try? JSONSerialization.jsonObject(with: reply) as? [String: Any],
              let models = (root["data"] as? [[String: Any]]) ?? ((root["result"] as? [String: Any])?["data"] as? [[String: Any]])
        else { return nil }
        let offered = models.filter { ($0["hidden"] as? Bool) != true }
        func id(_ model: [String: Any]) -> String? { (model["id"] as? String) ?? (model["model"] as? String) }
        if let luna = offered.first(where: { id($0)?.lowercased().contains("luna") == true }) {
            return id(luna)
        }
        let light = offered.first { model in
            let words = ((model["description"] as? String) ?? "").lowercased() + " " + (id(model) ?? "").lowercased()
            return ["fast", "efficient", "mini"].contains(where: words.contains)
        }
        return light.flatMap(id)
    }

    /// Nil means authorization ended before the send, so there is no attempt
    /// to record. A CLI already started may have sent even if we cancel now.
    static func start(_ provider: Provider, hours: PrimerHours) async -> Outcome? {
        guard !Task.isCancelled, hours.contains(Date()) else { return nil }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        switch provider {
        case .claudeCode:
            let home = NSHomeDirectory()
            guard let claude = CommandLocator.locate("claude", extra: ["\(home)/.claude/local/claude"]) else {
                return .toolMissing
            }
            guard let outcome = await run(claude, claudeArguments(), hours: hours) else { return nil }
            removeEmptyClaudeProject(home: home)
            return outcome
        case .codex:
            guard let codex = CodexAppServer.locateCodex() else { return .toolMissing }
            let server = CodexAppServer(executable: codex)
            let model = (try? await server.models()).flatMap(cheapestCodexModel(in:))
            await server.shutDown()
            return await run(codex, codexArguments(model: model, folder: folder), hours: hours)
        default:
            return .failed
        }
    }

    /// The path with everything but letters and digits turned into dashes.
    static func claudeProjectFolder(for directory: URL, home: String) -> URL {
        let name = String(directory.path.map { $0.isASCII && ($0.isLetter || $0.isNumber) ? $0 : "-" })
        return URL(fileURLWithPath: home).appending(path: ".claude/projects").appending(path: name)
    }

    /// Claude Code makes a project folder even when told not to keep the
    /// session, listed beside the user's real ones. Removed only when it holds
    /// no file.
    private static func removeEmptyClaudeProject(home: String) {
        let project = claudeProjectFolder(for: folder, home: home)
        let fileManager = FileManager.default
        guard let walker = fileManager.enumerator(at: project, includingPropertiesForKeys: [.isRegularFileKey]) else { return }
        for case let item as URL in walker
        where (try? item.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true {
            return
        }
        try? fileManager.removeItem(at: project)
    }

    private static func run(_ binary: URL, _ arguments: [String], hours: PrimerHours) async -> Outcome? {
        // Looking up the Codex model can suspend across a switch change.
        guard !Task.isCancelled, hours.contains(Date()) else { return nil }
        let revoked = OSAllocatedUnfairLock(initialState: false)
        let result = await withTaskCancellationHandler {
            await BoundedProcess.run(
                binary,
                arguments,
                environment: BoundedProcess.environment(leading: binary, over: BoundedProcess.inheritedEnvironment),
                currentDirectory: folder,
                deadline: deadline,
                outputCeiling: 64 * 1024,
                mayStart: { hours.contains(Date()) && !revoked.withLock { $0 } }
            )
        } onCancel: {
            revoked.withLock { $0 = true }
        }
        switch result {
        case .success: return .sent
        case .failure(.couldNotStart): return Task.isCancelled || !hours.contains(Date()) ? nil : .toolMissing
        case .failure(.timedOut): return .timedOut
        case .failure(.exited): return .failed
        }
    }
}
