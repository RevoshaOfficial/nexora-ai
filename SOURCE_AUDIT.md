# Nexora AI source audit

Reviewed 18 December 2026. The starting point is [Freefall 0.3.0](https://github.com/walidboulanouar/freefall/tree/301ada2acee930cbfc0c39f4c65ed1cbb7081da7). See [source provenance and measured results](PROJECT_STATUS.md). This is a review of the source tree, critical paths and available tests. A complete dependency vulnerability scan, live tests and independent security review remain open.

## What should change

| Boundary | Observed implementation | Decision and remaining risk |
| --- | --- | --- |
| Mac shell | SwiftPM, AppKit lifecycle and SwiftUI views in app/Sources/FreefallApp. The menu, command field, onboarding, history and settings drive AppState. | Preserve keyboard navigation, disclosure and accessible states. Replace identity and test at larger text sizes. Keep capture indicators visible. |
| Client | FreefallClient coordinates sockets, overlays, voice, ScreenCaptureKit and Accessibility. FreefallCore holds protocol, parser, mapping, task, disclosure and input policies. | Keep typed contracts. Require cancellation at each async boundary. Test concurrent close, incoming media and app switches. |
| Local service | The Swift launcher starts Python or connects to a configured service. Owner proofs and local channel checks distinguish app-launched sessions. | Keep the launch proof and separation of child credentials. Recheck conflicting listeners, stale children and reconnects on a machine with loopback available. |
| Audio | Audio.swift converts to 24 kHz mono PCM16 and emits 40 ms chunks. LiveSupport.swift plays streamed replies. Python audio and live adapters handle turn detection and transport. | Fixed idle playback initialization. Original converter dropped samples on repeated synthetic buffers here. Measure interruption and route changes separately. |
| Capture | CaptureOptions defaults to 4 fps, 1280 px longest edge, JPEG quality 0.7 and a one-second heartbeat. A coarse change grid avoids redundant frames. App mode masks to window geometry. | Preserve change detection. Synthetic tests exposed failed masking on Intel. Opaque CPU compositing now covers protected areas before encoding. Measure the additional copy. Test real display changes, AX failures and overlapping windows before relying on it. |
| Grounding and actions | live/resolve.py consults structured accessibility information before model grounding. Commands, risk gates, dispatch and post-action observations cross the Python and Swift boundary. | Preserve native interaction, dry run, confirmations, takeover and kill switch. Verify app identity and up-to-date state before a commit action. Add replay-safe checkpoints before unattended retries. |
| Data | Keychain, defaults, application support, local history, app notes, logs and optional memory have different lifetimes. Model, decision and auxiliary services can receive different inputs. | Separate Nexora storage from Freefall. Test deletion, retention, temporary data and recipient changes. Treat local diagnostics as sensitive. See [privacy](PRIVACY.md). |
| Build and supply chain | Python 3.11+, exact pins in pyproject.toml including MCP, HTTPX, WebSockets, Pillow and PyObjC. Local speech is gated to 3.12–3.13. Swift tools 6, Swift 5 language mode. Rust client tooling is pinned in Makefile. | Keep lock and parity checks. Verify native wheels and bundled runtime architecture. Audit bundled software and model licenses. No successful release build yet. |
| Updates | The inherited workflow generates draft assets on version tags. The source update key list is empty. | No release tags until build names, signing, provenance, dedicated trust keys, rollback and update recipients are tested. |
| Efficiency | Change gating and streaming reduce redundant processing. Full-frame composition, AX scans, model round trips and speech endpointing can each add work. | Instrument per-stage distributions before tuning. CPU, peak memory and energy have no verified live baseline yet. |

## Provider capability map

This table describes adapter paths in [providers](src/freefall/providers) and [live](src/freefall/live). No live model was authenticated for this audit. Model and account availability vary. A model can suggest an action. Only the local gated executor can perform it.

| Provider | Text and image path | Direct live audio | Tools and computer interaction |
| --- | --- | --- | --- |
| OpenAI | Responses adapter, image input for compatible models | Realtime adapter | Live tool bridge and planner commands. Validate model and access. |
| Google Gemini | Gemini payloads and a dedicated computer-use adapter | Gemini Live and duplex paths | Live tool bridge and specialized grounding. Validate chosen model. |
| Anthropic Claude | Messages streaming with image blocks | No dedicated duplex adapter here | Planner commands. Native tool dispatch unverified. |
| OpenAI-compatible endpoint | Chat payload with image URLs where accepted | No generic duplex route | Planner commands. Probe tool and vision capabilities per endpoint. |
| Ollama | Compatible adapter, requires a suitable installed model | No dedicated duplex adapter here | Local planner path. Check every auxiliary recipient before assuming offline operation. |

The inherited registry also includes other adapters, a fake provider and a Qwen live path. Preserve authorized integrations. A registered name does not prove entitlement. Connection tests, spend reporting and fallback must respect endpoint and model capabilities. Reconfirm consent before adding any recipient.

## Reference experience and acceptance scenarios

Sources reviewed on 18 December 2026 include the [OpenAI announcement](https://openai.com/index/meet-skydive/), [Mac usage guide](https://help.openai.com/en/articles/20001745-using-skydive-on-your-mac) and [safety material](https://deploymentsafety.openai.com/gpt-6-1-terra/skydive). Public demo references include [OpenAI video 1](https://www.youtube.com/watch?v=PTuBIC_1tmc) and [OpenAI video 2](https://www.youtube.com/watch?v=suIHOhNhgao). The written sources define the requirements here. Demo timing is not benchmark evidence.

| Public behavior | Existing foundation | Nexora acceptance scenario |
| --- | --- | --- |
| Compact desktop assistant with voice and typing | Menu controls, command box and shortcuts | Open by keyboard, type a command and switch to speech without losing the task. Measure cold and warm latency. |
| Live audio and changing visual context during interaction | Streaming adapters, capped JPEG frames and AX | Change the active window mid-sentence, interrupt the reply and verify the next action targets current context. |
| Guidance and direct interaction | Guide, overlay, action planning and dispatch | In Guide mode point at a fixture without pressing it. In control mode verify the result after a permitted click. |
| Takeover, stop, distinct mute and end states, sensitive action prompts | Input monitoring, confirmation and double Escape | Interrupt during a drag, refuse a sensitive step, verify no queued effects or held keys and inspect capture status. |

Published speed ratios use a different baseline. Direct audio or continuous video behavior in a reference product does not establish the same transport or speed here. Use [local measurements](PERFORMANCE.md).

## Provenance and name risk

Keep [LICENSE](LICENSE) and the 2026 Freefall contributors notice with every substantial copy, including distributed bundles. The [MIT text](https://opensource.org/license/mit) covers modification and redistribution with its notice condition. Track licenses for native libraries, runtimes, models and artwork independently.

Preliminary searches found [another voice project using Nexora](https://github.com/psitron/nexora-gemini-nextgen) and [a similarly named business](https://www.nexora-ai.co.in/). These are collision signals. No trademark clearance has been established. Before distribution review the intended jurisdictions, applicable goods and services, word and device marks and confusingly similar uses, including the [Indian registry](https://tmrsearch.ipindia.gov.in/tmrpublicsearch/).
