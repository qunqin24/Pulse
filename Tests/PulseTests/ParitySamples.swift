import Foundation
import Testing
@testable import Pulse

/// Whole-record fixtures for engine and spend packages. All paths are
/// explicit, relative to a new temporary directory. Never discover host roots.
extension ParityExport {
    @Test @MainActor func syntheticStores() async throws {
        var input: ParityObject = ["now": "2026-12-20T08:00:00.000Z", "kind": "ledger",
                                   "disk": ["json": ["files": [:]]], "exportBinary": true]
        let ledger = try #require(try await Self.sample(input) as? ParityObject)
        let bytes = try #require(ledger["base64"] as? String)
        input["binary"] = true
        input["disk"] = ["base64": bytes]
        let decoded = try await Self.sample(input)
        #expect(try ParityData.json(decoded) == ParityData.json(ledger))
        input["kind"] = "records"
        input["client"] = "pi"
        input["roots"] = ["logs"]
        input["files"] = ["logs/empty.jsonl": ["text": ""]]
        let read = try #require(try await Self.sample(input) as? ParityObject)
        #expect((read["records"] as? [Any])?.isEmpty == true)
        input["files"] = ["../outside": ["text": ""]]
        do {
            _ = try await Self.sample(input)
            Issue.record("accepted a path outside scratch")
        } catch ParityFailure.input { }
        input = ["now": "2026-12-20T08:00:00.000Z", "kind": "cache", "account": "extension#sample",
                 "report": ["json": ["schemaVersion": 1, "limits": [["label": "sample", "usedPercent": 25]]]]]
        let first = try #require(try await Self.sample(input) as? ParityObject)
        let disk = try #require(first["disk"] as? ParityObject)
        input["disk"] = ["json": disk]
        input.removeValue(forKey: "report")
        let restored = try #require(try await Self.sample(input) as? ParityObject)
        #expect(restored["usage"] is ParityObject)
    }

