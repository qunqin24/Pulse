// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import os
import PulseRust

/// Short-lived host for exactly one snapshot of an account's settings.
/// UniFFI callbacks may run on a different task from the original check.
final class RustHost: MacHost {
    private let key: @Sendable () -> String?
    private let session: URLSession
    private let collector: ResponseLog.Collector?
    private let events = OSAllocatedUnfairLock(initialState: [(String, String?, String?)]())

    init(key: @escaping @Sendable () -> String? = { nil }) {
        self.key = key
        session = ProviderInputs.current.session ?? NetworkSession.shared
        collector = ResponseLog.collector
    }

    func credential() -> String? { key() }

    func exchange(request: MacRequest) async -> MacReply? {
        guard let url = URL(string: request.url), let scheme = url.scheme,
              ["http", "https"].contains(scheme), url.host != nil,
              url.user == nil, url.password == nil, !Task.isCancelled else { return nil }
        var query = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: request.seconds)
        query.httpMethod = request.method
        query.allHTTPHeaderFields = request.headers
        query.httpBody = request.body
        query.httpShouldHandleCookies = false
        do {
            let (data, response) = try await session.data(for: query, delegate: NoRedirects())
            guard let http = response as? HTTPURLResponse else { return nil }
            collector?.append(ResponseLog.entry(query, response: http, data: data, error: nil, at: Date()))
            var headers = [String: String]()
            for (name, value) in http.allHeaderFields {
                if let name = name as? String, let value = value as? String { headers[name] = value }
            }
            return MacReply(status: UInt16(http.statusCode), headers: headers, body: data)
        } catch {
            collector?.append(ResponseLog.entry(query, response: nil, data: nil, error: error, at: Date()))
            return nil
        }
    }

    func notify(event: String, window: String?, detail: String?) {
        events.withLock { $0.append((event, window, detail)) }
    }

    func alerts(for usage: ProviderUsage) -> [UsageAlert] {
        events.withLock { $0 }.compactMap { event, id, detail in
            let kind: UsageAlert.Kind
            switch event {
            case "approaching":
                guard let percent = detail.flatMap(Int.init) else { return nil }
                kind = .approaching(percent: percent)
            case "reset": kind = .reset
            case "spent": kind = .spent
            case "lowBalance":
                guard let amount = usage.creditBalance else { return nil }
                kind = .lowBalance(remaining: amount)
            case "unreadable": kind = .unreadable(detail.flatMap(ProviderUsage.Unavailability.init(rawValue:)))
            default: return nil
            }
            return UsageAlert(account: usage.account, kind: kind, window: usage.windows.first { $0.id == id })
        }
    }
}

/// Only the in-process envelope adds state and attempts to the cache format.
struct RustReading: Codable {
    struct State: Codable {
        let `case`: String
        let reason: String?

        init(_ state: ProviderUsage.State) {
            switch state {
            case .live: self.case = "live"; reason = nil
            case .stale: self.case = "stale"; reason = nil
            case .unavailable(let why): self.case = "unavailable"; reason = why.rawValue
            }
        }

        var value: ProviderUsage.State {
            switch self.case {
            case "live": .live
            case "stale": .stale
            default: .unavailable(reason.flatMap(ProviderUsage.Unavailability.init(rawValue:)) ?? .unreadableReply)
            }
        }
    }

    struct Attempt: Codable {
        var route: UsageRoute
        var state: State
        var discardedForAccountMismatch: Bool
    }

    let account: String
    let windows: [UsageWindow]
    let observedAt: Date?
    let state: State
    let plan: String?
    let creditBalance: String?
    let unitBalance: ProviderUsage.UnitBalance?
    let creditRemaining: ProviderUsage.CreditAmount?
    let balanceExhausted: Bool
    let hasBalance: Bool
    let metrics: [UsageMetric]
    let productShare: ProductShare?
    let origin: UsageRoute?
    let scope: UsageScope?
    let cached: Bool
    let attempts: [Attempt]

    static func encode(_ value: ProviderUsage) -> Data? {
        let row = RustReading(account: value.account.id, windows: value.windows, observedAt: value.observedAt,
                              state: State(value.state), plan: value.plan, creditBalance: value.creditBalance,
                              unitBalance: value.unitBalance, creditRemaining: value.creditRemaining,
                              balanceExhausted: value.balanceExhausted, hasBalance: value.creditBalance != nil,
                              metrics: value.metrics, productShare: value.productShare, origin: value.origin,
                              scope: value.sourceScope, cached: value.isCached,
                              attempts: value.attempts.map {
                                  Attempt(route: $0.route, state: State($0.state),
                                          discardedForAccountMismatch: $0.discardedForAccountMismatch)
                              })
        return try? JSONEncoder().encode(row)
    }

    static func decode(_ bytes: Data?, for account: AccountKey) -> ProviderUsage? {
        guard let bytes, let row = try? JSONDecoder().decode(Self.self, from: bytes),
              row.account == account.id else { return nil }
        var balance = row.creditBalance
        if balance == nil, let money = row.creditRemaining {
            balance = money.amount.formatted(.currency(code: money.currency).locale(LocalizationSource.locale))
        }
        var reading = ProviderUsage(account: account, windows: row.windows, observedAt: row.observedAt,
                                    state: row.state.value, plan: row.plan, creditBalance: balance,
                                    unitBalance: row.unitBalance, creditRemaining: row.creditRemaining,
                                    balanceExhausted: row.balanceExhausted, metrics: row.metrics,
                                    productShare: row.productShare, origin: row.origin)
        reading.sourceScope = row.scope
        reading.isCached = row.cached
        reading.attempts = row.attempts.map {
            ConnectionDiagnostic.Attempt(route: $0.route, state: $0.state.value,
                                         discardedForAccountMismatch: $0.discardedForAccountMismatch)
        }
        return reading
    }
}

enum RustBridge {
    static let core = MacCore()

    static func request(_ account: AccountKey, source: UsageSource) -> MacRead {
        let os = ProviderInputs.current.osVersion()
        return MacRead(account: account.id, source: source.rawValue, address: nil, site: nil, settings: Data("{}".utf8),
                       home: ProviderInputs.current.home(), binaries: [:],
                       proxy: NetworkSession.currentSettings.processEnvironment(over: [:]), offline: false,
                       os: "\(os.majorVersion).\(os.minorVersion).\(os.patchVersion)")
    }

    static func read(_ input: MacRead, for account: AccountKey,
                     key: @escaping @Sendable () -> String?) async -> ProviderUsage {
        let bytes = await core.fetch(input: input, host: RustHost(key: key))
        return RustReading.decode(bytes, for: account) ?? .unavailable(account, reason: .unreadableReply)
    }

    static func alerts(memory: inout AlertMemory, reading: ProviderUsage, raw: ProviderUsage,
                       threshold: AlertThreshold, reset: Bool, failure: Bool, low: Double?,
                       stale: Bool, now: Date) -> [UsageAlert]? {
        guard let data = RustReading.encode(reading), let original = RustReading.encode(raw),
              let previous = try? JSONEncoder().encode(memory) else { return nil }
        let host = RustHost()
        let input = AlertInput(reading: data, raw: original, memory: previous, threshold: Int32(threshold.rawValue),
                               reset: reset, failure: failure, low: low, stale: stale, now: now.timeIntervalSince1970)
        guard let updated = core.deliver(host: host, input: input),
              let next = try? JSONDecoder().decode(AlertMemory.self, from: updated) else { return nil }
        memory = next
        return host.alerts(for: reading)
    }
}
