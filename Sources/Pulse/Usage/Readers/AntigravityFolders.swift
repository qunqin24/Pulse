// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

/// ACP hosts choose their own --gemini-dir and --app-data-dir. Probe only
/// known layouts. No process arguments, login files or host settings.
enum AntigravityFolders {
    private static func children(_ directory: URL) -> [URL] {
        (try? FileManager.default.contentsOfDirectory(
            at: directory, includingPropertiesForKeys: nil, options: .skipsHiddenFiles
        )) ?? []
    }

    private static func hasConversations(_ directory: URL) -> Bool {
        DatabaseReaderSupport.isDirectory(directory.appending(path: "conversations"))
    }

    /// A direct profile wins. Otherwise enumerate just one layer. Paperclip
    /// gives each session a fixed provider subpath beneath its acpx namespace.
    static func profiles(under folder: URL) -> [URL] {
        if hasConversations(folder) { return [folder] }
        var found: [URL] = []
        for slot in children(folder) {
            guard !Task.isCancelled else { return [] }
            if hasConversations(slot) {
                found.append(slot)
            } else if folder.lastPathComponent == "acpx" {
                let profile = slot.appending(path: "antigravity-home/antigravity-acp")
                if hasConversations(profile) { found.append(profile) }
            }
        }
        return found
    }

    static func discover(home: URL, root: URL, environment: [String: String]) -> [URL] {
        let support = DatabaseReaderSupport.applicationSupport(home: home)
        func configured(_ key: String) -> URL? {
            guard let path = DatabaseReaderSupport.environment(key, environment) else { return nil }
            if path.hasPrefix("~/") { return home.appending(path: String(path.dropFirst(2))) }
            return path.hasPrefix("/") ? DatabaseReaderSupport.directory(path) : nil
        }

        // The standalone ACP server has a Gemini home independent of the CLI.
        var directories = [root.appending(path: "antigravity-acp")]
        let gemini = configured("GEMINI_HOME") ?? home.appending(path: ".gemini")
        if gemini.path != root.path { directories.append(gemini.appending(path: "antigravity-acp")) }

        let clawHome = configured("OPENCLAW_HOME") ?? home
        let profile = environment["OPENCLAW_PROFILE"]?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let named = profile.lowercased() != "default"
            && profile.range(of: "^[A-Za-z0-9][A-Za-z0-9_-]{0,63}$", options: .regularExpression) != nil
        let claw = configured("OPENCLAW_STATE_DIR")
            ?? clawHome.appending(path: named ? ".openclaw-\(profile)" : ".openclaw")
        directories.append(claw.appending(path: "acpx/agy-contained/gemini/antigravity-cli"))

        let trilium = configured("TRILIUM_DATA_DIR").map { [$0] }
            ?? [home.appending(path: "trilium-data"), support.appending(path: "trilium-data")]
        directories += trilium.map { $0.appending(path: "antigravity-agent/home/antigravity-acp") }

        // T3 Code keys each profile by the SHA-256 of its provider instance id.
        let t3 = configured("T3CODE_HOME") ?? home.appending(path: ".t3")
        for state in ["userdata", "dev"] {
            for profile in children(t3.appending(path: "\(state)/providers/antigravity")) {
                let key = profile.lastPathComponent
                guard key.count == 64, key.allSatisfy(\.isHexDigit) else { continue }
                directories.append(profile.appending(path: "antigravity-acp"))
            }
        }

        var parents = [support.appending(path: "orca/agy-sessions")]
        if let runner = configured("PAPERCLIP_RUNNER_HARNESS_STATE_DIR") {
            parents.append(runner.appending(path: "acpx"))
        }
        parents += children(CapturedUsageReaders.importRoot(home: home, client: "antigravity-cli"))
        parents += (try? AntigravityFolderStore.load(home: home)) ?? []
        var visited: Set<String> = []
        var found = directories.filter(hasConversations)
        for parent in parents {
            guard !Task.isCancelled else { return [] }
            let resolved = parent.resolvingSymlinksInPath()
            guard visited.insert(resolved.path).inserted else { continue }
            found += profiles(under: resolved)
        }
        return found.sorted { $0.path < $1.path }
    }
}

/// Settings edits only Pulse's own list. Removing a path never touches the
/// selected directory or the user's independently maintained import links.
actor AntigravityFolderStore {
    static let shared = AntigravityFolderStore(home: FileManager.default.homeDirectoryForCurrentUser)
    private let home: URL
    init(home: URL) { self.home = home }

    enum Failure: Error { case noProfiles, duplicate }
    enum Change { case add(URL), remove(URL) }

    private static func file(home: URL) -> URL {
        DatabaseReaderSupport.applicationSupport(home: home).appending(path: "Pulse/antigravity-folders.json")
    }

    static func load(home: URL) throws -> [URL] {
        let url = file(home: home)
        guard FileManager.default.fileExists(atPath: url.path) else { return [] }
        let paths = try JSONDecoder().decode([String].self, from: Data(contentsOf: url))
        return paths.filter { $0.hasPrefix("/") }.map(DatabaseReaderSupport.directory)
    }

    func folders(_ change: Change? = nil) throws -> [URL] {
        var folders = try Self.load(home: home)
        guard let change else { return folders }
        switch change {
        case .add(let selected):
            var folder = selected.standardizedFileURL.resolvingSymlinksInPath()
            if folder.lastPathComponent == "conversations" { folder.deleteLastPathComponent() }
            guard !folders.contains(where: { $0.path == folder.path }) else { throw Failure.duplicate }
            guard !AntigravityFolders.profiles(under: folder).isEmpty else { throw Failure.noProfiles }
            folders.append(folder)
        case .remove(let folder):
            folders.removeAll { $0.path == folder.path }
        }
        let file = Self.file(home: home)
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONEncoder().encode(folders.map(\.path)).write(to: file, options: .atomic)
        return folders
    }
}
