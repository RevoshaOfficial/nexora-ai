import Foundation
import FreefallClient
import FreefallCore
import Testing
@testable import FreefallApp

/// The OpenCode plan picker in AppState: saved settings, the provider spec
/// passed to the brain and the connection URL in its environment.
@MainActor
@Suite struct OpenCodeAppTests {
    func state(_ suite: String = "ai.freefall.app.opencode-tests") -> (AppState, UserDefaults) {
        KeychainStore.service = "ai.freefall.opencode-tests"
        AppState.keyPresence.clear()
        let store = UserDefaults(suiteName: suite)!
        store.removePersistentDomain(forName: suite)
        let s = AppState(store: store)
        s.keyIsSaved = { $0 == OpenCode.keyAccount }
        s.applyBrainSettings = {}
        return (s, store)
    }

    @Test func defaultPlanIsOpenCodeModels() {
        let (s, _) = state()
        s.chooseModel("OpenCode")
        #expect(s.provider == "OpenCode")
        #expect(s.openCodePlan == .models)
        #expect(s.providerSpec == "opencode:claude-haiku-5-5")
        #expect(s.brainExtraEnvironment.isEmpty)
        #expect(s.recipients(includeLive: false) == ["OpenCode"])
    }

    @Test func selectingGoAndAProviderConnectionChangesTheSpecAndEnvironment() {
        let (s, store) = state()
        s.chooseModel("OpenCode")
        s.model = "kimi-k3"
        s.openCodePlan = .go
        #expect(s.providerSpec == "opencode-go:kimi-k3")
        #expect(store.string(forKey: "opencodePlan") == "go")
        s.openCodePlan = .provider
        s.openCodeProviderURL = "https://opencode.ai/inference/custom/conn_abc123/"
        #expect(s.providerSpec == "opencode-provider:kimi-k3")
        #expect(s.brainExtraEnvironment == [OpenCode.providerBaseURLEnvVar: "https://opencode.ai/inference/custom/conn_abc123"])
        s.openCodeProviderURL = "conn_abc123"
        #expect(s.brainExtraEnvironment == [OpenCode.providerBaseURLEnvVar: "https://opencode.ai/inference/custom/conn_abc123"])
        s.openCodeProviderURL = "https://evil.example/custom/conn_abc123"
        #expect(s.brainExtraEnvironment.isEmpty)
        // Another provider never receives the OpenCode connection URL.
        s.chooseModel("OpenAI")
        #expect(s.brainExtraEnvironment.isEmpty)
        #expect(s.providerSpec == "openai:gpt-6-luna")
    }

    @Test func savedPlanAndConnectionURLLoadAtLaunch() {
        let suite = "ai.freefall.app.opencode-load"
        let store = UserDefaults(suiteName: suite)!
        store.removePersistentDomain(forName: suite)
        store.set("OpenCode", forKey: "provider")
        store.set("kimi-k3", forKey: "model")
        store.set("provider", forKey: "opencodePlan")
        store.set("conn_saved", forKey: "opencodeProviderURL")
        let s = AppState(store: store)
        s.applyBrainSettings = {}
        #expect(s.provider == "OpenCode")
        #expect(s.openCodePlan == .provider)
        #expect(s.providerSpec == "opencode-provider:kimi-k3")
        #expect(s.brainExtraEnvironment == [OpenCode.providerBaseURLEnvVar: "https://opencode.ai/inference/custom/conn_saved"])
    }
}
