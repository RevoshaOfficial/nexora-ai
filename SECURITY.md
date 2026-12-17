# Security

Yo Chat is a personal, local-first voice assistant for macOS. It can click, type and open apps on your Mac, so please report problems privately.

## Reporting a vulnerability

Open a private security advisory on this repository (Security tab > Report a vulnerability). Please do not open a public issue for a vulnerability.

## What the app does to protect you

- **Confirmation for irreversible actions.** Sending a message or email, deleting, purchases, payments and entering credentials ask first.
- **Passwords stay out.** Password and secure text fields are never read or sent, and the app covers the focused password field in every frame. If it cannot tell whether a field is a password field, it sends no frame.
- **Keys stay in the environment.** API keys are read from the environment at call time. `.env` and the `local/` folder are never committed.
- **Local first.** Voice recognition, wake-phrase detection and everyday shortcuts run on your Mac. Complex requests send screenshots only to the model server you configure.
- **You can always stop it.** Esc twice stops everything, and touching the mouse or keyboard pauses it.

Yo Chat is a fork of [Freefall](https://github.com/walidboulanouar/freefall) (MIT). Problems in the upstream code can also be reported there.
