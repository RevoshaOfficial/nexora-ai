import AppKit
import FreefallCore

extension Executor {
    static func desktopChord(_ op: String, _ bundle: String) -> String? {
        let browser = ["org.mozilla.firefox", "com.apple.Safari", "com.google.Chrome",
                       "com.brave.Browser", "com.microsoft.edgemac"].contains(bundle)
        if browser, let chord = [
            "close_tab": "cmd+w", "hard_refresh": "cmd+shift+r", "bookmark": "cmd+d",
            "private_window": bundle == "org.mozilla.firefox" ? "cmd+shift+p" : "cmd+shift+n",
            "browser_downloads": bundle == "org.mozilla.firefox" ? "cmd+j" : "cmd+shift+j",
            "history": bundle == "org.mozilla.firefox" ? "cmd+shift+h" : "cmd+y"
        ][op] { return chord }
        if bundle == "com.apple.finder", let chord = [
            "rename": "return", "duplicate": "cmd+d", "quick_look": "space",
            "get_info": "cmd+i", "parent_folder": "cmd+up", "new_folder": "cmd+shift+n"
        ][op] { return chord }
        if op == "new_chat", ["com.openai.chat", "com.openai.codex"].contains(bundle) { return "cmd+n" }
        return ["new_window": "cmd+n", "save": "cmd+s", "save_as": "cmd+shift+s",
                "cut": "cmd+x", "escape": "escape", "enter": "return",
                "screenshot": "cmd+shift+3", "lock_screen": "control+cmd+q", "quit": "cmd+q",
                "hide_others": "cmd+option+h", "show_desktop": "f11", "next_desktop": "control+right",
                "previous_desktop": "control+left", "print": "cmd+p", "preferences": "cmd+,",
                "bold": "cmd+b", "italic": "cmd+i", "underline": "cmd+u", "paste_plain": "cmd+shift+v"][op]
    }

    func desktopShortcut(_ op: String, _ bundle: String, _ query: String,
                         _ command: Command, _ active: () -> Bool) -> ExecOutcome {
        let failure = ControlRun.failure("focus_changed")
        guard active(), case .press(let keys) = command, targetApp == nil, held.isEmpty,
              mode == .drive || mode == .background else { return failure }
        if op == "volume", keys == ["volumeup"], let amount = Int(query), (0...100).contains(amount) {
            return changeVolume(up: true, level: Float32(amount) / 100, active: active)
        }
        if (op == "slightly_louder" && keys == ["volumeup"]) || (op == "slightly_quieter" && keys == ["volumedown"]) {
            return changeVolume(up: op == "slightly_louder", small: true, active: active)
        }
        guard !bundle.isEmpty, let app = Apps.frontmost, app.bundleIdentifier == bundle,
              app.processIdentifier != ProcessInfo.processInfo.processIdentifier,
              Self.desktopChord(op, bundle) == keys.joined(separator: "+"),
              Apps.find(bundle)?.processIdentifier == app.processIdentifier else { return failure }
        if ["cut", "bold", "italic", "underline", "paste_plain"].contains(op) {
            guard let focus = AXNode.application(pid: app.processIdentifier).focused,
                  ["AXTextArea", "AXTextField", "AXComboBox"].contains(focus.role),
                  !focus.isSecure else { return failure }
        }
        if ["rename", "duplicate", "quick_look", "parent_folder", "get_info", "new_folder"].contains(op) {
            guard let window = Self.focusedWindow(app), window.subrole != "AXDialog",
                  let focus = AXNode.application(pid: app.processIdentifier).focused,
                  !["AXTextField", "AXComboBox", "AXTextArea"].contains(focus.role) else { return failure }
        }
        guard active(), Apps.frontmost?.processIdentifier == app.processIdentifier else { return failure }
        // The session consumed an explicit one-use approval for this command.
        // Raw lock, logout and force-quit keystrokes remain blocked in execute().
        if op == "lock_screen" {
            guard mode == .drive,
                  let bar = AXNode.application(pid: app.processIdentifier).node(kAXMenuBarAttribute),
                  let apple = bar.children.first, apple.role == "AXMenuBarItem",
                  let menu = apple.children.first, menu.role == "AXMenu",
                  let item = menu.children.first(where: { $0.role == "AXMenuItem" && $0.title == "Lock Screen" }),
                  item.enabled, active(), Apps.frontmost?.processIdentifier == app.processIdentifier,
                  item.perform(kAXPressAction) else { return ControlRun.failure("lock_unavailable") }
            return ExecOutcome(ok: true, via: "ax-lock", postedAt: clock.now())
        }
        let global = ["show_desktop", "previous_desktop", "next_desktop", "screenshot"].contains(op)
        if global {
            guard mode == .drive else { return failure }
            return execute(command, mapping: nil)
        }
        let restricted = restrictClicksToTarget
        targetApp = bundle
        restrictClicksToTarget = true
        defer { targetApp = nil; restrictClicksToTarget = restricted }
        return execute(command, mapping: nil)
    }
}
