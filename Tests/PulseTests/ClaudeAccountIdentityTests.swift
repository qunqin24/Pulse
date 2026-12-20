import Foundation
import Testing
@testable import Pulse

/// Which account the CLI is signed in to, and which profiles may say so.
@Suite("Claude account identity")
struct ClaudeAccountIdentityTests {
    private static func profile(
        account: String,
        email: String? = nil,
        organization: String? = nil
    ) -> [String: Any] {
        var accountNode: [String: Any] = ["uuid": account]
        if let email { accountNode["email_address"] = email }
        var root: [String: Any] = ["account": accountNode]
        if let organization { root["organization"] = ["uuid": organization] }
        return root
    }

    @Test("an added account's profile never replaces the CLI account's identity")
    func addedAccountDoesNotOverwritePrimary() {
        let (defaults, cleanup) = TestDefaults.make("ClaudeAccountIdentity")
        defer { cleanup() }

        let primary = AccountKey(.claudeCode)
        let added = AccountKey(.claudeCode, slot: "work")
        let cli = ClaudeAccountIdentity.fingerprint(
            fromProfile: Self.profile(account: "cli", email: "cli@example.com")
        )
        let other = ClaudeAccountIdentity.fingerprint(
            fromProfile: Self.profile(account: "other", email: "other@example.com")
        )

        ClaudeAccountIdentity.remember(cli, for: primary, defaults: defaults)
        ClaudeAccountIdentity.remember(other, for: added, defaults: defaults)

        #expect(ClaudeAccountIdentity.remembered(defaults: defaults) == cli)
        #expect(ClaudeAccountIdentity.maySubstitute(cli, defaults: defaults))
        #expect(!ClaudeAccountIdentity.maySubstitute(other, defaults: defaults))
    }

    @Test("an added account cannot seed the identity before the CLI has one")
    func addedAccountDoesNotSeed() {
        let (defaults, cleanup) = TestDefaults.make("ClaudeAccountIdentity")
        defer { cleanup() }

        let added = AccountKey(.claudeCode, slot: "work")
        let other = ClaudeAccountIdentity.fingerprint(fromProfile: Self.profile(account: "other"))

        ClaudeAccountIdentity.remember(other, for: added, defaults: defaults)

        #expect(ClaudeAccountIdentity.remembered(defaults: defaults) == nil)
        // Unknown still permits the desktop route.
        #expect(ClaudeAccountIdentity.maySubstitute(other, defaults: defaults))
    }

    @Test("the primary CLI profile is remembered in the injected preferences")
    func primaryIsRemembered() {
        let (defaults, cleanup) = TestDefaults.make("ClaudeAccountIdentity")
        defer { cleanup() }

        let primary = AccountKey(.claudeCode)
        let actual = ClaudeAccountIdentity.fingerprint(
            fromProfile: Self.profile(
                account: "CLI-1",
                email: "CLI@Example.com",
                organization: "ORG-1"
            )
        )

        ClaudeAccountIdentity.remember(actual, for: primary, defaults: defaults)

        #expect(ClaudeAccountIdentity.remembered(defaults: defaults) == actual)
        #expect(actual.accounts == ["cli-1"])
        #expect(actual.emails == ["cli@example.com"])
        #expect(actual.organizations == ["org-1"])
    }

    @Test("after an upgrade the old record is ignored, and the fallback stays available until the CLI's profile answers")
    func upgrade() throws {
        let (defaults, cleanup) = TestDefaults.make("ClaudeLegacyIdentity")
        defer { cleanup() }
        let oldKey = "claudeCode.accountFingerprint"
        let other = ClaudeAccountIdentity.Fingerprint(accounts: ["other"])
        let primary = ClaudeAccountIdentity.Fingerprint(accounts: ["cli"])
        defaults.set(try JSONEncoder().encode(other), forKey: oldKey)
        #expect(ClaudeAccountIdentity.remembered(defaults: defaults) == nil)
        // Unknown, with or without a CLI login: the fallback is not withheld.
        #expect(ClaudeAccountIdentity.maySubstitute(other, defaults: defaults))
        #expect(ClaudeAccountIdentity.maySubstitute(primary, defaults: defaults))
        ClaudeAccountIdentity.remember(primary, for: AccountKey(.claudeCode), defaults: defaults)
        #expect(defaults.data(forKey: oldKey) == nil)
        #expect(ClaudeAccountIdentity.maySubstitute(primary, defaults: defaults))
        #expect(!ClaudeAccountIdentity.maySubstitute(other, defaults: defaults))
    }

    @Test("A changed Claude token supersedes an old plan lookup even after switching back")
    func latePlan() async {
        let plans = ClaudeCodeUsageService.ClaudePlan()
        let primary = AccountKey(.claudeCode)
        let first = await plans.login(for: primary, token: "a")
        _ = await plans.login(for: AccountKey(.claudeCode, slot: "work"), token: "c")
        #expect(await plans.login(for: primary, token: "a") == first)
        let second = await plans.login(for: primary, token: "b")
        let latest = await plans.login(for: primary, token: "a")
        #expect(first != second)
        #expect(first != latest)
        #expect(await plans.plan(for: primary, login: first, token: "a") == nil)
    }

    @Test("identity comparison requires a shared identifier where both sides state one")
    func compare() {
        let one = ClaudeAccountIdentity.Fingerprint(
            accounts: ["a"],
            organizations: ["org-a"],
            emails: ["one@example.com"]
        )
        let samePerson = ClaudeAccountIdentity.Fingerprint(
            accounts: [],
            organizations: ["org-b"],
            emails: ["one@example.com"]
        )
        let sameOrganization = ClaudeAccountIdentity.Fingerprint(
            accounts: ["b"],
            organizations: ["org-a"],
            emails: ["two@example.com"]
        )
        let differentPerson = ClaudeAccountIdentity.Fingerprint(
            accounts: ["b"],
            organizations: ["org-b"],
            emails: ["two@example.com"]
        )

        #expect(ClaudeAccountIdentity.compare(one, samePerson) == .same)
        #expect(ClaudeAccountIdentity.compare(one, sameOrganization) == .different)
        #expect(ClaudeAccountIdentity.compare(one, differentPerson) == .different)
        #expect(ClaudeAccountIdentity.compare(one, .init(organizations: ["org-a"])) == .same)
        #expect(ClaudeAccountIdentity.compare(
            ClaudeAccountIdentity.Fingerprint(accounts: ["a"]),
            ClaudeAccountIdentity.Fingerprint(emails: ["other@example.com"])
        ) == .unknown)
    }
}
