// Copyright (c) 2026 qunqin24. Licensed under the Apache License, Version 2.0.
import Foundation
import Observation

/// The credential typed or read for the provider whose pane is open: the key
/// field, whether it shows what is in it, what the last look through the
/// browsers found, and the two actions that put a credential on disk.
///
/// The shell holds it, because a browser read can outlive the pane that
/// started it (the keychain dialog may stay up while somebody changes pane)
/// and its result is checked against the pane that is showing by then.
@MainActor
@Observable
final class ProviderCredentialModel {
    private let store: UsageStore
    private let settings: AppSettings
    private let navigation: SettingsNavigation
    private let history: AccountHistoryModel

    init(store: UsageStore, settings: AppSettings, navigation: SettingsNavigation, history: AccountHistoryModel) {
        self.store = store
        self.settings = settings
        self.navigation = navigation
        self.history = history
    }

    /// The key field's contents. Seeded from the store when the pane opens;
    /// the store is a file, not something SwiftUI can observe.
    var apiKey = ""
    /// Whether the key field shows what is in it. Hidden again whenever
    /// another pane opens, so a key shown once is not left on screen.
    var revealsKey = false
    var savedKey = ""
    /// What the last look through the browsers found.
    var sessionMessage: String?
    /// The browser read in flight, if any. A read that comes back after the
    /// site changed, the session was forgotten, or a key was saved by hand
    /// finds a different id here and keeps nothing: what it found is the
    /// other host's session, or no longer the one the user chose.
    private var sessionReadID: UUID?

    /// The account pane opened, or its account or its switch changed: what the
    /// store holds is what the field shows.
    func seed(for account: AccountKey) {
        let shown = account.provider
        revealsKey = false
        // Copilot has no key field, but its token lives in the same store
        // and the pane needs to know whether there is one. A gateway's added
        // account has a key of its own, kept under its slot.
        guard settings.isEnabled(account), account.isPrimary || shown.addsAccountsByAddress,
              shown.usesAPIKey || shown == .copilot else {
            apiKey = ""
            savedKey = ""
            return
        }
        // An imported whole session is saved with each cookie's scope; the
        // field shows its cookies as a header, which is what a reader can
        // check or copy. Saving the field as it is changes nothing.
        apiKey = APIKeyStore.key(for: shown, slot: settings.keySlot(for: account)).map(ImportedSession.shown) ?? ""
        savedKey = apiKey
    }

    /// Changing a site discards the saved session, which belongs to the other
    /// host; this is what follows the discard.
    ///
    /// Qoder's and StepFun's, which keep one session for both sites. A
    /// profiled provider's sites keep one each (`siteChanged(for:)`).
    func forgetSession(of provider: Provider, for account: AccountKey) {
        sessionReadID = nil
        guard APIKeyStore.setKey(nil, for: provider) else { return }
        apiKey = ""
        savedKey = ""
        sessionMessage = nil
        store.loadAPIKeys()
        store.resetReading(for: account)
    }

    /// A profiled provider's site changed. Each site keeps its own session,
    /// so nothing is deleted: the field shows the new site's, and a browser
    /// read still out is dropped, since what it finds is the other site's.
    /// The store reloads its keys and refreshes through `onChange`.
    func siteChanged(for account: AccountKey) {
        sessionReadID = nil
        sessionMessage = nil
        seed(for: account)
    }

