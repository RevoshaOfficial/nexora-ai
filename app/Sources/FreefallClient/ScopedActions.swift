import AppKit
import ApplicationServices
import FreefallCore

extension Executor {
    /// Only the exact focused browser find field can receive a query. No
    /// fallback to typing into whatever happens to have focus.
    func findText(_ query: String, bundle: String, active: () -> Bool) -> ExecOutcome {
        let refused = ExecOutcome(ok: false, error: "find_unavailable", via: "none")
        guard ["org.mozilla.firefox", "com.apple.Safari", "com.google.Chrome",
               "com.brave.Browser", "com.microsoft.edgemac"].contains(bundle),
              targetApp == nil, mode != .guide, held.isEmpty, !query.isEmpty, query.count <= 100,
              query.rangeOfCharacter(from: .controlCharacters) == nil else { return refused }
        if mode == .dryRun { return ExecOutcome(ok: true, via: "dry-run") }
        guard let app = Apps.frontmost, app.bundleIdentifier == bundle else { return refused }
        let ax = AXNode.application(pid: app.processIdentifier)
        for attempt in 0..<8 {
            guard active(), Apps.frontmost?.processIdentifier == app.processIdentifier else { return refused }
            if let field = ax.focused, field.pid == app.processIdentifier,
               ["AXTextField", "AXComboBox"].contains(field.role),
               field.string(kAXSubroleAttribute) != "AXSecureTextField",
               [field.title, field.label, field.string(kAXPlaceholderValueAttribute) ?? ""].contains(where: {
                   ["find", "find in page", "find in page…", "find on page", "find in document"].contains($0.lowercased())
               }), field.isSettable(kAXValueAttribute),
               let current = ax.focused, CFEqual(current.element, field.element),
               active(), field.set(kAXValueAttribute, query as CFString) {
                return ExecOutcome(ok: true, via: "ax-value", postedAt: clock.now())
            }
            if attempt < 7 { usleep(20_000) }
        }
        return refused
    }

    func scopedAction(_ kind: String?, bundle: String, command: Command, areas: [CGRect] = [], active: () -> Bool) -> ExecOutcome {
        if kind == "edit" { return browserAction(bundle, command: command, editing: true) }
        let refused = ExecOutcome(ok: false, error: "window_unavailable", via: "none")
        guard kind == "media" || kind == "window", !bundle.isEmpty, targetApp == nil, held.isEmpty,
              mode != .guide, case .press(let keys) = command else { return refused }
        let chord = keys.joined(separator: "+")
        let media = ["space": ["play", "play (k)", "play playback", "resume"],
                     "cmd+right": ["next", "next track", "next song", "next (shift+n)"],
                     "cmd+left": ["previous", "previous track", "previous song", "previous (shift+p)"]]
        if kind == "media" {
            guard media[chord] != nil,
                  ["com.apple.Music", "com.apple.QuickTimePlayerX", "com.spotify.client", "org.videolan.vlc",
                   "com.colliderli.iina", "org.mozilla.firefox", "com.apple.Safari", "com.google.Chrome"].contains(bundle)
            else { return refused }
        } else if !["cmd+m", "control+cmd+f", "cmd+`", "cmd+grave",
                    "fn+control+up", "fn+control+left", "fn+control+right"].contains(chord) { return refused }
        if mode == .dryRun { return ExecOutcome(ok: true, via: "dry-run") }
        guard active(), let app = Self.windowApp("front"), app.bundleIdentifier == bundle,
              let window = Self.focusedWindow(app), window.pid == app.processIdentifier else { return refused }
        func valid() -> Bool {
            guard active(), !app.isTerminated, Apps.frontmost?.processIdentifier == app.processIdentifier,
                  let current = Self.focusedWindow(app) else { return false }
            return CFEqual(current.element, window.element)
        }
        let ok: Bool
        if kind == "media", let names = media[chord] {
            // A generic Next button on a web page can submit a form.
            let browser = ["org.mozilla.firefox", "com.apple.Safari", "com.google.Chrome"].contains(bundle)
            let labels = browser ? names.filter { $0.contains("(") } : names
            guard let button = window.first(maxNodes: 500, where: { node in
                node.role == "AXButton" && node.enabled &&
                    [node.title, node.label].contains { labels.contains($0.lowercased()) }
            }), button.pid == app.processIdentifier else { return refused }
            ok = valid() && button.perform(kAXPressAction)
        } else if chord == "cmd+m" {
            ok = valid() && window.set(kAXMinimizedAttribute, kCFBooleanTrue)
        } else if chord == "control+cmd+f" {
            guard let state = window.attr("AXFullScreen") as? Bool else { return refused }
            ok = valid() && window.set("AXFullScreen", state ? kCFBooleanFalse : kCFBooleanTrue)
        } else if keys.first == "cmd" {
            let windows = AXNode.application(pid: app.processIdentifier).windows.filter {
                $0.pid == app.processIdentifier && ($0.attr(kAXMinimizedAttribute) as? Bool) != true
            }
            guard windows.count > 1, let i = windows.firstIndex(where: { CFEqual($0.element, window.element) })
            else { return refused }
            ok = valid() && windows[(i + 1) % windows.count].perform(kAXRaiseAction)
        } else {
            guard let frame = window.frame, window.isSettable(kAXSizeAttribute), window.isSettable(kAXPositionAttribute),
                  let visible = areas.first(where: { $0.contains(CGPoint(x: frame.midX, y: frame.midY)) })
            else { return refused }
            let width = keys.last == "up" ? visible.width : floor(visible.width / 2)
            var point = CGPoint(x: keys.last == "right" ? visible.maxX - width : visible.minX, y: visible.minY)
            var size = CGSize(width: width, height: visible.height)
            guard let pos = AXValueCreate(.cgPoint, &point), let dimension = AXValueCreate(.cgSize, &size) else { return refused }
            ok = valid() && window.set(kAXSizeAttribute, dimension) && valid() && window.set(kAXPositionAttribute, pos)
        }
        return ok ? ExecOutcome(ok: true, via: "ax-window", postedAt: clock.now()) : refused
    }
}
