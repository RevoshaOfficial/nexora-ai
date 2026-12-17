import AppKit
import SwiftUI

/// One non-activating panel. Only tick during a timed break, even in full screen.
@MainActor
final class SocialCountdown: ObservableObject {
    static let shared = SocialCountdown()
    @Published private(set) var label = ""
    @Published private(set) var site = ""
    private var panel: NSPanel?
    private var timer: Timer?
    private var deadline = Date()
    private var finished = false

    nonisolated static func remaining(_ interval: TimeInterval) -> String {
        let seconds = Int(ceil(interval))
        return seconds > 0 ? String(format: "%d:%02d", seconds / 60, seconds % 60) : "Time’s up"
    }

    func start(_ name: String) {
        dismiss()
        guard let screen = NSScreen.main ?? NSScreen.screens.first else { return }
        site = name
        finished = false
        deadline = Date().addingTimeInterval(300)
        label = Self.remaining(300)
        let area = screen.visibleFrame
        let frame = NSRect(x: area.maxX - 202, y: area.maxY - 66, width: 186, height: 50)
        let window = NSPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel],
                             backing: .buffered, defer: false)
        window.isOpaque = false
        window.backgroundColor = .clear
        window.level = .floating
        window.hidesOnDeactivate = false
        window.isMovableByWindowBackground = true
        window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        window.contentView = NSHostingView(rootView: BreakBadge(clock: self))
        window.orderFrontRegardless()
        panel = window
        let tick = Timer(timeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.update() }
        }
        tick.fireDate = Date().addingTimeInterval(1)
        RunLoop.main.add(tick, forMode: .common)
        timer = tick
    }

    private func update() {
        let left = deadline.timeIntervalSinceNow
        if finished {
            if left <= -10 { dismiss() }
            return
        }
        label = Self.remaining(left)
        if left <= 0 {
            finished = true
            NSSound(named: "Glass")?.play()
        }
    }

    func dismiss() {
        timer?.invalidate()
        timer = nil
        panel?.orderOut(nil)
        panel = nil
    }
}

private struct BreakBadge: View {
    @ObservedObject var clock: SocialCountdown
    var body: some View {
        HStack(spacing: 8) {
            Circle().fill(Theme.Palette.canopy).frame(width: 9, height: 9)
            Text(clock.site).font(.system(size: 13, weight: .semibold))
            Spacer(minLength: 0)
            Text(clock.label).font(.system(size: 17, weight: .bold, design: .rounded))
                .monospacedDigit().lineLimit(1).minimumScaleFactor(0.75)
            Button { clock.dismiss() } label: {
                Image(systemName: "xmark").frame(width: 20, height: 24).contentShape(Rectangle())
            }.buttonStyle(.plain).accessibilityLabel("Dismiss timer")
        }
        .padding(.horizontal, 10)
        .frame(width: 186, height: 50)
        .foregroundStyle(Theme.Palette.ink)
        .background(Theme.Palette.surface)
        .clipShape(RoundedRectangle(cornerRadius: 13))
        .overlay(RoundedRectangle(cornerRadius: 13).strokeBorder(Theme.Palette.sky, lineWidth: 2))
    }
}
