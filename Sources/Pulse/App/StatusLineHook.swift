// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import AppKit
import Foundation

/// Pulse's side of Claude Code's status line.
///
/// Claude Code publishes no usage figure Pulse could read: transcripts carry
/// token counts but no limits, and `rateLimits` appears only on a rate-limit
/// *error*. It does pipe a JSON blob to the registered status line command
/// after every response (code.claude.com/docs/en/statusline), carrying
/// `rate_limits.five_hour` and `rate_limits.seven_day` with the official
/// `used_percentage` and `resets_at`.
///
/// So Pulse registers itself as that command: `Pulse --statusline` reads the
/// blob from stdin, keeps the usage part, and prints a status line back.
///
/// This is a push, not a pull: figures refresh only while a Claude Code session
/// runs, which is why `ClaudeCodeUsageService` reports the reading's age.
enum StatusLineHook {
    /// Where the captured usage is parked for the app to pick up.
    static var cacheFile: URL {
        URL(fileURLWithPath: ProviderInputs.current.home())
            .appending(path: ".claude/pulse-usage.json")
    }

    static var settingsFile: URL {
        URL(fileURLWithPath: ProviderInputs.current.home())
            .appending(path: ".claude/settings.json")
    }

    /// The argument that switches the executable out of app mode.
    static let modeArgument = "--statusline"

    /// Reads one status line payload from stdin, banks the usage figures, and
    /// prints the line Claude Code should show.
    ///
    /// Anything unexpected is swallowed on purpose: this runs inside someone's
    /// editor after every response, and a status line that errors out or hangs
    /// is far worse than one that says nothing.
    static func runAsStatusLine() {
        let input = FileHandle.standardInput.readDataToEndOfFile()

        guard
            let root = try? JSONSerialization.jsonObject(with: input) as? [String: Any]
        else { return }

        if let limits = root["rate_limits"] as? [String: Any] {
            capture(limits)
        }

        if let chained = chainedOutput(for: input) {
            print(chained, terminator: "")
        } else {
            print(defaultLine(root), terminator: "")
        }
    }

