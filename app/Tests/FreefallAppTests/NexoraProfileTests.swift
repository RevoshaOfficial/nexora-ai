import Foundation
import FreefallCore
import Testing
@testable import FreefallApp

@MainActor
struct NexoraProfileTests {
    private func manifest() throws -> [String: Any] {
        let app = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let data = try Data(contentsOf: app.appendingPathComponent("Resources/Freefall-Info.plist"))
        return try #require(PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any])
    }

    @Test func preferencesDoNotInheritOrClearTheLegacyProfile() throws {
        let fixture = UUID()
        let id = fixture.uuidString
        let oldName = "ai.freefall.app.tests." + id
        let newName = try #require(try manifest()["CFBundleIdentifier"] as? String) + ".tests." + id
        let legacy = try #require(UserDefaults(suiteName: oldName))
        let fresh = NexoraProfile.preferences(testID: fixture)
        #expect(newName == NexoraProfile.identifier + ".tests." + id)
        defer {
            legacy.removePersistentDomain(forName: oldName)
            fresh.removePersistentDomain(forName: newName)
        }
        legacy.set("LegacyFixture", forKey: "provider")
        legacy.set(true, forKey: "updateDailyCheck")
        #expect(fresh.string(forKey: "provider") == nil)
        #expect(!fresh.bool(forKey: "updateDailyCheck"))
        fresh.set("Demo", forKey: "provider")
        #expect(UserDefaults(suiteName: newName)?.string(forKey: "provider") == "Demo")
        #expect(legacy.string(forKey: "provider") == "LegacyFixture")
        fresh.removePersistentDomain(forName: newName)
        #expect(legacy.string(forKey: "provider") == "LegacyFixture")
        #expect(legacy.bool(forKey: "updateDailyCheck"))
    }

    @Test func nativeIdentityAndPermissionNamesMatch() throws {
        let info = try manifest()
        #expect(info["CFBundleIdentifier"] as? String == "ai.nexora.app")
        #expect(info["CFBundleDisplayName"] as? String == "Nexora AI")
        for key in ["NSMicrophoneUsageDescription", "NSScreenCaptureUsageDescription",
                    "NSAccessibilityUsageDescription", "NSAppleEventsUsageDescription",
                    "NSSpeechRecognitionUsageDescription"] {
            #expect((info[key] as? String)?.contains("Nexora AI") == true)
        }
        #expect(NexoraProfile.support.lastPathComponent == "Nexora AI")
        #expect(NexoraProfile.logs.lastPathComponent == "Nexora AI")
        #expect(MemoryStore.defaultDirectory.lastPathComponent == ".nexora-ai")
        #expect(NexoraProfile.configuration.path.hasSuffix("/.config/nexora-ai/config.toml"))
        let home = URL(fileURLWithPath: "/fixture")
        #expect(InputReadiness.statusURL(home: home).path == "/fixture/Library/Application Support/Nexora AI/readiness.json")
    }
}
