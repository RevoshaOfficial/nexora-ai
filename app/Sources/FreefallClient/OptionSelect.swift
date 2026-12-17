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

    /// A combo box whose value can be set: match a listed option (or write the
    /// literal text of an editable box) and read it back. A non-editable combo
    /// box (and one that refuses the write) opens its list and confirms a row
    /// instead.
    private func selectCombo(_ wanted: String, node: AXNode, center: CGPoint?, started: Double,
                             fail: (String, String?) -> ExecOutcome) -> ExecOutcome {
        if node.isSettable(kAXValueAttribute) {
            let listed = Self.comboItems(node)
            var value = wanted
            if !listed.isEmpty {
                guard let i = OptionMatch.best(wanted, listed) else {
                    return fail("select_ambiguous: no single option matches \(wanted.debugDescription)",
                                "options: " + listed.prefix(40).joined(separator: ", "))
                }
                value = listed[i]
            }
            if node.set(kAXValueAttribute, value as CFString) {
                _ = node.perform("AXConfirm")
                usleep(60_000)
                let now = (node.value ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
                if OptionMatch.norm(now) == OptionMatch.norm(value) {
                    return ExecOutcome(ok: true, via: "ax-value", postedAt: started, observed: node.summary, cursor: center)
                }
            }
        }
        return selectComboFromList(wanted, node: node, center: center, started: started, fail: fail)
    }

    /// A non-editable NSComboBox lists its choices only after its arrow button
    /// is pressed: rows (AXGroup with a text field, or the text element
    /// itself) inside an AXList. Select the matching row through the list's
    /// AXSelectedChildren and confirm on the combo box.
    private func selectComboFromList(_ wanted: String, node: AXNode, center: CGPoint?, started: Double,
                                     fail: (String, String?) -> ExecOutcome) -> ExecOutcome {
        var list = Self.comboList(of: node)
        if list == nil {
            guard let button = node.children.first(where: { $0.role == "AXButton" }),
                  button.actions.contains(kAXPressAction), button.perform(kAXPressAction) else {
                return fail("select_failed: this combo box has no option list", nil)
            }
            for _ in 0..<12 {
                usleep(80_000)
                if let opened = Self.comboList(of: node) { list = opened; break }
            }
        }
        guard let list else { return fail("select_failed: the combo box list did not open", nil) }
        var items: [(node: AXNode, title: String)] = []
        for row in list.children {
            let title = (Self.firstLabel(in: row) ?? row.value ?? row.title)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if !title.isEmpty { items.append((row, title)) }
            if items.count >= 200 { break }
        }
        guard let pick = OptionMatch.best(wanted, items.map(\.title)) else {
            Self.closeComboList(node)
            return fail("select_ambiguous: no single option matches \(wanted.debugDescription)",
                        "options: " + items.map(\.title).prefix(40).joined(separator: ", "))
        }
        let chosen = items[pick]
        let selection = [chosen.node.element] as CFArray
        let err = AXUIElementSetAttributeValue(list.element, "AXSelectedChildren" as CFString, selection)
        guard err == .success else {
            Self.closeComboList(node)
            return fail("select_failed: could not select the option \(chosen.title.debugDescription)", nil)
        }
        _ = node.perform("AXConfirm")
        var now = ""
        for _ in 0..<12 {
            usleep(50_000)
            now = (node.value ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            if OptionMatch.norm(now) == OptionMatch.norm(chosen.title) { break }
        }
        if OptionMatch.norm(now) != OptionMatch.norm(chosen.title) {
            Self.closeComboList(node)
            return fail("select_failed: chose \(chosen.title.debugDescription) but the value reads \(now.debugDescription)", nil)
        }
        var observed = node.summary
        observed["selected"] = chosen.title
        return ExecOutcome(ok: true, via: "ax-confirm", postedAt: started, observed: observed, cursor: center)
    }

    /// Opens the control's menu, finds the single matching enabled item and
    /// presses it; then reads the value back and closes a menu that is still
    /// open.
    private func selectFromMenu(_ wanted: String, node: AXNode, center: CGPoint?, started: Double,
                                fail: (String, String?) -> ExecOutcome) -> ExecOutcome {
        let before = node.value ?? ""
        var menu = Self.openMenu(of: node)
        if menu == nil {
            let preferred = node.role != "AXPopUpButton" && node.actions.contains("AXShowMenu")
                ? "AXShowMenu" : kAXPressAction
            // Some controls need the app active before the first press opens
            // their menu; try the other action once when the first does not.
            var actions: [String] = [preferred]
            for a in [kAXPressAction, "AXShowMenu"] where a != preferred && node.actions.contains(a) {
                actions.append(a)
            }
            for action in actions where node.actions.contains(action) {
                guard node.perform(action) else { continue }
                for _ in 0..<10 {
                    usleep(60_000)
                    if let opened = Self.openMenu(of: node) { menu = opened; break }
                }
                if menu != nil { break }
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
        // A pressed item keeps the menu on screen for a few frames while the
        // selection applies. Wait for it to close on its own: cancelling it
        // during that time would throw the choice away.
        var waited = 0
        while waited < 700, Self.openMenu(of: node) != nil {
            usleep(50_000)
            waited += 50
        }
        if let still = Self.openMenu(of: node) { _ = still.perform("AXCancel") }
        var after = ""
        for _ in 0..<12 {
            after = (node.value ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            if OptionMatch.norm(after) == OptionMatch.norm(chosen.title) { break }
            if !after.isEmpty && after != before { break }
            usleep(50_000)
        }
        // A control that exposes a value must show the chosen option. When it
        // exposes none (before and after both empty), only a successful press
        // is known; do not invent a failure for that.
        if !after.isEmpty, OptionMatch.norm(after) != OptionMatch.norm(chosen.title) {
            return fail("select_failed: chose \(chosen.title.debugDescription) but the value reads \(after.debugDescription)", nil)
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

    /// The open option list of a combo box, wherever it sits under the control.
    static func comboList(of node: AXNode) -> AXNode? {
        var stack = node.children
        while let cur = stack.popLast() {
            if cur.role == "AXList" { return cur }
            stack.append(contentsOf: cur.children)
        }
        return nil
    }

    /// The first non-empty text in a combo list row (a row is an AXGroup with
    /// an AXTextField on AppKit; other apps may put the text directly).
    static func firstLabel(in node: AXNode) -> String? {
        var stack = [node]
        var seen = 0
        while let cur = stack.popLast(), seen < 200 {
            seen += 1
            if ["AXStaticText", "AXTextField", "AXCell"].contains(cur.role) {
                let label = (cur.value ?? cur.title).trimmingCharacters(in: .whitespacesAndNewlines)
                if !label.isEmpty { return label }
            }
            stack.append(contentsOf: cur.children)
        }
        return nil
    }

    /// Closes an open combo list without choosing (cancel, else collapse).
    static func closeComboList(_ node: AXNode) {
        _ = node.perform("AXCancel")
        if comboList(of: node) != nil {
            _ = AXUIElementSetAttributeValue(node.element, "AXExpanded" as CFString, kCFBooleanFalse)
        }
    }
}
