# Nexora AI changelog

## Unreleased · 2026-12-18

- Fixed packaged preferences initialization and made synthetic onboarding independent of desktop registration. Added an optional check for 15 pairs of rendered screens in the extracted debug archive.
- Fixed a Python shutdown crash when startup fails while the app holds its input pipe open. Isolated speech storage tests from host proxy settings.

- Assigned Nexora AI its own Mac bundle identifier, preferences, configuration, history, readiness, service discovery, logs, model cache and control socket. Retained the common action lock to prevent conflicting input.
- Disabled in-app updates until a trusted Nexora signing key and installer exist. Changed the default release target to this repository.
- Added a local Universal debug ZIP builder with architecture checks and strict ad-hoc signature verification after extraction. The Python service is separate. Packaged launch is still blocked.

- Created an independent [public repository](https://github.com/RevoshaOfficial/nexora-ai) with Freefall's Git history. Preserved the original MIT license and contributor copyright.
- Archived the supplied Freefall 0.3.0 source at [8fc22dd](https://github.com/walidboulanouar/freefall/commit/8fc22dd0255aebf05d1aa777dd2920ebdcdd472a). Reconciled it with [two subsequent upstream commits](https://github.com/walidboulanouar/freefall/compare/8fc22dd0255aebf05d1aa777dd2920ebdcdd472a...301ada2acee930cbfc0c39f4c65ed1cbb7081da7) covering a Windows prompt example, tests, README and website.
- Added project instructions, architecture notes, compatibility planning and a resumable setup checkpoint.
- Identified an Intel packaging limitation in the upstream DMG script. No Nexora application binary or installer has been released.
- Fixed privacy mask compositing before JPEG output and added synthetic dual-mask coverage.
- Deferred the playback graph, stopped session audio on close and added continuous resampling for common microphone rates.
- Fixed test fixture handling for project paths containing spaces.
- Added a native menu mark, connecting animation with reduced-motion support, light and dark onboarding colors, an original app icon and initial Nexora UI labels.
- Verified both Swift debug architectures in one executable. Python runtime bundling and native Apple Silicon execution remain open.
- Added an audit, privacy boundaries, test instructions, performance measurements, Mac matrix, issue template and development roadmap.
- Separated Swift credential queries and Python Keychain diagnostics from the Freefall provider service. Added dummy credential tests and rejected unrecognized service overrides.
