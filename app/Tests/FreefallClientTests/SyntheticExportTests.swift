import CoreImage
import Foundation
import Testing
@testable import FreefallClient
@testable import FreefallCore

@Suite struct SyntheticExportTests {
    @Test func bothMasksSurviveJPEGEncoding() throws {
        let area = SecureFieldMaskTests.area
        let fields = [SecureFieldMaskTests.field, CGRect(x: -250, y: 80, width: 20, height: 15)]
        let pb = try SecureFieldMaskTests.white()
        var bytes: Data?
        let capture = ScreenCapturer(options: CaptureOptions(), clock: SessionClock()) { bytes = $0.jpeg }
        capture.secureFields = { _ in .mask(fields) }
        capture.emit(pb, width: 160, height: 120, changed: [], area: area)
        let screen = try #require(bytes)
        let window = (x: -230.0, y: 42.0, w: 50.0, h: 35.0)
        let app = try #require(ScreenCapturer.maskedJPEG(CIImage(cvPixelBuffer: pb), windows: [window], fields: fields,
                                                        width: 160, height: 120, area: area, quality: 0.7, context: CIContext()))
        let luma = MaskTests.luma(app.jpeg)
        #expect(luma.px[20 * 160 + 60] < 10)
        #expect(luma.px[50 * 160 + 90] > 240)
        #expect(luma.px[96 * 160 + 60] < 10)
        // Optional independent decoder input. These bytes originate only from the synthetic white buffer.
        if let path = ProcessInfo.processInfo.environment["NEXORA_SYNTHETIC_FIXTURES"] {
            for (name, data) in [("screen", screen), ("app", app.jpeg)] {
                try data.write(to: URL(fileURLWithPath: path).appendingPathComponent(name + ".jpg"), options: .atomic)
            }
        }
    }

    @Test func invalidMappingAndMissingPrivateTargetHoldTheFrame() throws {
        let pb = try SecureFieldMaskTests.white()
        var options = CaptureOptions()
        let invalid = DisplayGeometry(id: 1, x: 0, y: 0, widthPt: 0, heightPt: 60, scale: 2)
        for mode in [CaptureMode.screen, .app] {
            options.mode = mode
            let c = ScreenCapturer(options: options, clock: SessionClock()) { _ in Issue.record("unexpected frame") }
            c.secureFields = { _ in .mask([SecureFieldMaskTests.field]) }
            c.emit(pb, width: 160, height: 120, changed: [], area: invalid)
            c.emit(pb, width: 159, height: 120, changed: [], area: SecureFieldMaskTests.area)
            if mode == .app { c.emit(pb, width: 160, height: 120, changed: [], area: SecureFieldMaskTests.area) }
            #expect(c.framesSent == 0)
        }
    }
}
