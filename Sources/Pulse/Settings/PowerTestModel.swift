// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import Observation

/// Runs `Pulse --power-test` for Settings → About. The shell keeps it, so the
/// test goes on while another pane is looked at; closing the window ends it.
@MainActor
@Observable
final class PowerTestModel {
    enum State: Equatable {
        case idle
        case running
        case cancelled
        case failed
        case done(PowerTest.Report)
    }

    private(set) var state: State

    @ObservationIgnored private let executable: URL?
    @ObservationIgnored private let arguments: [String]
    @ObservationIgnored private var process: Process?

    init(
        executable: URL? = Bundle.main.executableURL,
        arguments: [String] = [PowerTest.modeArgument],
        state: State = .idle
    ) {
        self.executable = executable
        self.arguments = arguments
        self.state = state
    }

    var isRunning: Bool { state == .running }

    func start() {
        guard !isRunning else { return }
        guard let executable else {
            state = .failed
            return
        }
        let process = Process()
        let output = Pipe()
        process.executableURL = executable
        process.arguments = arguments
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        process.standardInput = FileHandle.nullDevice
        // The report is a few hundred bytes, far less than a pipe holds, so it
        // is read once the process has ended.
        process.terminationHandler = { [weak self] ended in
            let data = output.fileHandleForReading.readDataToEndOfFile()
            let status = ended.terminationStatus
            Task { @MainActor in self?.finish(ended, status: status, data: data) }
        }
        do {
            try process.run()
            self.process = process
            state = .running
        } catch {
            state = .failed
        }
    }

    func cancel() {
        guard isRunning else { return }
        let running = process
        process = nil
        state = .cancelled
        running?.terminate()
    }

    private func finish(_ ended: Process, status: Int32, data: Data) {
        // A cancelled run, or one replaced since, has nothing to say.
        guard ended === process else { return }
        process = nil
        state = Self.result(status: status, data: data)
    }

    static func result(status: Int32, data: Data) -> State {
        guard status == 0, let report = try? JSONDecoder().decode(PowerTest.Report.self, from: data) else {
            return .failed
        }
        return .done(report)
    }
}
