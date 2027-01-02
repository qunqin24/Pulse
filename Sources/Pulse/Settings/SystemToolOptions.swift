// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.

/// One setting that belongs to a single utility, and so is drawn on that tool's
/// page. What every tool shares stays on Settings → Utilities.
///
/// A new one is a case here, its place in `SystemTool.options`, and its row in
/// `SystemToolOptionRow`. The page, the chevron on the overview and the
/// sidebar's search follow from the list.
enum SystemToolOption: Hashable {
    case memoryFormula
    case smoothGPU
    case detail(SystemToolDetail)

    var isAvailable: Bool {
        switch self {
        case .memoryFormula: true
        case .smoothGPU: SystemTool.gpu.isAvailable
        case .detail(let detail): detail.isAvailable
        }
    }

    var title: String {
        switch self {
        case .memoryFormula: .localized("Memory formula")
        case .smoothGPU: .localized("Smooth GPU reading")
        case .detail(let detail): detail.title
        }
    }
}

extension SystemTool {
    /// The tool's own settings that this Mac can use, in the order its page draws them.
    var options: [SystemToolOption] {
        let all: [SystemToolOption] = switch self {
        case .cpu: [.detail(.cpuCores)]
        case .gpu: [.smoothGPU, .detail(.gpuBreakdown)]
        case .memory: [.memoryFormula, .detail(.memoryBreakdown)]
        case .battery, .network: []
        }
        return all.filter(\.isAvailable)
    }

    /// A tool with nothing of its own to set is a switch on the overview and no more.
    var hasSettingsPage: Bool { isAvailable && !options.isEmpty }

    var symbol: PulseSymbol {
        switch self {
        case .battery: .battery
        case .cpu: .cpu
        case .gpu: .circuitBoard
        case .memory: .memoryStick
        case .network: .arrowUpDown
        }
    }

    /// What the row with its switch says it shows.
    var explanation: String {
        switch self {
        case .battery: .localized("The charge that is left, with that of connected Bluetooth devices on its card. Turns red at 20% while on battery.")
        case .cpu: .localized("How much of the processor is in use. Turns red at 90%.")
        case .gpu: .localized("How much of the graphics processor is in use. Turns red at 90%.")
        case .memory: .localized("How much memory is in use. macOS normally uses most of it, so the colour follows memory pressure instead.")
        case .network: .localized("The current download and upload speed over Wi-Fi and cable, the local network included.")
        }
    }
}
