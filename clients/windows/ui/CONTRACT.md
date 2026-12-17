# Freefall for Windows: the app window

Freefall.exe replaces the terminal windows (freefall.cmd's "What should
Freefall do?" prompt and the "Freefall brain" console). It is one small
window that looks like the panel on freefall.run (and like the old macOS
popover, see `git show 74f5aac^:app/Sources/FreefallApp/PopoverView.swift`
and its siblings Components.swift, OnboardingStyle.swift, SettingsView.swift).

## Pieces and owners

- `clients/windows/ui/` (HTML, CSS, JS, images): the whole look. No build
  step, no framework, no CDN, no web fonts from the network: plain files
  that WebView2 loads from the app. Owner: the UI work.
- Everything else (the Rust host `Freefall.exe` with WebView2, the brain
  process, keys, updates, running tasks, installer, tests, CI): owner: the
  functionality work.

## The window

- About 420 x 640 logical px, resizable within sensible limits, rounded
  Windows 11 frame, title "Freefall", app icon = the orange drop.
- Tray icon (orange drop) with Open, and Quit. Closing the window hides it
  to the tray while the brain keeps running; Quit stops the brain too.
- Ctrl+Space (global) shows the window and focuses the task field.
- No console window ever appears: the brain runs hidden, its output goes to
  `%LOCALAPPDATA%\Freefall\logs\brain.log`.

## Screens (UI)

1. Starting: the drop, "Starting Freefall..." while the brain comes up.
   Error variant: what went wrong, buttons "Try again" and "Open log".
2. Setup (first run, no key saved): pick how Freefall plans:
   "Sign in with Claude" (Claude Console account), "Use an API key"
   (provider list from `state.providers`, a password field), or
   "Try the offline demo". Short line on what leaves the PC.
3. Main panel, like the website card:
   - header: drop + "Freefall", status pill (Ready / Working / Offline),
     gear (settings).
   - task field "Ask Freefall to do something" with the Ctrl+Space hint
     chip and a mic button (disabled with a tooltip while
     `state.voice` is false).
   - segmented control Dry-run / Background / Drive, with one line under
     it saying what the mode does:
       Dry-run: "Plans and shows each step. Nothing is clicked or typed."
       Background: "Works inside the target app. Your pointer stays put."
       Drive: "Moves the pointer and types for you. Esc twice stops."
   - "Now": the running task card: title, timer, red Stop button, the
     step list (done = orange check, active = orange ring, pending =
     grey ring, failed = red), each step with its seconds.
   - "Earlier": finished tasks, collapsed, newest first.
   - an update banner when `state.update` is set: "Freefall X is ready"
     [Restart to update].
4. Settings: provider/model in use, keys per vendor (saved / not saved,
   replace, remove), sign in/out of Claude, "Open log", version, "Check
   for updates", Quit Freefall.

Light theme like the website by default, a matching dark theme under
`prefers-color-scheme: dark`. Accent orange from the site (#F2541B-ish
drop gradient), ink navy #0F1B2D for primary buttons, system font stack
"Segoe UI Variable", "Segoe UI", sans-serif.

## Bridge

JSON messages over WebView2: UI to host with
`window.chrome.webview.postMessage(obj)`, host to UI with
`PostWebMessageAsJson`, received in JS by
`window.chrome.webview.addEventListener('message', e => e.data)`.
When `window.chrome?.webview` is missing (a normal browser), `app.js`
uses a built-in mock host so the UI can be previewed and screenshotted;
`index.html?mock=setup|ready|running|error|update` picks the scene.

UI to host:

| type | fields | meaning |
|---|---|---|
| `ready` | | the page loaded; host answers with `state` |
| `run` | `text`, `mode` ("dry-run"/"background"/"drive") | start a task |
| `stop` | | stop the running task (same as Esc twice) |
| `setMode` | `mode` | remember the default mode |
| `signInClaude` | | start the Claude Console sign-in |
| `signOutClaude` | | forget the Claude Console sign-in |
| `saveKey` | `vendor`, `key` | save a key (DPAPI) |
| `removeKey` | `vendor` | forget a saved key |
| `useDemo` | | plan with the offline demo model |
| `retry` | | start the brain again |
| `openLog` | | open brain.log |
| `checkUpdate` | | look for an update now |
| `applyUpdate` | | install the waiting update (the app closes and reopens) |
| `hide` | | hide to the tray |
| `quit` | | stop the brain and exit |

Host to UI:

| type | fields |
|---|---|
| `state` | `brain`: "starting" / "ready" / "error"; `detail` (text for error); `needsSetup` (bool); `provider` (e.g. "anthropic:claude-haiku-5-5"); `providers`: [{`vendor`, `label`, `saved` (bool)}]; `claudeSignedIn` (bool); `mode`; `voice` (bool); `version`; `update`: null or {`version`} |
| `focus` | Show the task panel and focus the task field |
| `taskStarted` | `id`, `text`, `mode` |
| `step` | `id`, `index`, `label`, `status`: "active"/"done"/"failed", `ms` (when done) |
| `say` | `id`, `text` (what Freefall says to the user) |
| `taskEnded` | `id`, `outcome`: "done"/"stopped"/"failed", `detail` |
| `notice` | `level`: "info"/"error", `text` |

The host sends a full `state` whenever any of its fields change. Unknown
message types are ignored on both sides.

## Live session: the floating drop

The main way to use Freefall. Behaviour goal: a hands-free session that runs
on top of whatever the user is doing. Our own look (the orange drop, our
colours and wording), not a copy of another product's artwork.

1. Start: Ctrl+Space anywhere, the mic button, or "Start session" in the
   panel. The panel hides; a small orange drop floats at the top centre of
   the screen with a status word and a stop (x) button.
2. It greets with a caption under the drop ("Tell me what to do") and
   listens continuously. No push to talk: voice detection finds each
   utterance. The caption shows what it heard, then what it says.
3. It works in the user's real apps with the real pointer (Drive). The
   session stays open between requests: "left", "now faster", "make that
   bold" are follow-ups that keep their context.
4. Speaking while it works redirects it. "Stop" stops the task, not the
   session.
5. Moving the mouse or typing takes over at once: status "Paused, you have
   control". It goes on at the next request.
6. Before a risky action (sending, deleting, paying) it pauses and asks on
   the overlay: what it will do, [Allow] [Don't allow]. No answer = no.
7. End: the x, Esc twice, or Ctrl+Space again. The microphone and screen
   sharing stop right then, and the drop disappears.
8. Clicking the drop opens a small text field, so typing works too.

Dry-run and Background stay available for typed tasks in the panel.

First session only, in the panel: a consent screen that says plainly what
Freefall shares (screen and voice text, and with whom), that it will move the
pointer and type, and how to stop. Starting needs an explicit click. If voice
needs a speech model, the same screen offers the download with its size and
progress; without it the session works by typing.

### Overlay window

`ui/overlay.html` (with overlay.css and overlay.js) in a second WebView2:
transparent, topmost, never takes focus except while the text field is open,
click-through outside its controls, on the monitor in use, and left out of
screen capture so the agent never sees or clicks it. Same bridge and the same
mock approach: `overlay.html?mock=listening|heard|working|saying|confirm|paused|typing|error`.

UI to host (either page unless noted):

| type | fields | meaning |
|---|---|---|
| `startSession` | | start a live session |
| `endSession` | | end it |
| `giveConsent` | | the user accepted the consent screen (panel) |
| `installSpeech` | | download the speech model (panel) |
| `sessionText` | `text` | a typed request in the session |
| `confirm` | `id`, `allow` (bool) | answer a confirmation |
| `mute` | `on` (bool) | stop or resume listening |
| `overlayRects` | `rects`: [{`x`,`y`,`w`,`h`}] in CSS px; `shown`: the same for what is drawn (bar, caption, text field, confirmation) | the clickable areas; the host shows only the drawn areas, so everything else is see-through and click-through |
| `overlayInput` | `open` (bool) | the text field opened or closed (focus allowed only while open) |

Host to UI:

| type | fields |
|---|---|
| `session` | `status`: "off" / "starting" / "listening" / "hearing" / "thinking" / "working" / "paused" / "error"; `muted`; `detail` |
| `level` | `value` 0..1 (microphone level, about 15 per second while listening) |
| `heard` | `text`, `final` (bool) |
| `say` | as above, also shown as the caption |
| `confirmRequest` | `id`, `summary` |
| `confirmClosed` | `id` |

Extra `state` fields: `consented` (bool); `speech`: {`ready` (bool),
`installing` (bool), `progress` 0..1, `sizeMb`, `name`} or null when this PC
has no speech model to offer (the session is then typed); `sharesWith` (the
provider's display name); `voiceSharesWith` ("" while speech is turned into
text on this PC: the audio never leaves it); `target` (Background mode's app,
or null).

Voice: with the speech model ready, the microphone opens when the session is
connected and closes on mute or at the end. Voice detection finds each
utterance; while a session is open every utterance is a request (short noises
are dropped, and the brain ignores what is not speech). Confirmations are
answered with the buttons only, never by voice.

### Consent and focus rules

- `focus` takes an optional `reason`. Without it (tray, second launch): show
  the panel and focus the task field, never the consent screen. With
  `reason: "session"` (Ctrl+Space before consent): show the consent screen.
- "Agree and start" sends `giveConsent`, then `startSession`.
- The host enforces it: `startSession` without recorded consent starts
  nothing and answers `focus` with `reason: "session"`. `giveConsent` counts
  only from the panel page, never from the overlay.
- After consent the host handles Ctrl+Space itself: start, or end.
- The overlay page posts `ready`; the host answers with `state` and
  `session`. The overlay WebView is at least 460 x 260 CSS px.
