import Foundation
import Testing
@testable import Pulse

/// One ordered tape per scenario, shared across its reads. Never pass any
/// part of an invocation or reply to a failure diagnostic.
final class ParityProcesses: ProviderProcesses, @unchecked Sendable {
    private struct Script {
        let command: String
        let arguments: [String]
        let stdin: Data?
        let result: Result<Data, BoundedProcess.Failure>

        init(_ raw: ParityObject) throws {
            guard let name = raw["command"] as? String, !name.isEmpty, !name.contains("/"),
                  let args = raw["arguments"] as? [String] else { throw ParityFailure.input }
            command = name
            arguments = args.map(ParityData.expand)
            stdin = try ParityData.bytes(raw["stdin"])
            switch raw["error"] as? String {
            case "timedOut": result = .failure(.timedOut)
            case "failed": result = .failure(.couldNotStart)
            case nil:
                guard let code = raw["exitCode"] as? Int, let status = Int32(exactly: code) else { throw ParityFailure.input }
                if status == 0 {
                    result = .success(try ParityData.bytes(raw["stdout"]) ?? Data())
                } else {
                    let stderr = try ParityData.bytes(raw["stderr"]) ?? Data()
                    result = .failure(.exited(status: status, standardError: String(decoding: stderr, as: UTF8.self)))
                }
            default: throw ParityFailure.input
            }
        }
    }

    private let lock = NSLock()
    private var pending: ArraySlice<Script>
    private var sent: [ParityObject] = []
    private var failed = false
    private var rpc: Script?
    private var written = Data()
    private var replies: ArraySlice<Data> = []

    init(_ raw: [ParityObject]) throws {
        pending = try raw.map(Script.init)[...]
    }

    func find(_ name: String) -> URL? {
        lock.withLock {
            pending.contains { $0.command == name } ? URL(fileURLWithPath: "/virtual/bin/\(name)") : nil
        }
    }

    private func record(_ script: Script, stdin: Data?) {
        if script.stdin != stdin { failed = true }
        var row: ParityObject = ["command": script.command, "arguments": script.arguments, "stdin": NSNull()]
        if let stdin { row["stdin"] = ["text": String(decoding: stdin, as: UTF8.self)] }
        sent.append(row)
    }

    private func close() {
        if let rpc { record(rpc, stdin: written.isEmpty ? nil : written) }
        rpc = nil
        written = Data()
        replies = []
    }

    private func take(_ name: String, _ args: [String]) -> Script? {
        close()
        guard let next = pending.popFirst(), next.command == name, next.arguments == args else {
            failed = true
            return nil
        }
        return next
    }

    func run(_ name: String, _ arguments: [String], ceiling: Int) -> Result<Data, BoundedProcess.Failure> {
        lock.withLock {
            guard let script = take(name, arguments) else { return .failure(.couldNotStart) }
            record(script, stdin: nil)
            return script.result.map { Data($0.prefix(ceiling)) }.mapError { error in
                guard case .exited(let code, let message) = error else { return error }
                return .exited(status: code, standardError: String(bytes: message.utf8.prefix(ceiling), encoding: .utf8) ?? "")
            }
        }
    }

    func start(_ name: String, _ arguments: [String]) throws {
        try lock.withLock {
            guard let script = take(name, arguments) else { throw BoundedProcess.Failure.couldNotStart }
            rpc = script
            if case .failure(.couldNotStart) = script.result { throw BoundedProcess.Failure.couldNotStart }
            if case .success(let bytes) = script.result {
                replies = bytes.split(separator: 10, omittingEmptySubsequences: false).dropLast()
            }
        }
    }

    func write(_ message: Data, id: Int?) throws -> Data {
        try lock.withLock {
            guard let rpc else { failed = true; throw ParityFailure.input }
            written.append(try ParityData.json(JSONSerialization.jsonObject(with: message)))
            written.append(10)
            guard let id else { return Data() }
            if case .failure(let error) = rpc.result { throw error }
            while let line = replies.popFirst() {
                guard let reply = try? JSONSerialization.jsonObject(with: line) as? ParityObject,
                      reply["id"] as? Int == id else { continue }
                if let error = reply["error"] as? ParityObject {
                    let reason = error["message"] as? String ?? "unknown"
                    if rpc.command == "codex" { throw CodexAppServer.Failure.server(reason) }
                    throw KiroACPClient.Failure.server(reason)
                }
                return try ParityData.json(reply["result"] as? ParityObject ?? [:])
            }
            throw BoundedProcess.Failure.couldNotStart
        }
    }

    func finish(last: Bool) throws -> [ParityObject] {
        try lock.withLock {
            close()
            guard !failed else { throw ParityFailure.unexpected }
            guard !last || pending.isEmpty else { throw ParityFailure.missing }
            defer { sent = [] }
            return sent
        }
    }
}

extension ParityExport {
    @Test func syntheticRPC() async throws {
        let stdin = """
        {"id":1,"jsonrpc":"2.0","method":"initialize","params":{"clientCapabilities":{},"clientInfo":{"name":"Pulse","version":"0.1"},"protocolVersion":1}}
        {"id":2,"jsonrpc":"2.0","method":"_kiro/account/getUsage","params":{}}

        """
        let transport = try ParityProcesses([[
            "command": "kiro-cli", "arguments": ["acp", "--agent-engine", "v3", "--auth-method", "cli"],
            "stdin": ["text": stdin], "exitCode": 0,
            "stdout": ["text": "{\"id\":1,\"result\":{}}\n{\"id\":2,\"result\":{\"success\":true}}\n"]
        ]])
        try await ProviderInputs.$current.withValue(ProviderInputs(processes: transport)) {
            let bytes = try await KiroACPClient().usage()
            #expect(bytes == Data(#"{"success":true}"#.utf8))
            let renewed = await DeepSeekConsole.renewed(replacing: ParityData.expand("<<TOKEN>>"))
            #expect(renewed == nil)
        }
        #expect(try transport.finish(last: true).count == 1)
    }

    @Test func syntheticCommands() async throws {
        let script: [ParityObject] = [["command": "dim", "arguments": ["usage", "--json"], "exitCode": 0,
                                      "stdout": ["text": "{}"]]]
        let transport = try ParityProcesses(script)
        let inputs = ProviderInputs(processes: transport)
        let result = await ProviderInputs.$current.withValue(inputs) {
            await BoundedProcess.run(URL(fileURLWithPath: "/virtual/bin/dim"), ["usage", "--json"],
                                     environment: nil, deadline: 1, outputCeiling: 2)
        }
        guard case .success(let data) = result, data == Data("{}".utf8) else { throw ParityFailure.unexpected }
        #expect(try transport.finish(last: true).count == 1)
        let mismatch = try ParityProcesses(script)
        _ = mismatch.run("dim", [], ceiling: 2)
        #expect(throws: ParityFailure.self) { try mismatch.finish(last: true) }
        let missing = try ParityProcesses(script)
        #expect(throws: ParityFailure.self) { try missing.finish(last: true) }
    }
}
