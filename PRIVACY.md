# Privacy in the development build

**Use synthetic content while testing.** The Mac preview has separate default paths. Explicit overrides and inherited components still require review. Do not run against a personal desktop or reuse an existing installation's keys, history or service.

| Data | Local handling | When it may leave the Mac |
| --- | --- | --- |
| Screen and application text | ScreenCaptureKit, Accessibility, cropping, secure-field checks and JPEG encoding | The selected vision model, grounding or decision services can receive images and text. A remote service also receives the inputs sent to it. |
| Microphone | Audio capture, resampling, local transcription where selected and available | A configured speech service or live model can receive audio. The transcript can reach a separate planner. |
| Commands and results | Task state, optional memory, per-app instructions and diagnostics | The active model can receive the request, relevant notes, prior context, actions and results. |
| Credentials | Nexora Keychain service for saved keys and environment variables for the launched child | Providers receive the credentials necessary for their authenticated requests. Never share keys in reports. |
| Updates and models | Downloaded files and metadata | Preview updates are disabled. Model downloads can contact their hosts independently of inference. |

## Controls and limits

- The Mac credential service and CLI probe use `ai.nexora.app`. They do not import Freefall keys. Invalid service overrides disable credential operations. The preview also uses this identifier for its settings and bundle. Side-by-side installation remains untested. A Keychain service name alone does not establish application-level access control.
- Review the recipient list and selected screen scope before connecting. Grant only required permissions. Denying a permission must remain a supported recovery path. Stop and disconnect before opening sensitive applications or changing provider.
- The inherited whole-display option can expose other windows. Private mode limits capture to a selected application's windows. Redaction depends on Accessibility and correct geometry. Custom controls, overlapping windows, browser content and the separate Python capture path require independent validation.
- A dry run can still send data. Muting the mic does not end a screen session. A local speech model does not guarantee local planning, checks or storage. Use fake providers and synthetic inputs in automated tests.
- Treat local task databases, memory, app notes, logs and exported diagnostics as private. Mac defaults include `~/.nexora-ai`, `~/.config/nexora-ai`, `~/Library/Logs/Nexora AI` and `~/Library/Application Support/Nexora AI`. The cross-client input lock still uses `~/.freefall/acting.lock`. Never delete that lock while a client may be active. No uniform retention or complete deletion guarantee has been verified. Review each provider's retention terms separately.
- Release gates include isolated storage, visible capture indicators, opt-in retention, deletion tests, sensitive-app exclusions, recipient-change consent and a review of all outbound traffic. Hidden monitoring and undisclosed telemetry are out of scope.
