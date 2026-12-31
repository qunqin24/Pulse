// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Darwin
import Foundation
import IOKit

/// Current speed of one hardware fan, read-only from AppleSMC.
struct FanReading: Equatable, Sendable {
    let rpm: Int
    /// Maximum rated speed when reported by SMC.
    var maxRPM: Int?
}

/// Optional read-only hardware thermal and fan telemetry from AppleSMC.
/// Fields are omitted whenever the sensor key is unavailable on this Mac.
struct ThermalReading: Equatable, Sendable {
    /// Highest valid CPU sensor temperature in Celsius.
    var cpuHotspot: Double?
    /// Highest valid GPU sensor temperature in Celsius.
    var gpuHotspot: Double?
    /// Reported fan speeds in RPM; empty on fanless Macs.
    var fans: [FanReading] = []

    var isEmpty: Bool { cpuHotspot == nil && gpuHotspot == nil && fans.isEmpty }
}

/// Read-only AppleSMC IOKit client (no root, no private dylibs, no write commands).
/// Fails closed and returns `nil` when AppleSMC cannot be opened or a key is absent.
final class SystemSMC: @unchecked Sendable {
    private enum Command: UInt8 {
        case kernelIndex = 2
        case readBytes = 5
        case readKeyInfo = 9
    }

    private struct KeyData {
        typealias Bytes = (
            UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8,
            UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8,
            UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8,
            UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8
        )

        struct Version {
            var major: UInt8 = 0
            var minor: UInt8 = 0
            var build: UInt8 = 0
            var reserved: UInt8 = 0
            var release: UInt16 = 0
        }

        struct PowerLimit {
            var version: UInt16 = 0
            var length: UInt16 = 0
            var cpu: UInt32 = 0
            var gpu: UInt32 = 0
            var memory: UInt32 = 0
        }

        struct KeyInfo {
            var dataSize: IOByteCount32 = 0
            var dataType: UInt32 = 0
            var attributes: UInt8 = 0
        }

        var key: UInt32 = 0
        var version = Version()
        var powerLimit = PowerLimit()
        var keyInfo = KeyInfo()
        var padding: UInt16 = 0
        var result: UInt8 = 0
        var status: UInt8 = 0
        var data8: UInt8 = 0
        var data32: UInt32 = 0
        var bytes: Bytes = (
            0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0
        )
    }

    private enum ChipGeneration: Sendable {
        case m1, m2, m3, m4, m5, intel, unknown

        static func detect(brand: String = cpuBrandString()) -> ChipGeneration {
            let lower = brand.lowercased()
            if lower.contains("apple m5") { return .m5 }
            if lower.contains("apple m4") { return .m4 }
            if lower.contains("apple m3") { return .m3 }
            if lower.contains("apple m2") { return .m2 }
            if lower.contains("apple m1") { return .m1 }
            if lower.contains("intel") { return .intel }
            return .unknown
        }

        var cpuTemperatureKeys: [String] {
            switch self {
            case .m1:
                ["Tp09", "Tp0T", "Tp01", "Tp05", "Tp0D", "Tp0H", "Tp0L", "Tp0P", "Tp0X", "Tp0b"]
            case .m2:
                ["Tp1h", "Tp1t", "Tp1p", "Tp1l", "Tp01", "Tp05", "Tp09", "Tp0D", "Tp0X", "Tp0b", "Tp0f", "Tp0j"]
            case .m3:
                ["Te05", "Te0L", "Te0P", "Te0S", "Tf04", "Tf09", "Tf0A", "Tf0B", "Tf0D", "Tf0E",
                 "Tf44", "Tf49", "Tf4A", "Tf4B", "Tf4D", "Tf4E"]
            case .m4:
                ["Te05", "Te0S", "Te09", "Te0H", "Tp01", "Tp05", "Tp09", "Tp0D", "Tp0V", "Tp0Y", "Tp0b", "Tp0e"]
            case .m5:
                ["Tp00", "Tp04", "Tp08", "Tp0C", "Tp0G", "Tp0K", "Tp0O", "Tp0R", "Tp0U", "Tp0X",
                 "Tp0a", "Tp0d", "Tp0g", "Tp0j", "Tp0m", "Tp0p", "Tp0u", "Tp0y"]
            case .intel:
                ["TC0D", "TC0E", "TC0F", "TC0P", "TC0C", "TC1C", "TC2C", "TC3C"]
            case .unknown:
                ["Tp01", "Tp05", "Tp09", "Tp0D", "Te05", "TC0P", "TC0D"]
            }
        }

