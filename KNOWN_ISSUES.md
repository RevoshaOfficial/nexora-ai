# Known issues

Updated 18 December 2026. Track verification in [PROJECT_STATUS.md](PROJECT_STATUS.md).

| Priority | Issue | Required evidence to close |
| --- | --- | --- |
| Release blocker | The default Mac profile is separate in source. Explicit overrides, some UI strings, the inherited launcher and distribution scripts still need review. Updates are disabled. | A separate, tested profile must never read or overwrite Freefall data or reuse its approvals. Verify side-by-side launch, upgrade and rollback. |
| Release blocker | The extracted Universal preview passed signature checks and offline rendering on Intel. LaunchServices still returned -10827 with an executable present. A normal interactive launch has not been verified. | Reproduce with synthetic onboarding on a standard Mac desktop. Confirm both architectures launch and render all 30 images from the extracted bundle. |
| Release blocker | The project name has potential collisions. | Complete an appropriate name and mark review before distribution. |
| Release blocker | The inherited release pipeline targets Freefall. The DMG runtime is ARM-only and the pinned cryptography 51.0.1 release lacks an Intel Mac wheel in the reviewed package index. | Supply a verified native dependency build for each supported architecture. Check hashes, notices, signatures, updates and notarization. Keep the pin until a reviewed replacement or build exists. |
| Release blocker | Security findings and CI failures remain open on the imported baseline. | Review code-scanning results, triage affected targets, rerun affected jobs and verify the full dependency, secret and platform gates on the latest revision. |
| High | Synthetic redaction passes, but real AX, custom controls, browser fields, focus transitions, overlapping windows and separate capture paths remain unverified. | Validate on synthetic desktop fixtures with explicit permissions. Require fresh scope and safe holds during transitions. |
| High | The restricted test environment rejects Unix sockets. Local service launch, ownership and socket-driven tests fail here. | Reproduce on a standard development host using a fixture profile and verify startup, denial of foreign clients, shutdown and recovery. Preserve the protected control channel. |
| High | System speech rendering stalled. Live speaker, microphone changes and provider routing are unverified. | Test with a working macOS speech service. Exercise device loss and reconnection while measuring audio loss and cancellation. |
| Open | The full Python run stalled. The Rust toolchain is unavailable locally. | Run the full pinned suites, cross-language parity and installer checks with the required tools. |
| Open | No representative performance run on physical Apple Silicon or older macOS. | Complete the platform and performance matrices before defining support or speed claims. |

Fixed in offline testing were the Intel mask failures, playback initialization on idle cancellation, dropped samples at common microphone input rates and path-sensitive Swift and Python test fixtures. Hardware verification remains separate.
