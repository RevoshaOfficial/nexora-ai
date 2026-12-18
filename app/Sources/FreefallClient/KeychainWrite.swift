import Foundation
import Security

public enum KeychainWrite {
    public static func save(update: () -> OSStatus, insert: () -> OSStatus) -> Bool {
        let status = update()
        if status == errSecItemNotFound { return insert() == errSecSuccess }
        return status == errSecSuccess
    }
}

/// Only the launched service receives the selected provider keys. Never fall back
/// to a Freefall login item, even if an inherited environment override requests it.
public enum KeychainStore {
    private static let appService = "ai.nexora.app"

    // Keep the test wrapper and CLI in sync. Invalid overrides disable Keychain access.
    static func configuredService(_ override: String?) -> String? {
        guard let override else { return appService }
        if override == "ai.freefall.test" || override == "ai.freefall.tests"
            || override.hasPrefix("ai.nexora.tests.") { return override }
        return nil
    }

    public static var service = configuredService(ProcessInfo.processInfo.environment["FREEFALL_KEYCHAIN_SERVICE"]) ?? ""

    /// The service constraint is mandatory on every read, write, listing and deletion.
    static func baseQuery(service: String, account: String? = nil) -> [String: Any]? {
        let scope: String
        if service == appService || configuredService(service) != nil {
            scope = service
        } else if service.hasPrefix("ai.freefall.test.")
            || (service.hasPrefix("ai.freefall.") && service.hasSuffix("-tests"))
            || service == "ai.freefall.onboarding-render" {
            // Existing in-process tests and the preview renderer set their own labels.
            scope = "ai.nexora.tests." + service
        } else {
            return nil
        }
        var query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: scope]
        if let account { query[kSecAttrAccount as String] = account }
        return query
    }

    @discardableResult
    public static func save(_ value: String, account: String) -> Bool {
        guard let query = baseQuery(service: service, account: account) else { return false }
        let attributes: [String: Any] = [kSecValueData as String: Data(value.utf8),
                                         kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlocked]
        return KeychainWrite.save(
            update: { SecItemUpdate(query as CFDictionary, attributes as CFDictionary) },
            insert: { SecItemAdd(query.merging(attributes) { _, new in new } as CFDictionary, nil) }
        )
    }

    /// Only for handing the key to the brain process the app starts; never shown in the UI.
    public static func read(account: String) -> String? {
        guard var q = baseQuery(service: service, account: account) else { return nil }
        q[kSecReturnData as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitOne
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data else { return nil }
        return String(data: d, encoding: .utf8)
    }

    public static func has(account: String) -> Bool {
        guard var q = baseQuery(service: service, account: account) else { return false }
        q[kSecReturnAttributes as String] = true
        return SecItemCopyMatching(q as CFDictionary, nil) == errSecSuccess
    }

    @discardableResult
    public static func delete(account: String) -> Bool {
        guard let q = baseQuery(service: service, account: account) else { return false }
        return SecItemDelete(q as CFDictionary) == errSecSuccess
    }

    /// The account names saved under this app's service (never the values).
    public static func accounts() -> [String] {
        guard var q = baseQuery(service: service) else { return [] }
        q[kSecReturnAttributes as String] = true
        q[kSecMatchLimit as String] = kSecMatchLimitAll
        var out: CFTypeRef?
        guard SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess,
              let items = out as? [[String: Any]] else { return [] }
        return items.compactMap { $0[kSecAttrAccount as String] as? String }.sorted()
    }

    /// The keys for `accounts` that are saved, as env var name -> value.
    public static func keys(for accounts: [String], read: (String) -> String? = KeychainStore.read) -> [String: String] {
        var out: [String: String] = [:]
        for a in accounts { if let v = read(a), !v.isEmpty { out[a] = v } }
        return out
    }
}
