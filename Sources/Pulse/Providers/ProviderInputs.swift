import Foundation

/// Defaults are evaluated where the provider used to ask the system. Child
/// tasks inherit a replay's inputs without changing concurrent live reads.
struct ProviderInputs: Sendable {
    @TaskLocal static var current = ProviderInputs()

    var session: URLSession? = nil
    var now: @Sendable () -> Date = { Date() }
    var home: @Sendable () -> String = { NSHomeDirectory() }
    var osVersion: @Sendable () -> OperatingSystemVersion = { ProcessInfo.processInfo.operatingSystemVersion }
    var calendar: @Sendable () -> Calendar = { .current }
    var appVersion: @Sendable () -> String = {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
    }
    var processes: (any ProviderProcesses)?
    var claudePlan: ClaudeCodeUsageService.ClaudePlan = .shared
    var workspace: OpenCodeConsoleWorkspace = .shared
    var actionCache: TypeSafeUsageService.ActionCache?
    var desktopSession: ClaudeDesktopSession.Known = .shared
    var desktopCookie: String?
    /// A desktop adapter may pass the successful quota body to a second
    /// parser. Authentication and the identity response stay in Swift.
    var desktopQuota: (@Sendable (Data) -> Void)?
    /// Keep a replay's number formatting independent of other tests changing
    /// the application language.
    var creditLocale: Locale?
    var readOnly = false
    var traceID: @Sendable () -> String = { UUID().uuidString.lowercased() }
}

/// Optional offline transport. A missing command on this transport is final:
/// no lookup, launch or fallback on the host.
protocol ProviderProcesses: Sendable {
    func find(_ name: String) -> URL?
    func run(_ name: String, _ arguments: [String], ceiling: Int) -> Result<Data, BoundedProcess.Failure>
    func start(_ name: String, _ arguments: [String]) throws
    func write(_ message: Data, id: Int?) throws -> Data
}
