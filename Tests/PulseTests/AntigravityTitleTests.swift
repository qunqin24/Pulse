import Foundation
import SQLite3
import Testing
@testable import Pulse

/// Antigravity's conversations are listed by their own titles, which live
/// beside `conversations/` rather than in each conversation's database.
@Suite("Antigravity conversation titles")
struct AntigravityTitleTests {
    private static func folder() throws -> URL {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root.appending(path: "conversations"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: root.appending(path: "annotations"), withIntermediateDirectories: true)
        return root
    }

    private static func summaries(at root: URL, _ rows: [(String, String, String, String)]) {
        var handle: OpaquePointer?
        #expect(sqlite3_open(root.appending(path: "conversation_summaries.db").path, &handle) == SQLITE_OK)
        defer { sqlite3_close(handle) }
        var statements = ["""
            CREATE TABLE conversation_summaries (conversation_id text, title text NOT NULL DEFAULT "",
            parent_conversation_id text NOT NULL DEFAULT "", agent_name text NOT NULL DEFAULT "",
            PRIMARY KEY (conversation_id));
            """]
        for (id, title, parent, agent) in rows {
            statements.append("INSERT INTO conversation_summaries VALUES ('\(id)', '\(title)', '\(parent)', '\(agent)');")
        }
        for statement in statements {
            #expect(sqlite3_exec(handle, statement, nil, nil, nil) == SQLITE_OK, "\(statement)")
        }
    }

    @Test("The list's title, then the annotation's; a subagent is folded into its top conversation")
    func titles() throws {
        let root = try Self.folder()
        defer { try? FileManager.default.removeItem(at: root) }
        Self.summaries(at: root, [
            ("main", "整理白皮书", "", ""),
            ("noted", "", "", ""),
            ("child", "", "main", "white_data_writer"),
            ("grandchild", "", "child", "helper"),
            ("orphan", "", "gone", "writer"),
            ("loop-a", "", "loop-b", ""),
            ("loop-b", "", "loop-a", ""),
        ])
        try #"title:"From \"notes\""  last_user_view_time:{seconds:1}"#
            .write(to: root.appending(path: "annotations/noted.pbtxt"), atomically: true, encoding: .utf8)
        try #"title:"\346\225\264\347\220\206"  last_user_view_time:{seconds:1}"#
            .write(to: root.appending(path: "annotations/only-here.pbtxt"), atomically: true, encoding: .utf8)

        let conversations = AntigravityCLIReader.conversations(beside: root.appending(path: "conversations"))
        let titles = conversations.titles
        #expect(titles["main"] == "整理白皮书")
        #expect(titles["noted"] == #"From "notes""#)
        #expect(titles["only-here"] == "整理", "octal-escaped UTF-8 is decoded")

        // Subagents count in the task they were opened for, under its title.
        #expect(conversations.session(of: "child") == "main")
        #expect(conversations.session(of: "grandchild") == "main")
        #expect(titles[conversations.session(of: "grandchild")] == "整理白皮书")
        // A parent the list does not know leaves the subagent its own row.
        #expect(conversations.session(of: "orphan") == "orphan")
        #expect(titles["orphan"] == nil, "no title is better than a made-up one")
        // A loop ends rather than spins.
        #expect(["loop-a", "loop-b"].contains(conversations.session(of: "loop-a")))
    }

    @Test("No summaries and no annotations is no titles")
    func nothingBeside() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        #expect(AntigravityCLIReader.titles(beside: root.appending(path: "conversations")).isEmpty)
        #expect(AntigravityCLIReader.annotationTitle("seconds:1") == nil)
        #expect(AntigravityCLIReader.annotationTitle(#"title:"unterminated"#) == nil)
        #expect(AntigravityCLIReader.annotationTitle(#"title: "Spaced"  x:{}"#) == "Spaced")
    }
}

@Suite("Antigravity title sources")
struct AntigravityTitleSourceTests {
    @Test("A changed title moves the cache stamp; the list is never read as a conversation")
    func titleMovesStamp() throws {
        let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: home) }
        let client = home.appending(path: ".gemini/antigravity-cli")
        try FileManager.default.createDirectory(at: client.appending(path: "conversations"), withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: client.appending(path: "annotations"), withIntermediateDirectories: true)
        let roots = AntigravityCLIReader.inputs(client: "antigravity-cli", home: home, environment: [:])
            .filter { FileManager.default.fileExists(atPath: $0.path) }

        let before = AgentCache.sourceFingerprint(of: roots)
        try #"title:"New""#.write(to: client.appending(path: "annotations/x.pbtxt"), atomically: true, encoding: .utf8)
        #expect(AgentCache.sourceFingerprint(of: roots) != before)
        #expect(AntigravityCLIReader.records(roots: roots).isEmpty)
    }
}
