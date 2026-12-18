# Nexora AI development checkpoint

**18 December 2026 · development · Mac preview in progress.** Setup and source preservation are complete. Work on identity and Mac compatibility is in phases 07 and 08. The full baseline, security review, integration and packaging gates are still open. There is no installable Nexora AI release. Use synthetic data only.

## Source and Git

- [RevoshaOfficial/nexora-ai](https://github.com/RevoshaOfficial/nexora-ai) is an independent public repository. The original [Freefall](https://github.com/walidboulanouar/freefall) history, [MIT license](LICENSE) and contributor attribution are preserved. The upstream remote is for reading only.
- The supplied ZIP is 11,899,980 bytes. SHA-256 is `6974d4c72485b1755d6e89a050e542ca8adb012dfddfd631c74246f89ac0b0b2`. The read-only archive and verified Git backups live outside the checkout. The local tag `freefall-archive-8fc22dd` matches the upstream [8fc22dd tree](https://github.com/walidboulanouar/freefall/tree/8fc22dd0255aebf05d1aa777dd2920ebdcdd472a), including all 763 files and modes. No private ZIP modifications were found.
- Inspected the 17 changed files and one addition through [301ada2](https://github.com/walidboulanouar/freefall/commit/301ada2acee930cbfc0c39f4c65ed1cbb7081da7). The local setup tree matches GitHub main at `1581b3e`. Preserve the separate local archive branches and the original tag.
- The owner approved verified public development commits. Mac sources and tests matched [development at 46505bf](https://github.com/RevoshaOfficial/nexora-ai/tree/46505bf) before the Python fixtures and documentation update. Local code checkpoint `8c03760` includes the fixture changes. Browser uploads create separate Git commits. Fetch and compare entire trees before aligning tracking. Use `git log -1 --oneline` for the revision containing this record. Store the verified remote SHA and backup location in the private checkpoint.

## Build and test evidence

Intel Core i7, 16 GB RAM, macOS 26.7.3, Command Line Tools, SDK 26.5, Swift 6.3.3 and Git 2.50.1. The isolated Python environment uses 3.12.16. Full Xcode is not selected. Rust, uv and GitHub CLI were unavailable on PATH. The [audit](SOURCE_AUDIT.md) covers dependencies and trust boundaries.

| Check | Verified result and limit |
| --- | --- |
| Capture | Two secure-field and three private-window failures reproduced on Intel. Compositing now uses opaque pixels before encoding and holds invalid geometry. 34 checks passed, including 21 secure-field checks. Pillow independently confirmed protected and permitted regions on two synthetic JPEGs. |
| Playback | Delayed audio graph startup and stopped pending playback on close. Both previous crash sites passed in a 37-test check. The broader 175-test run also passed. |
| Microphone conversion | A one-second 48 kHz fixture originally retained 2,040 output samples. The new streaming filter retained 24,000 at each of five input rates. Uneven input buffers produced identical output. 71 targeted client tests passed. |
| Identity and builds | Original N artwork, app icon with ten decoded representations, menu, About, onboarding, consent and reduced-motion behavior added. SwiftPM built x86_64 locally and cross-compiled arm64. lipo verified both debug slices. otool reported a macOS 14 minimum on both. The app was not installed. |
| Swift | Serial run with a path containing spaces and `--skip 'SpokenReplyTests\|BrainProcessTests'` reported 689 cases in 75 suites. **684 passed, 5 individually skipped.** Two suites were excluded. Speech rendering stalled. Ten service launcher cases failed during earlier attempts. Local TCP works but Unix socket binding returns EPERM. |
| Python | The first broad run excluded test_update.py and stalled after 902 passes and 121 failures, 104 of them permission errors. A separate selection recorded 286 passes and 9 permission failures. The provider stub now handles spaces in the interpreter path. Its rerun passed 58 tests with one socket case deselected. Warm integration and the full suite remain open. |
| Timing | 90 offline replays on nine inputs produced no early or missing endpoints. Clean speech ended after 520–540 ms, fan noise after 820 ms and cough noise after 1,780 ms. These are endpoint decisions. Live latency is unknown. |

The runs overlap. See [test instructions](TESTING.md), [performance](PERFORMANCE.md), [compatibility](COMPATIBILITY.md) and [known issues](KNOWN_ISSUES.md). No physical Apple Silicon run, older Mac run, real mic, screen, input, live model, signing, notarization or installer validation has been completed.

## Security and remaining gates

- Local pattern review found no confirmed live credentials. GitHub secret scanning displayed zero alerts at review. The imported [main CI run](https://github.com/RevoshaOfficial/nexora-ai/actions/runs/50157993522) passed its history scan but failed overall with the Mac Python job cancelled. The [CodeQL run](https://github.com/RevoshaOfficial/nexora-ai/actions/runs/50157993675) did not finish Swift. GitHub listed 140 open code-scanning alerts, including test and Scorecard findings. Triage and rerun on the current branch. These results do not certify the development tree.
- The pinned cryptography 51.0.1 release had no Intel Mac wheel in the checked index. The ARM-only DMG path still needs an Intel runtime. Validate a reviewed build of the pinned dependency without weakening update verification. Rerun the service fixtures with Unix sockets available and test speech separately.
- Personal Keychain, storage, service discovery and update identifiers still overlap with Freefall. Keep the preview away from personal profiles. Do not enable live capture or control, publish release tags or distribute a build. Name clearance is pending.

## Exact next step

Fetch origin and confirm the current development tree and private checkpoint agree. Add a failing test in app/Tests/FreefallClientTests for an isolated Nexora credential service using a disposable profile. Seed only dummy Freefall entries. Require zero reads, writes or deletion in the legacy namespace. Run it with the Swift wrapper before and after the change. Preserve the wrapper's throwaway Keychain override.

Then review KeychainWrite, BrainProcess, Memory, InputReadiness, AppState, UpdateController, the app plist, bundle script and matching Python data paths together. Test separate defaults, logs, local control and update trust before side-by-side launch. Continue with the [roadmap](ROADMAP.md) and [architecture](ARCHITECTURE.md).
