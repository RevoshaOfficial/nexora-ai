# Nexora AI · Setup checkpoint

**2026-12-18 · Phase 0 · Source imported, validation incomplete.** No Nexora build has been released. Keep screen, voice and computer-control tests synthetic until the open privacy and audio checks pass.

## Source record

- [Independent public repository](https://github.com/RevoshaOfficial/nexora-ai) imported with upstream history. [Freefall](https://github.com/walidboulanouar/freefall) remains the upstream source. The MIT license and Freefall contributor attribution are intact.
- The owner confirmed that the local Downloads archive is the supplied source. Its 11,899,980 bytes have SHA-256 `6974d4c72485b1755d6e89a050e542ca8adb012dfddfd631c74246f89ac0b0b2`. The ZIP comment identifies [8fc22dd](https://github.com/walidboulanouar/freefall/commit/8fc22dd0255aebf05d1aa777dd2920ebdcdd472a). All 763 extracted files and executable modes were checked against the local Git snapshot. A read-only copy and a verified Git bundle are outside the working tree.
- GitHub reported two later commits through [301ada2](https://github.com/walidboulanouar/freefall/commit/301ada2acee930cbfc0c39f4c65ed1cbb7081da7). Checked all 17 prior blobs and the one new path against the archive. Verified the 18 incoming blobs by Git hash before applying them. No project-specific edits were overwritten. Other archive files were preserved, without independently checking every file against GitHub.
- The connected Mac uses a local archive-based Git history. The GitHub import retains the original history. Shell DNS prevented a direct fetch. Keep the local snapshot tag `freefall-archive-8fc22dd`. Compare the local and remote trees before establishing tracking. Never force-push the archive history over GitHub.

## Verified on the Mac

Intel Core i7, 16 GB RAM, macOS 26.7.3, Command Line Tools, SDK 26.5, Swift 6.3.3 and Git 2.50.1. System Python 3.9.6 is too old. An isolated Python 3.12.16 environment was created. Full Xcode is not selected. Rust, uv and GitHub CLI were unavailable on PATH.

| Check | Observed result |
| --- | --- |
| Intel debug build | SwiftPM produced an x86_64 FreefallApp binary. No installer or live session was run. |
| Swift core | 310 tests in 38 suites passed with a temporary directory without spaces. Two fixture scripts failed with a space in the temporary path. |
| Swift client and app | 45 of 47 targeted tests passed. Two privacy checks failed again in isolation. Broader runs stopped during AVAudioPlayerNode initialization. Full suite remains open. |
| Python | All 342 tracked Python files compiled in memory. 19 individual gate, parser and website fixture functions passed across two direct runs. A follow-up run used existing read-only Freefall runtime packages for missing imports. No full pytest run. |
| Hygiene | Project pin, workflow, conflict and personal-data checks passed on the source. Pattern scan found no confirmed live credentials. Credential-like hits were in tests and fixtures. The example environment has eight empty values. Full history secret scanning remains unverified. |
| Outstanding | Pinned pytest could not be installed locally. Rust, Apple Silicon, older macOS versions, live voice, real input, signing and distribution remain unverified. The upstream DMG builder requires Apple Silicon. |

## Exact next step

After the setup report, reproduce the failed privacy suite on the Intel Mac with synthetic frames. Review the local diagnostic notes. Run `app/scripts/test.sh --filter SecureFieldMaskTests` with a space-free temporary directory. Require all 21 tests to pass and verify the encoded output independently before any live screen test. Keep any sensitive diagnostics out of the public repository.

Then investigate audio initialization, reconcile the Git histories without discarding changes, install the pinned test dependencies in a network-enabled development environment and rerun the full baseline. See the [roadmap](ROADMAP.md) and [architecture](ARCHITECTURE.md).
