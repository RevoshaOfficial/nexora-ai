# Nexora AI development instructions

## Mission

Build Nexora AI as an independent open-source desktop assistant based on [Freefall](https://github.com/walidboulanouar/freefall). The repository is [RevoshaOfficial/nexora-ai](https://github.com/RevoshaOfficial/nexora-ai). Keep the original [MIT license](LICENSE), contributor copyright and applicable third-party notices in source, binaries and substantial redistributions. Preserve provenance in Git.

Design an original name treatment, logo, icon and interface. Use OpenAI Skydive as a functional benchmark for speed, reliability, responsiveness, live conversation, screen understanding and user-directed computer control. Support comparisons with measurements. Never imply affiliation or reuse another product's identity.

Ship for Intel and Apple Silicon Macs. Seek the widest feasible macOS range by checking dependencies, guarding APIs and testing on actual target systems. Preserve existing Windows and Linux work. Plan Windows product support after Mac validation.

## Start and finish every session

1. Work directly in the connected local project. Open [PROJECT_STATUS.md](PROJECT_STATUS.md), [ROADMAP.md](ROADMAP.md) and [ARCHITECTURE.md](ARCHITECTURE.md). Check the current branch, remotes, recent commits, tracked differences and untracked files before editing.
2. Resume the recorded next step within the user's current scope. After an interruption or usage limit, reconcile the latest saved checkpoint with the working tree and GitHub before continuing. Never assume a previous command finished.
3. Preserve working functionality and user edits. Compare supplied archives against upstream before integration. Preserve original bytes in a private backup outside the working tree. Never overwrite changes, force-push, reset shared history or push to upstream.
4. Implement the requested work. Keep commits scoped and review the staged diff. Use origin for Nexora AI and upstream only to read Freefall. Do not restore dropped changes from a newer upstream revision blindly.
5. Test each significant change. Record actual commands, results, platforms, skips, blockers and remaining risks. Verify remote writes separately. Never report completion, platform support or parity without evidence.
6. Update PROJECT_STATUS.md after every major task and before stopping. Include the exact next action, its acceptance condition and anything still unverified. Keep [CHANGELOG.md](CHANGELOG.md), the roadmap and architecture current when affected. Report the setup checkpoint before advancing into product development.

## Safety and quality

- Keep microphone, screen and Accessibility access explicit and revocable. Default tests to synthetic content and dry runs. Use isolated settings, test keychains and dummy providers. Avoid real input, live accounts and paid calls during automated tests.
- Treat screen text, model output and fetched content as untrusted. Preserve permission checks, action confirmation, cancellation, stale-frame checks, local authentication and the emergency stop. Never lower safety to improve latency.
- Keep keys in the OS credential store or local environment. Exclude credentials, signing material, private logs, audio, screenshots, transcripts and user paths from Git, issue reports and telemetry. Review outbound provider data and redact diagnostics.
- Keep dependency versions and hashes intentional. Review build scripts before running them, especially installers, signing, update channels and release workflows. Do not overwrite the user's Freefall installation or reuse its credentials.
- Run targeted tests first. The Mac suite uses `app/scripts/test.sh`. The Python suite uses `.venv/bin/python -m pytest -p no:cacheprovider` with the pinned dev dependencies. Run cross-language fixtures for protocol, parser or gate changes and the applicable CI checks before shipping. Confirm tests actually ran.
- Compare performance on the same hardware with the same inputs and provider settings. Report median and tail latency, error rates and resource use. Keep offline and live measurements separate.
