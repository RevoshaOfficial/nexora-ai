import Foundation
import Testing
@testable import FreefallClient
@testable import FreefallCore

struct VoiceActionTests {
    @Test func audioNeedsAnExplicitRegularFile() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let config = root.appendingPathComponent("aliases.json")
        let song = root.appendingPathComponent("Olivia Rodrigo - the cure.mp3")
        try Data().write(to: song)
        let aliases = ["folders": ["music": root.path], "songs": ["the cure": song.lastPathComponent]]
        try JSONEncoder().encode(aliases).write(to: config)
        #expect(Executor.songURL(song.path, config: config)?.path == song.path)
        #expect(Executor.songURL("/tmp/" + song.lastPathComponent, config: config) == nil)
        try FileManager.default.removeItem(at: song)
        try FileManager.default.createSymbolicLink(at: song, withDestinationURL: config)
        #expect(Executor.songURL(song.path, config: config) == nil)
    }

    @Test func scopedCloseNeverPostsGlobalKeys() throws {
        let cmd = try #require(CommandParser.parse("press cmd+w")?.command)
        #expect(Executor(mode: .dryRun).closeClaude(cmd).ok)
        #expect(!Executor(mode: .guide).closeClaude(cmd).ok)
        #expect(!Executor(mode: .dryRun, targetApp: "Safari").closeClaude(cmd).ok)
        #expect(!Executor(mode: .dryRun).closeClaude(.press(keys: ["cmd", "q"])).ok)
    }
}