    /// Finds this provider's session in whichever browser signed in.
    ///
    /// The default browser leads, because that is where the session actually
    /// is — another browser may hold one months out of date, and finding that
    /// is worse than the keychain asking. Whatever turns up goes through the
    /// provider's own filter before it is kept, so only the cookies that
    /// actually authenticate ever reach the store; everything else read along
    /// the way is discarded unseen.
    func readSession(for account: AccountKey) {
        // Devin's credential is not a cookie and is not saved: the service
        // reads it from the browser on every pass, so this button's job is to
        // say whether there is one to read and where it was found.
        guard account.provider.usesSessionCookie else {
            readBrowserStorage(for: account)
            return
        }

        // Named, that one and no other. Left on Default browser, this Mac's
        // default browser and no other.
        let chosen = settings.sessionBrowser(for: account).map { [$0] }
        let browsers = chosen ?? BrowserCookies.defaultOnly(among: BrowserCookies.present())
        let asked = chosen ?? BrowserCookies.preferred().map { [$0] } ?? []

        guard !browsers.isEmpty else {
            sessionMessage = BrowserCookies.refusalMessage(BrowserCookies.refused(asked))
                ?? (chosen == nil
                    ? String.localized("Pulse can't read your default browser. Choose a browser from the list.")
                    : String.localized("No browser cookie store was found."))
            return
        }

        Task { [self] in
            // Off the main thread: this opens a database or two and may ask
            // the keychain, and the settings window should not freeze while it
            // does.
            // **Which site, and which cookies of it are worth keeping.** Two
            // providers read a session now, and the normalizer is the thing
            // that decides what leaves the browser — a shared one that kept
            // everything it found would forward whichever cookie either site
            // adds next.
            //
            // **Exhaustive, no `default`.** A fall-through would hand the next
            // provider added Ollama's host and Ollama's filter, and it would
            // find nothing and say so in that provider's own pane — the
            // failure `Provider.soleRoute` was made exhaustive to prevent,
            // where Grok's pane described Antigravity's language server.
            let host: String
            let keep: @Sendable (String) -> String?
            // Whether the session is saved with each cookie's scope and its
            // browser (`ImportedSession`) rather than as one header.
            var scoped = false
            if let written = account.provider.handWritten {
                switch written {
                case .ollamaCloud:
                    host = "ollama.com"
                    keep = { try? OllamaSessionCookie.normalize($0) }
                case .xiaomiMiMo:
                    host = XiaomiMiMoClient.host
                    keep = { try? XiaomiMiMoCookie.normalize($0) }
                // The chosen site's host and no other: `qoder.com.cn`'s session
                // is not `qoder.com`'s, and is never read on its behalf.
                case .qoder:
                    host = settings.qoderSite.host
                    keep = { try? QoderCookie.normalize($0) }
                // Likewise StepFun: the chosen console's host only.
                case .stepFun:
                    host = settings.stepFunSite.host
                    keep = { try? StepFunCookie.normalize($0) }
                case .claudeCode, .codex, .kiro, .antigravity, .cursor, .openCodeGo,
                     .kimiCode, .zai, .glmCoding, .minimax, .copilot,
                     .grok, .grokBot, .volcengine, .commandCode, .deepSeek, .devin,
                     .sub2api, .newAPI, .v2ex, .pulseExtension:
                    // Not session-based: `readSession` sends those to
                    // `readBrowserStorage` before it gets here.
                    return
                }
            } else {
                // The profile names the host and the cookies worth keeping —
                // the chosen site's, for a provider with more than one.
                guard case .sessionCookie(let profileHost, let cookies) = account.provider.profile?.credential
                else { return }
                let site = settings.profileSite(for: account.provider)
                host = site?.host ?? profileHost
                let kept = site?.cookies ?? cookies
                keep = { ProviderProfile.keep($0, cookies: kept) }
                // A whole session is every cookie for the host and its
                // subdomains, so each one keeps where it may be sent. Named
                // cookies are kept by name, as before.
                scoped = kept == ProviderProfile.wholeSession
            }

            // The chosen site's entry as the read starts, so what it finds is
            // kept where that site's session goes and nowhere else.
            let slot = settings.keySlot(for: account)
            let readID = UUID()
            sessionReadID = readID
            let found = await Task.detached(priority: .userInitiated) {
                BrowserCookies.session(forHost: host, allowing: browsers, keep: keep)
            }.value

            // **Still the read the user is waiting for, for the same host.**
            // Switching Qoder's or StepFun's site while the keychain prompt was
            // up used to save the old site's session after the switch had
            // cleared it, and the refresh that followed sent it to the new
            // site. Checked before anything is stored, not only before the
            // message is shown.
            guard sessionReadID == readID, Self.sessionHost(for: account.provider, settings: settings) ?? host == host else {
                return
            }
            sessionReadID = nil

            if let found {
                let saved = scoped && !found.cookies.isEmpty
                    ? ImportedSession(browser: found.browser, cookies: found.cookies).encoded() ?? found.header
                    : found.header
                guard saveCredential(saved, for: account, slot: slot) else { return }
                // The keychain dialog may outlive the pane that opened it.
                if navigation.pane == .account(account) {
                    apiKey = ImportedSession.shown(saved)
                    savedKey = apiKey
                    sessionMessage = String.localized("Read from \(found.browser.name).")
                }
                return
            }

            // A store macOS kept shut is said as that, not as a missing
            // sign-in (issue #101).
            let refused = await Task.detached(priority: .userInitiated) {
                BrowserCookies.refused(browsers)
            }.value
            if navigation.pane == .account(account), let message = BrowserCookies.refusalMessage(refused) {
                sessionMessage = message
                return
            }

            if navigation.pane == .account(account) {
                let signIn = settings.profileSite(for: account.provider)?.signIn ?? host
                // Named per provider for the same reason the switch above is
                // exhaustive: a shared sentence would send somebody to the
                // wrong site.
                sessionMessage = switch account.provider {
                case .xiaomiMiMo:
                    String.localized("No Xiaomi session found. Sign in at platform.xiaomimimo.com first.")
                case .qoder:
                    String.localized("No Qoder session found. Sign in at \(settings.qoderSite.host) first.")
                case .stepFun:
                    String.localized("No StepFun session found. Sign in at \(settings.stepFunSite.host) first.")
                case _ where account.provider.profile != nil:
                    String.localized("No session found. Sign in at \(signIn) first.")
                default:
                    String.localized("No Ollama session found. Sign in at ollama.com first.")
                }
            }
        }
    }

