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
