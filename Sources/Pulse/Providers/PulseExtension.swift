// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import ImageIO

/// A program in the extensions folder that reports one account's usage.
///
/// **Out of process, and host-drawn.** Pulse starts the program, reads one
/// JSON object from its standard output and draws that with its own ring and
/// card. Nothing is loaded into Pulse, nothing the program sends is drawn as it
/// sent it, and Pulse hands it no credential: the program owns its own login.
/// The contract is Docs/extensions.md; this file is its one implementation.
///
/// Each extension is an account of `Provider.pulseExtension`, with the
/// manifest's `id` as its slot, so the rail, the cache and `--json` carry it
/// the way they carry an added account.
struct PulseExtension: Identifiable, Equatable, Sendable {
    /// Also the account's slot; see `ExtensionCatalog.isValidID`.
    let id: String
    /// The program's own word, never translated.
    let name: String
    let directory: URL
    let executable: URL
    let timeout: TimeInterval
    /// Capturing the bytes makes a same-path icon replacement observable on the next scan.
    let iconData: Data?

    init(id: String, name: String, directory: URL, executable: URL,
         timeout: TimeInterval, iconData: Data? = nil) {
        self.id = id
        self.name = name
        self.directory = directory
        self.executable = executable
        self.timeout = timeout
        self.iconData = iconData
    }

    var account: AccountKey { AccountKey(.pulseExtension, slot: id) }
}

/// **Reading a manifest never runs anything.** A dropped-in folder is only
/// listed until switched on, like every built-in provider.
enum ExtensionCatalog {
    static let manifestName = "pulse-extension.json"
    static let schemaVersion = 1

    /// Pulse's own Application Support folder, which nothing else writes to.
    static var folder: URL { PulseStorage.directory.appending(path: "Extensions") }

    static let defaultTimeout: TimeInterval = 20
    /// A pass waits for every extension, so this bounds how late every other ring can be.
    static let timeoutRange: ClosedRange<TimeInterval> = 1...60

    struct Scan: Equatable, Sendable {
        var extensions: [PulseExtension] = []
        var problems: [Problem] = []
    }

    struct Problem: Equatable, Sendable, Identifiable {
        let folder: String
        let reason: Reason
        var id: String { folder }
    }

    enum Reason: Equatable, Sendable {
        case noManifest
        case unreadableManifest
        case unsupportedSchema(Int)
        case invalidID
        case missingName
        case executableOutsideFolder
        case executableMissing
        case duplicateID(String)

        var message: String {
            switch self {
            case .noManifest:
                .localized("No pulse-extension.json in this folder.")
            case .unreadableManifest:
                .localized("pulse-extension.json isn't valid JSON, or is missing a field.")
            case .unsupportedSchema(let version):
                .localized("Written for extension schema \(String(version)), which this version of Pulse doesn't read.")
            case .invalidID:
                .localized("Its id must be lowercase letters, digits, dots, dashes or underscores, 64 at most.")
            case .missingName:
                .localized("Its name is empty.")
            case .executableOutsideFolder:
                .localized("Its program has to be inside its own folder.")
            case .executableMissing:
                .localized("Its program isn't there, or isn't executable.")
            case .duplicateID(let id):
                .localized("Another extension already uses the id \(id).")
            }
        }
    }

    private struct Manifest: Decodable {
        let schemaVersion: Int
        let id: String
        let name: String
        let executable: String
        let timeoutSeconds: Double?
        let icon: IconPath?
    }

    private struct IconPath: Decodable {
        let value: String?

        init(from decoder: Decoder) throws {
            value = try? decoder.singleValueContainer().decode(String.self)
        }
    }

    static let iconByteCeiling = 256 * 1024
    static let iconDimensionCeiling = 1024

