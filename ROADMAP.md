# Nexora AI roadmap

[Current checkpoint](PROJECT_STATUS.md) · [Architecture](ARCHITECTURE.md) · [Source and reference audit](SOURCE_AUDIT.md)

Only measured behavior counts towards release readiness. The initial baseline disclosed privacy and playback failures. We moved those repairs and synthetic voice checks ahead of branding to avoid testing live data on an unsafe baseline. Continue independent work while hardware or network checks are blocked.

| Phase | Engineering work | Exit evidence |
| --- | --- | --- |
| 01 | Establish the Mac workspace and preserve inputs | Inventory, untouched ZIP, hashes and restorable Git history |
| 02 | Audit code, dependencies, licensing and trust boundaries | Component decisions, risk register and redistribution checklist |
| 03 | Reproduce the baseline | Debug builds, offline fixtures and categorized results for Swift, Python and Rust |
| 04 | Establish independent version control | Public main and development, backups, reviewed changes, contributor templates and verified automation |
| 05 | Compare documented Skydive behavior and demos | Source-linked gaps and repeatable interaction scenarios |
| 06 | Set architecture and priorities | Separate UI, stream, provider, safety and execution contracts with acceptance tests |
| 07 | Give Nexora AI a distinct identity | Original assets, app and installer, clear attribution, isolated storage, identifiers and updates |
| 08 | Establish Mac support | Test oldest feasible OS and both CPU families, inspect all native dependencies, package separate builds if needed |
| 09 | Build the native experience | Keyboard-accessible floating controls, consent, live states, text, history, onboarding, devices, progress and emergency stop in both appearances |
| 10 | Improve conversational voice | Measure detection, interruption and recovery across devices, silence, noise and changed routes |
| 11 | Improve screen context | Validate moving windows, multiple monitors, scaling, app and window scope, private exclusions, AX and stale frames |
| 12 | Harden computer control | Exercise native actions in a disposable fixture, verify outcomes and stop on uncertainty, takeover or revoked permission |
| 13 | Make tasks recoverable | Resume multi-step work after interruption without duplicate writes, bound retries and record progress |
| 14 | Validate provider selection | Test BYOK, capability discovery, connection checks, usage and fallback disclosure per model |
| 15 | Measure and optimize | Publish comparable distributions for latency, failure rates, CPU, memory, network, idle and energy use |
| 16 | Review security and privacy | Verify retention controls, diagnostics, permissions, secret scans, dependency audit, update trust and malicious content handling |
| 17 | Run stability and recovery tests | Record unit, integration, end-to-end and soak results by platform with no unresolved release blockers |
| 18 | Package for macOS | Validate clean install, signatures, notarization, checksums, runtime architecture, rollback and uninstall |
| 19 | Prepare the public release | Review documentation, support matrix, notices, name clearance, signed drafts and CI evidence |
| 20 | Review production readiness | Obtain explicit approval before publishing v1.0.0 after alpha, beta and release candidate validation |

Windows remains future work. Keep the existing client and platform-independent contracts available for that phase.
