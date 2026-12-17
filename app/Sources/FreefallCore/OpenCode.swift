import Foundation

/// The OpenCode inference plans and their different endpoints (docs:
/// opencode.ai/docs/console/go and /docs/console/harnesses). OpenCode has one
/// API key (`OPENCODE_API_KEY`, `oc_sk_...`), but pay-as-you-go, Go and a
/// Console provider connection are served from different base URLs.
public enum OpenCodePlan: String, CaseIterable, Codable, Sendable {
    /// OpenCode Models, paid from workspace credits: https://opencode.ai/inference/openai/v1
    case models
    /// OpenCode Go, Go Plus and Go Teams: https://opencode.ai/inference/go/openai/v1
    case go
    /// A provider connected in Console > Providers: https://opencode.ai/inference/custom/<connection_id>
    case provider

    public var title: String {
        switch self {
        case .models: return "OpenCode Models (pay-as-you-go)"
        case .go: return "OpenCode Go (Go, Go Plus, Go Teams)"
        case .provider: return "OpenCode provider connection"
        }
    }

    public var shortTitle: String {
        switch self {
        case .models: return "Models"
        case .go: return "Go"
        case .provider: return "Provider"
        }
    }

    /// Brain vendor (provider spec prefix) for this endpoint.
    public var vendor: String {
        switch self {
        case .models: return "opencode"
        case .go: return "opencode-go"
        case .provider: return "opencode-provider"
        }
    }

    public var detail: String {
        switch self {
        case .models:
            return "Pay as you go from your OpenCode Console workspace credits. Endpoint: https://opencode.ai/inference/openai/v1"
        case .go:
            return "Your OpenCode Go, Go Plus or Go Teams subscription. Endpoint: https://opencode.ai/inference/go/openai/v1"
        case .provider:
            return "A provider connected in OpenCode Console > Providers, called through its Console API URL (https://opencode.ai/inference/custom/conn_...)."
        }
    }
}

public enum OpenCode {
    public static let providerName = "OpenCode"
    public static let keyAccount = "OPENCODE_API_KEY"
    /// Present on both OpenCode Models and Go.
    public static let defaultModel = "claude-haiku-5-5"
    public static let providerBaseURLEnvVar = "FREEFALL_OPENCODE_PROVIDER_BASE_URL"

    /// The Console API URL for a provider connection: accepts the connection id
    /// (`conn_...`) or the full https://opencode.ai/inference/custom/<id> URL,
    /// with an optional trailing slash or `/chat/completions`. nil when invalid.
    public static func connectionBaseURL(_ input: String) -> String? {
        var s = input.trimmingCharacters(in: .whitespacesAndNewlines)
        while s.hasSuffix("/") { s.removeLast() }
        let suffix = "/chat/completions"
        if s.lowercased().hasSuffix(suffix) {
            s.removeLast(suffix.count)
            while s.hasSuffix("/") { s.removeLast() }
        }
        guard !s.isEmpty else { return nil }
        let id: String
        if s.contains("://") {
            guard let c = URLComponents(string: s), let scheme = c.scheme?.lowercased(), scheme == "https",
                  let host = c.host?.lowercased(), host == "opencode.ai",
                  c.user == nil, c.password == nil, c.query == nil, c.fragment == nil else { return nil }
            let parts = c.path.split(separator: "/").map(String.init)
            guard parts.count == 3, parts[0] == "inference", parts[1] == "custom" else { return nil }
            id = parts[2]
        } else {
            id = s
        }
        guard !id.isEmpty, id.count <= 128,
              id.allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "_" || $0 == "-") }) else {
            return nil
        }
        return "https://opencode.ai/inference/custom/\(id)"
    }
}
