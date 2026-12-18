# Verification guide

Run commands from the repository root. Use a disposable profile, fake providers, synthetic desktop and generated audio. No personal keys, recordings, app accounts or real input are required for the offline checks. The Swift wrapper uses a throwaway Keychain service by default. Keep it isolated.

## Mac checks

```sh
app/scripts/test.sh --no-parallel --filter 'NexoraProfileTests|CredentialIsolationTests|KeychainStoreTests|keychainInsertOnlyWhenMissing'
app/scripts/test.sh --no-parallel --filter 'MaskTests|SyntheticExportTests|CaptureStartTests|DisplayMoveTests'
app/scripts/test.sh --no-parallel --filter 'StreamingPCMTests|VoiceLifecycleTests|MicTapFormatTests|DiscreteMicrophoneTests|ClientTests.ClientTests'
app/scripts/test.sh --no-parallel
```

Leave FREEFALL_KEYCHAIN_TESTS unset for offline tests. The isolation tests use an in-memory dictionary and inspect the query before any Keychain call. The optional live round trip requires a separate disposable profile and explicit approval.

To inspect synthetic JPEGs with a second decoder, set NEXORA_SYNTHETIC_FIXTURES to a new private temporary directory. Inspect screen.jpg and app.jpg. Verify dark protected rectangles, white permitted content and black pixels outside the private window. Never export a live capture as a test artifact.

For audio, compare one second of generated tone with the same input split into uneven buffers. Require 24,000 mono output samples, identical boundaries, retained speech-band volume and attenuation of the 15 kHz input. Test silence, channel mapping, interruption, teardown before audio and lost devices. The system voice rendering test needs a working macOS speech service. Launcher tests need local loopback and a provisioned Python environment.

## Local Mac debug archive

Use a fresh scratch directory for each architecture. Run on macOS with the Swift toolchain and the project Python environment. The archive stays under ignored app/build. Never run the inherited installer for this check.

```sh
build_dir="$(mktemp -d)"
for arch in x86_64 arm64
do
  swift build --package-path app --scratch-path "$build_dir/$arch" \
    --triple "$arch-apple-macosx14.0" --product FreefallApp || exit 1
done
intel="$build_dir/x86_64/x86_64-apple-macosx/debug/FreefallApp"
arm="$build_dir/arm64/arm64-apple-macosx/debug/FreefallApp"
.venv/bin/python scripts/build_mac_preview.py --intel "$intel" --arm "$arm" --check-render
```

The builder checks each input, combines the slices, signs a new bundle ad hoc, writes a ZIP and verifies a fresh extraction. With `--check-render` it runs only the extracted executable’s offline onboarding path and checks 15 pairs of nonblank PNGs with Pillow. It never installs the app or opens an interactive session. Keep extracted bundles outside synced folders that can add Finder metadata. An ad-hoc verification checks integrity only. The archive omits the Python service runtime.

For a synthetic rendering check on Intel, run `"$intel" --render-onboarding "$(mktemp -d)"` and inspect the output directory. Expect 15 light and 15 dark PNGs at 1440 by 1400. Check the packaged renderer separately in a disposable desktop profile. Record the actual files, process outcome and any LaunchServices errors. Do not grant live permissions or start the app in normal mode for this test.

## Service and project checks

Install the pinned development dependencies in an isolated Python 3.12 environment as described in [CONTRIBUTING.md](CONTRIBUTING.md). Check the imported source location. On macOS, a synced folder can mark a virtual environment's editable-install .pth file hidden. Python skips such files. In that case use the checkout's src directory explicitly for local tests. The service launcher needs a working installation separately. Confirm that `.venv/bin/python -IB -c 'import freefall.cli'` succeeds without relying on PYTHONPATH. In the local synced development checkout, a relative link from the ignored virtual environment’s site-packages/freefall to the same checkout’s src/freefall restored the editable import. Never replace an existing installation with a link or ship the development link in a release.

```sh
PYTHONPATH="$PWD/src" .venv/bin/python -m pytest -p no:cacheprovider tests/test_firstrun.py -k doctor
PYTHONPATH="$PWD/src" .venv/bin/python -m pytest -p no:cacheprovider
.venv/bin/python scripts/ci/gate.py pins
.venv/bin/python scripts/ci/gate.py workflows
.venv/bin/python scripts/ci/gate.py conflicts
.venv/bin/python scripts/ci/gate.py leaks
make ci
```

The complete gate needs additional Rust, lint and security tools. Check discovered test counts and report skipped suites explicitly. A filtered test run cannot establish a full pass. Record the platform, revision, test count, failure class, reproduction and exact next check in [PROJECT_STATUS.md](PROJECT_STATUS.md).

## Before distribution

Exercise cold startup, onboarding, denied and revoked permissions, changing displays, hidden windows, real mic and speaker routing, noisy speech, live interruption, offline recovery and provider failures in a controlled environment. Verify prompts and postconditions in a disposable app. During a queued action press Escape twice and verify that input is released and the queue stays empty. Check multi-step recovery after disconnect, no duplicate side effects, malicious on-screen instructions, history deletion, logs, spend and recipient consent. Run prolonged idle and active profiles per [PERFORMANCE.md](PERFORMANCE.md) on the [target systems](COMPATIBILITY.md). Keep platform and provider evidence separate.
