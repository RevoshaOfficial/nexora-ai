# Nexora AI architecture

This describes the inherited Freefall 0.3.0 code at [301ada2](https://github.com/walidboulanouar/freefall/commit/301ada2acee930cbfc0c39f4c65ed1cbb7081da7). The Mac preview adds an independent Nexora profile to this baseline. The source modules, protocol, other desktop clients and legacy release scripts still contain inherited names.

## One interaction

1. The Swift app manages settings and permissions. The client captures authorized audio, screen frames and available accessibility information.
2. The app starts the Python service through `BrainProcess`. The local WebSocket carries session events. App-launched sessions use a per-launch secret and nonce-based HMAC proofs. A manually started service has different trust assumptions.
3. The Python session selects a provider. Text, frames or audio can leave the machine depending on provider and mode. Local speech recognition alone does not make a session offline.
4. The parser interprets streamed commands. The safety gate, confirmation flow and dispatch checks decide which actions can proceed. The client performs permitted input or displays guidance. Cancellation must stop pending work and release held input.
5. The next frame provides feedback. Redact sensitive content from errors, traces and diagnostics at every boundary.

## Where changes belong

| Component | Entry points | Responsibility |
| --- | --- | --- |
| Mac app | `app/Sources/FreefallApp`, `app/Resources` | Menu bar, onboarding, settings, app lifecycle, bundle declarations |
| Swift libraries | `app/Sources/FreefallCore`, `app/Sources/FreefallClient` | Protocol, planning, capture, overlays, audio, service startup, input and emergency stop |
| Local service | `src/freefall/cli.py`, `src/freefall/server/` | Startup, local authentication, session state and dispatch |
| Model and voice | `src/freefall/brain/`, `providers/`, `live/`, `audio/` under `src/freefall` | Prompt construction, streamed responses, provider adapters, transcription |
| Action safety | `src/freefall/commands.py`, `safety/`, `privacy.py`, `redact.py` under `src/freefall` | Grammar, risk decisions, outbound data control and error scrubbing |
| Shared interfaces | `protocol/`, `clients/`, `tests/`, `app/Tests/` | Wire contracts, Rust clients, gate and parser parity fixtures, regression tests |
| Local Mac preview | `scripts/build_mac_preview.py` | Combine Swift slices, include resources and license, sign ad hoc, archive and verify an extracted copy |
| Distribution | `app/scripts/bundle.sh`, `scripts/build_dmg.sh`, `scripts/dmg_brain.py` | App bundles, Python runtime, signing and installer checks |

## Build constraints and trust boundaries

- SwiftPM tools 6.0, Swift 5 language mode, macOS 14.0 minimum in the package and plist. No remote Swift packages are declared. Apple frameworks include ScreenCaptureKit, AVFoundation, Speech, AppKit and ApplicationServices. The test wrapper configures the Command Line Tools testing framework.
- Python 3.11 or later. Prefer 3.12 or 3.13 for the pinned local speech stack. See [pyproject.toml](pyproject.toml) for MCP, WebSockets, HTTP, Pillow, PyObjC, optional sounddevice, ONNX Runtime and dev pins. Review the separate runtime hash locks when changing dependencies.
- Rust 1.98.1 is selected by the [Makefile](Makefile) for client checks. Cross-compilation does not validate native UI or OS permission behavior.
- The Swift Keychain queries and CLI credential probe default to `ai.nexora.app`. They accept only test services as environment overrides. The packaged app uses standard defaults only when its bundle identifier is ai.nexora.app. The unbundled executable opens the explicit Nexora suite. Test domains have unique suffixes. Opening an explicit suite named after the running app causes Foundation to reject it. The preview disables update checks, download, installation and rollback. The Python feed points to RevoshaOfficial/nexora-ai and has no trusted release keys. Do not distribute a Nexora build until update trust, signing, data separation and migration have been verified.
- The local control channel uses a Unix socket on macOS and loopback with a token on Windows. Keep service access local. Test stale observations, denied permissions and untrusted instructions before enabling real control.

## Changes under development

- The Mac client composites privacy masks into opaque pixels before JPEG encoding. Drop a protected frame if geometry cannot be mapped. Test both the image and its allowed region. Continue treating AX content as an independent outbound channel.
- Playback allocates its graph only for valid media with an output device. Closing clears the media callback and stops live and synthesized speech. Common float PCM inputs use an integer-phase resampler with a windowed low-pass filter and Accelerate dot products. Other layouts retain the system converter.
- The branded preview uses the N icon in the Mac app and a native ribbon mark in the interface. The shell and service retain legacy technical names. Swift NexoraProfile and the Python Mac defaults use `~/.nexora-ai` for local data and control, `~/.config/nexora-ai/config.toml` for user configuration and `~/Library/Application Support/Nexora AI` for support files. Logs from the Swift launcher go under `~/Library/Logs/Nexora AI`. Review explicit environment overrides and the inherited installer separately.
- The control directory rejects symbolic links, foreign ownership and group or public write access. The service restricts an owned, read-shared directory to its owner. The existing `~/.freefall/acting.lock` remains shared to serialize computer actions across clients. Keep this safety boundary when reviewing remaining legacy paths.
- For task recovery, persist only the minimum approved checkpoint. Read fresh application state before resuming. A lost acknowledgement must never silently repeat a consequential action. Keep cancellable observation and audio work separate from serialized input.
- Select provider features from tested model capabilities. Request new disclosure when fallback changes recipients. Keep the shared commands and schemas stable across platform-specific implementations. See the [audit](SOURCE_AUDIT.md) for boundaries and open work.
