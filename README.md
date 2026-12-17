<p align="center">
  <img src="assets/yo-chat.svg" width="100%" alt="LostMe · Yo Chat — Your very own Jarvis">
</p>

<p align="center">
  <a href="#quick-start"><strong>Quick start</strong></a> &nbsp; · &nbsp;
  <a href="https://github.com/SnakeCherry/Yo-Chat/tree/main">Assistant source</a> &nbsp; · &nbsp;
  <a href="https://github.com/SnakeCherry/Yo-Chat/blob/main/ASSISTANT.md">User guide</a> &nbsp; · &nbsp;
  <a href="LICENSE">MIT license</a>
</p>

**Yo Chat** is my very own JARVIS. I shout Yo Chat + instruction, and it does it for me. It's optimised for Apple Silicon Macs, and everything runs offline. 

> **“Yo Chat, open the browser.”**<br>
> Firefox opens.<br>
> **“Open Gmail.”**<br>
> Your inbox opens in Firefox.<br>
> **“That’s enough.”**<br>
> Yo Chat goes back to waiting for its wake phrase.

Hold your talk shortcut for a single request, or turn on hands-free mode for follow-ups. The menu bar shows how long you have left to speak. The default is 15 seconds.

## How it works

| What you say | What handles it | Where it runs |
| --- | --- | --- |
| “Open DaVinci.” | A saved nickname launches DaVinci Resolve. | macOS |
| “Bring up that OpenAI app.” | Qwen3-4B can match a paraphrase to a registered app. | Mac · Metal |
| “Click the Settings button.” | Freefall checks for a unique accessible button in the shared app. If needed, Holo4 examines the screen. | Mac or Spark |
| “Work out why this window is stuck.” | Holo4 plans a sequence of actions using screen context. | DGX Spark |

Whisper transcribes speech on the Mac. The wake detector keeps a short rolling buffer in memory. When visual planning is needed, the app can send request text and screenshots to your Spark over SSH. Use **Private mode** to limit capture to one application.

## Quick start

The assistant is a **source preview** on `main`. The upstream Freefall release has a different feature set.

You’ll need macOS 14 or later on Apple silicon, Swift 6 command-line tools, Python 3.12 or 3.13 and `uv`. Setup currently expects a compatible OpenWhispr installation with the Whisper base model downloaded. It checks both files against [pinned checksums](https://github.com/SnakeCherry/Yo-Chat/blob/main/src/freefall/assistant/services.py).

```sh
git clone --branch main https://github.com/SnakeCherry/Yo-Chat.git
cd Yo-Chat
./scripts/install.sh --brain
./scripts/assistant setup
./scripts/assistant build
open local/YoChat.app
```

The app still appears as **Freefall** in Finder and macOS permissions. After setup, open it directly. It starts Whisper and the local classifier and tries to connect to the SSH host `spark`. For visual tasks, follow the [Spark setup notes](https://github.com/SnakeCherry/Yo-Chat/blob/main/ASSISTANT.md#manage-from-the-freefall-folder).

Start in **Dry Run** to see what the assistant would do. Choose **Drive** when you want it to control the foreground app.

## Teach it your vocabulary

Say **“Chat, when I say uni, I mean Blackboard”** and choose **Save** in the menu. Next time, say **“open uni.”** You can also edit `local/config/aliases.json` directly. The [example configuration](https://github.com/SnakeCherry/Yo-Chat/blob/main/scripts/assistant-defaults/aliases.json) includes app nicknames, folders and websites.

When a prompt says **Say yes or no**, say **yes** to approve the displayed action or **no** to decline. Hold the talk keys, or answer directly during the hands-free follow-up window. Outside that window, use your wake phrase first. A prompt never turns on the microphone. For a task switch, **yes** interrupts the current task and **no** keeps it running. Choose **Do next** in the app to queue instead.

In **Settings → Voice**, choose “Yo Chat” or “Hey Chat”, change the follow-up window or select apps that turn off hands-free listening. Anyone within earshot can trigger a voice command. Use push-to-talk for sensitive work.

## Built on Freefall

Yo Chat is a fork of [Freefall](https://github.com/walidboulanouar/freefall) by Walid Boulanouar and the Freefall contributors. The original [Freefall guide](https://github.com/walidboulanouar/freefall/blob/4ddb9ab5ba59b7576f63ae4d8a7423344bd25bee/README.md) covers the upstream app, command grammar and safety controls.

[Security](SECURITY.md) · [MIT license](LICENSE)
