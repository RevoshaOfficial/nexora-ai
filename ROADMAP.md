# Nexora AI roadmap

Progress and current blockers live in [PROJECT_STATUS.md](PROJECT_STATUS.md). Each phase ends with evidence and a recorded next step.

| Phase | Work and exit criteria |
| --- | --- |
| 0 · Source and environment | Preserve the archive and license, compare upstream, check Git history, inspect dependencies, scan for secrets and record baseline test results. Report before product changes. |
| 1 · Reproducible Mac baseline | Reconcile local and remote Git history. Run the pinned Python and Swift suites, Rust parity checks and a scripted offline session. Record failures before renaming modules or changing behavior. Establish a native build on both architectures. |
| 2 · Original identity | Develop an original logo, app icon, wordmark and UI. Isolate the bundle ID, app data, Keychain service, permissions, signing and updater. Adjust repository ownership, support links and packaging. Test side-by-side with Freefall and retain notices. |
| 3 · Voice and speed | Measure speech end to first feedback, first safe action and completed response. Test interruption, cancellation, reconnects, noise, missing keys and provider outages. Check CPU, memory and latency on both Mac architectures. |
| 4 · Screen and actions | Test redaction, capture scope, display scaling, multiple monitors, changed windows and Accessibility fallback. Verify preview, confirmations, emergency stop and permission revocation with synthetic fixtures before controlled live tests. |
| 5 · Mac distribution | Package an architecture-matched Python runtime and dependencies for Intel and Apple Silicon. Verify signed builds, notarization, clean installs, upgrades, rollback and uninstalls. Publish only tested OS and architecture combinations. |
| 6 · Windows | Reuse the existing Rust client and protocol fixtures. Review Windows permissions, credential storage, UI automation, voice and installer behavior. Require Windows-native tests before announcing support. |

## Mac compatibility decisions

Start with the inherited macOS 14 minimum. Audit ScreenCaptureKit, audio, speech, system APIs and Python wheel availability before lowering it. Use guarded fallbacks where reliability and privacy can be maintained. Check the oldest candidate OS, the current supported OS and both CPU families. Record any exclusions and the failing API or dependency.

The upstream DMG script explicitly rejects Intel builds. A successful Intel Swift compile only establishes that the tested target compiles. A distributable Intel app also needs native runtime libraries, local speech support and a clean-machine launch test.

## Release evidence

For each candidate, record source revision, OS, CPU, dependency versions, test counts, observed regressions and unresolved issues. Include cold and warm starts, median and p95 response times, failed or incorrect actions, successful recovery and cancellation time. Set numerical budgets after measuring the baseline.
