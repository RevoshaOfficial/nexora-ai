import AppKit
import Testing

@testable import FreefallClient
@testable import FreefallCore

@Suite struct LocalControlTests {
  @Test func desktopChordsAreScoped() {
    #expect(Executor.desktopChord("close_tab", "org.mozilla.firefox") == "cmd+w")
    #expect(Executor.desktopChord("close_tab", "com.apple.Terminal") == nil)
    #expect(Executor.desktopChord("rename", "com.apple.finder") == "return")
    #expect(Executor.desktopChord("rename", "org.mozilla.firefox") == nil)
    #expect(Executor.desktopChord("new_chat", "com.openai.codex") == "cmd+n")
    #expect(Executor.desktopChord("new_chat", "com.apple.Notes") == nil)
    #expect(Executor.desktopChord("shell", "com.apple.Terminal") == nil)
  }

  @Test func cancelledPollDoesNothing() {
    let run = ControlRun(
      queue: .main, active: { false }, finish: { _ in Issue.record("stale result") })
    run.poll(
      0,
      check: {
        Issue.record("stale input")
        return nil
      }, error: "no")
  }

  @Test func liveFindFixture() async throws {
    guard ProcessInfo.processInfo.environment["YOCHAT_FIND_FIXTURE"] == "1" else { return }
    let app = try #require(Apps.frontmost)
    let win = try #require(Executor.focusedWindow(app))
    try #require(
      app.bundleIdentifier == "org.mozilla.firefox"
        && win.title.contains("YoChat isolated Find check 72819"))
    let backend = Executor(mode: .background)
    let queue = DispatchQueue(label: "local-find-check")
    for query in ["applied security", "Digital Humanities"] {
      try #require(Executor.focusedWindow(app).map { CFEqual($0.element, win.element) } == true)
      let result: ExecOutcome = await withCheckedContinuation { continuation in
        queue.async {
          backend.scopedFind(
            "find", query, "org.mozilla.firefox",
            ControlRun(
              queue: queue, active: { true }, finish: { continuation.resume(returning: $0) }))
        }
      }
      if !result.ok, let f = AXNode.application(pid: app.processIdentifier).focused {
        print(
          "fixture focus", f.role, f.subrole, f.title, f.label, f.identifier,
          f.string(kAXPlaceholderValueAttribute) ?? "", f.isSettable(kAXValueAttribute))
      }
      #expect(result.ok)
      #expect(AXNode.application(pid: app.processIdentifier).focused?.value == query)
    }
  }
}

extension LocalControlTests {
  @Test func liveSearchFixture() async throws {
    guard ProcessInfo.processInfo.environment["YOCHAT_SEARCH_FIXTURE"] == "1" else { return }
    let backend = Executor(mode: .drive)
    backend.assistantFirefox = true
    let queue = DispatchQueue(label: "local-yt-check")
    let query = "Shakira Waka Waka"
    let url = "https://www.youtube.com/results?search_query=Shakira+Waka+Waka"
    let result: ExecOutcome = await withCheckedContinuation { continuation in
      queue.async {
        backend.videoControl(
          "search", query, url, .open(target: url),
          ControlRun(
            queue: queue, active: { true },
            finish: { continuation.resume(returning: $0) }))
      }
    }
    #expect(result.ok)
  }

  @Test func noUnscopedTypingOrClosing() {
    let backend = Executor(mode: .drive)
    for command in [Command.type(text: "hello"), Command.press(keys: ["cmd", "w"])] {
      var refused = false
      backend.localControl(
        ["kind": "browser_find", "target": "org.mozilla.firefox", "op": "find", "query": "query"],
        command: command, approved: nil, areas: [], queue: .main, active: { true }
      ) { refused = !$0.ok }
      #expect(refused)
    }
  }
}
extension LocalControlTests {
  @Test func delayedPlayAcknowledgement() {
    var activation = PlayerActivation()
    let first = activation.claim()
    #expect(first)
    for _ in 0..<100 {
      let repeated = activation.claim()
      #expect(!repeated)
    }
  }

  @Test func livePlaybackFixture() async throws {
    guard ProcessInfo.processInfo.environment["YOCHAT_PLAYER_FIXTURE"] == "1" else { return }
    let backend = Executor(mode: .drive)
    backend.assistantFirefox = true
    let queue = DispatchQueue(label: "local-player-check")
    let url = "https://www.youtube.com/watch?v=pRpeEdMmmQ0"
    for op in ["play", "resume", "pause", "resume", "pause"] {
      let result: ExecOutcome = await withCheckedContinuation { continuation in
        queue.async {
          backend.videoControl(
            op, "", op == "play" ? url : "org.mozilla.firefox",
            op == "play" ? .open(target: url) : .press(keys: ["space"]),
            ControlRun(
              queue: queue, active: { true }, finish: { continuation.resume(returning: $0) }))
        }
      }
      print("Playback", op, result.ok)
      try await Task.sleep(for: .milliseconds(1200))
      try #require(result.ok, "Playback step \(op)")
    }
  }
}
