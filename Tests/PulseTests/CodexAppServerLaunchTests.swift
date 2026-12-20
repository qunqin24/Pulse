import Foundation
import Testing
@testable import Pulse

/// What `codex app-server` is started with.
///
/// With plugins on, Codex 0.145.0's app server downloads the whole global
/// plugin directory at startup (about 221 MB cached, at least 127 pages) and
/// does it again on every start. Pulse's helper turns plugins off for itself.
///
/// Driven against a stand-in `codex` (a Perl script, always on macOS) that
/// logs its arguments and answers every request, so no real CLI is needed.
@Suite("Codex app server launch")
struct CodexAppServerLaunchTests {
    /// The stand-ins that exit at once leave Pulse writing `initialize` into a
    /// closed pipe. The app ignores SIGPIPE process-wide (`AppDelegate`); the
    /// test runner does not, and on a slow CI machine the signal killed it.
    init() {
        signal(SIGPIPE, SIG_IGN)
    }

    private enum Behaviour {
        case answers
        /// An older CLI: exits at once when given `-c`.
        case refusesOverride
        /// Dies whatever it is given.
        case dies
    }

    private static func fakeCodex(_ behaviour: Behaviour) throws -> (executable: URL, log: URL, cleanup: () -> Void) {
        let folder = FileManager.default.temporaryDirectory
            .appending(path: "PulseTests.codex.\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let log = folder.appending(path: "arguments.log")
        let executable = folder.appending(path: "codex")
        let exit: String
        switch behaviour {
        case .answers: exit = ""
        case .refusesOverride: exit = "exit 2 if $ARGV[0] eq '-c';"
        case .dies: exit = "exit 3;"
        }
        let script = """
        #!/usr/bin/perl
        $| = 1;
        open(my $f, '>>', '\(log.path)'); print $f join(' ', @ARGV), "\\n"; close $f;
        \(exit)
        while (my $line = <STDIN>) {
            if ($line =~ /"id"\\s*:\\s*(\\d+)/) { print "{\\"jsonrpc\\":\\"2.0\\",\\"id\\":$1,\\"result\\":{}}\\n"; }
        }
        """
        try script.write(to: executable, atomically: true, encoding: .utf8)
        try FileManager.default.setAttributes([.posixPermissions: 0o755], ofItemAtPath: executable.path)
        return (executable, log, { try? FileManager.default.removeItem(at: folder) })
    }

    private static func launches(_ log: URL) -> [String] {
        ((try? String(contentsOf: log, encoding: .utf8)) ?? "")
            .split(separator: "\n").map(String.init)
    }

    @Test("the helper starts with plugins off, through a config key rather than --disable")
    func pluginsOff() async throws {
        #expect(CodexAppServer.arguments == ["-c", "features.plugins=false", "app-server"])

        let fake = try Self.fakeCodex(.answers)
        defer { fake.cleanup() }
        let server = CodexAppServer(executable: fake.executable, requestTimeout: .seconds(5))

        _ = try await server.rateLimits()
        _ = try await server.models()
        await server.shutDown()

        // One start for both requests, and with the override.
        #expect(Self.launches(fake.log) == ["-c features.plugins=false app-server"])
    }

    @Test("a CLI that refuses the override gets the plain command, and keeps it")
    func olderCLI() async throws {
        let fake = try Self.fakeCodex(.refusesOverride)
        defer { fake.cleanup() }
        let server = CodexAppServer(executable: fake.executable, requestTimeout: .seconds(5))

        _ = try await server.rateLimits()
        await server.shutDown()
        _ = try await server.rateLimits()
        await server.shutDown()

        #expect(Self.launches(fake.log) == [
            "-c features.plugins=false app-server",
            "app-server",
            // Restarted later: straight to what worked.
            "app-server",
        ])
    }

    @Test("a helper that dies either way does not lose the override")
    func diesEitherWay() async throws {
        let fake = try Self.fakeCodex(.dies)
        defer { fake.cleanup() }
        let server = CodexAppServer(executable: fake.executable, requestTimeout: .seconds(5))

        await #expect(throws: (any Error).self) { _ = try await server.rateLimits() }
        await #expect(throws: (any Error).self) { _ = try await server.rateLimits() }

        #expect(Self.launches(fake.log) == [
            "-c features.plugins=false app-server", "app-server",
            "-c features.plugins=false app-server", "app-server",
        ])
    }
}
