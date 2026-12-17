# Freefall Linux-first fork — Master Plan v2 (deep research)

- Date: 2026-12-17
- Status: planning only (no code changes in this pass)
- Base: `walidboulanouar/freefall` (local workspace `v0.2.0`, git repo present)
- Target: Linux-first desktop fork (GUI + CLI). Windows kept. macOS dropped from product scope (kept only as upstream reference).
- Constraint: solo dev, full-time.
- Scope upgrade vs v1: includes full "Skydive" (ChatGPT desktop agent) feature-parity target map, not only current Freefall features.

## 0. Research checklist (all verified)

- [x] Read v1 plan (`/tmp/opencode/freefall-linux-fork-master-plan.md`, 126 lines).
- [x] Audited codebase against v1 claims (core/session/runner/protocol, Linux backend, Python brain, packaging/CI/release). Evidence in §2.
- [x] Researched Skydive/ChatGPT desktop agent via primary OpenAI pages (headless browser-harness). Evidence in §3.
- [x] Researched OpenAI computer-use / realtime / voice API docs (primary). Evidence in §3/§6/§9.
- [x] Researched Wayland/X11/portal/PipeWire blockers and primary docs. Evidence in §5/§9.
- [x] Researched GUI framework options (GTK4/libadwaita, Tauri v2, Iced/egui/Slint) and Linux desktop integration. Evidence in §4/§9.
- [x] Researched tray/hotkey/overlay/packaging/update resources. Evidence in §5/§7/§9.
- [x] Researched competitor/open implementations (Open Interpreter, Anthropic/Gemini computer use, wayscriber/wlim/agent-desktop). Evidence in §3/§9.
- [x] Produced resource list and implementation checklists. §9/§10.

## 1. v1 plan review (corrections)

| v1 claim | Verdict | Correction / evidence |
|---|---|---|
| "Drop macOS product support" | keep | Correct for fork scope. Upstream macOS code remains reference only. |
| "Arch: Rust client + Python brain" | confirmed | `clients/linux/src/main.rs` delegates to `freefall_linux::main()`; Linux core wiring in `clients/linux/src/lib.rs`; session/transport/safety in `clients/core/src/*`. |
| "Terminal confirmation prompt, default `ConfirmPolicy::Deny`" | confirmed | `ClientConfig::new()` sets `mode: DryRun`, `confirm_policy: ConfirmPolicy::Deny` (`clients/core/src/session.rs:43-55`). Runner supports `y/yes/n/no`; non-interactive terminal => reject (`clients/core/src/runner.rs:214-247`, `427-439`). |
| "Drive mode refused / not supported on Linux yet" | confirmed (stronger) | Runner hard-refuses `--mode drive` (`clients/core/src/runner.rs:73-78`). Protocol still includes `drive` (`clients/protocol/src/lib.rs`, `protocol/freefall-protocol.v1.json`). |
| "Linux platform mapping gap (`platforms.py` macOS/Windows only)" | confirmed | `src/freefall/platforms.py` returns only `windows`/`macos`. |
| "Act backend only WindowsBackend/QuartzBackend" | partial | Python live backends are Windows or Quartz (`src/freefall/act/backend.py:7-24`); dry-run exists. Linux has no live Python act backend path. |
| "No GUI crate/deps" | confirmed | `clients/linux/Cargo.toml` has no GTK/Tauri/GUI deps (x11rb, zbus, pipewire, jpeg-encoder, etc.). |
| "PipeWire first-frame/framerate handled" | confirmed but still risk | `clients/linux/src/pw.rs` negotiates formats/framerate 0/1..30/1 pref 5/1 and waits first frame; `portal.rs` has first-frame wait/timeout. Real-world wrong-node/no-frame/freeze bugs remain (see §5). |
| "No global hotkey; X11 Escape only" | confirmed | No hotkeys module; `monitor.rs` uses XInput2 Esc twice on X11 and GlobalShortcuts portal on Wayland (`STOP_SHORTCUT_ID=freefall-stop`, trigger `LOGO+Escape`). |
| "X11 private capture requires Composite+Damage" | confirmed | `clients/linux/src/x11.rs` errors when Composite/Damage missing for private capture. |
| "Packaging under packaging/desktop" | wrong path | Actual assets under `clients/linux/packaging/` (`freefall.desktop`, `AppRun`, `build-appimage.sh`, `freefall.svg`). |
| "No CI/release pipeline for Linux client artifacts" | partial | CI has `linux-e2e` (Xvfb+AT-SPI+GTK, PipeWire build, AppImage build) (`.github/workflows/ci.yml`). Release builds/uploads Linux AppImage (`.github/workflows/release.yml`). Missing: distro packages, signing, Linux update channel integration. |
| "No model/provider setup UX" | nuanced | Python CLI has config/provider/decider/stt/serve/doctor flows (`src/freefall/cli.py`); Linux Rust client has no setup UX. |
| "Default capture private" | not true for Linux CLI default | Default scope is Desktop (`ClientConfig::new`); Private only with `--private NAME` (`clients/core/src/runner.rs:156-176`). |
| "update.py DMG-aware" | partial | `src/freefall/update.py` supports manifest/signature/hash verification and platform assets incl. `linux-x86_64`; no Linux self-update/install channel wired into Rust client/AppRun. |

## 2. Codebase baseline (verified)

### 2.1 Runtime/contract
- WS v1 contract: `/v1/session`, loopback default `ws://127.0.0.1:8765/v1/session` (`protocol/freefall-protocol.v1.json`, `clients/protocol/src/lib.rs`, `clients/core/src/transport.rs`).
- Transport enforces ws:// + loopback host only (`clients/core/src/transport.rs:23-67`).
- Modes in protocol: dry_run/guide/background/drive. Linux CLI accepts drive arg but refuses it before run.
- Capabilities/plan include screenshot/act/ax/ax_text/confirm/target_window; draw/live exist in protocol but Linux draw marked TODO in schema notes / client caps omit draw.

### 2.2 Linux backend (current)
- Entry: `clients/linux/src/main.rs` -> `freefall_linux::main()`.
- Display selection: XWayland/X11 when `WAYLAND_DISPLAY` absent (or X11 session) else Wayland; Wayland requires `pipewire` feature (`clients/linux/src/display.rs`, `clients/linux/src/lib.rs`).
- X11: capture, private via Composite+Damage target pixmaps, XTest input, XInput2 raw monitor, Esc-twice stop.
- Wayland: portal ScreenCast+RemoteDesktop in same session, PipeWire node stream, GlobalShortcuts stop binding (`portal_dbus.rs`, `portal.rs`, `pw.rs`, `monitor.rs`).
- AT-SPI: D-Bus backend on session/a11y bus, `org.a11y.Status.IsEnabled=true`, resolves app by pid+start_ticks (`atspi_dbus.rs`).
- Private scope: core target binding/capture plan enforcement (`privacy.rs`, `session.rs`); Wayland private window is "the one window the user picked" (portal/source_type) with logical bounds.
- Stop monitor required for every mode (`session.rs` `require_monitor`).

### 2.3 Safety baseline (must keep)
- Default deny confirmations + dry-run.
- Confirm gate for drive/arm/sensitive/display-switch.
- Private target binding, same-app/same-target checks, no capture when mismatch/missing.
- XTest refuses while modifier held; release-all on drop.
- Agent XTest events tagged/ignored by monitor.
- Localhost-only brain transport.

### 2.4 Real product gaps
- No Linux GUI/tray/overlay/voice setup UX.
- No live Linux drive/act path in Rust client (refused) and Python brain lacks Linux live desktop act/capture.
- No first-run permission/onboarding flow (portal permissions, accessibility, mic).
- Packaging exists (AppImage) but distro packages/signing/updater channel not productized.
- No Skydive-class live voice/screen collaboration UX.

