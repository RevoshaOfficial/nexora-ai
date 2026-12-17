# Local Mac controls

The signed client advertises `assistant.localControls`. Only an unrestricted owner session can use these commands. Use Control + Option + H or the popover to change hands-free mode. If the shortcut conflicts, choose another in Settings. “Go to sleep” ends the conversation. “Turn off hands-free” requires a manual restart of listening.

“Close Firefox” requests approval for one window. It never accepts save prompts. “Minimise that” refers to the last verified window for 15 seconds. If several minimised windows could be restored, name or focus the window first. Application discovery refreshes after two minutes.

“Find the word Digital Humanities” requires focus in a supported browser. An unknown field or a field inside a webpage cannot receive the text. “Type Waka Waka in YouTube” navigates to an encoded YouTube results URL. Search leaves results open. Only a playback request selects a video. An explicit YouTube request bypasses the music library. The metadata lookup sends the requested search terms to YouTube using yt-dlp if available. Playback checks require an accessible player. English labels are supported.

## Reproduce

Run with the project Python environment and pytest installed.

```sh
PYTHONPATH=src:tests python scripts/bench-local-controls.py
PYTHONPATH=src python -m pytest tests/test_local_controls.py
swift test --package-path app
```

The routing benchmark uses a fixed application catalogue and the default aliases. It measures parsing and target resolution only. The Firefox checks are opt-in and require macOS Accessibility permissions. The playback check opens a real YouTube video and can produce sound.

```sh
open -a Firefox tests/fixtures/local-find.html
YOCHAT_FIND_FIXTURE=1 swift test --package-path app --filter liveFindFixture
YOCHAT_SEARCH_FIXTURE=1 swift test --package-path app --filter liveSearchFixture
YOCHAT_PLAYER_FIXTURE=1 swift test --package-path app --filter livePlaybackFixture
```

For an armed 100-command passive sample, run `python scripts/local-control-report.py`. Set YOCHAT_INSTALL_ROOT to the checkout containing local/ when using a linked worktree. The observer stores timestamps, random request IDs and classifications. It does not save voice recordings or transcripts. The report separates the experimental shadow parser, live router, Qwen attempts, Spark attempts and response evidence. Missing timings are unknown. A verified completion requires a Mac readback. Speech end is estimated from PCM energy, so the feedback metric includes trailing silence.