    @Test @MainActor func samples() async throws {
        guard let mode = ProcessInfo.processInfo.environment["PULSE_PARITY"] else { return }
        guard ["check", "export"].contains(mode) else { throw ParityFailure.input }
        let root = try Self.scenarioRoot().deletingLastPathComponent().appending(path: "samples")
        let fm = FileManager.default
        guard fm.fileExists(atPath: root.path) else { return }
        func entries(_ directory: URL) throws -> [URL] {
            guard directory.resolvingSymlinksInPath().path == directory.standardizedFileURL.path else {
                throw ParityFailure.input
            }
            return try fm.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil,
                                              options: .skipsHiddenFiles).sorted { $0.path < $1.path }
        }
        for package in try entries(root) {
            guard package.lastPathComponent.wholeMatch(of: #/(?:engine-0[1-4]|spend-0[1-9]|common)/#) != nil
            else { throw ParityFailure.input }
            for file in try entries(package) {
                guard file.pathExtension == "json",
                      file.resolvingSymlinksInPath().path == file.standardizedFileURL.path else { throw ParityFailure.input }
                do {
                    guard var sample = try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? ParityObject,
                          let input = sample["input"] as? ParityObject, sample["swiftTests"] is [String]
                    else { throw ParityFailure.input }
                    let expected = try await Self.sample(input)
                    if mode == "export" {
                        sample["expected"] = expected
                        let bytes = try JSONSerialization.data(withJSONObject: sample,
                            options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes])
                        try (bytes + Data([10])).write(to: file, options: .atomic)
                    } else {
                        guard let old = sample["expected"], try ParityData.json(old) == ParityData.json(expected)
                        else { throw ParityFailure.stale }
                    }
                } catch {
                    throw ParityFailure.scenario("\(package.lastPathComponent)/\(file.lastPathComponent)", 0,
                                                 String(describing: error as? ParityFailure ?? .input))
                }
            }
        }
    }

    @MainActor private static func sample(_ input: ParityObject) async throws -> Any {
        let fm = FileManager.default
        let scratch = fm.temporaryDirectory.resolvingSymlinksInPath().appending(path: UUID().uuidString, directoryHint: .isDirectory)
        try fm.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? fm.removeItem(at: scratch) }
        func path(_ relative: String) throws -> URL {
            let url = scratch.appending(path: relative).standardizedFileURL
            guard !relative.isEmpty, !relative.hasPrefix("/"), !relative.contains("\\"),
                  !relative.split(separator: "/").contains(".."), url.path.hasPrefix(scratch.path + "/")
            else { throw ParityFailure.input }
            return url
        }
        guard let kind = input["kind"] as? String, let raw = input["now"] as? String,
              let now = ParityUsage.parse(raw) else { throw ParityFailure.input }
        let disk = try path("disk")
        let data = try ParityData.bytes(input["disk"])
        try data?.write(to: disk)
        func stored() throws -> Any {
            guard let bytes = try? Data(contentsOf: disk),
                  let json = try? JSONSerialization.jsonObject(with: bytes) else { return NSNull() }
            return json
        }
        switch kind {
        case "records":
            guard let client = input["client"] as? String, AgentRecordReaders.supportedClients.contains(client),
                  let roots = input["roots"] as? [String], !roots.isEmpty,
                  let files = input["files"] as? [String: ParityObject] else { throw ParityFailure.input }
            for (name, spec) in files {
                let file = try path(name)
                guard let bytes = try ParityData.bytes(spec) else { throw ParityFailure.input }
                try fm.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
                try bytes.write(to: file)
                try fm.setAttributes([.modificationDate: now], ofItemAtPath: file.path)
            }
            let read = try SessionLogPaths.$replayHome.withValue(scratch) {
                try SessionLogPaths.$replayZone.withValue(.gmt) {
                    let paths = try roots.map(path)
                    if input["ledger"] as? Bool == true, client == "devin-desktop" {
                        let stores = SpendAgent.devinCLI.stores(home: scratch, environment: [:])
                        return AgentRecordReaders.Read(records: DevinDesktopReader.records(
                            roots: paths, authoritativeDatabases: stores), notes: [])
                    }
                    return AgentRecordReaders.read(client: client, roots: paths)
                }
            }
            let records = try read.records.map { record -> ParityObject in
                let tally = try JSONSerialization.jsonObject(with: JSONEncoder().encode(record.tally))
                func optional(_ s: String?) -> Any {
                    guard let s else { return NSNull() }
                    return s.replacingOccurrences(of: scratch.path, with: "/home/user")
                }
                return ["timestamp": ParityUsage.timestamp(record.timestamp), "model": record.model, "tally": tally,
                        "sessionID": optional(record.sessionID), "sessionName": optional(record.sessionName),
                        "title": optional(record.title), "project": optional(record.project),
                        "deduplicationID": optional(record.deduplicationID), "provider": optional(record.provider),
                        "unclassifiedTokens": record.unclassifiedTokens, "isAggregate": record.isAggregate,
                        "isPartial": record.isPartial]
            }
            return ["records": records, "readsOwnLog": read.readsOwnLog, "noteCount": read.notes.count] as ParityObject
        case "ledger":
            guard let data else { throw ParityFailure.input }
            let cache: FileCache?
            if input["binary"] as? Bool == true {
                cache = try? TranscriptCacheCodec.decode(data)
            } else {
                cache = try? JSONDecoder().decode(FileCache.self, from: data)
            }
            guard let cache else { return ["valid": false] }
            let bytes = TranscriptCacheCodec.encode(cache)
            let restored = try TranscriptCacheCodec.decode(bytes)
            var result: ParityObject = ["valid": true, "json": try JSONSerialization.jsonObject(with: JSONEncoder().encode(restored))]
            // Swift dictionaries are unordered; export bytes only for a
            // single entry whose dictionary order cannot vary.
            if input["exportBinary"] as? Bool == true {
                guard cache.files.count <= 1, cache.files.values.allSatisfy({ entry in
                    entry.days.count <= 1 && entry.days.values.allSatisfy { $0.count <= 1 && $0.values.allSatisfy { $0.contextBands.count <= 1 } }
                        && entry.replies == nil && entry.timings == nil
                }) else { throw ParityFailure.input }
                result["base64"] = bytes.base64EncodedString()
            }
            return result
        default: break
        }
        guard let id = input["account"] as? String, let account = AccountKey(id: id) else { throw ParityFailure.input }
        let report = try ParityData.bytes(input["report"])
        let reading = report.map { ExtensionReport.reading(from: $0, for: account, now: now) }
        switch kind {
        case "extension":
            guard let reading else { throw ParityFailure.input }
            return ParityUsage.encode(reading)
        case "history":
            let history = QuotaHistory(file: disk)
            if let reading { history.observe(reading, as: account, now: now) }
            guard history.flush() else { throw ParityFailure.input }
            return try stored()
        case "cache", "report":
            let cache = UsageCache(file: disk, prepare: {})
            let result: ProviderUsage? = await ProviderInputs.$current.withValue(ProviderInputs(now: { now })) {
                if let reading { return await cache.reconciled(reading) }
                return await cache.lastReading(for: account)
            }
            if kind == "report" {
                let rail = AppSettings.StoredRail(accounts: [account], labels: input["labels"] as? [String:String] ?? [:],
                                                  pinnedWindows: input["pinnedWindows"] as? [String:String] ?? [:])
                guard let bytes = UsageReport.encode(rail: rail, readings: result.map { [id: $0] } ?? [:],
                                                     generatedAt: now) else { throw ParityFailure.input }
                return try JSONSerialization.jsonObject(with: bytes)
            }
            var answer: ParityObject = ["disk": try stored(), "usage": NSNull()]
            if let result { answer["usage"] = ParityUsage.encode(result) }
            return answer
        default: throw ParityFailure.input
        }
    }
}