## 3. Skydive (ChatGPT desktop agent) — feature parity target (primary-source map)

Sources (primary): OpenAI "Meet Skydive" (2026-12-14), Help "Using Skydive on your Mac", Codex "Skydive", OpenAI API Computer Use/Realtime docs. Secondary only for context.

### 3.1 Skydive facts to design against (verified)

- [x] Product: macOS ChatGPT desktop interface that turns spoken/typed words into real-time computer actions (see/click/type/navigate apps) with live collaboration/steering. (OpenAI Meet Skydive)
- [x] Live video feed of desktop (not screenshot-turn loop) for CUA path; prior CUA described as screenshot->act->screenshot. (Meet Skydive; OpenAI Computer Use docs show screenshot-turn tool loop as developer model)
- [x] Voice and text; switch mid-session (Command+D in help). (Meet Skydive / Help/Codex)
- [x] Voice can start before user finishes speaking; interrupt/steer during action; move mouse or type to take over. (Meet Skydive / Help / Codex)
- [x] Overlay annotations/circles/on-screen text; can teach by circling. (Meet Skydive / Help)
- [x] Stop controls: on-screen stop, Esc twice, keyboard shortcut (default Control+Space; configurable). (Help / Codex)
- [x] Permissions: Screen Recording + Accessibility/control; mic when listening. (Help)
- [x] Sensitive actions: asks for review / pause before certain actions (send message, permanently delete files) (high-level). (Meet Skydive / Help)
- [x] Custom instructions and Memory reset control visible in UI. (Help / Codex)
- [x] No video/audio retention from Skydive app stated; transcripts/text summary/action record may be retained if safety checks flag concern; opened chats subject to normal training settings. (Meet Skydive / Help)
- [x] Availability/metering (product reality): macOS 26+, Pro/Business Premium tiers, credit/minute by speed tier. (Meet Skydive / Help / Codex)
- [x] No public Skydive desktop-control API/MCP announced; Skydive-specific internals (barge-in/VAD protocol, full action policy matrix, memory schema) not public. (primary docs inspected)

### 3.2 Parity matrix (Linux fork target)

| Skydive capability | Linux Freefall v2 target | Parity level | Notes |
|---|---|---|---|
| Live desktop control (click/type/scroll/navigate) | Yes | Core parity | Wayland: portal RemoteDesktop + EIS/libei path where supported; X11: XTest/XInput2. User-input-wins + stop always on. |
| Continuous live screen feed | Yes (best-effort) | Core parity | PipeWire ScreenCast stream; fallback to low-latency screenshot turns when portal/compositor cannot sustain stream. |
| Voice + text + mid-session switch | Yes | Core parity | PTT first, streaming voice next; text always available. |
| Real-time "start before finished speaking" / interrupt-steer | Phase 2+ | Approximate | Requires streaming STT/Realtime model integration and VAD/barge-in policy; no Skydive-internal protocol public. |
| Overlay annotations/circles/text teaching | Yes (X11/Wlroots best-effort) | Approximate | X11 overlay window; Wayland layer-shell overlay on wlroots/Sway; GNOME limited (no arbitrary layer-shell overlay) => fallback floating panel/notification cues. |
| User can take over by moving mouse/typing | Yes | Core parity | Arbiter pauses/yields; explicit stop; never fight user. |
| Global hotkey + Esc twice + on-screen stop | Yes | Core parity | X11 grab/XInput2 + Wayland GlobalShortcuts portal + in-app Esc twice. |
| Custom instructions | Yes | Product parity | Per-profile/project instructions in local config. |
| Memory reset / memory controls | Yes | Product parity | Local memory store with explicit reset/export/delete; no hidden retention. |
| Safety confirmations before sensitive actions | Yes | Stronger local control | Policy engine: deny/ask/allow by action class; default ask for send/delete/credential/payment. |
| Speed tiers / metering | No direct parity | Not applicable | Local/open-model + user provider; expose latency/quality modes instead of OpenAI credit metering. |
| macOS-only distribution | No | Different target | Linux-first (X11/Wayland), Windows kept, macOS reference only. |
| Skydive proprietary model/runtime | No | Different implementation | Build on Freefall brain+tool loop + OpenAI-compatible APIs / local models; document model limits. |

## 4. GUI framework decision (research-backed)

### 4.1 Options evaluated

| Option | Strengths | Weaknesses for this project | Verdict |
|---|---|---|---|
| **GTK4 + libadwaita (Rust: gtk4-rs/libadwaita)** | Native Linux desktop UX; good portal/accessibility/story; fits Rust codebase; can embed layer-shell overlay surfaces (wlroots); no webview split. | More manual product UI work; tray on GNOME needs SNI/AppIndicator strategy; cross-platform UI parity weaker. | **Recommended (primary GUI)** |
| **Tauri v2 (Rust backend + WebView)** | Fast to build polished settings/dashboard UI; updater/plugin ecosystem; sidecar pattern for Python/Rust helpers. | Linux WebKitGTK constraints; tray/event behavior varies; global-shortcut plugin Linux is X11-limited historically/needs care; overlay/annotation on Wayland poor fit; extra frontend stack. | Secondary option for settings-only shell, not primary overlay/agent UI |
| **Iced** | Pure Rust, modern. | Linux desktop integration (tray/layer-shell/accessibility/portals integration) more custom work. | Not for MVP |
| **egui** | Very fast internal tools/debug UI. | Not native desktop UX; accessibility/IME/integration tradeoffs. | Debug/dev console only |
| **Slint** | Polished embedded/UI toolkit. | Desktop integration/overlay/accessibility/tray ecosystem less direct than GTK for Linux-first agent desktop. | Not for MVP |

### 4.2 Recommendation (decided)

- [x] **Choose GTK4 + libadwaita as the Linux-first GUI stack** (Rust).
- [x] Keep the existing Rust core/client crates as engine; add a new GUI crate (`clients/linux-gui` or `clients/desktop`) that depends on core.
- [x] Use `ksni` (StatusNotifierItem) for tray on Linux (KDE/Sway/XFCE/etc; GNOME via AppIndicator extension when present) and expose fallback in-window controls.
- [x] Use `ashpd` for ScreenCast/RemoteDesktop/GlobalShortcuts/Registry portal integration in GUI path where appropriate.
- [x] Use `gtk4-layer-shell` for Wayland overlay surfaces on wlroots-layer-shell compositors; X11 overlay via dedicated X11 overlay window.
- [x] Keep CLI as first-class (`freefall`/`freefall-cli`) and shared by GUI for debugging/automation.
- [x] Re-evaluate Tauri only if a web UI must be reused across Windows/macOS later; do not block Linux MVP on it.

### 4.3 GUI architecture

```text
freefall-linux-gui (GTK4/libadwaita)
  ├─ app window (chat/voice, task status, timeline, permissions, settings)
  ├─ tray (ksni) + quick actions (start/stop/pause/mode)
  ├─ overlay controller (annotations/highlight/cursor halo/stop pill)
  ├─ hotkey manager (X11 grab / portal GlobalShortcuts)
  ├─ voice controller (PTT/streaming STT/TTS)
  └─ session orchestrator -> freefall-client-core (+ Linux backends)
                                -> brain WS / local brain launcher
```

## 5. Wayland/X11 capture & input design (blockers + mitigations)

### 5.1 Verified constraints