    /// Read during discovery, never drawing. A bad icon leaves the program intact.
    private static func iconData(at path: String?, in root: URL) -> Data? {
        guard let path, !path.isEmpty, !path.hasPrefix("/") else { return nil }
        let file = root.appending(path: path).resolvingSymlinksInPath().standardizedFileURL
        guard file.path.hasPrefix(root.path + "/"),
              let values = try? file.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey]),
              values.isRegularFile == true,
              let size = values.fileSize, (1...iconByteCeiling).contains(size),
              let handle = try? FileHandle(forReadingFrom: file)
        else { return nil }
        defer { try? handle.close() }
        guard let data = try? handle.read(upToCount: iconByteCeiling + 1),
              !data.isEmpty, data.count <= iconByteCeiling,
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              CGImageSourceGetType(source) as String? == "public.png",
              CGImageSourceGetCount(source) == 1,
              let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [String: Any],
              let width = properties[kCGImagePropertyPixelWidth as String] as? Int,
              let height = properties[kCGImagePropertyPixelHeight as String] as? Int,
              (1...iconDimensionCeiling).contains(width),
              (1...iconDimensionCeiling).contains(height),
              CGImageSourceCreateImageAtIndex(source, 0, [kCGImageSourceShouldCache: false] as CFDictionary) != nil
        else { return nil }
        return data
    }

    /// **Not a style rule**: the id becomes `extension#<id>`, and account ids
    /// split on `#` and rail slots on `@`, so either character would cut the
    /// account in two.
    static func isValidID(_ id: String) -> Bool {
        guard (1...64).contains(id.count), let first = id.unicodeScalars.first else { return false }
        let allowed = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyz0123456789.-_")
        let leading = CharacterSet(charactersIn: "abcdefghijklmnopqrstuvwxyz0123456789")
        return leading.contains(first) && id.unicodeScalars.allSatisfy(allowed.contains)
    }

    /// Hidden entries and plain files are skipped (`.DS_Store` is not a broken extension).
    static func scan(in folder: URL = folder) -> Scan {
        let fileManager = FileManager.default
        guard let entries = try? fileManager.contentsOfDirectory(
            at: folder,
            includingPropertiesForKeys: [.isDirectoryKey],
            options: [.skipsHiddenFiles]
        ) else { return Scan() }

        var scan = Scan()
        var taken: Set<String> = []
        let folders = entries
            .filter { (try? $0.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true }
            .sorted { $0.lastPathComponent.localizedStandardCompare($1.lastPathComponent) == .orderedAscending }

        for directory in folders {
            switch load(directory) {
            case .success(let found) where taken.contains(found.id):
                // First in name order keeps it; two programs as one account
                // would draw whichever ran last.
                scan.problems.append(Problem(folder: directory.lastPathComponent, reason: .duplicateID(found.id)))
            case .success(let found):
                taken.insert(found.id)
                scan.extensions.append(found)
            case .failure(let problem):
                scan.problems.append(Problem(folder: directory.lastPathComponent, reason: problem.reason))
            }
        }
        return scan
    }

    private struct LoadFailure: Error { let reason: Reason }

    private static func load(_ directory: URL) -> Result<PulseExtension, LoadFailure> {
        let manifestURL = directory.appending(path: manifestName)
        guard FileManager.default.fileExists(atPath: manifestURL.path) else {
            return .failure(LoadFailure(reason: .noManifest))
        }
        guard let data = try? Data(contentsOf: manifestURL),
              let manifest = try? JSONDecoder().decode(Manifest.self, from: data)
        else { return .failure(LoadFailure(reason: .unreadableManifest)) }

        guard manifest.schemaVersion == schemaVersion else {
            return .failure(LoadFailure(reason: .unsupportedSchema(manifest.schemaVersion)))
        }
        guard isValidID(manifest.id) else { return .failure(LoadFailure(reason: .invalidID)) }

        let name = manifest.name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return .failure(LoadFailure(reason: .missingName)) }

        // Resolved first so neither `..` nor a link can make an outside program
        // look inside; the folder Settings shows is the one whose program runs.
        let root = directory.resolvingSymlinksInPath().standardizedFileURL
        let executable = root.appending(path: manifest.executable)
            .resolvingSymlinksInPath()
            .standardizedFileURL
        guard !manifest.executable.hasPrefix("/"),
              executable.path.hasPrefix(root.path + "/")
        else { return .failure(LoadFailure(reason: .executableOutsideFolder)) }

        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: executable.path, isDirectory: &isDirectory),
              !isDirectory.boolValue,
              FileManager.default.isExecutableFile(atPath: executable.path)
        else { return .failure(LoadFailure(reason: .executableMissing)) }

        let timeout = min(max(manifest.timeoutSeconds ?? defaultTimeout, timeoutRange.lowerBound), timeoutRange.upperBound)

        return .success(PulseExtension(
            id: manifest.id,
            name: String(name.prefix(60)),
            directory: root,
            executable: executable,
            timeout: timeout,
            iconData: iconData(at: manifest.icon?.value, in: root)
        ))
    }
}

/// Runs an extension and turns what it printed into a reading.
struct ExtensionUsageService: Sendable {
    let pulseExtension: PulseExtension

    /// Past it the bytes are dropped and the report fails to parse.
    static let outputCeiling = 256 * 1024

    func fetch() async -> ProviderUsage {
        let account = pulseExtension.account
        // Re-checked: the scan was at launch and the program may have gone.
        guard FileManager.default.isExecutableFile(atPath: pulseExtension.executable.path) else {
            return .unavailable(account, reason: .extensionMissing)
        }

        let result = await BoundedProcess.run(
            pulseExtension.executable,
            [],
            environment: Self.environment(for: pulseExtension),
            currentDirectory: pulseExtension.directory,
            deadline: pulseExtension.timeout,
            outputCeiling: Self.outputCeiling
        )

        switch result {
        case .success(let data):
            return ExtensionReport.reading(from: data, for: account)
        case .failure(.couldNotStart):
            return .unavailable(account, reason: .extensionMissing)
        case .failure(.timedOut):
            return .unavailable(account, reason: .extensionTimedOut)
        case .failure(.exited):
            return .unavailable(account, reason: .extensionFailed)
        }
    }

