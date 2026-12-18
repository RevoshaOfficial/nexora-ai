import AVFoundation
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


@Suite struct StreamingPCMTests {
    @Test(arguments: [32_000, 44_100, 48_000, 88_200, 96_000])
    func splittingTheSignalDoesNotChangeSamples(_ rate: Int) throws {
        let fmt = try #require(AVAudioFormat(standardFormatWithSampleRate: Double(rate), channels: 1))
        func render(_ block: Int, frequency: Double) throws -> [Int16] {
            let converter = try #require(PCMConverter(from: fmt))
            let buf = try #require(AVAudioPCMBuffer(pcmFormat: fmt, frameCapacity: AVAudioFrameCount(block)))
            let samples = try #require(buf.floatChannelData)[0]
            var result = [Int16]()
            for start in stride(from: 0, to: rate, by: block) {
                let size = min(block, rate - start)
                buf.frameLength = AVAudioFrameCount(size)
                for i in 0..<size {
                    samples[i] = 0.5 * Float(sin(2 * .pi * frequency * Double(start + i) / Double(rate)))
                }
                result += converter.convert(buf)
            }
            return result
        }
        let continuous = try render(rate, frequency: 440)
        #expect(continuous.count == 24_000)
        let fragmented = try render(1019, frequency: 440)
        #expect(continuous == fragmented)
        #expect(AudioLevel.rms(continuous) > 0.33)
        let ultrasonic = try render(1024, frequency: 15_000)
        #expect(AudioLevel.rms(Array(ultrasonic.dropFirst(100))) < 0.01)
    }
}
