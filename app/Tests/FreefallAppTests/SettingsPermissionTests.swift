import AppKit
import FreefallCore
import SwiftUI
import Testing
@testable import FreefallApp

@MainActor
@Test func privacyPaneRefreshesScreenAndAccessibilityWhenFreefallBecomesActive() async {
    var reads = 0
    var allowed = false
    let section = PrivacyPermissionsSection {
        reads += 1
        return InputReadiness.Permissions(screenRecording: allowed, accessibility: allowed, microphone: .allowed)
    }
    let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 700, height: 520),
                          styleMask: [.borderless], backing: .buffered, defer: false)
    window.contentView = NSHostingView(rootView: Form { section })
    window.contentView?.layoutSubtreeIfNeeded()
    await Task.yield()

    #expect(reads > 0)
    let before = reads
    allowed = true
    NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: NSApp)
    await Task.yield()
    #expect(reads > before)
}
