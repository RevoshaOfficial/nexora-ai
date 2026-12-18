import Foundation

/// Names used by both packaged builds and unbundled development launches.
/// Never use another process’s default domain for Nexora preferences.
public enum NexoraProfile {
    public static let identifier = "ai.nexora.app"
    public static let name = "Nexora AI"

    public static func preferences(testID: UUID? = nil) -> UserDefaults {
        // Foundation rejects an explicit suite named after the current bundle.
        // Only the packaged Nexora app owns this standard domain.
        if testID == nil, Bundle.main.bundleIdentifier == identifier {
            return .standard
        }
        let suite = identifier + (testID.map { ".tests." + $0.uuidString } ?? "")
        guard let store = UserDefaults(suiteName: suite) else {
            preconditionFailure("Cannot open the Nexora AI preferences domain.")
        }
        return store
    }

    public static var support: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent(name, isDirectory: true)
    }

    public static var logs: URL {
        FileManager.default.urls(for: .libraryDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Logs").appendingPathComponent(name, isDirectory: true)
    }

    public static var data: URL {
        FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".nexora-ai", isDirectory: true)
    }

    public static var configuration: URL {
        FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".config/nexora-ai/config.toml")
    }
}