    /// **Only what a program needs to run, and the proxy**, not Pulse's own
    /// environment (tokens exported for other tools included). The PATH covers
    /// the system and both Homebrew prefixes, where `node` or `python3` live.
    static func environment(
        for pulseExtension: PulseExtension,
        over inherited: [String: String] = NetworkSession.subprocessEnvironment()
            ?? ProcessInfo.processInfo.environment
    ) -> [String: String] {
        let passed = ["HOME", "USER", "LOGNAME", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "SHELL"]
        let proxies = ["http_proxy", "https_proxy", "all_proxy", "no_proxy"]
        var environment: [String: String] = [:]
        for (key, value) in inherited
        where passed.contains(key) || proxies.contains(key.lowercased()) {
            environment[key] = value
        }
        environment["PATH"] = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
        environment["PULSE_EXTENSION_ID"] = pulseExtension.id
        environment["PULSE_EXTENSION_SCHEMA"] = String(ExtensionCatalog.schemaVersion)
        return environment
    }
}

/// What an extension prints: one JSON object. See Docs/extensions.md.
///
/// **Pulse still invents nothing.** A limit is drawn from a percentage the
/// program states, or from a used amount and a limit it states; one with
/// neither is left off rather than drawn at zero, and a report with neither a
/// limit nor a balance left says so.
///
/// **A balance is money and nothing more.** A relay that sells prepaid credit
/// reports what is left and no allowance, so the report carries the amount and
/// its currency, and the ring it gets is every API account's — `BalanceRing`,
/// with a denominator Pulse watched, one the reader typed, or none.
///
/// **One unusable item cannot take the reading down.** An unusable limit,
/// metric or metric list is dropped and the rest stays; `metrics[]` came after
/// the first extensions (issue #80), so an extension without it is read as
/// before.
enum ExtensionReport {
    /// What the card has room for; the rest are left off, in program order.
    static let metricLimit = 4
    /// Older points are left off, not thinned: every kept point was stated.
    static let historyLimit = 120

    private struct Report: Decodable {
        let schemaVersion: Int
        let status: String?
        let plan: String?
        let limits: [Item<Limit>]?
        let balance: Balance?
        let metrics: Lossy<Metric>?
    }

    /// Decode every slot, keeping a nil placeholder for a malformed entry.
    /// Limits need their original index for pinning, and a non-array still fails.
    private struct Item<Element: Decodable>: Decodable {
        let value: Element?
        init(from decoder: Decoder) throws {
            value = try? Element(from: decoder)
        }
    }

    private struct Lossy<Element: Decodable>: Decodable {
        let elements: [Element]

        init(from decoder: Decoder) throws {
            elements = (try? [Item<Element>](from: decoder))?.compactMap(\.value) ?? []
        }
    }

    private struct Metric: Decodable {
        let id: String?
        let label: String?
        let value: Double?
        let unit: String?
        let history: Lossy<Point>?

        init(from decoder: Decoder) throws {
            let container = try decoder.container(keyedBy: CodingKeys.self)
            id = try? container.decodeIfPresent(String.self, forKey: .id)
            label = try? container.decodeIfPresent(String.self, forKey: .label)
            value = try? container.decodeIfPresent(Double.self, forKey: .value)
            unit = try? container.decodeIfPresent(String.self, forKey: .unit)
            history = try? container.decodeIfPresent(Lossy<Point>.self, forKey: .history)
        }

        private enum CodingKeys: String, CodingKey { case id, label, value, unit, history }
    }

    private struct Point: Decodable {
        let t: String
        let v: Double
    }

    private struct Balance: Decodable {
        let amount: Double?
        let currency: String?
    }

    private struct Limit: Decodable {
        let id: String?
        let label: String
        let usedPercent: Double?
        let used: Double?
        let limit: Double?
        let resetsAt: String?
        let windowSeconds: Int?
    }

