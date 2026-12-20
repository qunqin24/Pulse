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
}
