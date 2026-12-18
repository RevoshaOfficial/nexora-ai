import Foundation

/// Names used by both packaged builds and unbundled development launches.
/// No fallback to the running process's defaults or to a Freefall installation.
public enum NexoraProfile {
    public static let identifier = "ai.nexora.app"
    public static let name = "Nexora AI"

    public static func preferences(testID: UUID? = nil) -> UserDefaults {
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