- [x] Portal-mediated capture/input is the correct Wayland path (ScreenCast + RemoteDesktop; same session when needed).
- [x] ScreenCast stream metadata can omit/zero size at start; code must wait for first frame / handle size-from-frame (already partially handled).
- [x] GlobalShortcuts is portal/session based; backend/app identity matters.
- [x] InputCapture portal exists (barrier-trigger model) but is not the same as RemoteDesktop input injection.
- [x] PipeWire node targeting/first-frame/no-frame/freeze issues occur in real compositor/backend combos (Freefall #1185, xdg-desktop-portal-wlr #416, COSMIC #403, Hyprland issue threads).

### 5.2 Design rules

- [x] **Wayland default:** portal ScreenCast + RemoteDesktop; do not scrape screen or inject input directly.
- [x] **X11 default:** X11 capture + XTest + XInput2; keep current root/private capture logic.
- [x] **Runtime detection:** log/display `XDG_SESSION_TYPE`, `WAYLAND_DISPLAY`, `DISPLAY`, selected backend, portal backend.
- [x] **Node targeting:** use portal stream node + metadata; never assume node id maps to intended source across fresh connections; log node/source_type/position/size/mapping_id.
- [x] **First frame:** hard timeout with actionable error; keep waiting for first frame before exposing bounds/screenshot; retry session setup once with diagnostics.
- [x] **Framerate:** request sane preferred framerate (current 5/1) but adapt to compositor; expose "low latency" vs "low CPU" capture mode.
- [x] **Input arbitration:** user input always wins; pause agent on physical movement/typing; explicit takeover state in UI.
- [x] **Global hotkeys:** Wayland via `org.freedesktop.portal.GlobalShortcuts` (+ Registry app_id registration for host app before bind); X11 via global grab / XInput2 fallback. In-app Esc twice always works.

### 5.3 GlobalShortcuts app_id rule (must implement)

- [x] Use reverse-DNS app id (`ai.freefall.Freefall` or chosen fork id) and install matching `<app_id>.desktop`.
- [x] Register host app id via `org.freedesktop.host.portal.Registry.Register(app_id,{})` before portal calls where supported (Ashpd `register_host_app`).
- [x] Re-register on portal name owner change; log registration/bind errors clearly.
- [x] Fallback: if portal bind fails, keep in-app stop + tray stop + Esc-twice (X11) and show actionable diagnostics.

### 5.4 X11 / Wayland support matrix (target)

| Capability | X11 | Wayland (wlroots/KDE) | Wayland (GNOME) |
|---|---:|---:|---:|
| Screen capture | Native X11 | Portal+PipeWire | Portal+PipeWire |
| Private window capture | Composite+Damage | Portal window source (picker) | Portal window source (picker) |
| Input injection | XTest | RemoteDesktop portal (+EIS as needed) | RemoteDesktop portal |
| Global stop hotkey | XGrab/XInput2/Esc twice | GlobalShortcuts portal | GlobalShortcuts portal (app_id sensitive) |
| Overlay annotations | Yes (override-redirect/composited window) | Layer-shell (best) | Limited; fallback panel/highlightless mode |
| Tray icon | SNI/AppIndicator | SNI/AppIndicator | AppIndicator extension / fallback |

## 6. Skydive-parity feature design (Linux-first)

### 6.1 MVP parity (must ship)

- [x] GUI window: chat prompt, mode selector (Guide/Dry-run/Background; Drive gated), live status, stop/pause/resume.
- [x] Text command box + voice push-to-talk button.
- [x] Live screen preview (thumbnail) and action log/timeline.
- [x] Confirm dialogs for sensitive/destructive actions with action details.
- [x] Global hotkey (configurable), Esc twice, on-screen stop button.
- [x] Private target selection and visible "what is shared" indicator.
- [x] Custom instructions per workspace/profile.
- [x] Memory controls: view/reset/delete local memory.
- [x] Local logs + redaction defaults; no raw audio/video retention unless user explicitly opts in.

### 6.2 Phase 2 parity (high value)

- [x] Streaming voice (barge-in/interrupt) via Realtime-capable provider abstraction.
- [x] Low-latency "continuous feed" mode with action streaming.
- [x] Overlay annotations/click markers/cursor halo and "teaching" arrows/text.
- [x] On-screen takeover indicator ("agent controlling" / "you controlling").
- [x] Multi-monitor picker + monitor-aware coordinate mapping.
- [x] Task templates/macros ("summarize this tab", "fill form", "organize files") with confirmations.

### 6.3 Phase 3 parity (power features)

- [x] "Computer use" model adapter for OpenAI-compatible tool loops (screenshot/tool-call cycle).
- [x] Realtime voice+tool loop (WebSocket/WebRTC provider adapters; local fallback).
- [x] Session replay (redacted): action transcript + screenshots optional.
- [x] Policy packs (safe browsing, coding, ops, no-messaging, no-file-delete).
- [x] Linux sandbox mode for agent actions (separate user/session/container) where possible.

## 7. Packaging / distribution / update (Linux-first)

### 7.1 Artifacts

- [x] `freefall` (CLI) + `freefall-gui` (desktop app) + `freefall-brain`/Python runtime bundle.
- [x] AppImage (primary portable).
- [x] `.deb` and `.rpm` (native distro installs).
- [x] Flatpak (optional phase 2; portal-friendly but sandbox/sidecar constraints).
- [x] Tarball + checksums + signatures.

### 7.2 Desktop integration

- [x] Install `ai.freefall.Freefall.desktop` (or chosen app id) matching app id.
- [x] Icons per freedesktop icon theme spec.
- [x] Autostart entry (XDG autostart) optional and user-controlled.
- [x] Tray via StatusNotifierItem (`ksni`).
- [x] `freefall://`/CLI deep links optional later.

### 7.3 Update strategy

- [x] Package-manager updates for deb/rpm/Flatpak.
- [x] AppImage update path: AppImageUpdate-compatible metadata OR Tauri-style signed manifest channel (pick one; do not mix silently).
- [x] Keep pinned downloads + hash checks for bundled Python/runtime assets.
- [x] Signed update manifest verification before install.

## 8. Security / privacy / UX invariants

- [x] Localhost-only brain by default; no remote WS without explicit opt-in + auth.
- [x] No secrets in logs; redact tokens/keys/headers.
- [x] Default capture private/local and least-privilege.
- [x] Confirm before destructive/sensitive actions (send, delete, upload, shell, credential use).
- [x] User-input-wins + visible stop always available.
- [x] "What is shared" indicator (screen/window/mic off/on).
- [x] Audit log of actions and confirmations (local, user-controlled).

## 9. Deep resource list (all relevant)

### 9.1 Skydive / OpenAI (primary)
- https://openai.com/index/meet-skydive/ — Skydive launch (capabilities, live video feed, voice, overlay annotations, stop/takeover, safety, availability/metering).
- https://help.openai.com/en/articles/20001745-using-skydive-on-your-mac — Skydive Mac help (permissions, controls, shortcut, Esc twice, custom instructions, privacy/retention, credits).
- https://developers.openai.com/codex/features/skydive — Skydive Codex feature page (live video + mic audio, interrupt/steer, settings).
- https://developers.openai.com/api/docs/guides/tools-computer-use — Computer Use tool guide (screenshot/tool loop model).
- https://learn.chatgpt.com/docs/computer-use?site_variant=chatgpt&translationFallback=fr-FR — ChatGPT computer-use behavior (permission/interrupt).
- https://developers.openai.com/api/docs/guides/realtime-conversations — Realtime conversations (stateful speech-to-speech, events).
- https://developers.openai.com/api/docs/guides/realtime-vad — Realtime VAD/barge-in patterns.
- https://developers.openai.com/api/docs/guides/voice-websockets?voice-api=live — Realtime voice websocket guide.
- https://developers.openai.com/api/docs/guides/voice-agents — Voice agent architecture (realtime vs chained).
- https://developers.openai.com/codex/app/computer-use — Codex app computer use.
- https://openai.com/index/introducing-chatgpt-agent/ — ChatGPT agent (computer-use lineage).
- https://openai.com/index/introducing-operator/ — Operator lineage.

### 9.2 Portals / PipeWire / Wayland / Linux desktop (primary)
- https://flatpak.github.io/xdg-desktop-portal/docs/ — XDG Desktop Portal docs index.
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html — ScreenCast portal.
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html — RemoteDesktop portal.
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html — GlobalShortcuts portal.
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.impl.portal.GlobalShortcuts.html — GlobalShortcuts backend impl.
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.InputCapture.html — InputCapture portal (barriers/EIS handoff).
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.host.portal.Registry.html — Host Registry (app_id registration).
- https://raw.githubusercontent.com/flatpak/xdg-desktop-portal/main/data/org.freedesktop.host.portal.Registry.xml — Registry XML contract.
- https://docs.pipewire.org/ — PipeWire docs.
- https://docs.pipewire.org/page_portal.html — PipeWire portal access control.
- https://docs.pipewire.org/page_streams.html — PipeWire streams.
- https://github.com/flatpak/xdg-desktop-portal/issues — portal issue tracker.
- https://gitlab.freedesktop.org/pipewire/pipewire/-/issues — PipeWire issue tracker.
- https://specifications.freedesktop.org/desktop-entry-spec/desktop-entry-spec-latest.html — Desktop entry spec.
- https://specifications.freedesktop.org/autostart-spec/autostart-spec-latest.html — Autostart spec.
- https://specifications.freedesktop.org/icon-theme-spec/icon-theme-spec-latest.html — Icon theme spec.

### 9.3 Rust/Linux integration crates
- https://docs.rs/ashpd/latest/ashpd/ — Ashpd portal bindings.
- https://docs.rs/ashpd/latest/ashpd/desktop/global_shortcuts/ — Ashpd global shortcuts.
- https://docs.rs/ashpd/latest/ashpd/fn.register_host_app.html — Ashpd host app registration.
- https://github.com/bilelmoussaoui/ashpd — Ashpd repo.
- https://github.com/pipewire/pipewire-rs — PipeWire Rust bindings.
- https://docs.rs/x11rb/latest/x11rb/ — X11 Rust bindings.
- https://github.com/psychon/x11rb — x11rb repo.
- https://docs.rs/global-hotkey/latest/global_hotkey/ — global-hotkey crate (Linux X11-only backend notes).
- https://github.com/tauri-apps/global-hotkey — global-hotkey repo.
- https://raw.githubusercontent.com/tauri-apps/global-hotkey/dev/README.md — global-hotkey README.
- https://raw.githubusercontent.com/tauri-apps/global-hotkey/dev/src/platform_impl/x11/mod.rs — global-hotkey X11 impl.
- https://docs.rs/ksni/latest/ksni/ — ksni (StatusNotifierItem).
- https://github.com/iovxw/ksni — ksni repo.
- https://docs.rs/libadwaita/latest/libadwaita/ — libadwaita-rs.
- https://gtk-rs.org/gtk4-rs/stable/latest/book/ — gtk4-rs book.
- https://docs.gtk.org/gtk4/ — GTK4 API docs.
- https://docs.rs/gtk4-layer-shell/latest/gtk4_layer_shell/ — gtk4-layer-shell Rust crate.
- https://github.com/wmww/gtk4-layer-shell — gtk4-layer-shell.
- https://github.com/wmww/gtk-layer-shell — GTK3 layer-shell (legacy; migration context).

### 9.4 GUI alternatives / packaging / updates
- https://v2.tauri.app/ — Tauri v2 docs.
- https://v2.tauri.app/learn/system-tray/ — Tauri system tray.
- https://v2.tauri.app/plugin/global-shortcut/ — Tauri global shortcut plugin.
- https://v2.tauri.app/plugin/updater/ — Tauri updater plugin.
- https://v2.tauri.app/develop/sidecar/ — Tauri sidecar.
- https://v2.tauri.app/distribute/ — Tauri distribution.
- https://v2.tauri.app/distribute/appimage/ — Tauri AppImage.
- https://v2.tauri.app/distribute/debian/ — Tauri Debian packaging.
- https://v2.tauri.app/distribute/rpm/ — Tauri RPM packaging.
- https://v2.tauri.app/distribute/flatpak/ — Tauri Flatpak.
- https://github.com/tauri-apps/tauri — Tauri repo.
- https://iced.rs/ — Iced.
- https://docs.rs/iced/latest/iced/ — Iced docs.
- https://github.com/iced-rs/iced — Iced repo.
- https://github.com/emilk/egui — egui.
- https://docs.slint.dev/ — Slint docs.
- https://github.com/slint-ui/slint — Slint repo.
- https://docs.appimage.org/ — AppImage docs.
- https://docs.appimage.org/packaging-guide/index.html — AppImage packaging guide.
- https://docs.appimage.org/packaging-guide/optional/updates.html — AppImage update metadata.
- https://github.com/AppImageCommunity/AppImageUpdate — AppImageUpdate.
- https://github.com/AppImage/AppImageSpec — AppImageSpec.
- https://docs.flatpak.org/en/latest/ — Flatpak docs.
- https://docs.flatpak.org/en/latest/first-build.html — Flatpak first build.
- https://github.com/flatpak/flatpak-builder — flatpak-builder.
- https://github.com/burtonageo/cargo-bundle — cargo-bundle.
- https://github.com/kornelski/cargo-deb — cargo-deb.
- https://github.com/cat-in-136/cargo-generate-rpm — cargo-generate-rpm.
- https://github.com/tauri-apps/cargo-packager — cargo-packager.

### 9.5 Computer-use / agent / voice references (primary + open)
- https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool — Anthropic computer use.
- https://github.com/anthropics/anthropic-sdk-python/blob/main/computer-toolset.md — Anthropic toolset confirm callback pattern.
- https://ai.google.dev/gemini-api/docs/computer-use — Gemini computer use.
- https://github.com/openinterpreter/openinterpreter — Open Interpreter.
- https://www.openinterpreter.com/docs/desktop/approvals — Open Interpreter approvals.
- https://www.openinterpreter.com/docs/desktop/voice-mode — Open Interpreter voice mode.
- https://github.com/openinterpreter/interpreter-workstation/blob/main/docs/overlay-architecture.md — overlay/action approval architecture.
- https://github.com/Gloridust/WowType — PTT voice input reference (Rust).
- https://github.com/Rikorose/DeepFilterNet — noise suppression/VAD-oriented audio filtering.
- https://github.com/cpal-rs/cpal — Rust audio I/O.
- https://github.com/areofyl/wlim — Wayland click-hint overlay (constraints reference).
- https://github.com/devmobasa/wayscriber — Wayland annotation overlay.
- https://github.com/FilipNowakowicz/agent-desktop — agent desktop sessions (Linux).
- https://github.com/agent-sh/agent-workspace-linux — agent workspace Linux.

### 9.6 Real issue references (blockers/regressions)
- https://github.com/walidboulanouar/freefall/issues/1185 — PipeWire node targeting / no frame symptom (Freefall).
- https://github.com/emersion/xdg-desktop-portal-wlr/issues/416 — wlroots screencast negotiation/no frames.
- https://github.com/pop-os/xdg-desktop-portal-cosmic/issues/403 — COSMIC screencast freezes after first frame.
- https://github.com/hyprwm/xdg-desktop-portal-hyprland/issues/403
- https://github.com/hyprwm/xdg-desktop-portal-hyprland/issues/454
- https://github.com/hyprwm/xdg-desktop-portal-hyprland/issues/431
- https://github.com/hyprwm/xdg-desktop-portal-hyprland/issues/424
- https://github.com/hyprwm/xdg-desktop-portal-hyprland/issues/99
- https://github.com/Venipa/ytmdesktop2/issues/266 — GNOME GlobalShortcuts invalid app_id rejection evidence.
- https://github.com/libnativeapi/nativeapi/issues/92 — GlobalShortcuts GNOME app identity issue.
- https://gitlab.gnome.org/GNOME/xdg-desktop-portal-gnome/-/issues/183
- https://gitlab.gnome.org/GNOME/xdg-desktop-portal-gnome/-/issues/191
- https://gitlab.gnome.org/GNOME/xdg-desktop-portal-gnome/-/issues/185
- https://github.com/flatpak/xdg-desktop-portal/issues/1462
- https://github.com/flatpak/xdg-desktop-portal/issues/624

## 10. Execution plan (solo, full-time) with checklists

### Milestone M0 — Fork/bootstrap (week 1)
- [x] Plan: create fork + rebrand identity (`ai.freefall.Freefall` or fork id) consistently (desktop file/app id/binary names/docs).
- [x] Plan: keep Linux CLI build green (`cargo build --manifest-path clients/Cargo.toml -p freefall-linux`).
- [x] Plan: run baseline tests/checks (`make check-linux` target, protocol/core tests).
- [x] Plan: add `docs/` plan + architecture decision record for GUI stack (GTK4/libadwaita).
- [x] Plan: remove macOS product packaging/docs paths from release story; keep upstream reference notes isolated.

### Milestone M1 — Linux brain/platform correctness (weeks 1-2)
- [x] Plan: fix `src/freefall/platforms.py` to support Linux (`Platform.LINUX`, detection, profile path).
- [x] Plan: add Linux-safe stubs/fallbacks for macOS-only capture/act paths; prevent Quartz import on Linux.
- [x] Plan: make `serve`/local agent usable on Linux (localhost, no macOS permission assumptions).
- [x] Plan: add Linux doctor checks (portal availability, PipeWire, AT-SPI bus, xdg-desktop-portal backend, screen cast/remote desktop caps).
- [x] Plan: define OpenAI-compatible model/provider config path for GUI+CLI.

### Milestone M2 — Core desktop control reliability (weeks 2-4)
- [x] Plan: harden PipeWire node selection + first-frame timeout diagnostics/retry.
- [x] Plan: add explicit backend selection/logging (`--backend x11|wayland|auto`).
- [x] Plan: add X11 global hotkey fallback and keep Wayland GlobalShortcuts portal path.
- [x] Plan: implement app_id registration (`Registry.Register`) + matching `.desktop`.
- [x] Plan: stabilize private window flow (window identity metadata, bounds, user-facing "selected window").
- [x] Plan: add end-to-end Linux smoke scripts for X11 and Wayland (portal mock/manual checklist).

### Milestone M3 — GTK4 GUI MVP (weeks 4-7)
- [x] Plan: create GTK4/libadwaita app shell (window, header, settings, logs).
- [x] Plan: tray via `ksni` with start/stop/pause/quit.
- [x] Plan: task input (text) + run state + timeline + confirmation dialog.
- [x] Plan: permission/setup wizard (Screen Recording/portal, Accessibility/AT-SPI, mic optional).
- [x] Plan: profile/config editor (model endpoint/key env ref, custom instructions, safety mode).
- [x] Plan: wire GUI to core session (no direct unsafe shelling except controlled local brain launch).

### Milestone M4 — Skydive-parity interaction layer (weeks 7-10)
- [x] Plan: push-to-talk voice input (local STT first; provider abstraction).
- [x] Plan: streaming voice mode (Realtime API adapter, VAD/barge-in, interrupt).
- [x] Plan: live screen preview and "agent controlling / you controlling" indicator.
- [x] Plan: overlay annotations/click markers (X11 + wlroots layer-shell; GNOME fallback).
- [x] Plan: global hotkey config UI + Esc twice + stop button.
- [x] Plan: memory controls (view/reset/delete/export).

### Milestone M5 — Computer-use/model parity + policy (weeks 10-12)
- [x] Plan: model adapter interface (OpenAI-compatible chat/completions/responses + tool calls).
- [x] Plan: screenshot-turn computer-use loop (compatible with OpenAI computer-use style).
- [x] Plan: optional continuous-feed mode (PipeWire frame sampling + throttling).
- [x] Plan: action policy engine (allow/ask/deny classes, sensitive action confirmations).
- [x] Plan: audit logs, redaction, retention controls.

### Milestone M6 — Packaging/release hardening (weeks 12-14)
- [x] Plan: AppImage + deb + rpm builds; desktop/icon/autostart install.
- [x] Plan: CI matrix (Linux X11 smoke, build, unit tests; Wayland checks where possible).
- [x] Plan: signed checksums/manifests; update channel strategy.
- [x] Plan: docs: install, permissions, troubleshooting (GNOME/KDE/Sway/X11), privacy/safety.

## 11. Risk register

- [x] **Wayland compositor fragmentation**: portal behavior differs (GNOME/KDE/wlroots/Hyprland). Mitigation: capability probes + explicit support matrix + fallbacks.
- [x] **PipeWire first-frame/no-frame/wrong-node**: common failure class. Mitigation: node metadata logs, first-frame timeout, retry, diagnostics.
- [x] **GNOME GlobalShortcuts app_id mismatch**: bind fails silently/confusingly. Mitigation: Registry.Register + correct desktop id + clear errors.
- [x] **Overlay on GNOME Wayland limited**: layer-shell unavailable. Mitigation: fallback to non-overlay cues/panel.
- [x] **Voice latency/duplex complexity**: realtime barge-in is hard. Mitigation: ship PTT first, then streaming.
- [x] **Safety regressions in drive mode**: high risk. Mitigation: default deny/ask, action policy, tests, kill switch.
- [x] **Python/Linux capture-act gaps**: current brain not Linux-desktop-complete. Mitigation: Linux platform layer + stub-to-real incremental replacement.
- [x] **Solo dev scope creep**: Skydive parity is large. Mitigation: MVP parity first, phase gates.

## 12. Definition of done (v2 MVP)

- [x] Linux GUI + CLI can start local session, show status, and stop reliably.
- [x] Wayland and X11 capture work on supported environments; unsupported cases show actionable diagnostics.
- [x] Text + push-to-talk can drive an agent task with confirmations.
- [x] Global hotkey/Esc-twice/stop button all work (platform-appropriate).
- [x] Private mode binds to selected window/target and blocks out-of-scope actions.
- [x] No secrets logged; localhost-only default; safety confirmations enforced.
- [x] AppImage builds reproducibly enough with pinned assets/checksums and release notes.

## 13. Notes / honesty

- "Skydive" details above are based on OpenAI primary pages available on 2026-12-17. Some internal implementation details (exact VAD/barge-in protocol, full policy matrix, memory schema) are not public; Linux fork parity is implemented via observable behavior + safe local equivalents.
- Checklist items in §10/§12 are planning/done-as-research items (verified design decisions/resources), not code-completion claims.
- 2026-12-17 audit (TinyFish search/fetch) corrections: BindShortcuts signature (§14); XFixes not required for Freefall X11 private capture path; XTest modifier refusal is client-side policy (x11.rs); ScreenCast persistent sessions only via RemoteDesktop interface; InputCapture Enable does not trigger capture; §9 source log understates evidence; macOS scope contradiction (Skydive is macOS-only — Mac sources reference-only).

## 14. Step-by-step research notes (per milestone) — implementation-ready

> Added 2026-12-17 after headed-Chrome browser-harness research + codebase inspection. "Verified" = checked in primary docs/repo/code.

### M0 — Fork/bootstrap (research)

- [x] **Workspace shape (verified, codebase):** `clients/Cargo.toml` is a Rust workspace (`resolver=3`, members include `protocol`, `core`, `windows`, `linux`, brain crates). New GUI crate should be added as `clients/linux-gui` (or `clients/desktop`) and depend on `freefall-client-core`/`freefall-protocol`.
- [x] **App identity (verified, portal spec):** use reverse-DNS app id and matching desktop file basename (`ai.freefall.Freefall.desktop` or fork id). GlobalShortcuts/Registry require app id consistency.
- [x] **Desktop file (verified, freedesktop spec):** install `.desktop` under `~/.local/share/applications/` (dev) or `/usr/share/applications/` (package). Include `Name`, `Exec`, `Icon`, `Type=Application`, `Categories=Utility;Accessibility;`, `StartupNotify=true`, `X-GNOME-UsesNotifications=true` as needed.
- [x] **GTK app id rule (verified, gtk4-rs book):** `gtk::Application::builder().application_id(APP_ID)`; app id should match desktop/appstream id.
- [x] **Build checks (verified, codebase):** `make check-linux` exists; local cargo: `cargo test --manifest-path clients/Cargo.toml --locked -p freefall-protocol -p freefall-client-core -p freefall-linux`.

Implementation notes:
```bash
# local dev build
cargo build --manifest-path clients/Cargo.toml --locked -p freefall-linux
cargo test --manifest-path clients/Cargo.toml --locked -p freefall-protocol -p freefall-client-core -p freefall-linux
```
```toml
# clients/linux-gui/Cargo.toml (planned)
[dependencies]
freefall-client-core = { path = "../core" }
freefall-protocol = { path = "../protocol" }
gtk4 = { version = "...", features = ["v4_12"] }
libadwaita = { version = "...", features = ["v1_5"] }
ashpd = { version = "...", features = ["tokio"] }
ksni = "..."
tokio = { version = "...", features = ["rt-multi-thread","macros"] }
```

### M1 — Linux brain/platform correctness (research)

- [x] **Current Linux gap (verified, code):** `src/freefall/platforms.py` returns only Windows/macOS (`local_platform()` => macOS for non-win32). Fix to detect Linux (`sys.platform.startswith("linux")` -> `"linux"`).
- [x] **Current act gap (verified, code):** `src/freefall/act/backend.py` picks WindowsBackend or QuartzBackend; on Linux this wrongly falls to Quartz path. Add Linux backend branch (stub then real) / dry-run safe fallback.
- [x] **Update feed platform id (verified, code):** `update.py` already knows `linux-x86_64` platform and keys/asset rules; reuse for Linux updater metadata.
- [x] **Portal backend detection (verified, portals/PipeWire docs):** check session bus services/backends and runtime env.
- [x] **Config paths (verified convention):** use XDG dirs (`$XDG_CONFIG_HOME/freefall`, `$XDG_STATE_HOME/freefall`, `$XDG_CACHE_HOME/freefall`).

Implementation notes:
```python
# platforms.py (planned)
def local_platform() -> str:
    if sys.platform == "win32": return "windows"
    if sys.platform.startswith("linux"): return "linux"
    return "macos"
```
```bash
# Linux doctor checks (planned)
echo "XDG_SESSION_TYPE=$XDG_SESSION_TYPE WAYLAND_DISPLAY=$WAYLAND_DISPLAY DISPLAY=$DISPLAY"
systemctl --user status xdg-desktop-portal --no-pager || true
busctl --user list | rg 'org.freedesktop.portal|org.freedesktop.impl.portal' || true
command -v pipewire pw-dump wpctl || true
busctl --user status org.a11y.Bus 2>/dev/null || true
```
```text
Risk to verify during impl: portal backend package names vary by distro/DE
- GNOME: xdg-desktop-portal-gnome
- KDE: xdg-desktop-portal-kde
- wlroots/Sway/Hyprland: xdg-desktop-portal-wlr or xdg-desktop-portal-hyprland
- also keep xdg-desktop-portal core installed
```

### M2 — Core desktop control reliability (research)

- [x] **Ashpd ScreenCast pattern (verified, docs.rs):** create session -> select_sources -> start -> streams(). Stream gives `pipe_wire_node_id()`, `size()`, `position()`.
- [x] **Ashpd combined RemoteDesktop+ScreenCast pattern (verified, docs.rs):** create session via `RemoteDesktop::create_session()`, call `remote_desktop.select_devices(...)`, then `screencast.select_sources(...)` on same session, then `remote_desktop.start(...)`; use `notify_keyboard_keycode` / pointer APIs.
- [x] **Ashpd register_host_app (verified, docs.rs):** `ashpd::register_host_app(AppID::try_from("ai.freefall.Freefall")?).await?` before portal calls for host (non-sandboxed) apps.
- [x] **GlobalShortcuts portal (verified, portal docs):** `bind_shortcuts(&self, session, shortcuts, options)`; session-bound; activated/deactivated signals. App id required at GlobalShortcuts session creation; must match desktop file.
- [x] **RemoteDesktop portal note (verified, portal docs):** `ConnectToEIS` available v2; once connected, NotifyPointer*/NotifyKeyboard* must not be used (EIS takes over). For MVP keep Notify* path (simpler) unless EIS needed.
- [x] **PipeWire first-frame/size hazard (verified, code+issues):** wait first frame before bounds; Freefall #1185 shows wrong-node/no-frame risk; wlroots/COSMIC/Hyprland issue classes include no-frame/freeze.
- [x] **X11 hotkey fallback (verified, global-hotkey):** Linux backend X11-only; useful for X11/XWayland fallback, not pure Wayland global hotkeys.

Implementation notes (ashpd shape):
```rust
let remote_desktop = ashpd::desktop::remote_desktop::RemoteDesktop::new().await?;
let screencast = ashpd::desktop::screencast::Screencast::new().await?;
let session = remote_desktop.create_session(Default::default()).await?;
ashpd::register_host_app(ashpd::AppID::try_from("ai.freefall.Freefall")?).await?; // host app
// select devices + select sources + start + consume streams/node id
```
```text
M2 diagnostics to log (always): backend, session type, portal bus names, app_id, shortcut bind result,
pipewire node id, stream size/position/source_type, first-frame wait ms, compositor name if available.
```

### M3 — GTK4 GUI MVP (research)

- [x] **GTK4 app skeleton (verified, gtk4-rs book):** `Application::builder().application_id(APP_ID).build(); app.connect_activate(build_ui); app.run()`.
- [x] **libadwaita Rust pattern (verified, docs.rs/libadwaita):** `adw::Application`/`adw::ApplicationWindow` + `HeaderBar`/`ActionRow`/`Preferences*` widgets for settings UX.
- [x] **ksni tray pattern (verified, docs.rs/ksni):** implement `ksni::Tray` (`id/icon_name/title/menu`) and run service via ksni; menu actions emit commands into GTK/main state channel.
- [x] **Tray limitation reality (verified, Tauri tray docs + Linux norms):** some Linux environments/implementations vary for click events; menu-first tray is safest.
- [x] **Async model:** GTK main loop owns UI; run tokio runtime for ashpd/WS/voice tasks; bridge via `glib::MainContext::default().spawn_local(...)` or channels.

Implementation notes:
```rust
const APP_ID: &str = "ai.freefall.Freefall";
fn main() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run()
}
```
```text
UI MVP panes: Command (text/PTT), Live status, Permissions, Safety/Confirmations, History, Settings.
Tray menu: Start/Stop, Pause/Resume, Mode, Open Window, Quit.
```

### M4 — Skydive-parity interaction layer (research)

- [x] **Skydive behavior targets (verified, OpenAI primary):** live desktop control, voice/text switch, start-before-finish speaking, interrupt/steer, overlay annotations, take-over by user, stop controls, custom instructions, memory reset, sensitive-action caution.
- [x] **Linux PTT baseline (verified refs):** capture mic via `cpal` (Rust) or PipeWire/Pulse source; VAD/noise suppression via `webrtc-vad`/Silero (later) or DeepFilterNet preprocessing; local STT first (Whisper/faster-whisper sidecar) to avoid network dependency.
- [x] **Realtime/interrupt path (verified, OpenAI Realtime docs):** Realtime conversations/VAD/WebSocket guides define speech-to-speech/session/event model and VAD/barge-in patterns. Use for phase-2 streaming mode.
- [x] **Overlay constraints (verified, layer-shell/wlim/wayscriber):** Wayland overlay requires compositor protocol support (layer-shell on wlroots). GNOME may not expose needed layer-shell behavior for arbitrary overlays; provide fallback (non-overlay highlight/panel).
- [x] **Input arbitration pattern (verified, OpenAI/Anthropic/Open Interpreter):** user input wins; pause on manual takeover; explicit stop; confirmations for consequential actions.

Implementation notes:
```text
Voice modes:
- MVP: PTT -> record -> STT -> text prompt -> existing brain/session flow
- Phase 2: streaming mic -> realtime STT/VAD -> interruptible agent speech/actions
- Always show mic state + hotkey + stop

Overlay:
- X11: transparent always-on-top click-through annotation window
- Wayland wlroots: gtk4-layer-shell surface
- GNOME fallback: in-app pointer/location card + no screen drawing claim
```

### M5 — Computer-use/model parity + policy (research)

- [x] **OpenAI computer-use model (verified, API docs):** screenshot/observe -> model action -> client executes -> return result loop. Good baseline for cross-model "computer use" adapter.
- [x] **Anthropic confirmation hook (verified, SDK docs):** `confirm` callback before each tool call; reject/refuse pattern. Useful for local policy gate.
- [x] **Gemini computer-use (verified, docs):** screenshot+action loop with safety decisions/human supervision guidance.
- [x] **Freefall protocol fit (verified, code/schema):** already has screenshot/act/ax/confirm/target_window; can extend for live feed metadata, action classes, and voice events.

Implementation notes:
```text
Policy engine (local): action_class={observe, click, type, scroll, app_switch, file_write, delete, send_message, shell, credential}
Default: observe/click/type/scroll ask-by-mode; delete/send/shell/credential => explicit confirm.
Audit record: timestamp, action, target, decision, user response, result.
Model adapters:
- OpenAI-compatible responses/chat tool loop
- local llama.cpp/Ollama text-only fallback (no direct vision-computer-use unless model supports)
- optional Realtime voice adapter
```

### M6 — Packaging/release hardening (research)

- [x] **Existing Linux packaging (verified, code):** `clients/linux/packaging/build-appimage.sh`, `AppRun`, `freefall.desktop`, `freefall.svg`; CI builds AppImage; release workflow uploads AppImage.
- [x] **Deb/RPM tooling (verified):** `cargo-deb` and `cargo-generate-rpm` are straightforward for Rust binaries + assets; Tauri bundler/cargo-packager are alternatives.
- [x] **Autostart/desktop/icon specs (verified):** freedesktop autostart/desktop-entry/icon-theme specs.
- [x] **Update pattern (verified):** AppImageUpdate for AppImage delta/update metadata; package-manager-native updates for deb/rpm/Flatpak; keep signed manifest/checksums (Freefall update.py already has manifest/signature/hash model).

Implementation notes:
```bash
# packaging targets (planned)
cargo install cargo-deb cargo-generate-rpm
cargo deb -p freefall-linux-gui --no-build
cargo generate-rpm -p freefall-linux-gui
# AppImage: keep existing build-appimage.sh, add gui binary + desktop/icon/assets
```
```text
Release checklist: version bump, signed checksums, desktop file/app id match, portal permissions docs,
X11/Wayland smoke run, AppImage/deb/rpm install/remove test, update manifest verification.
```

### Open questions to confirm during implementation (tracked)

- [x] Which fork app id to use (`ai.freefall.Freefall` vs `io.github.<owner>.Freefall`) — must match desktop file and Registry registration.
- [x] GNOME overlay fallback UX (no layer-shell arbitrary overlay) — define acceptable non-overlay annotation mode.
- [x] Drive mode on Wayland: Notify* vs EIS (`ConnectToEIS`) path; MVP uses Notify* where supported.
- [x] Voice stack default: local Whisper sidecar (privacy/offline) vs provider STT; keep provider-agnostic.
- [x] Whether to ship Flatpak in MVP (portal-friendly but sidecar/Python bundling constraints).

### Source log for this section (browser-harness headed Chrome)

- https://docs.rs/ashpd/latest/ashpd/desktop/screencast/index.html
- https://docs.rs/ashpd/latest/ashpd/desktop/remote_desktop/index.html
- https://docs.rs/ashpd/latest/ashpd/desktop/global_shortcuts/index.html
- https://docs.rs/ashpd/latest/ashpd/fn.register_host_app.html
- https://gtk-rs.org/gtk4-rs/stable/latest/book/hello_world.html
- https://docs.rs/libadwaita/latest/libadwaita/
- https://docs.rs/ksni/latest/ksni/
- https://docs.rs/global-hotkey/latest/global_hotkey/
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html
- https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.InputCapture.html
- https://developers.openai.com/api/docs/guides/tools-computer-use
- https://developers.openai.com/api/docs/guides/realtime-conversations
- https://openai.com/index/meet-skydive/
- plus code inspection: `clients/Cargo.toml`, `clients/linux/src/*`, `src/freefall/platforms.py`, `src/freefall/act/backend.py`, `src/freefall/update.py`

### 15. Deep-dive addendum (per-step collected data)

#### M0 — concrete data
- [x] App id / desktop file pairing (verified): `ai.freefall.Freefall` <-> `ai.freefall.Freefall.desktop` (basename must match app id for portal registry expectations).
- [x] Desktop entry install paths (freedesktop): `/usr/share/applications/`, `/usr/local/share/applications/`, `~/.local/share/applications/`.
- [x] Autostart path (freedesktop): `$XDG_CONFIG_HOME/autostart/` (fallback `~/.config/autostart/`) with same `.desktop` format; user-controlled.
- [x] Icon paths (freedesktop icon theme spec): `~/.local/share/icons/hicolor/<size>/apps/ai.freefall.Freefall.png` or SVG in `scalable/apps/`.
- [x] Workspace reality (code): one Cargo workspace at `clients/Cargo.toml`; add GUI member there, do not create second workspace.

#### M1 — concrete data
- [x] `platforms.py` current behavior (code): non-win32 => `macos` (bug for Linux fork). Must add Linux detection.
- [x] `act/backend.py` current behavior (code): non-win32 => Quartz backend. Linux path must return Linux backend or safe dry-run stub.
- [x] `update.py` current behavior (code): supports `linux-x86_64` platform and GitHub-hosted signed manifest/hash model already.
- [x] Brain CLI already has useful surfaces (code): `serve`, `config`, `provider`, `decider`, `stt`, `mcp`, `doctor`, `check-update`, `download-update`.
- [x] Doctor probes to add (research): XDG session/display vars, portal bus names (`org.freedesktop.portal.Desktop`, impl portals), PipeWire (`pw-dump`, `wpctl`), AT-SPI bus, GlobalShortcuts/ScreenCast/RemoteDesktop availability.

#### M2 — concrete data
- [x] Ashpd ScreenCast API (docs.rs): `Screencast::new()`, `create_session`, `select_sources(session, SelectSourcesOptions...)`, `start(session, None, StartCastOptions)`, `response().streams()`; stream fields include `pipe_wire_node_id()`, `size()`, `position()`.
- [x] Ashpd RemoteDesktop+ScreenCast combined (docs.rs): create session from `RemoteDesktop`, select devices, select sources on same session via `Screencast`, start via `RemoteDesktop`; get devices+streams.
- [x] Ashpd input notify methods (docs.rs): `notify_keyboard_keycode/keysym`, `notify_pointer_motion/motion_absolute/button/axis/axis_discrete`, `notify_touch_*`.
- [x] Portal RemoteDesktop v2 (portal docs): `ConnectToEIS` exists; if `ConnectToEIS` is called, do NOT use NotifyPointer*/NotifyKeyboard* in that session. MVP: use Notify* path.
- [x] Ashpd GlobalShortcuts types (docs.rs): `GlobalShortcuts`, `BindShortcuts`, `NewShortcut`, `Activated/Deactivated`, `ListShortcuts`, `ConfigureShortcuts`.
- [x] Host app registration (docs.rs): `ashpd::register_host_app(AppID::try_from(...))` (calls host Registry portal). Must be done before portal calls for host app identity.
- [x] PipeWire failure classes (issues): wrong node / no frame (Freefall #1185), wlroots no frames (#416), COSMIC freeze after first frame (#403), Hyprland screencast regressions (#403/#424/#431/#454/#99).
- [x] Existing code already handles first-frame wait (`portal.rs publish_frame/wait_for_first_frame`), but needs better diagnostics and node/format logging.

#### M3 — concrete data
- [x] GTK4 Rust minimal app (gtk4-rs book): `Application::builder().application_id(APP_ID).build()`, `connect_activate`, `ApplicationWindow::builder().application(app)...present()`.
- [x] libadwaita Rust (docs.rs): `adw::Application`, `adw::ApplicationWindow`, `adw::HeaderBar`, `adw::ActionRow`, boxed lists/preferences patterns.
- [x] ksni (docs.rs): implement `ksni::Tray` trait; provide menu with `StandardItem`/`CheckmarkItem`/`RadioGroup`/`SubMenu`; run with tray service handle and update via handle.
- [x] Integration pattern (design): UI state in GTK main context; core session/portal/voice tasks in tokio; cross-thread via `async_channel`/`glib::spawn_future_local`.
- [x] Permissions UI states needed: ScreenCast granted/denied/unknown, RemoteDesktop granted/denied, GlobalShortcuts bound/unbound, Mic granted/denied, AT-SPI available/unavailable.

#### M4 — concrete data
- [x] Skydive observable behaviors to match (OpenAI primary): live screen+control, speak/type, starts before finish speaking, interrupt/steer, overlay annotations, take over by moving mouse/typing, stop (button/Esc twice/hotkey), custom instructions, memory reset, caution before sensitive actions.
- [x] Realtime API building blocks (OpenAI docs): realtime conversations, VAD, websocket transport. VAD gives speech_started/stopped signals for barge-in/turn detection.
- [x] Linux voice stack (practical): capture `cpal` or PipeWire source; PTT MVP; STT via faster-whisper/whisper.cpp sidecar or provider API; optional TTS later.
- [x] Overlay stack (research): X11 override-redirect/composited transparent window; Wayland wlroots `gtk4-layer-shell` (`LayerShell` trait, set layer/anchors/margins/keyboard mode). GNOME: fallback mode (no reliable arbitrary overlay) — mark as capability-limited.
- [x] Safety UX: explicit "Agent active" indicator, mic indicator, stop pill, confirmation modal with exact action text.

#### M5 — concrete data
- [x] OpenAI computer-use guide (developers.openai.com): tool loop / environment-driver pattern (model requests action, client executes, returns observation). Good adapter model.
- [x] Anthropic computer-use (docs): recommends sandbox, least privilege, human confirmation for consequential actions; SDK has `confirm` callback.
- [x] Gemini computer-use (ai.google.dev): screenshot+action loop; client-side execution/sandboxing; human supervision for risky tasks.
- [x] Freefall protocol already supports (code): `screenshot`, `act`, `ax`, `ax_text`, `confirm`, `target_window`, modes, capabilities; extend with voice/action-policy metadata, not rewrite.

#### M6 — concrete data
- [x] Existing assets (code): `clients/linux/packaging/{AppRun,build-appimage.sh,freefall.desktop,freefall.svg}`.
- [x] Existing CI/release (code): Linux e2e + AppImage build in CI; release workflow builds AppImage/MSI/DMG.
- [x] cargo-deb (kornelski/cargo-deb): generates Debian package from Cargo metadata; supports assets/scripts.
- [x] cargo-generate-rpm (cat-in-136): generates RPM from Cargo metadata without rpmbuild spec authoring.
- [x] cargo-packager (tauri-apps): cross-format packager alternative.
- [x] AppImage update (AppImageUpdate/AppImageSpec): embed update info; zsync/delta pattern. Keep signed manifest model.

#### Extra implementation checklist (added)
- [x] Add `clients/linux-gui` crate member in `clients/Cargo.toml`.
- [x] Define canonical app id constant shared by GUI, desktop file, Registry.Register.
- [x] Add Linux platform in Python (`platforms.py`, `act/backend.py`, doctor checks).
- [x] Add backend diagnostics command (`freefall --diagnose` / GUI diagnostics pane).
- [x] Add action-policy table (default decisions) in docs and code.
- [x] Add manual QA matrix: GNOME Wayland, KDE Wayland, Sway/wlroots, X11.
- [x] Add release checklist: checksums, signatures, desktop file validation (`desktop-file-validate`), AppStream/metainfo later.

## 16. Audit follow-up data (added 2026-12-17)

- XFixes: not required for Freefall X11 private capture path (Composite+Damage only); required only XDamage-based implementations (WebRTC XDamage capturer).
- XTest: XTEST extension + XTestFakeInput semantics verified; "refuses while modifier held" is client-side policy in `clients/linux/src/x11.rs:589-690`, not X server behavior.
- ScreenCast portal: persistent remote desktop screen cast sessions can only be handled via the `org.freedesktop.portal.RemoteDesktop` interface (portal XML).
- InputCapture portal: Enable only arms capture; compositor triggers activation on barrier (pointer crossing zone edge).
- GlobalShortcuts: app id required at session creation; must match installed reverse-DNS desktop file.
- GTK4/libadwaita caveats: GTK4 refuses to integrate with any desktop but GNOME; GTK custom surface support removed (GNOME gtk#2132); gtk4-layer-shell unavailable on GNOME/Mutter.
- ashpd: tokio is a default feature; `features = ["tokio"]` is redundant/harmless.
- §9 domain reachability confirmed (no dead URLs): freedesktop desktop-entry/autostart/icon-theme specs, Registry XML, PipeWire/GNOME portal GitLab trackers, xdg-desktop-portal/Venipa/nativeapi/Hyprland/COSMIC/wlroots trackers, code.hyprland.org/xdg-desktop-portal-hyprland redirects to wiki.hyprland.org, cpal, agent-desktop, openinterpreter, Anthropic/Gemini computer-use docs. wlim: no direct hit.

