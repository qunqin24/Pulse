// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import SwiftUI

/// The executable's entry point.
///
/// Claude Code runs this same binary as its status line command (see
/// `StatusLineHook`), which must read stdin, print one line and exit before
/// any of the app starts. Hence a separate entry type from `PulseApp`.
@main
enum PulseMain {
    static func main() {
        // Before everything: it measures its own process and touches nothing of Pulse's.
        if CommandLine.arguments.dropFirst().first == PowerTest.modeArgument {
            PowerTest.run()
        }

        if CommandLine.arguments.dropFirst().first == "--rust-compare" {
            guard CommandLine.arguments.count == 3 else { exit(2) }
            Task { @MainActor in
                let passed = await ReadingComparison.run(CommandLine.arguments[2])
                exit(passed ? 0 : 1)
            }
            dispatchMain()
        }
        if CommandLine.arguments.dropFirst().first == "--rust-switch-check" {
            Task { @MainActor in
                let passed = await CoreSwitchCheck.run()
                print(passed ? "Rust → Swift → Rust: OK" : "Core switch failed")
                exit(passed ? 0 : 1)
            }
            dispatchMain()
        }
        if CommandLine.arguments.dropFirst().first == "--rust-desktop" {
            Task { await DesktopProbe.run() }
            dispatchMain()
        }
        if CommandLine.arguments.contains(StatusLineHook.modeArgument) {
            StatusLineHook.runAsStatusLine()
            exit(0)
        }

        // Registering has to run from this executable, since what gets written
        // into Claude Code's settings is this binary's own path.
        if CommandLine.arguments.contains("--install-statusline") {
            print(StatusLineHook.install() ? "installed" : "failed")
            exit(0)
        }
        if CommandLine.arguments.contains("--uninstall-statusline") {
            print(StatusLineHook.uninstall() ? "uninstalled" : "failed")
            exit(0)
        }

        // Before `LegacyDefaults.migrateIfNeeded()` deliberately: this
        // read-only command may run every few seconds from a status line and
        // must not be what migrates an installation's defaults.
        if CommandLine.arguments.contains(UsageReport.modeArgument) {
            exit(UsageReport.run())
        }

        // Read-only like `--json`, so also before the migration.
        if CommandLine.arguments.contains(RecapReport.modeArgument) {
            RecapReport.run(arguments: CommandLine.arguments)
        }

        // Before anything reads a setting: running from a bundle changes
        // which `UserDefaults` domain that means.
        LegacyDefaults.migrateIfNeeded()

        // After the migration, so it reads the bundle's domain; before the
        // settings are restored, which marks even a fresh install as run.
        UpdateMessage.noteLaunch()
        WindowsNotice.noteLaunch()
        FirstOpening.note()

        PulseApp.main()
    }
}

struct PulseApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate

    var body: some Scene {
        // SwiftUI requires a scene; AppDelegate owns the real settings window.
        // Replacing the standard command keeps Command-, from opening this
        // empty one.
        Settings {
            EmptyView()
        }
        .commands {
            CommandGroup(replacing: .appSettings) {
                Button(String.localized("Settings…")) {
                    appDelegate.showSettings()
                }
                .keyboardShortcut(",", modifiers: .command)
            }
        }
    }
}