    static func reading(from data: Data, for account: AccountKey, now: Date = ProviderInputs.current.now()) -> ProviderUsage {
        if RustMode.enabled, let usage = RustCalc.extensionReading(data, for: account, now: now) { return usage }
        guard let report = try? JSONDecoder().decode(Report.self, from: data),
              report.schemaVersion == ExtensionCatalog.schemaVersion
        else { return .unavailable(account, reason: .unreadableReply) }

        // Named failures only, each one mapped to wording that names no
        // provider. Anything else is a reply Pulse cannot read.
        switch report.status ?? "ok" {
        case "ok": break
        case "signedOut": return .unavailable(account, reason: .extensionSignedOut)
        case "unreachable": return .unavailable(account, reason: .unreachable)
        case "rateLimited": return .unavailable(account, reason: .rateLimited)
        case "serverError": return .unavailable(account, reason: .serverError)
        case "noLimits": return .unavailable(account, reason: .noLimitsReported)
        default: return .unavailable(account, reason: .unreadableReply)
        }

        var seen: Set<String> = []
        let windows = (report.limits ?? []).enumerated().compactMap { index, entry -> UsageWindow? in
            guard let limit = entry.value, let fraction = usedFraction(of: limit) else { return nil }
            let label = limit.label.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !label.isEmpty else { return nil }
            // Pinning a ring to a limit is by id, so it has to stay put
            // across runs — the program's own if it gave one, else its
            // original place in the printed array.
            let id = "extension." + (limit.id.map { String($0.prefix(64)) } ?? String(index))
            guard seen.insert(id).inserted else { return nil }
            let seconds = limit.windowSeconds.flatMap { $0 > 0 ? $0 : nil }
            return UsageWindow(
                id: id,
                kind: .other(seconds: seconds ?? 0),
                scope: nil,
                usedFraction: fraction,
                windowSeconds: seconds ?? 0,
                resetsAt: limit.resetsAt.flatMap(date(from:)),
                // A length only when stated; otherwise no window clock.
                reportsLength: seconds != nil,
                isExhausted: fraction >= 1,
                label: String(label.prefix(60))
            )
        }

        let money = report.balance.flatMap(credit(from:))
        guard !windows.isEmpty || money != nil else { return .unavailable(account, reason: .noLimitsReported) }

        var usage = ProviderUsage(
            account: account,
            windows: windows,
            observedAt: now,
            state: .live,
            plan: report.plan.map { String($0.trimmingCharacters(in: .whitespacesAndNewlines).prefix(60)) }
                .flatMap { $0.isEmpty ? nil : $0 },
            creditBalance: money.map(formatted)
        )
        usage.creditRemaining = money
        usage.metrics = metrics(from: report.metrics?.elements ?? [])
        return usage.recording(.extensionProgram)
    }

    private static func metrics(from reported: [Metric]) -> [UsageMetric] {
        var seen: Set<String> = []
        var kept: [UsageMetric] = []
        for (index, metric) in reported.enumerated() {
            guard kept.count < metricLimit else { break }
            guard let value = metric.value, value.isFinite,
                  let label = metric.label?.trimmingCharacters(in: .whitespacesAndNewlines), !label.isEmpty
            else { continue }
            let id = metric.id.map { String($0.prefix(64)) } ?? String(index)
            guard seen.insert(id).inserted else { continue }
            let unit = metric.unit?.trimmingCharacters(in: .whitespacesAndNewlines).prefix(16)
            kept.append(UsageMetric(
                id: id,
                label: String(label.prefix(60)),
                value: value,
                unit: unit.flatMap { $0.isEmpty ? nil : String($0) },
                history: history(from: metric.history?.elements ?? [])
            ))
        }
        return kept
    }

    private static func history(from points: [Point]) -> [UsageMetric.Point] {
        var seen: Set<Date> = []
        let dated = points.compactMap { point -> UsageMetric.Point? in
            guard point.v.isFinite, let at = date(from: point.t), seen.insert(at).inserted else { return nil }
            return UsageMetric.Point(at: at, value: point.v)
        }
        return Array(dated.sorted { $0.at < $1.at }.suffix(historyLimit))
    }

    /// Below zero is kept (some services run an account negative and keep
    /// serving it); a non-number figure or non-ISO currency is no balance.
    private static func credit(from balance: Balance) -> ProviderUsage.CreditAmount? {
        guard let amount = balance.amount, amount.isFinite,
              let currency = balance.currency?.trimmingCharacters(in: .whitespaces).uppercased(),
              currency.count == 3,
              currency.unicodeScalars.allSatisfy({ ("A"..."Z").contains($0) })
        else { return nil }
        return ProviderUsage.CreditAmount(amount: amount, currency: currency)
    }

    private static func formatted(_ money: ProviderUsage.CreditAmount) -> String {
        return Money.reported(money.amount, code: money.currency)
    }

    private static func usedFraction(of limit: Limit) -> Double? {
        if let percent = limit.usedPercent {
            return percent.isFinite && percent >= 0 ? percent / 100 : nil
        }
        guard let used = limit.used, let total = limit.limit,
              used.isFinite, total.isFinite, used >= 0, total > 0
        else { return nil }
        return used / total
    }

    private static func date(from text: String) -> Date? {
        let plain = ISO8601DateFormatter()
        if let date = plain.date(from: text) { return date }
        let fractional = ISO8601DateFormatter()
        fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return fractional.date(from: text)
    }
}
