<p align="center"><img src="Nexora.png" width="112" alt="Nexora AI ribbon N"></p>

# Nexora AI

**Your voice. Your screen. Your AI.**

Nexora AI is an open-source desktop assistant for macOS. The goal is to let you ask a question by voice or text, point out something on screen and choose whether to receive guidance or allow a computer action.

**Development preview.** There is no installable Nexora AI release yet. The Mac preview has its own app identifier, preferences and data paths. Its local debug archive lacks the Python runtime. Packaged launch and side-by-side operation remain unverified. Updates are disabled. Use synthetic inputs in a disposable development profile.

## What works in the lab

- Two disposable settings profiles exercise separation from Freefall. On Intel, the debug executable and the extracted Universal preview both rendered 15 onboarding states in light and dark mode. Opening the app through macOS still needs validation.
- The native interface builds for Intel and cross-compiles for Apple Silicon. Offline tests cover onboarding contrast, keyboard behavior, session state, cancellation and synthetic screen masking.
- The voice pipeline converts common microphone formats to 24 kHz mono. Generated tones, silence, interruptions and missing playback devices have regression tests.
- The Python service includes a fake provider for offline work and adapters for several model families. Real provider access can require separate credits or subscriptions. See the [adapter map](SOURCE_AUDIT.md#provider-capability-map).

Live accuracy, end-to-end latency and release compatibility are still being evaluated. See the [latest results](PROJECT_STATUS.md), [known issues](KNOWN_ISSUES.md) and [Mac matrix](COMPATIBILITY.md).

## Try an offline check

From a Mac checkout with Swift 6 and the Command Line Tools or Xcode installed, run the synthetic checks below. The inherited module names remain in use.

```sh
git clone --branch development https://github.com/RevoshaOfficial/nexora-ai.git
cd nexora-ai
app/scripts/test.sh --no-parallel --filter 'SyntheticExportTests|StreamingPCMTests|VoiceLifecycleTests'
```

No microphone, screen permission or paid provider is required for these tests. Review [privacy](PRIVACY.md) before connecting a service. Use [security reporting](SECURITY.md) for sensitive findings.

## Project guide

- [Roadmap](ROADMAP.md) · [Architecture](ARCHITECTURE.md) · [Source audit](SOURCE_AUDIT.md)
- [Testing](TESTING.md) · [Performance evidence](PERFORMANCE.md) · [Changes](CHANGELOG.md)
- [Contributing](CONTRIBUTING.md) · [Engineering instructions](AGENTS.md)

## Attribution

Based on [Freefall](https://github.com/walidboulanouar/freefall), copyright © 2026 Freefall contributors, under the [MIT license](LICENSE). The [original usage guide](https://github.com/walidboulanouar/freefall/blob/301ada2acee930cbfc0c39f4c65ed1cbb7081da7/README.md) documents the inherited tooling. Its downloads install the upstream product. Nexora AI is independently maintained.
