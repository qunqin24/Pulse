// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation

extension Provider {
    /// Whether nothing can be read until the person has entered a key, read a browser session or signed in under
    /// Settings, so that finding the tool on this Mac is not enough. The chooser says so, and leaves these out of
    /// the ones it checks by itself: a rail of rings with nothing in them is a poor first look.
    var needsSetupInSettings: Bool {
        guard let written = handWritten else {
            guard let profile, !profile.asksItsApp, !profile.sourceOptions.contains(.savedLogin) else { return false }
            return switch profile.credential {
            case .localLogin, .apiKey(optional: true): false
            case .apiKey(optional: false), .sessionCookie, .browserStorage, .keyAndAddress: true
            }
        }
        return switch written {
        case .claudeCode, .codex, .kiro, .antigravity, .cursor, .grok, .grokBot, .openCodeGo, .glmCoding,
             .commandCode, .devin, .volcengine, .pulseExtension: false
        case .ollamaCloud, .xiaomiMiMo, .qoder, .stepFun, .copilot, .kimiCode, .zai, .minimax, .deepSeek, .v2ex,
             .sub2api, .newAPI: true
        }
    }

    /// Shown before enabling a provider, both in the chooser and in Settings.
    /// Pure copy: drawing this must never inspect the credentials it describes.
    var monitoringAccessDescription: String {
        guard let written = handWritten else { return profile?.accessDescription() ?? "" }
        return switch written {
        case .claudeCode:
            .localized("Reads Claude Code's saved login from Keychain or its credentials file. May ask for Keychain access, including Claude Desktop's cookie storage.")
        case .codex:
            .localized("Reads ~/.codex/auth.json and may run codex app-server with its saved login. Pulse does not request Keychain access.")
        case .kiro:
            .localized("Runs Kiro CLI's native ACP usage method with its saved login. Pulse does not read or store Kiro credentials.")
        case .antigravity:
            .localized("Reads the running editor's local language server and connection token, or runs the agy CLI with its saved login. Pulse does not request Keychain access.")
        case .cursor:
            .localized("Reads the login saved in Grok Build's local database. No Keychain prompt.")
        case .grokBot:
            .localized("Uses the Grok Build account you sign in to in Settings, or the login the Grok Build app saved.")
        case .grok:
            .localized("Reads the login saved in ~/.grok/auth.json. No Keychain prompt.")
        case .openCodeGo:
            .localized("Uses a key entered in Settings, or reads OpenCode's auth.json. No Keychain prompt.")
        case .glmCoding:
            .localized("Uses a key entered in Settings, or reads the saved GLM key files. No Keychain prompt.")
        case .commandCode:
            .localized("Uses a key entered in Settings, or reads ~/.commandcode/auth.json. No Keychain prompt.")
        case .devin:
            .localized("Reads Devin's web login from local Chromium browsers without a prompt; may also read the desktop app's saved plan.")
        case .volcengine:
            .localized("Runs arkcli with its saved login, or uses access keys entered in Settings. Pulse does not request Keychain access.")
        case .ollamaCloud, .xiaomiMiMo, .qoder, .stepFun:
            .localized("Uses a browser session you import in Settings. Importing may ask for browser Keychain access.")
        case .copilot:
            .localized("Uses the GitHub login you connect in Settings. No Keychain prompt.")
        case .kimiCode, .zai, .minimax, .deepSeek, .v2ex:
            .localized("Uses only the API key you enter in Settings. No Keychain prompt.")
        // The key goes nowhere but the reader's own server.
        case .sub2api, .newAPI:
            .localized("Sends the key you enter only to the server address you enter. No Keychain prompt.")
        // A program Pulse has not reviewed: say what Pulse gives it (nothing).
        case .pulseExtension:
            .localized("Runs a program from your extensions folder on the refresh schedule. Pulse passes it no credentials; what it reads and where it connects are up to the program.")
        }
    }
}
