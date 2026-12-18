# Nexora AI development checkpoint

**18 December 2026 · development · Mac preview in progress.** Setup and source preservation are complete. Work on identity and Mac compatibility is in phases 07 and 08. The full baseline, security review, integration and packaging gates are still open. There is no installable Nexora AI release. Use synthetic data only.

## Source and Git

- [RevoshaOfficial/nexora-ai](https://github.com/RevoshaOfficial/nexora-ai) is an independent public repository. The original [Freefall](https://github.com/walidboulanouar/freefall) history, [MIT license](LICENSE) and contributor attribution are preserved. The upstream remote is for reading only.
- The supplied ZIP is 11,899,980 bytes. SHA-256 is `6974d4c72485b1755d6e89a050e542ca8adb012dfddfd631c74246f89ac0b0b2`. The read-only archive and verified Git backups live outside the checkout. The local tag `freefall-archive-8fc22dd` matches the upstream [8fc22dd tree](https://github.com/walidboulanouar/freefall/tree/8fc22dd0255aebf05d1aa777dd2920ebdcdd472a), including all 763 files and modes. No private ZIP modifications were found.
- Inspected the 17 changed files and one addition through [301ada2](https://github.com/walidboulanouar/freefall/commit/301ada2acee930cbfc0c39f4c65ed1cbb7081da7). The archived setup tree matches GitHub main at `1581b3e`. Preserve the separate local archive branches and the original tag.
- The owner approved verified public development commits. The local and public trees at [abeef83](https://github.com/RevoshaOfficial/nexora-ai/commit/abeef838652c855e93e921e8f3151363c1c9ba77) matched on all 779 files. The local archive at `81cd2ba` and a complete verified Git bundle preserve this milestone. Browser uploads create separate Git commits. Fetch and compare entire trees before aligning tracking. Use `git log -1 --oneline` for the revision containing this record. Store the verified remote SHA and backup location in the private checkpoint.

## Build and test evidence

Intel Core i7, 16 GB RAM, macOS 26.7.3, Command Line Tools, SDK 26.5, Swift 6.3.3 and Git 2.50.1. The isolated Python environment uses 3.12.16. Full Xcode is not selected. Rust, uv and GitHub CLI were unavailable on PATH. The [audit](SOURCE_AUDIT.md) covers dependencies and trust boundaries.

| Check | Verified result and limit |
| --- | --- |
| Capture | Two secure-field and three private-window failures reproduced on Intel. Compositing now uses opaque pixels before encoding and holds invalid geometry. 34 checks passed, including 21 secure-field checks. Pillow independently confirmed protected and permitted regions on two synthetic JPEGs. |
| Playback | Delayed audio graph startup and stopped pending playback on close. Both previous crash sites passed in a 37-test check. The broader 175-test run also passed. |
| Microphone conversion | A one-second 48 kHz fixture originally retained 2,040 output samples. The new streaming filter retained 24,000 at each of five input rates. Uneven input buffers produced identical output. 71 targeted client tests passed. |
| Identity and builds | Original N artwork, app icon with ten decoded representations, menu, About, onboarding, consent and reduced-motion behavior added. SwiftPM built x86_64 locally and cross-compiled arm64. lipo verified both debug slices. otool reported a macOS 14 minimum on both. The app was not installed. |
| Swift | Serial run with a path containing spaces and `--skip 'SpokenReplyTests\|BrainProcessTests'` reported 689 cases in 75 suites. 684 passed, 5 individually skipped before the credential patch. Two suites were excluded. Speech rendering stalled. Ten service launcher cases failed during earlier attempts. Local TCP works but Unix socket binding returns EPERM. |
| Python | The first broad run excluded test_update.py and stalled after 902 passes and 121 failures, 104 of them permission errors. A separate selection recorded 286 passes and 9 permission failures. The provider stub now handles spaces in the interpreter path. Its rerun passed 58 tests with one socket case deselected. Warm integration and the full suite remain open. |
| Timing | 90 offline replays on nine inputs produced no early or missing endpoints. Clean speech ended after 520–540 ms, fan noise after 820 ms and cough noise after 1,780 ms. These are endpoint decisions. Live latency is unknown. |

The runs overlap. See [test instructions](TESTING.md), [performance](PERFORMANCE.md), [compatibility](COMPATIBILITY.md) and [known issues](KNOWN_ISSUES.md). No physical Apple Silicon run, older Mac run, real mic, screen, input, live model, Developer ID signing, notarization or installer validation has been completed.

## Security and remaining gates

- Local pattern review found no confirmed live credentials. GitHub secret scanning displayed zero alerts at review. The imported [main CI run](https://github.com/RevoshaOfficial/nexora-ai/actions/runs/50157993522) passed its history scan but failed overall with the Mac Python job cancelled. The [CodeQL run](https://github.com/RevoshaOfficial/nexora-ai/actions/runs/50157993675) did not finish Swift. GitHub listed 140 open code-scanning alerts, including test and Scorecard findings. Triage and rerun on the current branch. These results do not certify the development tree.
- The pinned cryptography 51.0.1 release had no Intel Mac wheel in the checked index. The ARM-only DMG path still needs an Intel runtime. Validate a reviewed build of the pinned dependency without weakening update verification. Rerun the service fixtures with Unix sockets available and test speech separately.
- The default Mac profile and credential service are separate in code. Review explicit environment overrides, remaining legacy paths, the shared input lock and installer before side-by-side testing. Keep the preview away from personal profiles. Do not enable live capture or control, publish release tags or distribute a build. Name clearance is pending.

## Credential isolation · local code checkpoint 5be90bd

- Changed KeychainWrite.swift and src/freefall/cli.py. Every Swift credential operation now uses the same scoped query. The CLI checks for an item without requesting its contents. Both default to `ai.nexora.app`. Invalid overrides fail closed. No keys are imported. The original test wrapper retains its disposable service.
- Added CredentialIsolationTests.swift and eight synthetic diagnostic cases in test_firstrun.py. Before the fix all three isolation tests and five Python cases failed against dummy data. After the fix all three and all eight passed. No personal Keychain round trip was attempted.
- The updated serial Swift run reported 692 tests in 76 suites. **687 passed, 5 skipped**, with the same two suites excluded. Both debug executables rebuilt. The combined binary again passed the arm64 and x86_64 checks. The Mac minimum remains 14.0 in both slices.
- The Python doctor selection passed 13 cases. The wider first-run check had 31 passes, 3 Unix socket permission failures and 1 deselection. Rerunning the offline selection passed 31 with all four socket cases excluded. The Mac repeatedly marked the editable-install path file hidden, which broke automatic imports. Explicitly selecting the local src directory worked for pytest. Resolve the installation before testing a launched service.

## Mac profile and Universal preview · local code checkpoint 4f7513d

- Before these changes GitHub development at [0dcee4b](https://github.com/RevoshaOfficial/nexora-ai/commit/0dcee4b46255c94f0c704d1b5cb290d31b26df09) matched the complete local tree at 45cb0da, including the credential changes. Preserve both histories. For the current sync use the fetched branch and the private checkpoint with both tree hashes.
- Added regression tests for two disposable preferences domains, bundle identity, permission copy and Python defaults. Two Swift tests and four Python tests initially exposed inherited defaults. The preview now uses its own preferences, configuration, history, memory, launcher logs, readiness, model cache, service discovery and control paths. The shared acting lock remains in place to prevent competing clients from acting at once. No personal data migration was attempted. In-app updates remain disabled pending release trust.
- The first targeted run passed 55 Swift tests. Updated stale VoiceOver expectations after a broader regression exposed three outdated labels. The final serial run reported 694 cases in 77 suites. **689 passed and 5 skipped** with SpokenReplyTests and BrainProcessTests still excluded. The extended offline Python selection returned **239 passed, 1 skipped and 13 deselected**. Eight integrations in an earlier selection hit the Unix socket restriction. Counts from overlapping selections are not additive.
- Both Swift debug slices built. The new [preview builder](scripts/build_mac_preview.py) rejected swapped inputs. A fresh ZIP extraction passed strict ad-hoc signature verification on both architectures. The app declares ai.nexora.app, macOS 14.0 and SDK 26.5. The license, icon and model selection data matched their sources. A synced directory had attached metadata that invalidated a previous uncompressed copy. The builder now stages in temporary storage. No Python runtime is embedded.
- The unbundled Intel renderer produced 30 nonblank PNGs at 1440 by 1400 with dummy state. The extracted app failed twice during application registration before rendering. LaunchServices also returned -10827 even though Foundation resolved the correct executable and confirmed execute access. The root cause is unresolved. There is no verified packaged launch, installation, live capture or release. See the [verification guide](TESTING.md) and [known issues](KNOWN_ISSUES.md).

### Onboarding review

The light-mode preview exposed a legacy product name in the Antigravity hint in AgentAccounts.swift. Corrected the hint. All 40 selected Swift tests passed. Both architectures rebuilt and strict signature checks passed after extraction. The unbundled app rendered 15 light and 15 dark views again. Visual review confirmed the new copy. The packaged retry still returned -10827.

## Launch investigation and results · 18 December 2026

- The nine files in e0032e0 matched the corresponding files at local bc300c4. After the next public commits, GitHub development at 8a8179e matched the application, service and builder sources at local a88262c. The tests and documentation follow in separate commits. After synchronization the private checkpoint records the final remote commit, full tree comparison and backup.
- In cf0ccc8, moved offline rendering before desktop registration. This exposed a second failure when Foundation rejected the app’s own bundle ID as a suite name. The packaged app now uses its own standard preferences. The command-line executable still uses an explicit Nexora suite. The new `--check-render` check reproduced the previous crash and passed on the fixed build.
- Both Swift architectures rebuilt. On Intel the extracted preview and unbundled executable each exited successfully with 15 light and 15 dark PNGs. All 30 per run passed size and nonblank checks. A missing output argument returned status 2. Signature verification passed on both slices. LaunchServices still returned -10827 with zero images. The direct offline run does not validate an interactive launch.
- Restored isolated Python CLI imports in the local ignored environment with a relative source link. In 9d87470 the parent watcher now reads from the raw stream and retains its owner. The startup failure fixture previously aborted with signal 6. It now returns the expected status while the parent holds the pipe open. The EOF test still verifies the child exits when the app closes.
- Serial Swift run via `app/scripts/test.sh --no-parallel --skip SpokenReplyTests` reported 711 tests in 78 suites. **696 passed, 6 skipped and 9 failed**. The failures are in BrainProcessTests. The service cannot bind its Unix control socket here (EPERM). No Python shutdown aborts recurred. The speech suite remains excluded. Do not weaken local authentication to make these tests pass.
- The first extended Python run had one failure because an offline storage fixture initialized the host proxy. After isolating that fixture in a88262c, **240 passed, 1 skipped and 13 deselected**. The full suite, interactive launch and real device tests are still open.

## Exact next step

Fetch development and reconcile the private checkpoint. On an interactive Intel Mac with an isolated test profile, check LaunchServices registration of a freshly extracted, verified preview using `--render-onboarding` and an empty directory. Require a clean exit, 30 images and no prompts. Compare the result with the direct executable. Separately verify that a private Unix socket can be bound, then rerun BrainProcessTests with the demo provider and confirm service startup, authentication, shutdown and recovery.

Keep permissions, live voice, real screen context, computer actions, Apple Silicon hardware, legacy override review, security triage, installer and release validation pending. See [testing](TESTING.md) and [known issues](KNOWN_ISSUES.md).
