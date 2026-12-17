import Foundation
import Testing
@testable import FreefallClient

@Suite struct VoiceLifecycleTests {
    @Test func idleCancellationDoesNotProbeOrCreateAudioHardware() {
        var probes = 0
        let player = VoicePlayer(canOutput: { probes += 1; return false })
        player.play(Data())
        player.play(Data([1]))
        player.flush()
        player.stop()
        player.stop()
        #expect(probes == 0)
    }

    @Test func missingOutputCanBeRetriedWithoutReportingPlayback() {
        var probes = 0
        let player = VoicePlayer(canOutput: { probes += 1; return false })
        player.onLevel = { _ in Issue.record("reported playback without an output") }
        for _ in 0..<2 {
            player.play(Data([0, 1, 0, 2]))
            player.flush()
            player.stop()
        }
        #expect(probes == 2)
    }

    @MainActor @Test func mutedSessionCanCloseBeforeReceivingMedia() {
        var config = SessionConfig()
        config.inputTap = false
        config.captureEnabled = false
        let session = ClientSession(config: config)
        session.speakLive = true
        session.speakLive = false
        session.stopLive()
        session.close()
        #expect(session.connection.onMedia == nil)
    }
}
