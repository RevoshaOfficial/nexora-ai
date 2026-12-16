import ApplicationServices
import Darwin
import Foundation
import FreefallCore

// Choosing an option in a pop-up button, a menu button or a combo box.
//
// The grammar is `select #N "option"` (commands.py / Commands.swift). The
// brain gates it like any mutating element command; the client then matches
// the requested name against what the control really lists (OptionMatch) and
// presses or sets the matching entry, never guessing when two options could
// mean the same thing.

extension Executor {
    /// Runs `select #N "option"` on an element already re-read and checked
    /// (executeElement has called ElementCheck.changed). Returns the outcome.
    func selectOption(_ option: String, node: AXNode, center: CGPoint?) -> ExecOutcome {
        let t = clock.now()
        func fail(_ error: String, _ detail: String? = nil) -> ExecOutcome {
            ExecOutcome(ok: false, error: error, via: "none", observed: detail.map { ["detail": $0] } ?? [:])
        }
        let wanted = option.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !wanted.isEmpty else { return fail("select_failed: select needs an option name", nil) }
        switch node.role {
        case "AXComboBox":
            return selectCombo(wanted, node: node, center: center, started: t, fail: fail)
        case "AXPopUpButton", "AXMenuButton":
            return selectFromMenu(wanted, node: node, center: center, started: t, fail: fail)
        default:
            return fail("select_failed: this element is not a pop-up button, menu button or combo box", nil)
        }
    }

    /// A combo box can list its options: match one and set the value. Without
    /// a list the literal text is written (the control may accept free text).
    private func selectCombo(_ wanted: String, node: AXNode, center: CGPoint?, started: Double,
                             fail: (String, String?) -> ExecOutcome) -> ExecOutcome {
        let listed = Self.comboItems(node)
        var value = wanted
        if !listed.isEmpty {
            guard let i = OptionMatch.best(wanted, listed) else {
                return fail("select_ambiguous: no single option matches \(wanted.debugDescription)",
                            "options: " + listed.prefix(40).joined(separator: ", "))
            }
            value = listed[i]
        }
        guard node.isSettable(kAXValueAttribute) else {
            return fail("select_failed: this combo box does not allow setting its value", nil)
        }
        guard node.set(kAXValueAttribute, value as CFString) else {
            return fail("select_failed: the combo box refused its value", nil)
        }
        _ = node.perform("AXConfirm")
        usleep(60_000)
        let now = (node.value ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard OptionMatch.norm(now) == OptionMatch.norm(value) else {
            return fail("select_failed: wrote \(value.debugDescription) but the value reads \(now.debugDescription)", nil)
        }
        return ExecOutcome(ok: true, via: "ax-value", postedAt: started, observed: node.summary, cursor: center)
    }

    /// Opens the control's menu, finds the single matching enabled item and
    /// presses it; then reads the value back and closes a menu that is still
    /// open.
    private func selectFromMenu(_ wanted: String, node: AXNode, center: CGPoint?, started: Double,
                                fail: (String, String?) -> ExecOutcome) -> ExecOutcome {
        let before = node.value ?? ""
        var menu = Self.openMenu(of: node)
        if menu == nil {
            let action = node.role != "AXPopUpButton" && node.actions.contains("AXShowMenu")
                ? "AXShowMenu" : kAXPressAction
            guard node.actions.contains(action), node.perform(action) else {
                return fail("select_failed: could not open the menu", nil)
            }
            for _ in 0..<12 {
                usleep(80_000)
                if let opened = Self.openMenu(of: node) { menu = opened; break }
            }
        }
        guard let menu else { return fail("select_failed: the menu did not open", nil) }
        var items: [(node: AXNode, title: String)] = []
        for child in menu.children {
            guard child.role == "AXMenuItem", child.enabled else { continue }
            let title = (child.title.isEmpty ? (child.value ?? "") : child.title)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if !title.isEmpty { items.append((child, title)) }
            if items.count >= 200 { break }
        }
        guard let pick = OptionMatch.best(wanted, items.map(\.title)) else {
            _ = menu.perform("AXCancel")
            return fail("select_ambiguous: no single option matches \(wanted.debugDescription)",
                        "options: " + items.map(\.title).prefix(40).joined(separator: ", "))
        }
        let chosen = items[pick]
        guard chosen.node.perform(kAXPressAction) else {
            _ = menu.perform("AXCancel")
            return fail("select_failed: could not press the option \(chosen.title.debugDescription)", nil)
        }
        usleep(200_000)
        if let still = Self.openMenu(of: node) { _ = still.perform("AXCancel") }
        let after = (node.value ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        // A control that exposes a value must now show the chosen option. When
        // it exposes none (before and after both empty), only a successful
        // press is known; do not invent a failure for that.
        if !after.isEmpty, before == after, OptionMatch.norm(after) != OptionMatch.norm(chosen.title) {
            return fail("select_failed: chose \(chosen.title.debugDescription) but the value still reads \(after.debugDescription)", nil)
        }
        var observed = node.summary
        observed["selected"] = chosen.title
        return ExecOutcome(ok: true, via: "ax-press", postedAt: started, observed: observed, cursor: center)
    }

    /// The labels a combo box lists under its list, table or scroll area.
    static func comboItems(_ node: AXNode) -> [String] {
        var out: [String] = []
        var seen = 0
        for child in node.children where ["AXList", "AXTable", "AXScrollArea"].contains(child.role) {
            var stack = child.children
            while let cur = stack.popLast(), out.count < 200, seen < 2_000 {
                seen += 1
                if ["AXStaticText", "AXTextField", "AXCell"].contains(cur.role) {
                    let label = (cur.value ?? cur.title).trimmingCharacters(in: .whitespacesAndNewlines)
                    if !label.isEmpty { out.append(label) }
                }
                stack.append(contentsOf: cur.children)
            }
        }
        return out
    }

    /// The element's currently open AXMenu child, if any.
    static func openMenu(of node: AXNode) -> AXNode? {
        node.children.first { child in
            child.role == "AXMenu" && !(child.frame?.isEmpty ?? true)
        }
    }
}
