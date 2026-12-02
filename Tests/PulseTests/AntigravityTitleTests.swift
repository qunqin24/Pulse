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

    @Test("The list's title, then the annotation's, then a subagent's parent and name")
    func titles() throws {
        let root = try Self.folder()
        defer { try? FileManager.default.removeItem(at: root) }
        Self.summaries(at: root, [
            ("main", "整理白皮书", "", ""),
            ("noted", "", "", ""),
            ("child", "", "main", "white_data_writer"),
            ("orphan", "", "gone", "writer"),
        ])
        try #"title:"From \"notes\""  last_user_view_time:{seconds:1}"#
            .write(to: root.appending(path: "annotations/noted.pbtxt"), atomically: true, encoding: .utf8)
        try #"title:"\346\225\264\347\220\206"  last_user_view_time:{seconds:1}"#
            .write(to: root.appending(path: "annotations/only-here.pbtxt"), atomically: true, encoding: .utf8)

        let titles = AntigravityCLIReader.titles(beside: root.appending(path: "conversations"))
        #expect(titles["main"] == "整理白皮书")
        #expect(titles["noted"] == #"From "notes""#)
        #expect(titles["child"] == "整理白皮书 · white_data_writer")
        #expect(titles["orphan"] == nil, "no title is better than a made-up one")
        #expect(titles["only-here"] == "整理", "octal-escaped UTF-8 is decoded")
    }

    @Test("No summaries and no annotations is no titles")
    func nothingBeside() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        #expect(AntigravityCLIReader.titles(beside: root.appending(path: "conversations")).isEmpty)
        #expect(AntigravityCLIReader.annotationTitle("seconds:1") == nil)
        #expect(AntigravityCLIReader.annotationTitle(#"title:"unterminated"#) == nil)
    }
}
