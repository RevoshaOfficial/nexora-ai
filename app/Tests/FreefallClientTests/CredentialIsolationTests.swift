import Security
import Testing
@testable import FreefallClient

/// Inspect the common query before any Security.framework call. Never access the login Keychain.
struct CredentialIsolationTests {
    @Test func legacyEntriesAreInvisibleAndUnchanged() throws {
        let account = "DUMMY_PROVIDER"
        var entries = ["ai.freefall.app": [account: "legacy fixture"]]
        let service = try #require(KeychainStore.configuredService(nil))
        #expect(service == "ai.nexora.app")
        let query = try #require(KeychainStore.baseQuery(service: service, account: account))
        let scope = try #require(query[kSecAttrService as String] as? String)
        #expect(query[kSecAttrAccount as String] as? String == account)
        #expect(entries[scope]?[account] == nil)
        entries[scope, default: [:]][account] = "new fixture"
        #expect(entries["ai.freefall.app"]?[account] == "legacy fixture")
        entries[scope]?.removeValue(forKey: account)
        #expect(entries["ai.freefall.app"]?[account] == "legacy fixture")
        let listing = try #require(KeychainStore.baseQuery(service: service))
        #expect(listing[kSecAttrService as String] as? String == scope)
        #expect(listing[kSecAttrAccount as String] == nil)
    }

    @Test func invalidOverridesBlockQueries() {
        for name in ["ai.freefall.app", "AI.Freefall.App", "", " ", "unrelated.service", "ai.freefall.tests-other"] {
            #expect(KeychainStore.configuredService(name) == nil)
            #expect(KeychainStore.baseQuery(service: name) == nil)
            #expect(KeychainStore.baseQuery(service: name, account: "DUMMY_PROVIDER") == nil)
        }
    }

    @Test func testServicesRemainIsolated() {
        for name in ["ai.freefall.test", "ai.freefall.tests", "ai.nexora.tests.fixture"] {
            #expect(KeychainStore.configuredService(name) == name)
            #expect(KeychainStore.baseQuery(service: name)?[kSecAttrService as String] as? String == name)
        }
        for label in ["ai.freefall.test.fixture", "ai.freefall.report-tests", "ai.freefall.onboarding-render"] {
            let query = KeychainStore.baseQuery(service: label)
            #expect(query?[kSecAttrService as String] as? String == "ai.nexora.tests." + label)
        }
    }
}