    /// Writes the reading somewhere the app can read it, replacing the file in
    /// one step so the app never catches it half-written.
    private static func capture(_ limits: [String: Any]) {
        let payload: [String: Any] = [
            "capturedAt": Date().timeIntervalSince1970,
            "rate_limits": limits
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: payload) else { return }

        let temporary = cacheFile.appendingPathExtension("tmp-\(ProcessInfo.processInfo.processIdentifier)")
        try? FileManager.default.createDirectory(
            at: cacheFile.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        guard (try? data.write(to: temporary)) != nil else { return }
        _ = try? FileManager.default.replaceItemAt(cacheFile, withItemAt: temporary)
    }

    /// If the user already had a status line before Pulse took the slot, run it
    /// with the same input and show its output, so installing Pulse doesn't
    /// quietly throw away their own status line.
    private static func chainedOutput(for input: Data) -> String? {
        guard let command = UserDefaults.standard.string(forKey: Key.previousCommand),
              !command.isEmpty
        else { return nil }

        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/sh")
        process.arguments = ["-c", command]

        let stdin = Pipe(), stdout = Pipe()
        process.standardInput = stdin
        process.standardOutput = stdout
        process.standardError = FileHandle.nullDevice

        guard (try? process.run()) != nil else { return nil }
        stdin.fileHandleForWriting.write(input)
        try? stdin.fileHandleForWriting.close()

        let data = stdout.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        return String(data: data, encoding: .utf8)
    }

    /// What Pulse shows when it owns the status line outright: the two limits,
    /// which is the reason the hook is there in the first place.
    private static func defaultLine(_ root: [String: Any]) -> String {
        let limits = root["rate_limits"] as? [String: Any]

        let parts = [("five_hour", "5h"), ("seven_day", "7d")].compactMap { key, label -> String? in
            guard
                let window = limits?[key] as? [String: Any],
                let percent = Self.percent(window["used_percentage"])
            else { return nil }
            return "\(label) \(Int(percent.rounded()))%"
        }

        let model = (root["model"] as? [String: Any])?["display_name"] as? String
        return ([model] + parts).compactMap { $0 }.joined(separator: "  ·  ")
    }

    static func percent(_ value: Any?) -> Double? {
        let number = (value as? Double) ?? (value as? Int).map(Double.init)
        // Claude Code has shipped builds where this field leaked the epoch
        // reset time instead of a percentage; anything past 101 is not a
        // percentage, so drop it rather than draw a full ring from it.
        guard let number, number >= 0, number <= 101 else { return nil }
        return number
    }

    static var isInstalled: Bool {
        guard let settings = readSettings(),
              let line = settings["statusLine"] as? [String: Any],
              let command = line["command"] as? String
        else { return false }
        return command.contains(modeArgument)
    }

    /// Points Claude Code's status line at this executable, remembering any
    /// command that was already there so it can be chained and later restored.
    @discardableResult
    static func install() -> Bool {
        // A file that exists but will not parse must be left alone: `?? [:]`
        // once replaced an unreadable settings.json wholesale, losing every
        // permission, hook and model setting. `JSONSerialization` refuses things
        // Claude Code tolerates, comments among them.
        guard let existing = currentSettings() else { return false }
        var settings = existing

        if let previous = settings["statusLine"] as? [String: Any],
           let command = previous["command"] as? String,
           !command.contains(modeArgument) {
            UserDefaults.standard.set(command, forKey: Key.previousCommand)
        }

        let executable = ProcessInfo.processInfo.arguments.first.map {
            URL(fileURLWithPath: $0).standardizedFileURL.path
        } ?? Bundle.main.executablePath ?? ""

        settings["statusLine"] = [
            "type": "command",
            "command": "\"\(executable)\" \(modeArgument)"
        ]
        return writeSettings(settings)
    }

    /// Puts the status line back the way it was.
    @discardableResult
    static func uninstall() -> Bool {
        guard var settings = readSettings() else { return false }

        if let previous = UserDefaults.standard.string(forKey: Key.previousCommand), !previous.isEmpty {
            settings["statusLine"] = ["type": "command", "command": previous]
        } else {
            settings.removeValue(forKey: "statusLine")
        }
        UserDefaults.standard.removeObject(forKey: Key.previousCommand)

        return writeSettings(settings)
    }

    /// Rewrites the registered path when the executable has moved, which it
    /// does whenever the project is rebuilt somewhere else.
    static func repairPathIfNeeded() {
        guard isInstalled else { return }
        guard let settings = readSettings(),
              let line = settings["statusLine"] as? [String: Any],
              let command = line["command"] as? String
        else { return }

        let executable = ProcessInfo.processInfo.arguments.first.map {
            URL(fileURLWithPath: $0).standardizedFileURL.path
        } ?? ""
        guard !executable.isEmpty, !command.contains(executable) else { return }

        install()
    }

    /// The settings as they stand, or nil when there is a file here that
    /// cannot be read. An *absent* file is an empty dictionary — there is
    /// nothing to lose by creating one.
    private static func currentSettings() -> [String: Any]? {
        guard FileManager.default.fileExists(atPath: settingsFile.path) else { return [:] }
        return readSettings()
    }

    private static func readSettings() -> [String: Any]? {
        guard let data = try? Data(contentsOf: settingsFile),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else { return nil }
        return root
    }

    private static func writeSettings(_ settings: [String: Any]) -> Bool {
        guard let data = try? JSONSerialization.data(
            withJSONObject: settings,
            options: [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        ) else { return false }

        // Keep a copy of the file as it was before Pulse first touched it.
        let backup = settingsFile.appendingPathExtension("pulse-backup")
        if !FileManager.default.fileExists(atPath: backup.path),
           let original = try? Data(contentsOf: settingsFile) {
            try? original.write(to: backup)
        }

        return (try? data.write(to: settingsFile)) != nil
    }

    /// Asks — once, ever — whether to connect the status line.
    ///
    /// Without it Pulse works only while Claude Code's saved login is fresh: a
    /// few hours after use, and never when someone opens their Mac wanting to
    /// know what is left.
    ///
    /// Still a question, not a default: connecting writes into *another
    /// program's* configuration and changes what it prints. Selecting Claude
    /// permits reading its login, not editing its configuration.
    ///
    /// Asked when Settings is opened after a read that found the login expired
    /// (`loginHadExpired`), and never again: the reply is recorded before the
    /// alert is shown, so a crash mid-question cannot turn into a second one.
    /// It used to follow the first choice of services at once, before any
    /// usage had been shown, asking to edit a file for a reason nobody had met. Declining is not a dead end: the row in Settings
    /// stays, and an expired login says where to find it.
    @MainActor
    static func offerIfNeeded(after usage: ProviderUsage) {
        guard loginHadExpired(usage) else { return }
        let defaults = UserDefaults.standard
        guard !defaults.bool(forKey: Key.offered) else { return }

        // Nothing to offer someone who doesn't have Claude Code.
        guard FileManager.default.fileExists(atPath: settingsFile.deletingLastPathComponent().path) else {
            return
        }

        defaults.set(true, forKey: Key.offered)
        guard !isInstalled else { return }

        let alert = NSAlert()
        alert.messageText = .localized("Keep reading Claude Code's usage after its login expires?")
        alert.informativeText = .localized("Claude Code's saved login lasts a few hours, and only Claude Code can renew it. Claude Code also sends your limits to the registered status line command; with Pulse as that command, usage stays current after the login expires.\n\nThis edits ~/.claude/settings.json and the status line at the bottom of your Claude Code sessions. Your existing status line keeps working, and you can disconnect in Settings.")
        alert.addButton(withTitle: .localized("Connect"))
        alert.addButton(withTitle: .localized("Not now"))

        // An .accessory app has to bring itself forward or the question opens
        // behind whatever the user was looking at.
        NSApp.activate(ignoringOtherApps: true)
        guard alert.runModal() == .alertFirstButtonReturn else { return }
        guard install() else {
            // Refusing to touch an unreadable settings.json is the right
            // answer, but silently is not: the question never comes back.
            let failed = NSAlert()
            failed.messageText = .localized("Couldn't connect the status line")
            failed.informativeText = .localized("~/.claude/settings.json couldn't be read, and Pulse won't overwrite a file it doesn't understand. Check it, then connect from Settings.")
            failed.runModal()
            return
        }
    }

    /// Whether the last read met an expired login and nothing live answered instead. A reading kept from before the
    /// failure is still a failure, so the attempts are looked at and not only what is shown.
    static func loginHadExpired(_ usage: ProviderUsage) -> Bool {
        if case .live = usage.state { return false }
        return usage.state == .unavailable(.claudeLoginExpired)
            || usage.attempts.contains { $0.state == .unavailable(.claudeLoginExpired) }
    }

    private enum Key {
        static let previousCommand = "statusLine.previousCommand"
        /// Whether the question has been put, regardless of the answer.
        static let offered = "statusLine.offered"
    }
}