        var gpuTemperatureKeys: [String] {
            switch self {
            case .m1:
                ["Tg05", "Tg0D", "Tg0L", "Tg0T"]
            case .m2:
                ["Tg0f", "Tg0j"]
            case .m3:
                ["Tf14", "Tf18", "Tf19", "Tf1A", "Tf24", "Tf28", "Tf29", "Tf2A"]
            case .m4:
                ["Tg0G", "Tg0H", "Tg1U", "Tg1k", "Tg0K", "Tg0L", "Tg0d", "Tg0e", "Tg0j", "Tg0k"]
            case .m5:
                ["Tg0U", "Tg0X", "Tg0d", "Tg0g", "Tg0j", "Tg1Y", "Tg1c", "Tg1g"]
            case .intel:
                ["TG0D", "TG0P", "TGDD"]
            case .unknown:
                ["Tg05", "Tg0D", "Tg0f", "Tg0j", "Tg0d", "TG0D"]
            }
        }
    }

    private static let shared = SystemSMC()
    private static let generation = ChipGeneration.detect()

    private let lock = NSLock()
    private var connection: io_connect_t = 0
    private var keyInfoCache: [UInt32: (size: UInt32, type: String)] = [:]

    private init?() {
        var iterator: io_iterator_t = 0
        guard IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("AppleSMC"), &iterator) == kIOReturnSuccess
        else { return nil }
        defer { IOObjectRelease(iterator) }
        let device = IOIteratorNext(iterator)
        guard device != 0 else { return nil }
        defer { IOObjectRelease(device) }
        guard IOServiceOpen(device, mach_task_self_, 0, &connection) == kIOReturnSuccess, connection != 0 else {
            return nil
        }
    }

    deinit {
        if connection != 0 { IOServiceClose(connection) }
    }

    /// True when AppleSMC is reachable and reports at least one valid temperature or fan reading.
    static let isAvailable: Bool = {
        guard let reading = read() else { return false }
        return !reading.isEmpty
    }()

    /// Reads CPU/GPU hotspot temperatures and fan RPMs. Returns nil if SMC is unavailable or reports nothing.
    static func read() -> ThermalReading? {
        guard let client = shared else { return nil }
        let cpuTemps = generation.cpuTemperatureKeys.compactMap { client.value(for: $0) }
        let gpuTemps = generation.gpuTemperatureKeys.compactMap { client.value(for: $0) }
        var fans: [FanReading] = []
        if let rawCount = client.value(for: "FNum"), rawCount.isFinite {
            let count = min(max(Int(rawCount.rounded()), 0), 4)
            for index in 0..<count {
                if let rpm = client.value(for: "F\(index)Ac"), rpm.isFinite, (0...20_000).contains(rpm) {
                    let maxRPM = client.value(for: "F\(index)Mx")
                        .flatMap { $0.isFinite && (100...25_000).contains($0) ? Int($0.rounded()) : nil }
                    fans.append(FanReading(rpm: Int(rpm.rounded()), maxRPM: maxRPM))
                }
            }
        }
        let reading = summarize(cpuTemps: cpuTemps, gpuTemps: gpuTemps, fans: fans)
        return reading.isEmpty ? nil : reading
    }

    static func summarize(cpuTemps: [Double], gpuTemps: [Double], fans: [FanReading]) -> ThermalReading {
        let validCPU = cpuTemps.filter { $0.isFinite && (1...115).contains($0) }
        let validGPU = gpuTemps.filter { $0.isFinite && (1...115).contains($0) }
        let validFans = fans.filter { (0...20_000).contains($0.rpm) }
        return ThermalReading(cpuHotspot: validCPU.max(), gpuHotspot: validGPU.max(), fans: validFans)
    }

    static func decodeValue(dataType: String, bytes: [UInt8]) -> Double? {
        guard !bytes.isEmpty else { return nil }
        switch dataType {
        case "ui8 ":
            return Double(bytes[0])
        case "ui16" where bytes.count >= 2:
            return Double(UInt16(bytes[0]) << 8 | UInt16(bytes[1]))
        case "ui32" where bytes.count >= 4:
            return Double(UInt32(bytes[0]) << 24 | UInt32(bytes[1]) << 16 | UInt32(bytes[2]) << 8 | UInt32(bytes[3]))
        case "sp1e" where bytes.count >= 2:
            return Double(UInt16(bytes[0]) << 8 | UInt16(bytes[1])) / 16_384
        case "sp3c" where bytes.count >= 2:
            return Double(UInt16(bytes[0]) << 8 | UInt16(bytes[1])) / 4_096
        case "sp4b" where bytes.count >= 2:
            return Double(UInt16(bytes[0]) << 8 | UInt16(bytes[1])) / 2_048
        case "sp5a" where bytes.count >= 2:
            return Double(UInt16(bytes[0]) << 8 | UInt16(bytes[1])) / 1_024
        case "sp69" where bytes.count >= 2:
            return Double(UInt16(bytes[0]) << 8 | UInt16(bytes[1])) / 512
        case "sp78" where bytes.count >= 2:
            return Double(Int16(bitPattern: UInt16(bytes[0]) << 8 | UInt16(bytes[1]))) / 256
        case "sp87" where bytes.count >= 2:
            return Double(Int16(bitPattern: UInt16(bytes[0]) << 8 | UInt16(bytes[1]))) / 128
        case "sp96" where bytes.count >= 2:
            return Double(Int16(bitPattern: UInt16(bytes[0]) << 8 | UInt16(bytes[1]))) / 64
        case "spa5" where bytes.count >= 2:
            return Double(Int16(bitPattern: UInt16(bytes[0]) << 8 | UInt16(bytes[1]))) / 32
        case "spb4" where bytes.count >= 2:
            return Double(Int16(bitPattern: UInt16(bytes[0]) << 8 | UInt16(bytes[1]))) / 16
        case "spf0" where bytes.count >= 2:
            return Double(Int16(bitPattern: UInt16(bytes[0]) << 8 | UInt16(bytes[1])))
        case "fpe2" where bytes.count >= 2:
            return Double((Int(bytes[0]) << 6) + (Int(bytes[1]) >> 2))
        case "flt " where bytes.count >= 4:
            let bits = UInt32(bytes[0]) | UInt32(bytes[1]) << 8 | UInt32(bytes[2]) << 16 | UInt32(bytes[3]) << 24
            return Double(Float(bitPattern: bits))
        default:
            return nil
        }
    }

    private func value(for key: String) -> Double? {
        guard key.utf8.count == 4 else { return nil }
        let code = key.utf8.reduce(UInt32(0)) { ($0 << 8) | UInt32($1) }
        lock.lock()
        defer { lock.unlock() }

        let info: (size: UInt32, type: String)
        if let cached = keyInfoCache[code] {
            info = cached
        } else {
            var input = KeyData()
            var output = KeyData()
            input.key = code
            input.data8 = Command.readKeyInfo.rawValue
            guard call(input: &input, output: &output) == kIOReturnSuccess, output.keyInfo.dataSize > 0 else {
                return nil
            }
            let type = fourCCString(output.keyInfo.dataType)
            info = (UInt32(output.keyInfo.dataSize), type)
            keyInfoCache[code] = info
        }

        var input = KeyData()
        var output = KeyData()
        input.key = code
        input.keyInfo.dataSize = IOByteCount32(info.size)
        input.data8 = Command.readBytes.rawValue
        guard call(input: &input, output: &output) == kIOReturnSuccess else { return nil }

        var bytes = [UInt8](repeating: 0, count: min(Int(info.size), 32))
        withUnsafeBytes(of: &output.bytes) { raw in
            for i in 0..<bytes.count { bytes[i] = raw[i] }
        }
        guard bytes.contains(where: { $0 != 0 }) || info.type == "ui8 " || info.type == "fpe2" || info.type == "flt " else {
            return nil
        }
        return Self.decodeValue(dataType: info.type, bytes: bytes)
    }

    private func call(input: inout KeyData, output: inout KeyData) -> kern_return_t {
        guard connection != 0 else { return kIOReturnNotOpen }
        var outputSize = MemoryLayout<KeyData>.stride
        return IOConnectCallStructMethod(
            connection,
            UInt32(Command.kernelIndex.rawValue),
            &input,
            MemoryLayout<KeyData>.stride,
            &output,
            &outputSize
        )
    }

    private func fourCCString(_ value: UInt32) -> String {
        let scalars = [24, 16, 8, 0].compactMap { shift in
            UnicodeScalar((value >> UInt32(shift)) & 0xFF)
        }
        return String(String.UnicodeScalarView(scalars))
    }

    private static func cpuBrandString() -> String {
        var size = 0
        guard sysctlbyname("machdep.cpu.brand_string", nil, &size, nil, 0) == 0, size > 0 else { return "" }
        var buffer = [CChar](repeating: 0, count: size)
        guard sysctlbyname("machdep.cpu.brand_string", &buffer, &size, nil, 0) == 0 else { return "" }
        return String(decoding: buffer.prefix { $0 != 0 }.map(UInt8.init(bitPattern:)), as: UTF8.self)
    }
}