    /// Devin: look now, say what was found, and ask for a refresh.
    ///
    /// **Nothing is stored.** A saved copy would be a second place for the
    /// session to go stale and the one that cannot renew itself; reading it
    /// each pass costs about forty milliseconds and is always current.
    private func readBrowserStorage(for account: AccountKey) {
        let chosen = settings.sessionBrowser(for: account)
        let browsers = chosen.map { [$0] } ?? BrowserCookies.defaultOnly(among: ChromiumLocalStorage.present())
        guard !browsers.isEmpty else {
            sessionMessage = chosen == nil
                ? String.localized("Pulse can't read your default browser. Choose a browser from the list.")
                : String.localized("No Chromium browser was found.")
            return
        }

        // A profiled provider's sign-in is saved like a pasted key, because
        // its fetch reads the credential it is handed and never the browser.
        if case .browserStorage(let origin, let keys) = account.provider.profile?.credential {
            Task { [self] in
                let found = await Task.detached(priority: .userInitiated) {
                    ChromiumLocalStorage.find(
                        origin: origin,
                        in: browsers,
                        accept: { ProviderProfile.storageCredential(from: $0, keys: keys) != nil }
                    )
                }.value
                guard let found, let credential = ProviderProfile.storageCredential(from: found.values, keys: keys),
                      saveCredential(credential, for: account, slot: settings.keySlot(for: account))
                else {
                    if navigation.pane == .account(account) {
                        let host = URL(string: origin)?.host() ?? origin
                        sessionMessage = String.localized("No session found. Sign in at \(host) first.")
                    }
                    return
                }
                if navigation.pane == .account(account) {
                    apiKey = credential
                    savedKey = credential
                    sessionMessage = String.localized("Read from \(found.browser.name).")
                }
            }
            return
        }

        Task { [self] in
            // Off the main thread: it opens every table in a browser profile's
            // storage, and the settings window should not freeze while it does.
            let found = await Task.detached(priority: .userInitiated) {
                DevinUsageService.fromBrowser(chosen)
            }.value

            guard navigation.pane == .account(account) else { return }
            guard let found else {
                sessionMessage = String.localized("No Devin session found. Sign in at app.devin.ai first.")
                return
            }

            sessionMessage = String.localized("Read from \(found.browser.name).")
            store.refresh(account)
        }
    }

    /// The host a site-dependent provider's session is read for now, or nil
    /// for one whose host does not move.
    static func sessionHost(for provider: Provider, settings: AppSettings) -> String? {
        switch provider {
        case .qoder: settings.qoderSite.host
        case .stepFun: settings.stepFunSite.host
        default: settings.profileSite(for: provider)?.host
        }
    }

    func saveKey(for account: AccountKey) {
        // A key typed and saved by hand outranks a browser read still out.
        sessionReadID = nil
        // Only call it saved if it was. Otherwise the Save button greys out
        // over a key that never reached disk.
        guard saveCredential(apiKey, for: account, slot: settings.keySlot(for: account)) else { return }
        savedKey = apiKey
        // Including the history, which otherwise keeps saying there is no key
        // until the pane is left and come back to.
        Task { [self] in await history.load() }
    }

    private func saveCredential(_ credential: String, for account: AccountKey, slot: String?) -> Bool {
        let previous = APIKeyStore.key(for: account.provider, slot: slot) ?? ""
        guard APIKeyStore.setKey(credential, for: account.provider, slot: slot) else { return false }
        store.loadAPIKeys()
        if previous == credential.trimmingCharacters(in: .whitespacesAndNewlines) {
            store.refresh(account)
        } else {
            store.resetReading(for: account)
        }
        return true
    }
}
