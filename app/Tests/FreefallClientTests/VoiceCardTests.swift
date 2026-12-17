import Testing
import SwiftUI
@testable import FreefallCore
@testable import FreefallClient

@Suite struct VoiceCardTests {
    @Test func timingAndReplacement() throws {
        let model = BuddyModel()
        model.caption("Checking command…", heard: "Open Claude")
        model.caption("Opened Claude", stage: "DONE")
        let c = try #require(model.voiceCaption)
        #expect(c.heard == "Open Claude")
        #expect(c.visible(at: c.start, reduce: false) == "O")
        #expect(c.visible(at: c.start + 0.3, reduce: false) == c.status)
        #expect(c.visible(at: c.start, reduce: true) == c.status)
        model.caption("Transcribing…", heard: "")
        #expect(model.voiceCaption?.heard == "")
    }

    @Test func clarifyOnlyRealOffers() {
        #expect(BuddyModel.VoiceCaption.message("Open Claude? · Choose in Freefall") == "Did you mean Claude? · Choose in YoChat")
        #expect(BuddyModel.VoiceCaption.message("Opened Claude") == "Opened Claude")
    }
    @Test @MainActor func voiceCaptionSurvivesHiddenBuddyAndIdleReset() {
        let model = BuddyModel()
        model.visible = false
        model.caption("Checking command…", heard: "Open Blackboard")
        model.caption("Opened Blackboard")
        model.setLabel("Idle")
        #expect(model.voiceCaption?.heard == "Open Blackboard")
        #expect(model.voiceCaption?.status == "Opened Blackboard")
        model.advance(pointer: .zero, now: BuddyModel.now + 5)
        #expect(model.voiceCaption == nil)
    }

    @Test @MainActor func captionWireKeepsRecognitionAndOutcomeTogether() {
        let overlay = OverlayController()
        overlay.model.visible = false
        let session = ClientSession(config: SessionConfig(), overlay: overlay)
        session.handle(Envelope(type: "assistant.caption", ts: 0, data: ["heard": "Open dash Blackboard", "preview": "yes"]))
        #expect(overlay.model.voiceCaption?.stage == "PREVIEW")
        session.handle(Envelope(type: "assistant.caption", ts: 1, data: ["heard": "Open dash Blackboard"]))
        session.handle(Envelope(type: EventType.labelUpdated, ts: 2, data: ["label": "Working", "detail": "Opening Blackboard…"]))
        #expect(overlay.model.voiceCaption?.status == "Opening Blackboard…")
        session.handle(Envelope(type: EventType.liveTranscript, ts: 3, data: ["role": "agent", "text": "Opened Blackboard", "final": true]))
        session.handle(Envelope(type: EventType.labelUpdated, ts: 4, data: ["label": "Listening"]))
        #expect(overlay.model.voiceCaption?.stage == "DONE")
        #expect(overlay.model.voiceCaption?.heard == "Open dash Blackboard")
    }

    @Test @MainActor func renderCard() throws {
        let model = BuddyModel()
        model.caption("Did you mean Claude? · Choose in YoChat", heard: "Open Cord", stage: "CLARIFY")
        let card = VoiceCard(caption: try #require(model.voiceCaption), time: BuddyModel.now+1)
            .frame(width: 400).padding(20)
        let renderer = ImageRenderer(content: card)
        renderer.scale = 2
        let image = try #require(renderer.cgImage)
        #expect(image.width == 880)
        if let path = ProcessInfo.processInfo.environment["YOCHAT_CARD_RENDER"] {
            let png = try #require(NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]))
            try png.write(to: URL(fileURLWithPath: path))
        }
    }
}
